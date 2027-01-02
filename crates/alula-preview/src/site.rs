//! A short-lived, read-only project origin for the preview panel.
#[cfg(test)]
mod tests;
use percent_encoding::percent_decode_str;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Owns the listener until the panel closes or navigates away.
pub struct Site {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Site {
    /// Serve an existing project HTML file and return its encoded loopback URL.
    ///
    /// # Errors
    /// Fails for inaccessible or disallowed paths and listener startup errors.
    pub fn open(project: &Path, selected: &Path) -> io::Result<(Self, String)> {
        let root = local_path(project)?;
        let selected = local_path(selected)?;
        let relative = selected.strip_prefix(&root).map_err(|_| denied())?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let mut url = url::Url::parse(&format!("http://{addr}/")).map_err(|_| denied())?;
        {
            let mut segments = url.path_segments_mut().map_err(|_| denied())?;
            for part in relative {
                segments.push(part.to_str().ok_or_else(denied)?);
            }
        }
        let (_, mime) = resource(&root, url.path()).ok_or_else(denied)?;
        if mime != "text/html" || url.as_str().len() > 4096 {
            return Err(denied());
        }
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = thread::Builder::new()
            .name("preview-http".into())
            .spawn(move || {
                let root = Arc::new(root);
                while !done.load(Ordering::Acquire) {
                    match listener.accept() {
                        // Bound concurrent connections, including speculative browser sockets.
                        Ok((stream, _)) if Arc::strong_count(&root) <= 8 => {
                            let root = root.clone();
                            let done = done.clone();
                            let _ = thread::Builder::new().spawn(move || {
                                let _ = respond(stream, &root, &done);
                            });
                        }
                        Ok(_) => (),
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::park_timeout(Duration::from_millis(15));
                        }
                        Err(_) => break,
                    }
                }
            })?;
        Ok((
            Self {
                addr,
                stop,
                worker: Some(worker),
            },
            url.into(),
        ))
    }

    /// Whether a toolbar navigation keeps this origin alive.
    pub fn owns(&self, raw: &str) -> bool {
        crate::local_url(raw).is_some_and(|url| {
            url.scheme() == "http"
                && url.host_str() == Some("127.0.0.1")
                && url.port() == Some(self.addr.port())
        })
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "Keep the verbatim Windows prefix for comparison with GetFinalPathNameByHandleW"
)]
fn local_path(path: &Path) -> io::Result<std::path::PathBuf> {
    path.canonicalize()
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn resource(root: &Path, raw: &str) -> Option<(File, &'static str)> {
    let mut path = root.to_owned();
    for segment in raw.strip_prefix('/')?.split('/') {
        let part = percent_decode_str(segment).decode_utf8().ok()?;
        if part.is_empty()
            || part.starts_with('.')
            || part.ends_with(['.', ' '])
            || part.contains(['/', '\\', ':', '\0'])
        {
            return None;
        }
        path.push(part.as_ref());
        let meta = fs::symlink_metadata(&path).ok()?;
        if meta.is_symlink() {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
            };
            if meta.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_HIDDEN) != 0
            {
                return None;
            }
        }
    }
    let mime = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => return None,
    };
    if !path.is_file() || local_path(&path).ok()? != path {
        return None;
    }
    let file = File::open(&path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    // Reject aliases and junction swaps between validation and open.
    #[cfg(windows)]
    if handle_path(&file)? != path {
        return None;
    }
    Some((file, mime))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn handle_path(file: &File) -> Option<std::path::PathBuf> {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buf = vec![0u16; 32768];
    // SAFETY: the borrowed file keeps its handle open and the buffer is writable for len units.
    let len = unsafe {
        GetFinalPathNameByHandleW(file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0)
    } as usize;
    (len > 0 && len < buf.len()).then(|| std::ffi::OsString::from_wide(&buf[..len]).into())
}

fn respond(mut stream: TcpStream, root: &Path, stop: &AtomicBool) -> io::Result<()> {
    let timeout = Duration::from_secs(3);
    // Accepted sockets inherit the listener's nonblocking mode on Windows.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    let start = Instant::now();
    let mut buf = [0; 16384];
    let mut used = 0;
    while start.elapsed() < timeout && !stop.load(Ordering::Acquire) {
        let n = stream.read(&mut buf[used..])?;
        if n == 0 {
            break;
        }
        used += n;
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        match req.parse(&buf[..used]) {
            Ok(httparse::Status::Partial) => continue,
            Err(_) => break,
            Ok(_) => (),
        }
        let host = stream.local_addr()?.to_string();
        let mut hosts = req
            .headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case("host"));
        if hosts.next().map(|h| h.value) != Some(host.as_bytes())
            || hosts.next().is_some()
            || req.headers.iter().any(|h| {
                h.name.eq_ignore_ascii_case("sec-fetch-site")
                    && !matches!(h.value, b"same-origin" | b"none")
            })
            || !matches!(req.method, Some("GET" | "HEAD"))
            || stop.load(Ordering::Acquire)
        {
            break;
        }
        let path = req
            .path
            .unwrap_or_default()
            .split('?')
            .next()
            .unwrap_or_default();
        let Some((file, mime)) = resource(root, path) else {
            break;
        };
        let size = file.metadata()?.len();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {size}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n"
        )?;
        if req.method == Some("GET") {
            io::copy(&mut file.take(size), &mut stream)?;
        }
        return Ok(());
    }
    stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

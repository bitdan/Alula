//! `pair`、`devices`、`access`、`revoke`、`status` 和运行中的服务怎么说话。
//!
//! 服务在状态目录的 `host/` 里听一个 Unix 套接字。目录只有本人能进，所以连得上的就是同一个用户
//! （或者 root）。命令发一行 JSON，服务回一行或几行；`pair` 连着就是还在配对，断开就是不配了。
//! 链接和二维码只经过这里，不写进文件和日志。
//!
//! Windows 上还没有实现，服务能运行，但不能配对。

#![cfg_attr(windows, allow(dead_code, reason = "套接字只有 Unix 上有"))]

use std::path::Path;

use winc_config::Json;

use crate::cli::{Ask, access, access_name};

/// 服务答复发起命令的一方，返回假时对方已经走了。
pub type Answer = Box<dyn FnMut(&Json) -> bool + Send>;

/// 连接上发生的事。
pub enum Said {
    /// 要做一件事，答复写给 [`Answer`]。
    Ask(Ask, Answer),
    /// 对方断开了。
    Gone,
}

fn write(ask: &Ask) -> Json {
    let text = |text: &str| Json::String(text.to_owned());
    match ask {
        Ask::Pair(access) => {
            Json::object([("do", text("pair")), ("access", text(access_name(*access)))])
        }
        Ask::Devices => Json::object([("do", text("devices"))]),
        Ask::Status => Json::object([("do", text("status"))]),
        Ask::Access(device, access) => Json::object([
            ("do", text("access")),
            ("device", text(device)),
            ("access", text(access_name(*access))),
        ]),
        Ask::Revoke(device) => Json::object([("do", text("revoke")), ("device", text(device))]),
    }
}

fn read(line: &str) -> Option<Ask> {
    let json = Json::parse(line)?;
    let part = |key: &str| json.get(key).and_then(Json::as_str);
    match part("do")? {
        "pair" => Some(Ask::Pair(access(part("access")?)?)),
        "devices" => Some(Ask::Devices),
        "status" => Some(Ask::Status),
        "access" => Some(Ask::Access(
            part("device")?.to_owned(),
            access(part("access")?)?,
        )),
        "revoke" => Some(Ask::Revoke(part("device")?.to_owned())),
        _ => None,
    }
}

/// 没有连上服务的原因。
#[derive(Debug)]
pub enum Unreachable {
    /// 没有在运行。
    NotRunning,
    /// 这个系统上还不支持。
    #[cfg_attr(unix, allow(dead_code, reason = "只有 Windows 上会这样"))]
    Unsupported,
    /// 别的，附上系统给的原因。
    Failed(std::io::Error),
}

/// 正在听的套接字，丢弃时删掉文件。
pub struct Listener {
    #[cfg(unix)]
    path: std::path::PathBuf,
}

impl Listener {
    /// 在状态目录 `state` 里听，连接上发生的事交给 `heard`，附上连接的编号。
    ///
    /// 只能在独占了状态目录以后调用：上次没有删掉的套接字会换成新的。
    ///
    /// # Errors
    ///
    /// 建不了目录或套接字时返回错误。
    pub fn start(
        state: &Path,
        heard: impl Fn(u64, Said) + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        #[cfg(unix)]
        return unix::listen(state, std::sync::Arc::new(heard));
        #[cfg(not(unix))]
        {
            let _ = (state, heard);
            Ok(Self {})
        }
    }
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// 让状态目录 `state` 的服务做 `ask`，每收到一行答复调用一次 `line`，直到服务说完。
///
/// # Errors
///
/// 连不上或中途断开时返回原因。
pub fn ask(state: &Path, ask: &Ask, line: impl FnMut(&Json)) -> Result<(), Unreachable> {
    #[cfg(unix)]
    return unix::ask(state, ask, line);
    #[cfg(not(unix))]
    {
        let _ = (state, write(ask), line);
        Err(Unreachable::Unsupported)
    }
}

#[cfg(unix)]
mod unix {
    use std::io::{self, BufRead, BufReader, ErrorKind, Read, Write};
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use winc_config::Json;

    use super::{Ask, Listener, Said, Unreachable, read, write};

    type Heard = Arc<dyn Fn(u64, Said) + Send + Sync>;

    /// 一条命令最多这么长。
    const LONGEST: u64 = 4096;

    /// 对方不收时最多等这么久：答复在主线程上写。
    const WRITE: Duration = Duration::from_secs(1);

    fn path(state: &Path) -> PathBuf {
        state.join("host").join("control.sock")
    }

    pub fn listen(state: &Path, heard: Heard) -> io::Result<Listener> {
        let path = path(state);
        let dir = state.join("host");
        (std::fs::DirBuilder::new().recursive(true).mode(0o700)).create(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = UnixListener::bind(&path)?;
        let made = Listener { path };
        std::thread::Builder::new()
            .name("control".to_owned())
            .spawn(move || accept(&listener, &heard))?;
        Ok(made)
    }

    fn accept(listener: &UnixListener, heard: &Heard) {
        for (id, stream) in (1..).zip(listener.incoming()) {
            let Ok(stream) = stream else {
                // 例如打开的文件太多，歇一会儿再来。
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            let heard = Arc::clone(heard);
            // 开不了线程时连接随闭包丢弃，对方会看到断开。
            let _ = (std::thread::Builder::new().name("control-client".to_owned()))
                .spawn(move || serve(id, stream, &heard));
        }
    }

    fn serve(id: u64, stream: UnixStream, heard: &Heard) {
        let Ok(mut out) = stream.try_clone() else {
            return;
        };
        let _ = out.set_write_timeout(Some(WRITE));
        let mut input = BufReader::new(stream.take(LONGEST));
        let mut line = String::new();
        let Some(ask) = (input.read_line(&mut line).ok()).and_then(|_| read(&line)) else {
            return;
        };
        let answer = move |json: &Json| {
            (out.write_all(json.compact().as_bytes()))
                .and_then(|()| out.write_all(b"\n"))
                .is_ok()
        };
        heard(id, Said::Ask(ask, Box::new(answer)));
        // 对方不会再说什么，读到结尾就是断开了。
        let _ = io::copy(&mut input, &mut io::sink());
        heard(id, Said::Gone);
    }

    pub fn ask(state: &Path, ask: &Ask, mut line: impl FnMut(&Json)) -> Result<(), Unreachable> {
        let mut stream = UnixStream::connect(path(state)).map_err(|error| match error.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => Unreachable::NotRunning,
            _ => Unreachable::Failed(error),
        })?;
        let mut talk = || -> io::Result<()> {
            stream.write_all(format!("{}\n", write(ask).compact()).as_bytes())?;
            for answer in BufReader::new(&stream).lines() {
                let answer = Json::parse(&answer?).ok_or(ErrorKind::InvalidData)?;
                line(&answer);
                if answer.get("more").is_none() {
                    return Ok(());
                }
            }
            Err(ErrorKind::UnexpectedEof.into())
        };
        talk().map_err(Unreachable::Failed)
    }
}

#[cfg(test)]
mod tests {
    use alula_remote::Access;

    use super::*;

    #[test]
    fn what_is_asked_arrives_unchanged() {
        for ask in [
            Ask::Pair(Access::Read),
            Ask::Pair(Access::Operate),
            Ask::Pair(Access::FullAuto),
            Ask::Devices,
            Ask::Status,
            Ask::Access("手机".to_owned(), Access::Read),
            Ask::Revoke("客厅的「平板」\n".to_owned()),
        ] {
            assert_eq!(read(&write(&ask).compact()), Some(ask));
        }
        for bad in [
            "",
            "{}",
            r#"{"do":"stop"}"#,
            r#"{"do":"pair","access":"all"}"#,
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}

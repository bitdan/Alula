//! 对话里的图片：按内容存一份，缩略图、清理都在这里。
//!
//! 编号是内容的 SHA-256，手机发的、电脑上粘贴或附上的、续上会话时读回来的同一张图是同一个编号，也只存一份。放在用户
//! 缓存目录的 `media` 里，文件名就是编号，所以从路径就知道是哪一张；缩略图放在它旁边。
//!
//! 图片的内容都不可信：先看字节数和文件头里的宽高，超过上限的不解码；解不开只影响这一张。
//!
//! 除了 [`Library::known`] 只读文件的开头，别的都要在后台线程上调用。

#![allow(
    clippy::disallowed_methods,
    reason = "只读写本机的缓存目录；附上的文件在后台线程上读"
)]

mod probe;
#[cfg(test)]
mod tests;
mod thumbnail;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest, Sha256};
use winc_preview::image::{self, Pixels, Source};

use probe::{Kind, Probe, probe};

/// 一张图片最多这么多字节。
pub const BYTES: u64 = 32 * 1024 * 1024;
/// 一张图片最多这么多像素（宽 × 高）。
const PIXELS: u64 = 64_000_000;
/// 缩略图的长边，像素。
pub const THUMB_EDGE: u32 = 480;
/// 缩略图的质量。
const THUMB_QUALITY: u8 = 82;
/// 默认保留的天数。
pub const KEEP_DAYS: u16 = 30;
/// 全部图片加起来最多这么多字节，再多就从最早的删起。
const MOST: u64 = 2 * 1024 * 1024 * 1024;
/// 隔这么久清理一次。
const CLEAN: Duration = Duration::from_secs(6 * 60 * 60);
/// 又用到时，离上次记下的时间不到这么久就不再改它。
const TOUCH: Duration = Duration::from_secs(60 * 60);
/// 看宽高时读文件开头的这么多字节。JPEG 的宽高在附加信息后面，附加信息的一段最长 64 KiB。
const HEAD: u64 = 256 * 1024;
/// 编号的长度。
const ID: usize = 64;

/// 存着的一张图片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// 编号：内容的 SHA-256，64 个小写的十六进制字符。
    pub id: String,
    /// 看到的宽，像素；照片里记着的方向已经算进去。
    pub width: u32,
    /// 看到的高，像素。
    pub height: u32,
    /// 字节数。
    pub bytes: u64,
}

/// 图片显示不出来的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// 已经清理掉，或者原来的文件不在了。
    Gone,
    /// 太大、不认识，或者内容坏了。
    Broken,
}

/// 图片存放的地方。
#[derive(Debug, Clone)]
pub struct Library {
    dir: PathBuf,
    /// 以前的版本存手机发来的图片的目录：不再往里放，Codex 的旧会话还指着它，和现在的一起到期清理。
    old: PathBuf,
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static TEST: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// 测试里把图片放在 `dir`；没设时一张也不存。
#[cfg(any(test, feature = "test-support"))]
pub fn use_folder_for_test(dir: Option<PathBuf>) {
    TEST.with(|test| *test.borrow_mut() = dir);
}

/// 能在对话里显示的图片文件（按扩展名看）。别的附上时还是只写名字。
pub fn is_shown(path: &Path) -> bool {
    let named = path.extension().and_then(|ext| ext.to_str());
    named.is_some_and(|ext| Kind::of_extension(&ext.to_ascii_lowercase()).is_some())
}

/// 内容 `bytes` 只有开头时也行：看出来的宽高，看不出来时为 `None`。
pub(crate) fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    let found = probe(bytes)?;
    Some((found.width, found.height))
}

impl Library {
    /// 当前用户的；测试里没有指定目录时为 `None`。
    pub fn user() -> Option<Self> {
        #[cfg(any(test, feature = "test-support"))]
        if crate::data::testing() {
            return TEST.with(|test| test.borrow().clone()).map(Self::at);
        }
        let base = winc_config::files::cache_dir()
            .unwrap_or_else(|| std::env::temp_dir().join(winc_version::product::DIR));
        Some(Self::at(base))
    }

    /// 放在目录 `base` 里。
    pub fn at(base: PathBuf) -> Self {
        Self {
            dir: base.join("media"),
            old: base.join("phone"),
        }
    }

    /// 存下一张图片，已经有同样的就不再写；返回它和文件的路径。
    ///
    /// # Errors
    ///
    /// 太大、不认识，或者写不进去时返回 [`Lost::Broken`]。
    pub fn add(&self, bytes: &[u8]) -> Result<(Stored, PathBuf), Lost> {
        let found = check(bytes.len() as u64, bytes)?;
        let id = name(bytes);
        let path = self.dir.join(format!("{id}.{}", found.kind.extension()));
        match std::fs::metadata(&path) {
            Ok(meta) if meta.len() == bytes.len() as u64 => touch(&path, &meta),
            _ => self.write(&path, bytes).map_err(|_| Lost::Broken)?,
        }
        let stored = Stored {
            id,
            width: found.width,
            height: found.height,
            bytes: bytes.len() as u64,
        };
        Ok((stored, path))
    }

    /// 把文件 `path` 存一份；本来就是这里的不再存。
    ///
    /// # Errors
    ///
    /// 文件不在了返回 [`Lost::Gone`]，其余同 [`Library::add`]。
    pub fn add_file(&self, path: &Path) -> Result<Stored, Lost> {
        if self.id_of(path).is_some() {
            return self.known(path).ok_or(Lost::Gone);
        }
        let meta = std::fs::metadata(path).map_err(|_| Lost::Gone)?;
        // 管道、设备文件读起来没有终点。
        if !meta.is_file() || meta.len() > BYTES {
            return Err(Lost::Broken);
        }
        let mut bytes = Vec::new();
        let file = File::open(path).map_err(|_| Lost::Broken)?;
        // 看过大小以后可能又变长了。
        (file.take(BYTES + 1).read_to_end(&mut bytes)).map_err(|_| Lost::Broken)?;
        self.add(&bytes).map(|(stored, _)| stored)
    }

    /// 文件 `path` 就是这里存着的一张时，它是哪一张。只读文件的开头，可以在界面线程上调用。
    pub fn known(&self, path: &Path) -> Option<Stored> {
        let id = self.id_of(path)?.to_owned();
        let file = File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        let mut head = Vec::new();
        file.take(HEAD).read_to_end(&mut head).ok()?;
        let found = check(meta.len(), &head).ok()?;
        touch(path, &meta);
        Some(Stored {
            id,
            width: found.width,
            height: found.height,
            bytes: meta.len(),
        })
    }

    /// 文件 `path` 是不是放在这里的一张。
    pub fn holds(&self, path: &Path) -> bool {
        self.id_of(path).is_some()
    }

    /// 把文件 `path` 移进来，返回新的位置。
    ///
    /// # Errors
    ///
    /// 同 [`Library::add_file`]，这时原来的文件还在。
    pub fn take(&self, path: &Path) -> Result<PathBuf, Lost> {
        let kept = self.find(&self.add_file(path)?.id).ok_or(Lost::Gone)?;
        let _ = std::fs::remove_file(path);
        Ok(kept)
    }

    /// 把存着的一张 `from` 另存为 `to`。
    ///
    /// # Errors
    ///
    /// 读写失败时返回原因。
    pub fn export(from: &Path, to: &Path) -> io::Result<()> {
        // 目标可能就是源文件或它的硬链接，直接覆盖会截断源文件。
        let mut source = std::fs::File::open(from)?;
        if from == to {
            return Ok(());
        }
        let mut copy = tempfile::NamedTempFile::new_in(to.parent().unwrap_or(Path::new(".")))?;
        io::copy(&mut source, &mut copy)?;
        drop(source);
        copy.persist(to)?;
        Ok(())
    }

    /// `path` 在这里、名字是编号时，返回编号。
    fn id_of<'a>(&self, path: &'a Path) -> Option<&'a str> {
        let id = path.file_stem()?.to_str()?;
        (path.parent() == Some(&self.dir) && is_id(id)).then_some(id)
    }

    /// 编号为 `id` 的原图在哪里；已经清理时为 `None`。`id` 可以是外面送来的。
    pub fn find(&self, id: &str) -> Option<PathBuf> {
        if !is_id(id) {
            return None;
        }
        (Kind::ALL.into_iter())
            .map(|kind| self.dir.join(format!("{id}.{}", kind.extension())))
            .find(|path| path.is_file())
    }

    /// 打开编号为 `id` 的原图：文件、字节数和媒体类型。
    ///
    /// # Errors
    ///
    /// 已经清理时返回 [`Lost::Gone`]。
    pub(crate) fn read(&self, id: &str) -> Result<(File, u64, &'static str), Lost> {
        let path = self.find(id).ok_or(Lost::Gone)?;
        let file = File::open(&path).map_err(|_| Lost::Gone)?;
        let meta = file.metadata().map_err(|_| Lost::Gone)?;
        touch(&path, &meta);
        let kind = (Kind::ALL.into_iter())
            .find(|kind| path.extension() == Some(kind.extension().as_ref()));
        Ok((file, meta.len(), kind.map_or("", Kind::media_type)))
    }

    /// 缩略图，长边最多 [`THUMB_EDGE`] 的 JPEG；没有时现在生成。
    ///
    /// # Errors
    ///
    /// 原图已经清理，或者解不开时返回原因。
    pub fn thumb(&self, id: &str) -> Result<Vec<u8>, Lost> {
        let original = self.find(id).ok_or(Lost::Gone)?;
        let path = self.dir.join(format!("{id}.thumb"));
        if let Some(ready) = thumbnail::cached(&path) {
            return Ok(ready);
        }
        let jpeg = encode(&thumbnail::open(&original)?).ok_or(Lost::Broken)?;
        // 存不下只是下次再生成一遍。
        let _ = self.write(&path, &jpeg);
        Ok(jpeg)
    }

    /// 解码好的缩略图。
    ///
    /// # Errors
    ///
    /// 同 [`Library::thumb`]。
    pub fn thumb_pixels(&self, id: &str) -> Result<Pixels, Lost> {
        image::thumbnail::decode_bytes(&self.thumb(id)?, THUMB_EDGE).map_err(|_| Lost::Broken)
    }

    /// 解码整张图，方向已经转正；很大的缩到长边 2560 像素。
    ///
    /// # Errors
    ///
    /// 同 [`Library::thumb`]。
    pub fn pixels(&self, id: &str) -> Result<Pixels, Lost> {
        open(&self.find(id).ok_or(Lost::Gone)?)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        // 照片只给本人看。
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&self.dir)?;
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        file.write_all(bytes)?;
        match file.persist(path) {
            Ok(_) => Ok(()),
            // 几处同时存同一张：Windows 上别处正在读它时换不上去，内容一样，有就行。
            Err(_) if path.is_file() => Ok(()),
            Err(error) => Err(error.error),
        }
    }

    /// 删去保留了超过 `keep` 的图片（`None` 是不限），其余的加起来超过 `most` 字节时再从最早的删起。
    /// 读不到和删不掉的跳过。
    fn clean(&self, now: SystemTime, keep: Option<Duration>, most: u64) {
        /// 原图和它的缩略图：最近用到的时间、一共多少字节、有哪些文件。
        struct Item(SystemTime, u64, Vec<PathBuf>);
        let mut items: HashMap<PathBuf, Item> = HashMap::new();
        for dir in [&self.dir, &self.old] {
            let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
            for entry in entries {
                let path = entry.path();
                // 不跟随链接。
                let Some(meta) = entry.metadata().ok().filter(std::fs::Metadata::is_file) else {
                    continue;
                };
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                let thumb = path.extension().is_some_and(|ext| ext == "thumb");
                let item = (items.entry(path.with_extension(""))).or_insert(Item(
                    SystemTime::UNIX_EPOCH,
                    0,
                    Vec::new(),
                ));
                // 缩略图跟着原图走；剩下它自己时当成最早的。
                if !thumb {
                    item.0 = item.0.max(modified);
                }
                item.1 += meta.len();
                item.2.push(path);
            }
        }
        let mut items: Vec<Item> = items.into_values().collect();
        items.sort_by_key(|item| std::cmp::Reverse(item.0));
        let mut total = 0;
        for Item(used, bytes, paths) in items {
            total += bytes;
            let age = now.duration_since(used).unwrap_or_default();
            if keep.is_some_and(|keep| age >= keep) || total > most {
                for path in paths {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }
}

/// 到时候了，或者改了保留的天数，就在后台清理一遍；`days` 为 0 是一直保留，只受总大小的限制。
pub(crate) fn clean_later(days: u16) {
    static LAST: Mutex<Option<(Instant, u16)>> = Mutex::new(None);
    if crate::data::testing() {
        return;
    }
    let now = Instant::now();
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|(at, with)| with == days && now < at + CLEAN) {
            return;
        }
        *last = Some((now, days));
    }
    let keep = (days > 0).then(|| Duration::from_secs(u64::from(days) * 24 * 60 * 60));
    if let Some(library) = Library::user() {
        winc_editor::background::spawn_blocking(move || {
            library.clean(SystemTime::now(), keep, MOST);
        });
    }
}

fn is_id(text: &str) -> bool {
    text.len() == ID && (text.bytes()).all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 内容的编号。
fn name(bytes: &[u8]) -> String {
    let mut id = String::with_capacity(ID);
    for byte in Sha256::digest(bytes) {
        let _ = write!(id, "{byte:02x}");
    }
    id
}

/// 小图保留原文件（尤其是透明截图），大图缩小后再发到手机。
pub(crate) fn file_preview(bytes: &[u8], limit: usize) -> Option<String> {
    let found = check(bytes.len() as u64, bytes).ok()?;
    if bytes.len() <= limit {
        return Some(data_encoding::BASE64.encode(bytes));
    }
    let mut pixels = decode(bytes, found).ok()?;
    for edge in [1600, 960, THUMB_EDGE] {
        pixels = shrink(pixels, edge);
        let jpeg = encode(&pixels)?;
        if jpeg.len() <= limit {
            return Some(data_encoding::BASE64.encode(&jpeg));
        }
    }
    None
}

/// 一共 `len` 字节、以 `head` 开头的图片能不能收。
fn check(len: u64, head: &[u8]) -> Result<Probe, Lost> {
    let found = (len <= BYTES).then(|| probe(head)).flatten();
    found
        .filter(|p| p.width > 0 && p.height > 0)
        .filter(|p| u64::from(p.width) * u64::from(p.height) <= PIXELS)
        .ok_or(Lost::Broken)
}

/// 又用到了：从现在起重新算保留的时间。
fn touch(path: &Path, meta: &std::fs::Metadata) {
    let now = SystemTime::now();
    let recent =
        (meta.modified().ok()).is_some_and(|at| now.duration_since(at).unwrap_or_default() < TOUCH);
    if !recent && let Ok(file) = File::options().write(true).open(path) {
        let _ = file.set_modified(now);
    }
}

/// 互传文件的预览，不把文件复制到会话图片库。
///
/// # Errors
///
/// 文件丢失、超出限制或无法解码时返回对应的原因。
pub fn file_thumbnail(path: &Path) -> Result<Pixels, Lost> {
    thumbnail::open(path)
}

/// 读出并解码一张存着的图。
fn open(path: &Path) -> Result<Pixels, Lost> {
    let bytes = std::fs::read(path).map_err(|_| Lost::Gone)?;
    decode(&bytes, check(bytes.len() as u64, &bytes)?)
}

pub(crate) fn partial_jpeg(bytes: &[u8]) -> Result<Pixels, Lost> {
    let found = check(bytes.len() as u64, bytes)?;
    // A transfer can trigger several decodes before the final thumbnail.
    if found.kind != Kind::Jpeg || u64::from(found.width) * u64::from(found.height) > 16_000_000 {
        return Err(Lost::Broken);
    }
    decode(bytes, found).map(|pixels| shrink(pixels, THUMB_EDGE))
}

fn decode(bytes: &[u8], found: Probe) -> Result<Pixels, Lost> {
    let picture = image::load_bytes(bytes).map_err(|_| Lost::Broken)?;
    match picture.source {
        Source::Raster(pixels) => Ok(probe::upright(pixels, found.turn)),
        Source::Vector(_) => Err(Lost::Broken),
    }
}

/// 按比例缩到长边不超过 `edge`；本来就不超过的不动。
pub fn shrink(pixels: Pixels, edge: u32) -> Pixels {
    let long = pixels.width.max(pixels.height);
    if long <= edge {
        return pixels;
    }
    let scale = |n: u32| (u64::from(n) * u64::from(edge) / u64::from(long)).max(1) as u32;
    image::resize(&pixels, scale(pixels.width), scale(pixels.height))
}

/// 编码成 JPEG；透明的地方是白色。
pub(crate) fn encode(pixels: &Pixels) -> Option<Vec<u8>> {
    let size = |n: u32| u16::try_from(n).ok();
    let (width, height) = (size(pixels.width)?, size(pixels.height)?);
    let rgb: Vec<u8> = (pixels.rgba.as_chunks::<4>().0.iter())
        .flat_map(|&[r, g, b, a]| {
            let over = |c: u8| {
                let (c, a) = (u32::from(c), u32::from(a));
                ((c * a + 255 * (255 - a)) / 255) as u8
            };
            [over(r), over(g), over(b)]
        })
        .collect();
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, THUMB_QUALITY)
        .encode(&rgb, width, height, jpeg_encoder::ColorType::Rgb)
        .ok()?;
    Some(jpeg)
}

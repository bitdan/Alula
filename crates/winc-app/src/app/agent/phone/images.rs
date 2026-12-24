//! 手机随消息发来的图片：存成文件，作为图片交给 Agent，和粘贴到输入框的图片（`chat::paste`）一样。
//!
//! 存在用户缓存目录下的 `phone`，名字由这里定。发出以后还留着：Codex 轮到这条消息时才读，Claude 也可能
//! 再按路径打开它。留 7 天，和粘贴的图片相同；没有发出的由 `alula-remote` 马上删掉。

#![allow(
    clippy::disallowed_methods,
    reason = "只读写本机的缓存目录，不会是远端的路径"
)]

use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use alula_agent::chat::Input;
use winc_i18n::t;

use crate::app::agent::chat::remote::Message;

/// 图片保留的时间。
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// 全部图片加起来最多这么多字节，再多就从最早的删起。
const MOST: u64 = 1024 * 1024 * 1024;

const EXTENSION: &str = "jpg";

/// 存放的目录：用户缓存目录下的 `phone`，无法确定时在系统临时目录里。
pub(super) fn folder() -> PathBuf {
    let base = winc_config::files::cache_dir().unwrap_or_else(|| std::env::temp_dir().join("winc"));
    base.join("phone")
}

/// 把 `jpeg` 存进 `dir`，返回文件的路径。顺便清理旧的。
///
/// # Errors
///
/// 目录建不了或写入失败时返回错误，不留下半个文件。
pub(super) fn save(dir: &Path, jpeg: &[u8]) -> io::Result<PathBuf> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    // 照片只给本人看。
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)?;
    let now = SystemTime::now();
    clean(dir, now, MOST.saturating_sub(jpeg.len() as u64));
    let stamp = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut n = 0;
    loop {
        let path = dir.join(format!("{stamp}-{n}.{EXTENSION}"));
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(jpeg) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error);
                }
                return Ok(path);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(error) => return Err(error),
        }
    }
}

/// 删去 `dir` 里太旧的图片，其余的加起来超过 `most` 字节时再从最早的删起。读不到和删不掉的跳过。
fn clean(dir: &Path, now: SystemTime, most: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut images: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|e| e == EXTENSION))
        .filter_map(|entry| {
            // 不跟随链接。
            let meta = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some((meta.modified().ok()?, meta.len(), entry.path()))
        })
        .collect();
    images.sort_by_key(|image| std::cmp::Reverse(image.0));
    let mut total = 0;
    for (modified, len, path) in images {
        total += len;
        let old = now.duration_since(modified).is_ok_and(|age| age >= KEEP);
        if old || total > most {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// 远程服务启动时在后台清理：以后不再发图片，旧的也不会一直留着。
#[cfg_attr(test, allow(dead_code, reason = "测试不碰用户的目录"))]
pub(crate) fn clean_later() {
    winc_editor::background::spawn_blocking(|| clean(&folder(), SystemTime::now(), MOST));
}

/// 手机发来的一条消息；带着图片时，对话里显示的末尾写上几张。
pub(crate) fn message(text: &str, images: Vec<PathBuf>, now: bool, sent: String) -> Message {
    let mut message = Message {
        steer: now,
        sent: Some(sent),
        ..Message::plain(text)
    };
    if !images.is_empty() {
        let note = t!("agent-phone-images", count = images.len());
        message.shown.push_str(&format!("\n\n↳ {note}"));
        message.input.extend(images.into_iter().map(Input::Image));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<PathBuf> {
        let mut names: Vec<PathBuf> = (std::fs::read_dir(dir).unwrap())
            .map(|entry| entry.unwrap().path())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn images_get_names_of_their_own_and_old_ones_go() {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("phone");
        let first = save(&dir, b"one").unwrap();
        let second = save(&dir, b"two").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert!(first.starts_with(&dir) && second.starts_with(&dir));

        let old = SystemTime::now() - KEEP - Duration::from_secs(60);
        let file = std::fs::File::options().write(true).open(&first).unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        // 不是这里存的不动。
        let other = dir.join("notes.txt");
        std::fs::write(&other, "x").unwrap();
        let third = save(&dir, b"three").unwrap();
        let mut left = vec![second, third, other];
        left.sort();
        assert_eq!(names(&dir), left);
    }

    #[test]
    fn the_oldest_go_when_there_is_too_much() {
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        for (n, age) in [30, 20, 10].into_iter().enumerate() {
            let file = std::fs::File::create_new(dir.path().join(format!("{n}.jpg"))).unwrap();
            file.set_len(100).unwrap();
            file.set_modified(now - Duration::from_secs(age)).unwrap();
        }
        clean(dir.path(), now, 250);
        assert_eq!(
            names(dir.path()),
            [dir.path().join("1.jpg"), dir.path().join("2.jpg")]
        );
    }
}

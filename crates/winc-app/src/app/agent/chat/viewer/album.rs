//! 把同一条消息中的图片按顺序保存到选中的目录。
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use super::{App, PictureAnswer};

impl App {
    pub(in crate::app::agent) fn save_album(&mut self, ids: Vec<Option<String>>, dir: PathBuf) {
        self.picture_job(move |library| {
            let mut saved = 0;
            for (index, id) in ids.iter().enumerate() {
                let source = id.as_ref().and_then(|id| library.as_ref()?.find(id));
                if source.is_some_and(|path| export(&path, &dir, index + 1).is_ok()) {
                    saved += 1;
                }
            }
            PictureAnswer::Album(saved, ids.len() - saved)
        });
    }
}

// 先复制到临时文件，写完才显示为原图。不覆盖目录里的文件。
#[allow(
    clippy::disallowed_methods,
    reason = "原图来自本机媒体库，目标是本机文件夹选择器返回的目录"
)]
fn export(source: &Path, dir: &Path, number: usize) -> io::Result<()> {
    let mut input = File::open(source)?;
    let mut copy = tempfile::NamedTempFile::new_in(dir)?;
    io::copy(&mut input, &mut copy)?;
    let name = super::save_name(source);
    let mut path = dir.join(format!("{number:02}-{name}"));
    for suffix in 2.. {
        match copy.persist_noclobber(&path) {
            Ok(_) => return Ok(()),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                copy = error.file;
                path = dir.join(format!("{number:02}-{suffix}-{name}"));
            }
            Err(error) => return Err(error.error),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_existing_files_and_original_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("12345678.png");
        let name = super::super::save_name(&source);
        let existing = dir.path().join(format!("01-{name}"));
        std::fs::write(&existing, b"existing").unwrap();
        std::fs::write(&source, b"original").unwrap();
        export(&source, dir.path(), 1).unwrap();
        assert_eq!(std::fs::read(existing).unwrap(), b"existing");
        assert_eq!(
            std::fs::read(dir.path().join(format!("01-2-{name}"))).unwrap(),
            b"original"
        );
    }
}

//! 手机上新建对话时逐层选文件夹：列出一个目录里的子目录。
//!
//! 只列本机盘上的：网络上的连不上时要等很久，远端主机的不归这里管。读盘放在后台线程，读好以后叫醒界面
//! 线程答复（见 `crate::winc::phone::browse`）。

use std::io;
use std::path::{Component, Path, PathBuf, Prefix};

use alula_remote as remote;

use crate::app::agent::chat::saved::dir_key;
use crate::app::workspace::picker::home_dir;

/// 一次最多列出几个。
const MOST: usize = 500;

/// 是不是手机上能选的位置：本机上的完整路径。不看它在不在。
pub(crate) fn browsable(path: &Path) -> bool {
    let elsewhere = path.components().any(|part| match part {
        Component::ParentDir => true,
        Component::Prefix(prefix) => !matches!(prefix.kind(), Prefix::Disk(_)),
        _ => false,
    });
    path.is_absolute() && !elsewhere && winc_backend::locate(path).is_none()
}

/// `dir` 里的子目录，按名字排列，不含隐藏的；`None` 是最上面一层：主目录和各个盘。
///
/// # Errors
///
/// 不是本机的目录，或者读不了时返回错误。
pub(crate) fn list(dir: Option<&Path>) -> io::Result<remote::Folders> {
    let Some(dir) = dir else {
        return Ok(remote::Folders {
            folders: (home_dir().into_iter().chain(roots()))
                .map(|dir| project(&dir))
                .collect(),
            ..remote::Folders::default()
        });
    };
    if !browsable(dir) {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut folders = children(dir)?;
    folders.sort_by_cached_key(|folder| folder.name.to_lowercase());
    let more = folders.len() > MOST;
    folders.truncate(MOST);
    Ok(remote::Folders {
        path: Some(dir_key(dir)),
        parent: dir.parent().map(dir_key),
        folders,
        more,
    })
}

fn project(dir: &Path) -> remote::Project {
    let name = winc_editor::display_name(dir);
    remote::Project {
        path: dir_key(dir),
        // 盘的根目录没有名字，显示的是路径。
        name: match name.trim_end_matches('\\') {
            "" => name.into_owned(),
            short => short.to_owned(),
        },
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "只访问本机：调用前已经用 `browsable` 核对过"
)]
fn children(dir: &Path) -> io::Result<Vec<remote::Project>> {
    let is_dir = |entry: &std::fs::DirEntry| {
        let kind = entry.file_type().ok()?;
        // 链接要看指向的是不是目录。
        Some(kind.is_dir() || kind.is_symlink() && std::fs::metadata(entry.path()).ok()?.is_dir())
    };
    Ok(std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter(|entry| !hidden(entry) && is_dir(entry) == Some(true))
        // 名字写不成 UTF-8 的送过去再送回来就不是它了。
        .filter(|entry| entry.file_name().to_str().is_some())
        .map(|entry| project(&entry.path()))
        .collect())
}

fn hidden(entry: &std::fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
        };
        let special = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
        if (entry.metadata()).is_ok_and(|data| data.file_attributes() & special != 0) {
            return true;
        }
    }
    entry.file_name().to_string_lossy().starts_with('.')
}

/// 各个盘；不访问它们，空的光驱和断开的网络盘也在里面。
#[cfg(windows)]
#[allow(unsafe_code)]
fn roots() -> Vec<PathBuf> {
    // SAFETY: 只查询，返回各盘是否存在的位图。
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (b'A'..=b'Z')
        .enumerate()
        .filter(|&(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, letter)| PathBuf::from(format!("{}:\\", char::from(letter))))
        .collect()
}

#[cfg(not(windows))]
fn roots() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_listed_level_by_level() {
        let top = list(None).unwrap();
        assert_eq!((top.path, top.parent), (None, None));
        assert!(!top.folders.is_empty());

        let dir = tempfile::tempdir().unwrap();
        for name in ["b", "A", ".git", "A/inner"] {
            winc_backend::fs::create_dir_all(dir.path().join(name)).unwrap();
        }
        winc_backend::fs::write(dir.path().join("file"), "").unwrap();
        let found = list(Some(dir.path())).unwrap();
        let names: Vec<&str> = found.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["A", "b"], "不列文件和隐藏的，不分大小写排");
        assert!(!found.more);
        let inner = list(Some(Path::new(&found.folders[0].path))).unwrap();
        assert_eq!(inner.parent, found.path);
        assert_eq!(inner.folders[0].name, "inner");
    }

    #[test]
    fn only_full_paths_on_this_computer_are_browsable() {
        for bad in ["", "project", "../x", r"\\server\share", "//server/../x"] {
            assert!(!browsable(Path::new(bad)), "{bad}");
            assert!(list(Some(Path::new(bad))).is_err(), "{bad}");
        }
        assert!(browsable(&std::env::temp_dir()));
        assert!(!browsable(&std::env::temp_dir().join("..")));
        assert!(list(Some(&std::env::temp_dir().join("没有这个目录"))).is_err());
    }
}

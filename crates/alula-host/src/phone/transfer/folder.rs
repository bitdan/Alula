//! 收到的文件放在哪里。
//!
//! 用户设过的（`agent.transferFolder`）要已经在那里，不替它建：盘没插上时建出来的是另一个地方。没设过时用系统「下载」
//! 目录下的 `Alula`，没有就建。不能用时说明原因，不换地方。

use std::io;
use std::path::{Path, PathBuf};

use winc_i18n::t;

use super::name::PENDING;

/// 默认的文件夹的名字。
const NAME: &str = "Alula";

/// 接收文件夹不能用的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderProblem {
    /// 没设过，也找不到系统的「下载」目录。
    NoDownloads,
    /// 写的不是这台电脑上的完整路径。
    NotAbsolute(PathBuf),
    /// 不在了。
    Missing(PathBuf),
    /// 不是文件夹。
    NotFolder(PathBuf),
    /// 建不了或读不了，附上系统给的原因。
    Unusable(PathBuf, String),
}

impl FolderProblem {
    /// 出了什么事。
    pub fn text(&self) -> String {
        let show = |path: &Path| path.display().to_string();
        match self {
            Self::NoDownloads => t!("agent-transfer-no-downloads").to_owned(),
            Self::NotAbsolute(path) => t!("agent-transfer-not-absolute", path = show(path)),
            Self::Missing(path) => t!("agent-transfer-missing", path = show(path)),
            Self::NotFolder(path) => t!("agent-transfer-not-folder", path = show(path)),
            Self::Unusable(path, error) => {
                t!(
                    "agent-transfer-unusable",
                    path = show(path),
                    error = error.as_str()
                )
            }
        }
    }
}

/// 接收文件夹：`set` 是用户设的，`downloads` 是系统的「下载」目录。`create` 为真时建好默认的那个。
pub(super) fn find(
    set: Option<&Path>,
    downloads: Option<&Path>,
    create: bool,
) -> Result<PathBuf, FolderProblem> {
    let Some(set) = set else {
        let folder = downloads.ok_or(FolderProblem::NoDownloads)?.join(NAME);
        if create {
            let made = std::fs::create_dir_all(&folder);
            made.map_err(|e| FolderProblem::Unusable(folder.clone(), e.to_string()))?;
        }
        return match std::fs::metadata(&folder) {
            Ok(meta) if !meta.is_dir() => Err(FolderProblem::NotFolder(folder)),
            _ => Ok(folder),
        };
    };
    let folder = set.to_path_buf();
    if !folder.is_absolute() || winc_backend::is_remote(&folder) {
        return Err(FolderProblem::NotAbsolute(folder));
    }
    match std::fs::metadata(&folder) {
        Ok(meta) if meta.is_dir() => Ok(folder),
        Ok(_) => Err(FolderProblem::NotFolder(folder)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(FolderProblem::Missing(folder)),
        Err(e) => Err(FolderProblem::Unusable(folder, e.to_string())),
    }
}

/// 用户要把接收文件夹设成 `folder`：没有就建好，再试试能不能写。
///
/// # Errors
///
/// 不能用时返回原因，这时不要设。
pub fn prepare(folder: &Path) -> Result<(), FolderProblem> {
    if folder.is_absolute() && !winc_backend::is_remote(folder) && !folder.exists() {
        let made = std::fs::create_dir_all(folder);
        made.map_err(|e| FolderProblem::Unusable(folder.to_path_buf(), e.to_string()))?;
    }
    try_writing(&find(Some(folder), None, false)?)
}

/// 在 `folder` 里写一个临时文件，马上删掉。
pub(super) fn try_writing(folder: &Path) -> Result<(), FolderProblem> {
    let tried = tempfile::NamedTempFile::new_in(folder);
    let tried = tried.and_then(tempfile::NamedTempFile::close);
    tried.map_err(|e| FolderProblem::Unusable(folder.to_path_buf(), e.to_string()))
}

/// 文件夹 `folder` 里放没收完的文件的目录，没有就建。
///
/// `folder` 是解析过链接的；现在解析出来的不一样了，或者那个目录是链接，说明有人想把文件引到别处，返回错误。
pub(super) fn pending(folder: &Path) -> io::Result<PathBuf> {
    if winc_config::files::canonicalize(folder)? != folder {
        return Err(io::Error::other("the folder now leads elsewhere"));
    }
    let dir = folder.join(PENDING);
    match std::fs::create_dir(&dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    // 不跟随链接；目录联接也算链接。
    match std::fs::symlink_metadata(&dir)?.is_dir() {
        true => Ok(dir),
        false => Err(io::Error::other("not a plain directory")),
    }
}

/// 系统的「下载」目录；找不到时为 `None`。
pub fn downloads() -> Option<PathBuf> {
    imp::downloads()
}

/// `folder` 所在的盘还剩多少字节给当前用户用。
pub(super) fn free(folder: &Path) -> io::Result<u64> {
    imp::free(folder)
}

/// 打开时不跟随链接的标志。
pub(super) const NO_FOLLOW: NoFollow = imp::NO_FOLLOW;

#[cfg(windows)]
type NoFollow = u32;
#[cfg(unix)]
type NoFollow = i32;

#[cfg(windows)]
mod imp {
    #![allow(unsafe_code, reason = "这两样系统只给了 C 接口")]

    use std::ffi::OsString;
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::ptr::null_mut;

    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OPEN_REPARSE_POINT, GetDiskFreeSpaceExW,
    };
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
    };

    pub(super) const NO_FOLLOW: u32 = FILE_FLAG_OPEN_REPARSE_POINT;

    /// 用户可以把它移到别的盘，所以问系统，不拼 `%USERPROFILE%\Downloads`。
    pub(super) fn downloads() -> Option<PathBuf> {
        let mut path = null_mut();
        let flags = KF_FLAG_DONT_VERIFY.cast_unsigned();
        // SAFETY: 编号有效；令牌为空表示当前用户；`path` 是可写的输出指针。
        let result =
            unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, flags, null_mut(), &mut path) };
        let found = (result >= 0 && !path.is_null()).then(|| {
            // SAFETY: 成功时指向以 0 结尾的 UTF-16，释放以前一直有效。
            let wide = unsafe {
                let len = (0..).take_while(|&at| *path.add(at) != 0).count();
                std::slice::from_raw_parts(path, len)
            };
            PathBuf::from(OsString::from_wide(wide))
        });
        // SAFETY: 不管成没成都要由调用方释放，空指针也允许。
        unsafe { CoTaskMemFree(path.cast()) };
        found
    }

    pub(super) fn free(folder: &Path) -> io::Result<u64> {
        let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        // SAFETY: 路径以 0 结尾，`free` 是可写的输出指针，另外两个按文档可以为空。
        let done = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, null_mut(), null_mut()) };
        match done {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(free),
        }
    }
}

#[cfg(unix)]
mod imp {
    #![allow(unsafe_code, reason = "系统只给了 C 接口")]

    use std::ffi::CString;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    pub(super) const NO_FOLLOW: i32 = libc::O_NOFOLLOW;

    fn home() -> Option<PathBuf> {
        std::env::home_dir().filter(|home| home.is_absolute())
    }

    /// 问系统，得到的可能以 `~` 开头。
    #[cfg(target_os = "macos")]
    pub(super) fn downloads() -> Option<PathBuf> {
        let mut path = [0; libc::PATH_MAX as usize];
        // SAFETY: 两个参数都是系统定义的值，返回的状态只给下面用。
        let state = unsafe {
            libc::sysdir_start_search_path_enumeration(
                libc::sysdir_search_path_directory_t::SYSDIR_DIRECTORY_DOWNLOADS,
                libc::sysdir_search_path_domain_mask_t::SYSDIR_DOMAIN_MASK_USER,
            )
        };
        // SAFETY: 缓冲区有文档要求的 `PATH_MAX` 个字节。
        if unsafe { libc::sysdir_get_next_search_path_enumeration(state, path.as_mut_ptr()) } == 0 {
            return None;
        }
        // SAFETY: 成功时系统写进了以 0 结尾的字符串，`path` 在这里一直有效。
        let found = unsafe { std::ffi::CStr::from_ptr(path.as_ptr()) };
        let found = Path::new(std::ffi::OsStr::from_bytes(found.to_bytes()));
        match found.strip_prefix("~") {
            Ok(rest) => Some(home()?.join(rest)),
            Err(_) => Some(found.to_path_buf()),
        }
    }

    /// 桌面环境写在 `user-dirs.dirs` 里；没有桌面的机器没有这个文件，用 `~/Downloads`。
    #[cfg(not(target_os = "macos"))]
    pub(super) fn downloads() -> Option<PathBuf> {
        let home = home()?;
        let config = (std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
            .filter(|dir| dir.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        let text = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
        Some(from_user_dirs(&text, &home).unwrap_or_else(|| home.join("Downloads")))
    }

    /// 文件里写的「下载」目录：`XDG_DOWNLOAD_DIR="$HOME/下载"`，或者一个完整路径。
    #[cfg_attr(target_os = "macos", allow(dead_code, reason = "只有测试用"))]
    pub(super) fn from_user_dirs(text: &str, home: &Path) -> Option<PathBuf> {
        let value = (text.lines())
            .filter_map(|line| line.trim().strip_prefix("XDG_DOWNLOAD_DIR="))
            .next_back()?
            .trim()
            .strip_prefix('"')?
            .strip_suffix('"')?;
        let mut plain = String::new();
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            plain.extend(match c {
                '\\' => chars.next(),
                c => Some(c),
            });
        }
        match plain.strip_prefix("$HOME") {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                Some(home.join(rest.trim_start_matches('/')))
            }
            _ => Some(PathBuf::from(plain)).filter(|path| path.is_absolute()),
        }
    }

    pub(super) fn free(folder: &Path) -> io::Result<u64> {
        let path = CString::new(folder.as_os_str().as_bytes())?;
        // SAFETY: 全是整数的结构体，全零是有效的值。
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        // SAFETY: 路径以 0 结尾，`stat` 是可写的输出指针。
        if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
            return Err(io::Error::last_os_error());
        }
        #[allow(clippy::unnecessary_cast, reason = "各系统上的宽度不同")]
        let free = (stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64);
        Ok(free)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_knows_the_downloads_folder_and_free_space() {
        let downloads = downloads().unwrap();
        assert!(downloads.is_absolute(), "{downloads:?}");
        let dir = tempfile::tempdir().unwrap();
        assert!(free(dir.path()).unwrap() > 0);
    }

    #[test]
    fn a_chosen_folder_must_be_there_and_the_default_is_made() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("Downloads");
        let shown = find(None, Some(&downloads), false).unwrap();
        assert!(!shown.exists() && shown == downloads.join("Alula"));
        assert!(find(None, Some(&downloads), true).unwrap().is_dir());
        assert_eq!(find(None, None, true), Err(FolderProblem::NoDownloads));

        let chosen = |path: &Path| find(Some(path), Some(&downloads), true);
        let gone = dir.path().join("gone");
        assert_eq!(chosen(&gone), Err(FolderProblem::Missing(gone.clone())));
        assert!(!gone.exists(), "不替用户建");
        let relative = PathBuf::from("inbox");
        assert_eq!(chosen(&relative), Err(FolderProblem::NotAbsolute(relative)));
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert_eq!(chosen(&file), Err(FolderProblem::NotFolder(file)));
        assert_eq!(chosen(dir.path()).unwrap(), dir.path());
    }

    #[cfg(unix)]
    #[test]
    fn linux_desktops_say_where_downloads_are() {
        let read = |line: &str| imp::from_user_dirs(line, Path::new("/home/me"));
        let whole =
            "# made by xdg\nXDG_DESKTOP_DIR=\"$HOME/桌面\"\nXDG_DOWNLOAD_DIR=\"$HOME/下载\"\n";
        assert_eq!(read(whole), Some("/home/me/下载".into()));
        assert_eq!(
            read(r#"XDG_DOWNLOAD_DIR="/data/a\"b""#),
            Some(r#"/data/a"b"#.into())
        );
        for bad in ["", "XDG_DOWNLOAD_DIR=\"Downloads\"", "XDG_DOWNLOAD_DIR=x"] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}

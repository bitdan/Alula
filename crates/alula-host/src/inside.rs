//! 一个路径是不是在会话的目录里：对话里的引用、手机发来的路径都不可信，打开以前先过这一关。
//!
//! 先只按写法判断，再去碰磁盘：`\\server\share` 不能让本机去连它，管道和设备不能去打开。写法在目录里的再解析
//! 符号链接和目录联接，指到外面去的不算。

use std::path::{Component, Path, PathBuf};

/// 目录里的一个文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inside {
    /// 完整路径，照给的写法，只去掉了 `.` 和 `..`。
    pub path: PathBuf,
    /// 解析过链接的完整路径。读内容用它：检查过的就是它。
    pub real: PathBuf,
}

/// `path` 是 `root` 里的哪个文件，相对路径从 `dir` 算起；不存在、不是普通文件、在 `root` 之外，或者 `dir`
/// 不在本机时为 `None`。在后台调用。
pub fn find(dir: &Path, root: &Path, path: &str) -> Option<Inside> {
    if winc_backend::is_remote(dir) || !plain(Path::new(path)) {
        return None;
    }
    let root = lexical(root)?;
    let path = lexical(&dir.join(path))?;
    if !within(&path, &root) {
        return None;
    }
    let real = |p: &Path| winc_config::files::canonicalize(p).ok();
    let inside = Inside {
        real: real(&path)?,
        path,
    };
    let fine = within(&inside.real, &real(&root)?) && winc_backend::fs::is_file(&inside.real);
    fine.then_some(inside)
}

/// `path` 从 `dir` 算起怎么写，用 `/` 隔开，上一层是 `..`；不在 `root` 里，或者名字写不成 UTF-8 时为 `None`。
/// 不访问磁盘。[`find`] 认得写出来的。
pub fn relative(dir: &Path, root: &Path, path: &Path) -> Option<String> {
    let (dir, root, path) = (lexical(dir)?, lexical(root)?, lexical(path)?);
    if !within(&path, &root) {
        return None;
    }
    let same = (dir.components().zip(path.components()))
        .take_while(|(a, b)| same_part(*a, *b))
        .count();
    let up = dir.components().skip(same).map(|_| Some(".."));
    let down = path.components().skip(same).map(|c| c.as_os_str().to_str());
    let parts: Vec<&str> = up.chain(down).collect::<Option<_>>()?;
    Some(parts.join("/"))
}

/// 不是设备、不是文件里的另一个数据流。这些写法在 Windows 上有别的意思，别处只是普通的名字。
fn plain(path: &Path) -> bool {
    !cfg!(windows)
        || path.components().all(|part| match part {
            Component::Prefix(prefix) => matches!(prefix.kind(), std::path::Prefix::Disk(_)),
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                !name.contains(':') && !name.ends_with(['.', ' ']) && !is_device(&name)
            }
            _ => true,
        })
}

/// `CON`、`nul.txt`、`COM1` 这些在任何目录里都是设备。
pub(crate) fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |kind: &str| {
        (stem.strip_prefix(kind)).is_some_and(|n| {
            matches!(n.chars().next(), Some('0'..='9' | '¹' | '²' | '³')) && n.chars().count() == 1
        })
    };
    matches!(
        &*stem,
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || numbered("COM")
        || numbered("LPT")
}

/// 去掉 `.` 和 `..`，不访问磁盘；退到根以上时为 `None`。
fn lexical(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    return None;
                }
                out.pop();
            }
            part => out.push(part),
        }
    }
    Some(out)
}

/// `path` 在目录 `dir` 里；Windows 上不分大小写。
fn within(path: &Path, dir: &Path) -> bool {
    let mut parts = path.components();
    let inside = |want| parts.next().is_some_and(|got| same_part(got, want));
    dir.components().all(inside) && parts.next().is_some()
}

fn same_part(a: Component<'_>, b: Component<'_>) -> bool {
    let lower = |part: Component<'_>| part.as_os_str().to_string_lossy().to_lowercase();
    a == b || cfg!(windows) && lower(a) == lower(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `repo/src/a.rs`，和它外面的 `secret.txt`。
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let dir = base.path().join("repo");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "x").unwrap();
        std::fs::write(base.path().join("secret.txt"), "x").unwrap();
        (base, dir)
    }

    #[test]
    fn only_files_inside_are_found() {
        let (base, dir) = folder();
        let full = dir.join("src").join("a.rs");
        for inside in ["src/a.rs", "./src/../src/a.rs", full.to_str().unwrap()] {
            assert_eq!(find(&dir, &dir, inside).unwrap().path, full, "{inside}");
        }
        let secret = base.path().join("secret.txt");
        for outside in [
            "",
            "src",
            "src/b.rs",
            "../secret.txt",
            "src/../../secret.txt",
            "../../../../../../../../../../../secret.txt",
            secret.to_str().unwrap(),
            "/etc/passwd",
            "\\\\no-such-host\\c$\\a.rs",
            "//no-such-host/c$/a.rs",
            "src/a.rs\0",
        ] {
            assert_eq!(find(&dir, &dir, outside), None, "{outside}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn special_windows_paths_are_not_even_tried() {
        let (_base, dir) = folder();
        let verbatim = format!(r"\\?\{}", dir.join("src").join("a.rs").display());
        for special in [
            verbatim.as_str(),
            r"\\.\pipe\x",
            r"\\.\C:",
            r"C:\Windows\win.ini",
            "C:src/a.rs",
            r"\src\a.rs",
            "src/a.rs::$DATA",
            "src/a.rs:hidden",
            "src/a.rs.",
            "src/a.rs ",
            "NUL",
            "src/con.txt",
            "com1",
            "LPT9.log",
        ] {
            assert_eq!(find(&dir, &dir, special), None, "{special}");
        }
        // 只是名字像。
        for fine in ["console.rs", "com10", "comma.txt", "nullable.rs"] {
            assert!(plain(Path::new(fine)), "{fine}");
        }
    }

    /// 目录里的链接指到外面去：写法没问题，也不能打开。
    #[test]
    fn links_that_lead_out_are_refused() {
        let (base, dir) = folder();
        let out = base.path().join("out");
        std::fs::create_dir(&out).unwrap();
        std::fs::write(out.join("b.rs"), "x").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&out, dir.join("linked")).unwrap();
            std::os::unix::fs::symlink(base.path().join("secret.txt"), dir.join("s.txt")).unwrap();
            std::os::unix::fs::symlink(dir.join("src"), dir.join("near")).unwrap();
        }
        // 建符号链接要特权，目录联接不用。
        #[cfg(windows)]
        for (name, to) in [("linked", &out), ("near", &dir.join("src"))] {
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(dir.join(name))
                .arg(to)
                .output()
                .unwrap();
            assert!(made.status.success());
        }
        assert_eq!(find(&dir, &dir, "linked/b.rs"), None);
        assert_eq!(find(&dir, &dir, "s.txt"), None);
        let near = find(&dir, &dir, "near/a.rs").unwrap();
        assert_eq!(near.path, dir.join("near").join("a.rs"));
        assert!(near.real.ends_with("src/a.rs"));
    }

    /// 会话在仓库的子目录里：同一个工作树里、它上面的也算。
    #[test]
    fn paths_start_at_the_folder_and_stay_in_the_root() {
        let (base, root) = folder();
        std::fs::create_dir(root.join("docs")).unwrap();
        std::fs::write(root.join("docs/x.md"), "x").unwrap();
        let dir = root.join("src");
        let write = |path: &Path| relative(&dir, &root, path);
        assert_eq!(write(&dir.join("a.rs")).as_deref(), Some("a.rs"));
        let above = write(&root.join("docs").join("x.md")).unwrap();
        assert_eq!(above, "../docs/x.md");
        assert!(find(&dir, &root, &above).is_some());
        assert_eq!(find(&dir, &dir, &above), None);
        assert_eq!(write(&base.path().join("secret.txt")), None);
    }
}

//! 找到 Agent 的命令行程序：启动前先按 `PATH` 找，找不到时给出明确的原因，而不是让
//! `cmd /C` 报一句半截的「不是内部或外部命令」。
//!
//! Windows 上按 `PATHEXT`（`.COM;.EXE;.BAT;.CMD`……）找，npm 装的是 `.cmd`；没有扩展名的同名
//! 文件是给 Git Bash 用的 shell 脚本，跳过。`.cmd`/`.bat` 直接交给 [`Command`]：标准库会经
//! `cmd.exe` 运行并安全地转义参数。

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 找不到程序。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {
    /// 程序名，如 `codex`。
    pub program: String,
    /// 设置里指定、但不存在的路径；为 `None` 时是在 `PATH` 里没找到。
    pub custom: Option<PathBuf>,
}

impl fmt::Display for NotFound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.custom {
            Some(path) => write!(f, "{} 不存在", path.display()),
            None => write!(f, "在 PATH 里找不到 {}", self.program),
        }
    }
}

impl std::error::Error for NotFound {}

/// 从 [`crate::chat::Chat::start`] 的错误里取出 [`NotFound`]。
pub fn not_found(error: &io::Error) -> Option<&NotFound> {
    error.get_ref()?.downcast_ref::<NotFound>()
}

/// `program` 的完整路径：`custom` 非空时用它，否则在 `PATH` 里找。
///
/// # Errors
///
/// 找不到时返回 [`io::ErrorKind::NotFound`]，里面是 [`NotFound`]。
pub fn resolve(program: &str, custom: Option<&Path>) -> io::Result<PathBuf> {
    let found = match custom {
        Some(path) => path.is_file().then(|| path.to_path_buf()),
        None => search(
            program,
            std::env::var_os("PATH"),
            std::env::var_os("PATHEXT"),
        ),
    };
    found.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            NotFound {
                program: program.to_owned(),
                custom: custom.map(Path::to_path_buf),
            },
        )
    })
}

/// 在 `path` 列出的目录里依次找 `program`。
fn search(program: &str, path: Option<OsString>, pathext: Option<OsString>) -> Option<PathBuf> {
    let names = candidates(program, pathext);
    std::env::split_paths(&path?)
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|file| runnable(file))
}

/// 要找的文件名。
fn candidates(program: &str, pathext: Option<OsString>) -> Vec<String> {
    if !cfg!(windows) || Path::new(program).extension().is_some() {
        return vec![program.to_owned()];
    }
    let pathext = pathext
        .and_then(|p| p.into_string().ok())
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".to_owned());
    pathext
        .split(';')
        .map(str::trim)
        .filter(|ext| ext.starts_with('.') && ext.len() > 1)
        .map(|ext| format!("{program}{}", ext.to_ascii_lowercase()))
        .collect()
}

/// 是能运行的文件。
fn runnable(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        file.is_file()
    }
}

/// 运行找到的程序 `file`；Windows 上不弹控制台窗口。
pub(crate) fn command(file: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(file);
    command.args(args);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

/// stderr 最多留这么多行、这么多字符：退出时作为原因显示。
const ERROR_LINES: usize = 6;
const ERROR_CHARS: usize = 1500;

/// 程序 stderr 的最后几行。
#[derive(Debug, Default, Clone)]
pub(crate) struct ErrorTail {
    lines: std::collections::VecDeque<String>,
}

impl ErrorTail {
    /// 记下一行，空行跳过。
    pub(crate) fn push(&mut self, line: &str) {
        let line = line.trim_end();
        if line.trim().is_empty() {
            return;
        }
        if self.lines.len() == ERROR_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line.to_owned());
    }

    /// 记下的几行，没有时为 `None`。
    pub(crate) fn take(&mut self) -> Option<String> {
        let text = Vec::from(std::mem::take(&mut self.lines)).join("\n");
        if text.is_empty() {
            return None;
        }
        let start = text.chars().count().saturating_sub(ERROR_CHARS);
        Some(match text.char_indices().nth(start) {
            Some((cut, _)) if start > 0 => format!("…{}", &text[cut..]),
            _ => text,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("winc-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(file: &Path) {
        std::fs::write(file, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    #[test]
    fn finds_the_program_in_the_first_directory_that_has_it() {
        let (a, b) = (temp_dir("a"), temp_dir("b"));
        let name = if cfg!(windows) { "agent.cmd" } else { "agent" };
        touch(&b.join(name));
        let path = std::env::join_paths([&a, &b]).unwrap();
        let pathext = Some(OsString::from(".EXE;.CMD"));
        assert_eq!(search("agent", Some(path), pathext), Some(b.join(name)));
    }

    #[cfg(windows)]
    #[test]
    fn a_bare_shell_script_is_not_taken_for_the_program() {
        // npm 升级到一半时只剩 Git Bash 用的脚本：不能拿它当程序。
        let dir = temp_dir("bare");
        touch(&dir.join("agent"));
        let path = Some(dir.clone().into_os_string());
        assert_eq!(search("agent", path.clone(), None), None);
        touch(&dir.join("agent.cmd"));
        assert_eq!(search("agent", path, None), Some(dir.join("agent.cmd")));
    }

    #[test]
    fn missing_programs_say_where_they_were_looked_for() {
        let error = resolve("winc-no-such-agent", None).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        let found = not_found(&error).unwrap();
        assert_eq!(found.program, "winc-no-such-agent");
        assert!(found.custom.is_none());

        let custom = Path::new("F:/nowhere/agent.exe");
        let error = resolve("agent", Some(custom)).unwrap_err();
        assert_eq!(not_found(&error).unwrap().custom.as_deref(), Some(custom));
    }

    #[test]
    fn the_error_tail_keeps_the_last_lines() {
        let mut tail = ErrorTail::default();
        assert_eq!(tail.take(), None);
        tail.push("'codex' is not recognized as an internal or external command,");
        tail.push("  ");
        tail.push("operable program or batch file.");
        assert_eq!(
            tail.take().unwrap(),
            "'codex' is not recognized as an internal or external command,\noperable program or batch file."
        );
        for i in 0..10 {
            tail.push(&format!("line {i}"));
        }
        assert_eq!(
            tail.take().unwrap(),
            "line 4\nline 5\nline 6\nline 7\nline 8\nline 9"
        );
    }
}

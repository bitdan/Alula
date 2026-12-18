//! 列出一个目录下某个 Agent 自己存的会话，不用先开一段对话。
//!
//! Claude 的直接读会话文件；Codex、Antigravity 的要问它们的程序：临时启动一个，只握手、要列表，
//! 不建立会话，拿到就结束。

use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::chat::{Backend, Event, SessionInfo};

/// 最多等这么久。
const WAIT: Duration = Duration::from_secs(20);

/// 目录 `cwd` 下 `backend` 自己存的会话，最近用过的在前。会启动程序、读文件，要放在后台线程上。
/// `program` 是设置里指定的程序路径，为 `None` 时在 `PATH` 里找。
///
/// # Errors
///
/// 找不到程序时是 [`io::ErrorKind::NotFound`]；无法启动、它报错或太久没有答复时也返回错误。
pub fn list(backend: Backend, cwd: &Path, program: Option<&Path>) -> io::Result<Vec<SessionInfo>> {
    if backend == Backend::Claude {
        return Ok(crate::claude::sessions(cwd));
    }
    let file = crate::launch::resolve(backend.program(), program)?;
    let mut command = crate::launch::command(&file, backend.args());
    command
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut tree = crate::tree::Tree::spawn(&mut command)?;
    let child = tree.child();
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other(format!("{} 没有管道", backend.program())));
    };
    let (tx, lines) = mpsc::channel();
    std::thread::Builder::new()
        .name(format!("{}-sessions", backend.program()))
        .spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        })?;

    let mut protocol = backend.protocol();
    let mut send = protocol.listing(cwd);
    let deadline = Instant::now() + WAIT;
    loop {
        for line in send.drain(..) {
            writeln!(stdin, "{line}")?;
        }
        stdin.flush()?;
        let left = deadline.saturating_duration_since(Instant::now());
        let line = lines.recv_timeout(left).map_err(|e| match e {
            mpsc::RecvTimeoutError::Timeout => io::Error::from(io::ErrorKind::TimedOut),
            mpsc::RecvTimeoutError::Disconnected => io::ErrorKind::UnexpectedEof.into(),
        })?;
        let handled = protocol.handle(&line);
        send = handled.send;
        let mut found = None;
        for event in handled.events {
            match event {
                // 出错时 Antigravity 先给一个空的列表。
                Event::Sessions(list) => found = Some(list),
                Event::OpenFailed(error) | Event::Error(error) => {
                    return Err(io::Error::other(error));
                }
                Event::AuthenticationRequired(_) => {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Event::IncompatibleSession | Event::WindowsSandboxNotConfigured => {
                    return Err(io::ErrorKind::Unsupported.into());
                }
                _ => {}
            }
        }
        if let Some(list) = found {
            return Ok(list);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实的程序：列得出来，也不会多出会话。
    #[test]
    #[ignore = "需要本机的 codex 和 agy"]
    fn the_real_programs_list_their_sessions_without_adding_one() {
        let cwd = std::env::current_dir().unwrap();
        let root = cwd.ancestors().nth(2).unwrap();
        for backend in [Backend::Codex, Backend::Antigravity] {
            let start = Instant::now();
            let first = list(backend, root, None);
            println!("{backend:?} {:?} {:?}", start.elapsed(), first);
            let again = list(backend, root, None);
            assert_eq!(first.ok(), again.ok(), "{backend:?}");
        }
    }
}

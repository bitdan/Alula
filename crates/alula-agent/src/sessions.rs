//! 不用先开一段对话，向 Agent 自己的程序要它存下的东西：列会话、读一段对话。
//!
//! Claude 的直接读会话文件；Codex、Antigravity 的要问它们的程序：临时启动一个，只握手、要东西，
//! 不建立会话、不提问，拿到就结束。

use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::carry::Item;
use crate::chat::{Backend, Capability, Event, SessionInfo};

/// 最多等这么久。
const WAIT: Duration = Duration::from_secs(20);

/// 在后台读取 Codex 账户额度，不建立会话。
///
/// # Errors
///
/// 程序不可用、请求失败或超时，同 [list]。
pub fn codex_quota(program: Option<&Path>) -> io::Result<Vec<crate::chat::RateLimit>> {
    ask(
        Backend::Codex,
        &std::env::temp_dir(),
        program,
        |p| p.read_quota(),
        |event| match event {
            Event::Quota(limits) => Some(limits),
            _ => None,
        },
    )
}

#[test]
#[ignore = "requires a signed-in Codex CLI"]
fn real_codex_quota() {
    let limits = codex_quota(None).unwrap();
    assert!(!limits.is_empty());
    eprintln!("{} windows", limits.len());
}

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
    ask(
        backend,
        cwd,
        program,
        |p| p.listing(cwd),
        |event| match event {
            // 出错时 Antigravity 先给一个空的列表，同一条消息里的错误仍要报。
            Event::Sessions(list) => Some(list),
            _ => None,
        },
    )
}

/// 没问过问题的会话：[`conversation`] 用它报错，界面据此给出本地化的说明。
pub const EMPTY: &str = "nothing was asked in this session";

/// 把 Antigravity 的会话 `id` 读成 [`Item`]：临时启动一个 `agy acp` 加载它，只读回放，不提问、
/// 不改动原会话，读完就结束进程。要放在后台线程上。`program` 同 [`list`]。
///
/// # Errors
///
/// 同 [`list`]；没问过问题的会话没有可带的内容，报 [`EMPTY`]。
pub fn conversation(id: &str, cwd: &Path, program: Option<&Path>) -> io::Result<Vec<Item>> {
    let backend = Backend::Antigravity;
    let past = ask(
        backend,
        cwd,
        program,
        |p| p.opening(cwd, Some(id)),
        |event| match event {
            Event::History(past) => Some(past),
            // 没有历史可放的会话只报就绪，不用等到超时。
            Event::Ready { .. } => Some(Vec::new()),
            _ => None,
        },
    )?;
    let items = crate::carry::items_from_past(&past);
    if !items.iter().any(|i| matches!(i, Item::User { .. })) {
        return Err(io::Error::other(EMPTY));
    }
    Ok(items)
}

/// 用 `backend` 自己的正式办法永久删除会话 `id`，不能恢复；从它分叉出去的会话不受影响。要放在
/// 后台线程上。`program` 同 [`list`]。
///
/// # Errors
///
/// 没有正式办法的（见 [`Capability::DeleteSession`]）报 [`io::ErrorKind::Unsupported`]，什么都
/// 不做；其余同 [`list`]。
pub fn delete(backend: Backend, id: &str, program: Option<&Path>) -> io::Result<()> {
    if !backend.supports(Capability::DeleteSession) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    // 会话的目录可能已经没了，删除也用不着它。
    ask(
        backend,
        &std::env::temp_dir(),
        program,
        |p| p.deleting(id),
        |event| matches!(event, Event::SessionDeleted).then_some(()),
    )
}

/// 对会话做的一项改动，见 [`change`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// 改名，不能是空的。
    Rename(String),
    /// 归档，或取消归档。
    Archive(bool),
}

/// 刚结束的进程可能还占着会话，隔这么久再试。
const BUSY_RETRY: Duration = Duration::from_millis(500);

/// 用 `backend` 自己的正式办法给没开着的会话 `id` 改名或归档。取消归档时，本来就没归档的也算成了。
/// 要放在后台线程上。`program` 同 [`list`]。
///
/// # Errors
///
/// 没有正式办法的（见 [`Capability::SyncSession`]）报 [`io::ErrorKind::Unsupported`]；会话正被
/// 别的进程用着也算失败；其余同 [`list`]。
pub fn change(
    backend: Backend,
    id: &str,
    change: &Change,
    program: Option<&Path>,
) -> io::Result<()> {
    if !backend.supports(Capability::SyncSession) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let mut left = 6;
    loop {
        let result = ask(
            backend,
            &std::env::temp_dir(),
            program,
            |p| p.changing(id, change),
            |event| matches!(event, Event::SessionChanged).then_some(()),
        );
        left -= 1;
        match result {
            Err(e) if left > 0 && e.to_string().contains("active writer") => {
                std::thread::sleep(BUSY_RETRY);
            }
            result => return result,
        }
    }
}

/// 临时启动 `backend`，把 `open` 给的开场白发出去，把答回来的行交给协议处理，直到 `pick` 从
/// 事件里拿到要的东西。退出时结束整棵进程树。
fn ask<T>(
    backend: Backend,
    cwd: &Path,
    program: Option<&Path>,
    open: impl FnOnce(&mut dyn crate::chat::Protocol) -> Vec<String>,
    mut pick: impl FnMut(Event) -> Option<T>,
) -> io::Result<T> {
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
    let mut send = open(&mut *protocol);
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
                Event::OpenFailed(error) | Event::Error(error) => {
                    return Err(io::Error::other(error));
                }
                Event::AuthenticationRequired(_) => {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                Event::IncompatibleSession | Event::WindowsSandboxNotConfigured => {
                    return Err(io::ErrorKind::Unsupported.into());
                }
                other => found = found.or_else(|| pick(other)),
            }
        }
        if let Some(value) = found {
            return Ok(value);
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

    /// 假的 codex：握手后答复删除；请求的内容由协议的测试核对。
    #[test]
    fn only_codex_deletes_through_its_own_program() {
        let dir = std::env::temp_dir().join(format!(
            "winc-delete-{}-{}",
            std::process::id(),
            crate::token::new_token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join(if cfg!(windows) { "codex.cmd" } else { "codex" });
        let started = dir.join("started");
        let run = |backend, reply: &str| {
            let hello = r#"{"id":1,"result":{}}"#;
            // 最后一直读到管道关上，免得还在发请求时就退出。
            let body = if cfg!(windows) {
                format!(
                    "@echo off\r\necho 1 >\"{}\"\r\necho {hello}\r\necho {reply}\r\nfindstr x >nul\r\n",
                    started.display()
                )
            } else {
                format!(
                    "#!/bin/sh\necho 1 >'{}'\necho '{hello}'\necho '{reply}'\ncat >/dev/null\n",
                    started.display()
                )
            };
            winc_backend::testing::write_script(&script, &body);
            let result = delete(backend, "s", Some(&script));
            (result, std::fs::remove_file(&started).is_ok())
        };
        let done = r#"{"id":2,"result":{}}"#;
        let (deleted, _) = run(Backend::Codex, done);
        let (failed, _) = run(
            Backend::Codex,
            r#"{"id":2,"error":{"code":-1,"message":"no rollout"}}"#,
        );
        let others = [Backend::Claude, Backend::Antigravity].map(|b| run(b, done));
        let _ = std::fs::remove_dir_all(&dir);
        deleted.unwrap();
        assert_eq!(failed.unwrap_err().to_string(), "no rollout");
        // 另外两家没有正式办法：不启动程序，直接说不支持。
        for (result, started) in others {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
            assert!(!started);
        }
    }

    /// 真实的 codex，只碰临时的 `CODEX_HOME`。
    #[test]
    #[ignore = "需要本机的 codex；先把 CODEX_HOME 设成空的临时目录"]
    fn the_real_codex_deletes_one_thread_and_keeps_the_rest() {
        let home = std::path::PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
        assert!(
            std::fs::read_dir(&home).unwrap().next().is_none(),
            "只能用空的临时目录"
        );
        let items = [Item::User {
            text: "Q".into(),
            images: Vec::new(),
        }];
        let write = |now| {
            crate::carry::write_codex(&home, &home, &items, now)
                .unwrap()
                .id
        };
        let (gone, kept) = (write(1_700_000_000), write(1_700_000_100));
        delete(Backend::Codex, &gone, None).unwrap();
        let left: Vec<_> = (list(Backend::Codex, &home, None).unwrap().into_iter())
            .map(|s| s.id)
            .collect();
        assert_eq!(left, [kept]);
        assert!(delete(Backend::Codex, &gone, None).is_err());
    }

    /// 假的 agy：收到 initialize 答握手，收到 session/load 回放一条提问、一个命令和一段回答。
    /// 只读：若收到 session/prompt 就退出报错。
    #[test]
    fn conversation_reads_a_fake_agy_without_prompting() {
        // 失败时也要清掉目录：先跑完检查再删。
        let dir = std::env::temp_dir().join(format!(
            "winc-sessions-{}-{}",
            std::process::id(),
            crate::token::new_token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            conversation_with_fake_agy(&dir)
        }));
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    }

    fn conversation_with_fake_agy(dir: &Path) {
        let initialized = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true}}}"#;
        let update = |item: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s","update":{item}}}}}"#
            )
        };
        let lines = [
            initialized.to_owned(),
            update(r#"{"sessionUpdate":"user_message_chunk","content":{"text":"Q"}}"#),
            update(
                r#"{"sessionUpdate":"tool_call","toolCallId":"c","title":"echo x","status":"completed","rawInput":{"CommandLine":"echo x"},"content":[{"type":"content","content":{"type":"text","text":"x"}}]}"#,
            ),
            update(r#"{"sessionUpdate":"agent_message_chunk","content":{"text":"A"}}"#),
            r#"{"jsonrpc":"2.0","id":2,"result":{}}"#.to_owned(),
        ];
        let script = dir.join(if cfg!(windows) { "agy.cmd" } else { "agy" });
        // 两次请求：握手后答 initialize，加载时一次送出全部回放和答复。
        let body = if cfg!(windows) {
            let mut body =
                "@echo off\r\nif not \"%~1\"==\"acp\" exit /b 1\r\nset /p init=\r\n".to_owned();
            body.push_str(&format!("echo {initialized}\r\nset /p load=\r\n"));
            for line in &lines[1..] {
                body.push_str(&format!("echo {line}\r\n"));
            }
            body.push_str("set /p extra=\r\nexit /b 1\r\n");
            body
        } else {
            let mut body = "#!/bin/sh\n[ \"$*\" = acp ] || exit 1\nread -r init\n".to_owned();
            body.push_str(&format!("echo '{initialized}'\nread -r load\n"));
            for line in &lines[1..] {
                body.push_str(&format!("echo '{line}'\n"));
            }
            body.push_str("read -r extra\nexit 1\n");
            body
        };
        winc_backend::testing::write_script(&script, &body);
        let items = conversation("s", dir, Some(&script)).unwrap();
        assert!(matches!(
            &items[..],
            [
                crate::carry::Item::User { text, .. },
                crate::carry::Item::Call(call),
                crate::carry::Item::Assistant(answer),
            ] if text == "Q"
                && call.name == "Bash"
                && call.shell == "echo x"
                && call.result == Some(("x".into(), false))
                && answer == "A"
        ));
        // 没问过问题：马上说明，不等到超时。
        let empty = if cfg!(windows) {
            format!(
                "@echo off\r\nset /p init=\r\necho {initialized}\r\nset /p load=\r\necho {}\r\nset /p extra=\r\n",
                lines[4]
            )
        } else {
            format!(
                "#!/bin/sh\nread -r init\necho '{initialized}'\nread -r load\necho '{}'\nread -r extra\n",
                lines[4]
            )
        };
        winc_backend::testing::write_script(&script, &empty);
        let error = conversation("s", dir, Some(&script)).unwrap_err();
        assert_eq!(error.to_string(), EMPTY);
        // 没登录：报需要权限，不 panic。
        let login = if cfg!(windows) {
            "@echo off\r\nset /p req=\r\necho {\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}\r\n"
        } else {
            "#!/bin/sh\nread -r req\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}'\n"
        };
        winc_backend::testing::write_script(&script, login);
        assert_eq!(
            conversation("s", dir, Some(&script)).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }
}

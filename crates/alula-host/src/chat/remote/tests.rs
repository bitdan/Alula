//! 每条都对窗口里的和停放着的会话各做一遍。进程是假的 `claude`：一启动就送出几行，然后不退出。

use super::*;
use alula_agent::chat::Backend;
use std::path::Path;

fn fake(dir: &Path, lines: &[String]) -> PathBuf {
    let (name, head, wait) = if cfg!(windows) {
        (
            "claude.cmd",
            "@echo off\r\n",
            "ping -n 61 127.0.0.1 >nul\r\n",
        )
    } else {
        ("claude", "#!/bin/sh\n", "sleep 60\n")
    };
    let echo = |line: &String| match cfg!(windows) {
        true => format!("echo {line}\r\n"),
        false => format!("echo '{line}'\n"),
    };
    let body: String = lines.iter().map(echo).collect();
    let file = dir.join(name);
    winc_backend::testing::write_script(&file, &format!("{head}{body}{wait}"));
    file
}

/// 用假的 `claude` 启动的 [`Launcher`]。
fn launcher(program: PathBuf) -> Launcher {
    Launcher {
        waker: Some(Waker::new(|_| {})),
        settings: AgentSettings::with_program(Backend::Claude, program),
        follow_record: true,
        ..Launcher::default()
    }
}

#[test]
fn a_session_without_a_process_resumes_its_own_record() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(fake(dir.path(), &[]));
    let mut session = Session {
        dir: dir.path().to_path_buf(),
        restore: Restore::Id("picked".into()),
        ..Session::default()
    };
    let send = |text: &str| Op::Send(Message::plain(text));
    assert_eq!(session.run_by_id(send("问"), &launcher), Ok(Done::Sent));
    assert_eq!(session.flow.resume.as_deref(), Some("picked"));
    assert_eq!(session.restore, Restore::Nothing);
    assert!(!session.flow.auto_resume, "续不上时不能另起一段");
    session.release();

    // 进程闲够久结束以后再发，续的还是同一段。
    session.session = Some("moved".into());
    assert_eq!(session.run_by_id(send("再问"), &launcher), Ok(Done::Sent));
    assert_eq!(session.flow.resume.as_deref(), Some("moved"));
    session.release();
}

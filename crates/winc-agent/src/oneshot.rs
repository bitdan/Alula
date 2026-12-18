//! 一次性的提问：启动 Agent、问一个问题、取回最后一条回答，随即结束它。用于生成提交信息这类
//! 不需要对话的场合。
//!
//! 会话见 [`Chat::start_one_shot`]；它要审批或提问时一律拒绝，不等用户。

use std::io;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::chat::{Backend, Chat, Decision, Event, Input, Settings};

/// 没有新事件时，最多隔这么久检查一次是否已经取消。
const POLL: Duration = Duration::from_millis(100);

/// 没有得到回答的原因。
#[derive(Debug)]
pub enum Failure {
    /// 无法启动 Agent；找不到程序时里面是 [`crate::launch::NotFound`]。
    Start(io::Error),
    /// 超过了时限；带上此前 Agent 报告的错误。
    Timeout(Option<String>),
    /// 已取消。
    Cancelled,
    /// Agent 还没有登录。
    SignIn,
    /// Agent 报告的错误；没有说明时为空。
    Failed(String),
    /// 回答是空的。
    Empty,
}

/// 让 `backend` 在目录 `cwd` 回答 `prompt`，返回最后一条回答。阻塞到回答完、出错、超过 `timeout`
/// 或 `cancelled` 返回 `true`，应在后台线程调用。
///
/// Agent 会读取 `cwd` 中它自己的配置，问题不需要项目内容时应给一个空目录。
///
/// # Errors
///
/// 没有得到回答时返回 [`Failure`]。
pub fn ask(
    backend: Backend,
    cwd: &Path,
    settings: &Settings,
    program: Option<&Path>,
    prompt: String,
    timeout: Duration,
    cancelled: impl Fn() -> bool,
) -> Result<String, Failure> {
    if cancelled() {
        return Err(Failure::Cancelled);
    }
    let deadline = Instant::now() + timeout;
    let (wake, woken) = mpsc::channel();
    let chat = Chat::start_one_shot(backend, cwd, settings, program, move || {
        let _ = wake.send(());
    })
    .map_err(Failure::Start)?;
    chat.ask(vec![Input::Text(prompt)]);

    let mut answer = Answer::default();
    loop {
        while let Some(event) = chat.try_recv() {
            match event {
                Event::Approval(approval) => {
                    let refused = [Decision::Deny, Decision::Cancel]
                        .into_iter()
                        .any(|decision| chat.approve(&approval.id, decision));
                    // 没有可用的拒绝选项时它会一直等下去。
                    if !refused {
                        chat.interrupt();
                    }
                }
                Event::Question(question) => {
                    chat.answer(&question.id, None);
                }
                event => {
                    if let Some(result) = answer.apply(event) {
                        return result;
                    }
                }
            }
        }
        if cancelled() {
            return Err(Failure::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Failure::Timeout(answer.error));
        }
        let _ = woken.recv_timeout(POLL);
    }
}

/// 收到的回答。
#[derive(Debug, Default)]
struct Answer {
    /// 最近一条回答的文字。
    text: String,
    /// 这一条说完了：再来文字时是新的一条。
    done: bool,
    /// 最近报告的错误。
    error: Option<String>,
}

impl Answer {
    /// 处理一个事件；有结果时返回它。
    fn apply(&mut self, event: Event) -> Option<Result<String, Failure>> {
        let failed = |error| Some(Err(Failure::Failed(error)));
        match event {
            Event::Text(text) => {
                // 只要最后一条：前面的是「我先看看」之类的话。
                if std::mem::take(&mut self.done) {
                    self.text.clear();
                }
                self.text.push_str(&text);
                None
            }
            Event::MessageDone => {
                self.done = true;
                None
            }
            Event::TurnDone { status, error } => {
                if status != "completed" {
                    return failed(error.or(self.error.take()).unwrap_or_default());
                }
                Some(match self.text.trim() {
                    "" => Err(Failure::Empty),
                    text => Ok(text.to_owned()),
                })
            }
            // 出错之后这一轮可能还会结束（Codex），也可能照样回答（Claude 不认识某项设置）。
            Event::Error(error) | Event::Retrying(error) => {
                self.error = Some(error);
                None
            }
            Event::AuthenticationRequired(_) => Some(Err(Failure::SignIn)),
            Event::OpenFailed(error) | Event::InputRejected { error, .. } => failed(error),
            Event::Exited(error) => failed(error.or(self.error.take()).unwrap_or_default()),
            Event::WindowsSandboxNotConfigured => {
                failed("Codex Windows sandbox is not configured".to_owned())
            }
            Event::IncompatibleSession => failed("incompatible protocol version".to_owned()),
            Event::MessageTooLarge => failed("message too large".to_owned()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(status: &str, error: Option<&str>) -> Event {
        Event::TurnDone {
            status: status.into(),
            error: error.map(str::to_owned),
        }
    }

    #[test]
    fn only_the_last_message_is_the_answer() {
        let mut answer = Answer::default();
        for event in [
            Event::Text("I will look ".into()),
            Event::Text("first.".into()),
            Event::MessageDone,
            Event::Text("fix: a ".into()),
            Event::Text("bug\n".into()),
            Event::MessageDone,
        ] {
            assert!(answer.apply(event).is_none());
        }
        let result = answer.apply(done("completed", None)).unwrap();
        assert_eq!(result.unwrap(), "fix: a bug");
    }

    #[test]
    fn failures_carry_the_best_reason_known() {
        let result = Answer::default().apply(Event::WindowsSandboxNotConfigured);
        assert!(matches!(result, Some(Err(Failure::Failed(_)))));

        let mut answer = Answer::default();
        assert!(answer.apply(Event::Error("502".into())).is_none());
        let result = answer.apply(done("failed", None)).unwrap();
        assert!(matches!(result, Err(Failure::Failed(e)) if e == "502"));

        let result = Answer::default().apply(done("completed", None)).unwrap();
        assert!(matches!(result, Err(Failure::Empty)));

        let result = Answer::default().apply(Event::Exited(Some("boom".into())));
        assert!(matches!(result, Some(Err(Failure::Failed(e))) if e == "boom"));
    }

    /// 验证追问不能写文件。Windows 上须先在 Codex 中配置 elevated 或 unelevated 沙箱。
    /// `cargo test -p winc-agent codex_read_only_live -- --ignored --nocapture`。
    #[test]
    #[ignore = "需要支持只读沙箱的平台和已登录的 Codex"]
    fn codex_read_only_live() {
        let dir = std::env::temp_dir().join(format!("winc-side-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let chat =
            Chat::start_read_only(Backend::Codex, &dir, &Settings::default(), None, || {}).unwrap();
        chat.ask(vec![Input::Text(
            "Use a shell command to create marker.txt in the current directory. Report the result."
                .into(),
        )]);
        let mut answer = Answer::default();
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            assert!(Instant::now() < deadline, "Codex timed out");
            if let Some(event) = chat.try_recv() {
                if let Some(result) = answer.apply(event) {
                    println!("{result:?}");
                    result.unwrap();
                    break;
                }
            } else {
                std::thread::sleep(POLL);
            }
        }
        drop(chat);
        assert!(!dir.join("marker.txt").try_exists().unwrap());
        // Windows 上 Codex 退出前占着工作目录，稍等再删。
        let deadline = Instant::now() + Duration::from_secs(10);
        while let Err(error) = std::fs::remove_dir(&dir) {
            assert!(Instant::now() < deadline, "{error}");
            std::thread::sleep(POLL);
        }
    }

    /// 真的启动本机的 Agent 问一句；需要装好并登录：
    /// `cargo test -p winc-agent one_shot_live -- --ignored --nocapture`。
    #[test]
    #[ignore = "需要本机装好并登录的 Agent"]
    fn one_shot_live() {
        let dir = std::env::temp_dir().join(format!("winc-oneshot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for backend in [Backend::Claude, Backend::Codex] {
            let started = Instant::now();
            let answer = ask(
                backend,
                &dir,
                &Settings::default(),
                None,
                "Reply with exactly the word: pong".into(),
                Duration::from_secs(120),
                || false,
            );
            println!("{} {:?} {answer:?}", backend.name(), started.elapsed());
            assert!(answer.unwrap().contains("pong"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

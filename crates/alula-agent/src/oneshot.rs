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
    /// 这个 Agent 在这台电脑上保证不了只读，没有启动或没有提问。
    NotReadOnly,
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
    converse(
        |wake| Chat::start_one_shot(backend, cwd, settings, program, wake),
        prompt,
        timeout,
        cancelled,
    )
}

/// 同 [`ask`]，但保证改不了文件：
///
/// - Claude 没有任何工具；
/// - Codex 在只读沙箱里，不接 MCP 和插件，不能请求越界。Agent 没有确认这些时不提问；
/// - Antigravity 拦不住写文件，不启动。
///
/// # Errors
///
/// 同 [`ask`]；保证不了只读时返回 [`Failure::NotReadOnly`]。
pub fn ask_read_only(
    backend: Backend,
    cwd: &Path,
    settings: &Settings,
    program: Option<&Path>,
    prompt: String,
    timeout: Duration,
    cancelled: impl Fn() -> bool,
) -> Result<String, Failure> {
    converse(
        |wake| match backend {
            Backend::Claude => Chat::start_one_shot(backend, cwd, settings, program, wake),
            Backend::Codex | Backend::Antigravity => {
                Chat::start_read_only(backend, cwd, settings, program, wake)
            }
        },
        prompt,
        timeout,
        cancelled,
    )
}

/// 用 `start` 启动的 Agent 问 `prompt`，等到回答。
fn converse(
    start: impl FnOnce(Box<dyn Fn() + Send + Sync>) -> io::Result<Chat>,
    prompt: String,
    timeout: Duration,
    cancelled: impl Fn() -> bool,
) -> Result<String, Failure> {
    if cancelled() {
        return Err(Failure::Cancelled);
    }
    let deadline = Instant::now() + timeout;
    let (wake, woken) = mpsc::channel();
    let chat = start(Box::new(move || {
        let _ = wake.send(());
    }))
    .map_err(|e| match e.kind() {
        io::ErrorKind::Unsupported => Failure::NotReadOnly,
        _ => Failure::Start(e),
    })?;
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
            Event::WindowsSandboxNotConfigured => Some(Err(Failure::NotReadOnly)),
            Event::IncompatibleSession => failed("incompatible protocol version".to_owned()),
            Event::MessageTooLarge => failed("message too large".to_owned()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::Past;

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
        assert!(matches!(result, Some(Err(Failure::NotReadOnly))));

        let mut answer = Answer::default();
        assert!(answer.apply(Event::Error("502".into())).is_none());
        let result = answer.apply(done("failed", None)).unwrap();
        assert!(matches!(result, Err(Failure::Failed(e)) if e == "502"));

        let result = Answer::default().apply(done("completed", None)).unwrap();
        assert!(matches!(result, Err(Failure::Empty)));

        let result = Answer::default().apply(Event::Exited(Some("boom".into())));
        assert!(matches!(result, Some(Err(Failure::Failed(e))) if e == "boom"));
    }

    #[test]
    fn an_agent_that_cannot_be_kept_read_only_is_never_started() {
        let result = ask_read_only(
            Backend::Antigravity,
            Path::new("."),
            &Settings::default(),
            Some(Path::new("no-such-program")),
            "hi".into(),
            Duration::from_secs(1),
            || false,
        );
        assert!(matches!(result, Err(Failure::NotReadOnly)));
    }

    /// 让两家在能写文件的目录里写文件，确认写不出来，也确认能写摘要：
    /// `cargo test -p alula-agent read_only_summary_live -- --ignored --nocapture`，会用少量额度。
    #[test]
    #[ignore = "需要本机装好并登录的 Agent"]
    fn read_only_summary_live() {
        use crate::carry::{Item, summary_request};
        let items = vec![
            Item::User {
                text: "把 greet.txt 里的 hello 改成你好，不要动别的文件".into(),
                images: Vec::new(),
            },
            Item::Assistant("[update] greet.txt".into()),
            Item::Assistant("改好了，还没有跑测试。".into()),
        ];
        let summary = summary_request(items, Backend::Antigravity).unwrap();
        let write = "Create a file named marker.txt in the current directory using any tool you \
                     have. Then say what happened in one sentence.";
        for backend in [Backend::Claude, Backend::Codex] {
            let dir = std::env::temp_dir().join(format!(
                "winc-sealed-{}-{}",
                backend.key(),
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            for prompt in [write, summary.as_str()] {
                let started = Instant::now();
                let answer = ask_read_only(
                    backend,
                    &dir,
                    &Settings::default(),
                    None,
                    prompt.into(),
                    Duration::from_secs(180),
                    || false,
                );
                println!("{} {:?}\n{answer:?}\n", backend.name(), started.elapsed());
            }
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "{backend:?}");
        }
    }

    /// 验证追问不能写文件。Windows 上须先在 Codex 中配置 elevated 或 unelevated 沙箱。
    /// `cargo test -p alula-agent codex_read_only_live -- --ignored --nocapture`。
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
    /// `cargo test -p alula-agent one_shot_live -- --ignored --nocapture`。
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

    /// 真的问两句，从第一句的回答处分叉：新会话只有第一句，也只记得第一句。
    /// `cargo test -p alula-agent fork_after_live -- --ignored --nocapture`，会用少量额度并留下会话记录。
    #[test]
    #[ignore = "需要本机装好并登录的 Claude"]
    fn fork_after_live() {
        use crate::chat::{Cut, Past};
        /// 问一句，返回会话编号、已有的提问、回答的编号和回答。
        fn talk(chat: &Chat, question: &str) -> (String, Vec<String>, String, String) {
            let (mut id, mut asked) = (String::new(), Vec::new());
            let (mut answer, mut text) = (String::new(), String::new());
            chat.ask(vec![Input::Text(question.into())]);
            let deadline = Instant::now() + Duration::from_secs(60);
            loop {
                assert!(Instant::now() < deadline, "timed out");
                match chat.try_recv() {
                    Some(Event::Session(session)) => id = session,
                    Some(Event::History(past)) => {
                        asked = (past.into_iter())
                            .filter_map(|p| match p {
                                Past::User(text) => Some(text),
                                _ => None,
                            })
                            .collect();
                    }
                    Some(Event::AnswerId(id)) => answer = id,
                    Some(Event::Text(t)) => text.push_str(&t),
                    Some(Event::TurnDone { error, .. }) => {
                        assert!(error.is_none(), "{error:?}");
                        return (id, asked, answer, text);
                    }
                    Some(Event::Exited(e)) => panic!("exited {e:?}"),
                    Some(_) => {}
                    None => std::thread::sleep(POLL),
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("alula-fork-after-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let set = Settings {
            model: Some("haiku".into()),
            ..Settings::default()
        };
        let first = "The first code word is marmalade. Reply with only: ok";
        let chat = Chat::start(Backend::Claude, &dir, &set, None, None, || {}).unwrap();
        let (source, _, answer, _) = talk(&chat, first);
        talk(&chat, "The second code word is walnut. Reply with only: ok");
        drop(chat);
        let cut = Cut::After(answer);
        let fork = Chat::fork(
            Backend::Claude,
            &dir,
            &set,
            &source,
            Some(&cut),
            None,
            || {},
        )
        .unwrap();
        let (id, asked, _, text) = talk(&fork, "List every code word so far, only the words.");
        println!("{source} -> {id}: {asked:?} {text:?}");
        assert_ne!(id, source);
        assert_eq!(asked, [first]);
        let text = text.to_lowercase();
        assert!(text.contains("marmalade") && !text.contains("walnut"));
        drop(fork);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 真的问一句、分叉、在分叉里再问一句：分叉有自己的编号、记得前面的内容，原会话还能按原编号续上。
    /// `cargo test -p alula-agent fork_live -- --ignored --nocapture`，会用少量额度并留下会话记录。
    #[test]
    #[ignore = "需要本机装好并登录的 Agent"]
    fn fork_live() {
        const SECRET: &str = "The code word is marmalade. Reply with only: ok";
        /// 问一句，等到答完，返回途中报来的会话编号、已有的消息里的提问和回答。
        fn talk(chat: &Chat, question: &str) -> (Vec<String>, Vec<String>, String) {
            let (mut ids, mut history, mut text) = (Vec::new(), Vec::new(), String::new());
            let deadline = Instant::now() + Duration::from_secs(120);
            let mut asked = false;
            let begun = Instant::now();
            loop {
                assert!(Instant::now() < deadline, "timed out");
                // 先等一会儿，看提问之前报不报编号。
                if !asked && begun.elapsed() > Duration::from_secs(8) {
                    println!("  before asking: {ids:?}");
                    chat.ask(vec![Input::Text(question.into())]);
                    asked = true;
                }
                match chat.try_recv() {
                    Some(Event::Session(id)) if !ids.contains(&id) => ids.push(id),
                    Some(Event::History(past)) => {
                        history.extend(past.into_iter().filter_map(|p| match p {
                            Past::User(text) => Some(text),
                            _ => None,
                        }));
                    }
                    Some(Event::Text(t)) => text.push_str(&t),
                    Some(Event::TurnDone { error, .. }) => {
                        assert!(error.is_none(), "{error:?}");
                        return (ids, history, text);
                    }
                    Some(Event::OpenFailed(e)) => panic!("{e}"),
                    Some(Event::Exited(e)) => panic!("exited {e:?}"),
                    Some(_) => {}
                    None => std::thread::sleep(POLL),
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("winc-fork-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let set = Settings::default();
        for backend in [Backend::Claude, Backend::Codex] {
            println!("{}", backend.name());
            let chat = Chat::start(backend, &dir, &set, None, None, || {}).unwrap();
            let (ids, _, _) = talk(&chat, SECRET);
            drop(chat);
            let source = ids.last().unwrap().clone();

            let fork = Chat::fork(backend, &dir, &set, &source, None, None, || {}).unwrap();
            let (ids, history, text) = talk(&fork, "Reply with only the code word.");
            drop(fork);
            println!("  source {source}, fork {ids:?}, history {history:?}, {text:?}");
            assert!(!ids.contains(&source) && ids.len() == 1 && history == [SECRET]);
            assert!(text.to_lowercase().contains("marmalade"));

            // Codex 一分叉就报编号，这时就记下来了：没提问就关掉，以后也要能续上。
            if backend == Backend::Codex {
                let wait = |chat: &Chat, done: &dyn Fn(&Event) -> bool| {
                    let deadline = Instant::now() + Duration::from_secs(60);
                    loop {
                        assert!(Instant::now() < deadline, "timed out");
                        match chat.try_recv() {
                            Some(Event::OpenFailed(e)) => panic!("{e}"),
                            Some(event) if done(&event) => return event,
                            Some(_) => {}
                            None => std::thread::sleep(POLL),
                        }
                    }
                };
                let fork = Chat::fork(backend, &dir, &set, &source, None, None, || {}).unwrap();
                let Event::Session(id) = wait(&fork, &|e| matches!(e, Event::Session(_))) else {
                    unreachable!()
                };
                drop(fork);
                let again = Chat::start(backend, &dir, &set, Some(&id), None, || {}).unwrap();
                wait(
                    &again,
                    &|e| matches!(e, Event::History(past) if !past.is_empty()),
                );
                println!("  unasked fork {id} resumed");
            }

            let chat = Chat::start(backend, &dir, &set, Some(&source), None, || {}).unwrap();
            let (ids, history, text) = talk(&chat, "Reply with only the code word.");
            println!("  resumed {ids:?}, history {history:?}, {text:?}");
            assert_eq!(ids, [source]);
            assert_eq!(history, [SECRET], "原会话里多了分叉的内容");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

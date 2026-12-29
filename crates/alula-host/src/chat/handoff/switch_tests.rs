//! 没有窗口时换 Agent：历史写成新会话续上，权限不放宽，原来的一点不变。

use std::path::Path;

use alula_agent::carry::{Item, use_homes_for_test, write_items};
use alula_agent::chat::{Access, Backend, Settings};

use super::*;
use crate::chat::pass::{NotReceived, Order, Passed};
use crate::chat::summary::{Summed, Written};
use crate::tasks::TaskInfo;

/// Claude、Codex 的会话目录和会话记录都指到临时目录。
struct Homes(tempfile::TempDir);

impl Homes {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (claude, codex) = (
            dir.path().join("claude-home"),
            dir.path().join("codex-home"),
        );
        use_homes_for_test(Some(claude), Some(codex));
        saved::use_file_for_test(Some(dir.path().join("chat.json")));
        std::fs::create_dir(dir.path().join("work")).unwrap();
        Self(dir)
    }

    fn work(&self) -> PathBuf {
        self.0.path().join("work")
    }

    fn settings(&self) -> AgentSettings {
        let program = crate::hub::test_support::fake_claude(self.0.path());
        AgentSettings::with_program(Backend::Claude, program)
    }

    fn launcher(&self) -> Launcher {
        Launcher {
            waker: Some(crate::Waker::new(|_| {})),
            settings: self.settings(),
            ..Launcher::default()
        }
    }

    /// 一段说过话的 Codex 会话，权限是只读；平时给 Claude 选的是全自动。
    fn codex(&self) -> Session {
        let items = [
            Item::User {
                text: "修复登录超时".into(),
                images: vec![],
            },
            Item::Assistant("改好了".into()),
        ];
        let written = write_items(&items, &self.work(), Backend::Codex).unwrap();
        let mut session = Session::default();
        session.backend = Backend::Codex;
        session.session = Some(written.id);
        session.dir = self.work();
        session.push_for_test(EntryKind::User, "修复登录超时");
        for (backend, mode) in [
            (Backend::Codex, "read-only"),
            (Backend::Claude, "bypassPermissions"),
        ] {
            let mode = Some(mode.to_owned());
            let settings = Settings {
                mode,
                ..Settings::default()
            };
            session.settings.insert(backend, settings);
        }
        session
    }
}

impl Drop for Homes {
    fn drop(&mut self) {
        use_homes_for_test(None, None);
        saved::use_file_for_test(None);
    }
}

fn history(id: &str, cwd: &Path) -> String {
    let items = alula_agent::carry::read(Backend::Claude, id, cwd).unwrap();
    format!("{items:?}")
}

#[test]
fn switching_agents_takes_the_history_along_and_never_widens_access() {
    let homes = Homes::new();
    let (cwd, launcher) = (homes.work(), homes.launcher());
    let mut session = homes.codex();
    let source = session.session.clone().unwrap();
    let job = (session.begin_carry(Backend::Claude, &cwd, &launcher.settings)).unwrap();
    assert!(job.quick() && session.carrying.is_none());
    let carried = write_carried(&job.run().unwrap(), &cwd, Backend::Claude).unwrap();
    let (before, title) = (session.access(), session.title());
    session.switch_to(Backend::Claude);
    let started = session.enter_carried(Backend::Codex, before, title, &carried, &launcher);
    assert_eq!(started, Ok(()));
    assert_eq!(session.backend, Backend::Claude);
    assert_eq!(session.session.as_deref(), Some(carried.id.as_str()));
    assert_eq!(session.title().as_deref(), Some("修复登录超时"));
    assert_eq!(session.mode().as_deref(), Some("default"), "权限不放宽");
    assert!(session.after_history.is_some());
    let new = history(&carried.id, &cwd);
    assert!(new.contains("修复登录超时") && new.contains("改好了"));
    assert!(alula_agent::carry::read(Backend::Codex, &source, &cwd).is_ok());
    session.stop();
}

#[test]
fn a_slow_read_is_not_used_after_the_session_moved_on() {
    let homes = Homes::new();
    let cwd = homes.work();
    let mut session = homes.codex();
    session.backend = Backend::Antigravity;
    let settings = AgentSettings::default();
    let job = (session.begin_carry(Backend::Claude, &cwd, &settings)).unwrap();
    assert!(!job.quick() && session.carrying.is_some());
    assert!(
        (session.begin_carry(Backend::Claude, &cwd, &settings)).is_none(),
        "一次只换一个"
    );
    // 期间又问了一句。
    session.queue_for_test("还有");
    let items = vec![Item::User {
        text: "问".into(),
        images: vec![],
    }];
    session.apply(alula_agent::chat::Event::TurnStarted);
    let refused = session.carry_read(true, &cwd, &job.pending, Ok(items));
    assert_eq!(refused.unwrap_err(), t!("agent-chat-carry-stale-asked"));
    assert!(session.carrying.is_none(), "可以再试");
    assert!(!homes.0.path().join("claude-home").exists(), "什么都没写");
}

#[test]
fn another_session_is_received_only_while_someone_still_waits() {
    let homes = Homes::new();
    let (cwd, settings) = (homes.work(), homes.settings());
    let session = homes.codex();
    let source = |session: &Session| {
        let mut row = session.row(None);
        row.repo = Some(cwd.clone());
        row.branch = Some("agent/login".into());
        row.fork_source(None, false, None).unwrap()
    };
    let order = |writer| Order {
        to: Backend::Claude,
        writer,
        before: Some(Access::Ask),
    };
    use crate::chat::remote::{Message, Op, Refused};
    for writer in [None, Some(Backend::Claude)] {
        let (mut pending, _job) = session.receiving(source(&session), order(writer), &settings);
        let launcher = homes.launcher();
        assert!(matches!(
            pending.ensure_open(&launcher),
            Err(Refused::Unavailable)
        ));
        for steer in [false, true] {
            let mut message = Message::plain("不要在交接时丢掉");
            message.steer = steer;
            assert!(matches!(
                pending.run_by_id(Op::Send(message), &launcher),
                Err(Refused::Unavailable)
            ));
        }
        assert!(pending.chat.is_none() && pending.flow.waiting.is_empty());
        assert!(pending.incoming.is_some());
    }
    let (mut next, job) = session.receiving(source(&session), order(None), &settings);
    assert_eq!(
        next.mode().as_deref(),
        Some("default"),
        "还没读完就已经收紧"
    );
    let id = session.session.as_deref().unwrap();
    assert!(!session.row(None).can_pass(Some(&next)), "正在换的不再提供");
    let Passed::Read(chat, items) = job.run() else {
        panic!("带完整历史");
    };
    assert_eq!(chat, next.id);
    let (incoming, carried) = next.receive_read(items, &cwd).unwrap();
    assert_eq!((incoming.from, &*incoming.source), (Backend::Codex, id));
    assert!(history(&carried.id, &cwd).contains("改好了"));
    let branch = next.task.as_ref().map(|t: &TaskInfo| t.branch.as_str());
    assert_eq!(branch, Some("agent/login"), "还在原来的工作树里");
    assert!(session.row(None).can_pass(Some(&next)));

    // 取消以后才到的不用。
    let (mut next, job) = session.receiving(source(&session), order(None), &settings);
    next.cancel_carry("不要了");
    let Passed::Read(_, items) = job.run() else {
        panic!("带完整历史");
    };
    let late = next.receive_read(items, &cwd);
    assert_eq!(late.err(), Some(NotReceived::Left));
    let writer = Some(Backend::Claude);
    let (mut next, _) = session.receiving(source(&session), order(writer), &settings);
    let failed = next.receive_written(Err(Some("额度用完".into())));
    assert_eq!(failed, Err(NotReceived::Failed));
    assert!(next.entries.last().unwrap().text.contains("额度用完"));
}

#[test]
fn a_summary_is_dropped_once_the_session_no_longer_wants_it() {
    let homes = Homes::new();
    let (cwd, settings) = (homes.work(), homes.settings());
    let mut session = homes.codex();
    let written = Written {
        by: Backend::Codex,
        text: "还没有跑测试".into(),
    };
    let ask = |session: &mut Session| session.begin_summary(Backend::Claude, &cwd, &settings);
    let job = ask(&mut session).unwrap();
    assert!(ask(&mut session).is_none());
    session.cancel_carry("不要了");
    let late = session.summary_done(true, &cwd, &job.pending, Ok(written.clone()));
    assert_eq!(late, Summed::Ignored);

    let job = ask(&mut session).unwrap();
    let failed = session.summary_done(true, &cwd, &job.pending, Err(Some("断了".into())));
    assert_eq!(failed, Summed::Failed);
    assert!(session.entries.last().unwrap().text.contains("断了"));

    let job = ask(&mut session).unwrap();
    let done = session.summary_done(true, &cwd, &job.pending, Ok(written.clone()));
    assert_eq!(done, Summed::Ready(written.clone()));
    let next = session.summarized(Backend::Claude, &written);
    assert_eq!(next.mode().as_deref(), Some("default"), "权限不放宽");
    let context = written.context(Backend::Codex);
    assert!(context.contains("还没有跑测试") && context.contains("Codex"));
}

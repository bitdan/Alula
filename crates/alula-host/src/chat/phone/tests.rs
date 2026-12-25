use alula_agent::chat::{Access, Event, ToolAction, ToolOutcome, TurnUsage};
use alula_remote::Conversation;

use super::*;
use crate::chat::saved;

fn session(backend: Backend) -> Session {
    Session {
        backend,
        ..Session::default()
    }
}

/// 每家的每个模式都写明，加了新模式不想清楚就过不了。
#[test]
fn only_the_modes_that_never_ask_are_full_auto() {
    let table = [
        (Backend::Claude, "default", false),
        (Backend::Claude, "plan", false),
        (Backend::Claude, "acceptEdits", false),
        (Backend::Claude, "dontAsk", false),
        (Backend::Claude, "auto", true),
        (Backend::Claude, "bypassPermissions", true),
        (Backend::Codex, "plan", false),
        (Backend::Codex, "read-only", false),
        (Backend::Codex, "auto", false),
        (Backend::Codex, "full-access", true),
        (Backend::Antigravity, "plan", false),
        (Backend::Antigravity, "default", false),
        (Backend::Antigravity, "accept-edits", false),
        (Backend::Antigravity, "bypassPermissions", true),
    ];
    for (backend, mode, full) in table {
        assert_eq!(is_full_auto(backend, mode), full, "{backend:?} {mode}");
    }
    for backend in Backend::ALL {
        assert!(is_full_auto(backend, "someday"), "不认识的按全自动算");
        for mode in backend.modes() {
            assert!(table.iter().any(|(b, m, _)| (b, m) == (&backend, mode)));
        }
    }
}

#[test]
fn an_unknown_mode_counts_as_full_auto_until_the_agent_says() {
    let millis = |_| 0;
    let mut claude = session(Backend::Claude);
    let view = claude.phone_view(&millis);
    assert_eq!((view.mode.as_str(), view.full_auto), ("", true));
    claude.agent_mode = Some("default".to_owned());
    assert!(!claude.phone_view(&millis).full_auto);

    // Codex 按自己的配置时，看配置实际有多宽。
    let mut codex = session(Backend::Codex);
    let config = |codex: &Session| {
        let view = codex.phone_view(&millis);
        assert_eq!(view.mode, "config");
        assert_eq!(view.modes[0].id, "config");
        assert_eq!(view.modes[0].full_auto, view.full_auto);
        view.full_auto
    };
    assert!(config(&codex));
    codex.configured = Some(Access::Workspace);
    assert!(!config(&codex));
    codex.configured = Some(Access::Full);
    assert!(config(&codex));
}

#[test]
fn a_revoked_device_leaves_the_usual_mode_or_a_safe_one() {
    let back = |session: &Session| match session.mode_after_revoke() {
        Op::Mode(mode) => mode,
        _ => panic!("只换模式"),
    };
    let with = |backend: Backend, usual: Option<&str>, own: &str| {
        let mut session = session(backend);
        session.settings.entry(backend).or_default().mode = usual.map(str::to_owned);
        session.own_mode = Some(Some(own.to_owned()));
        session
    };
    let mode = |mode: &str| Some(mode.to_owned());
    let full = "bypassPermissions";
    assert_eq!(
        back(&with(Backend::Claude, Some("plan"), full)),
        mode("plan")
    );
    assert_eq!(back(&with(Backend::Claude, None, full)), mode("default"));
    assert_eq!(
        back(&with(Backend::Claude, Some(full), full)),
        mode("default")
    );
    let mut codex = with(Backend::Codex, None, "full-access");
    assert_eq!(back(&codex), mode("auto"), "不知道配置有多宽");
    codex.configured = Some(Access::Ask);
    assert_eq!(back(&codex), None, "照它自己的配置");
}

#[test]
fn every_refusal_has_its_own_code() {
    use Code::*;
    let table = [
        (Refused::NoSession, NotFound),
        (Refused::NotBusy, NotPossible),
        (Refused::Busy, NotPossible),
        (Refused::Asking, NotPossible),
        (Refused::NothingHeld, NotPossible),
        (Refused::Handled, AlreadyHandled),
        (Refused::Changed, AlreadyHandled),
        (Refused::Gone, AlreadyHandled),
        (Refused::Invalid, BadRequest),
        (Refused::NotSteerable, NotPossible),
        (Refused::Fixed, NotPossible),
        (Refused::Unavailable, NotPossible),
        (Refused::Off, NotPossible),
        (Refused::NotStarted("C:/secret/path".to_owned()), Failed),
        (Refused::Lost, Failed),
        (Refused::Unsaved, Failed),
    ];
    for (refused, code) in table {
        let failure = refused_out(&refused, false);
        assert_eq!(failure.code, code, "{refused:?}");
        assert!(!failure.message.contains("secret"));
    }
    let computer = refused_out(&Refused::Unavailable, true);
    assert_eq!(computer.code, NeedsComputer);
}

/// 手机靠 `revision` 知道条目变了：内容、用时、token、工具状态改了，它都要变。
#[test]
fn whatever_the_phone_shows_changes_the_stamp() {
    let mut chat = session(Backend::Codex);
    let look = |chat: &Session| -> Vec<(u64, String)> {
        let talk = Talk(chat);
        (0..talk.len())
            .map(|at| {
                let entry = talk.entry(at);
                let tool = entry.tool.as_ref();
                let tool = tool.map(|t| (t.title.to_string(), t.state, t.detail.to_string()));
                let shown = format!(
                    "{:?} {} {tool:?} {:?} {:?}",
                    entry.kind, entry.text, entry.took, entry.tokens
                );
                (talk.stamp(at), shown)
            })
            .collect()
    };
    let command = |outcome| Event::ToolActivity {
        id: "c1".to_owned(),
        action: ToolAction::Command("cargo test".to_owned()),
        outcome,
    };
    let done = ToolOutcome {
        exit: Some(1),
        status: "failed".to_owned(),
        output: "boom".to_owned(),
    };
    chat.push(EntryKind::User, "跑测试");
    chat.flow.begin_turn();
    let mut before = look(&chat);
    for event in [
        Event::Thinking("先".to_owned()),
        Event::Thinking("想想".to_owned()),
        Event::Text("好".to_owned()),
        Event::Text("的".to_owned()),
        command(None),
        Event::CommandDelta {
            id: "c1".to_owned(),
            delta: "running 1 test".to_owned(),
        },
        command(Some(done)),
        Event::Text("没过".to_owned()),
        Event::TurnUsage(TurnUsage {
            input: 10,
            output: 2,
        }),
        Event::TurnDone {
            status: "completed".to_owned(),
            error: None,
        },
    ] {
        let name = format!("{event:?}");
        chat.apply(event);
        let after = look(&chat);
        for (old, new) in before.iter().zip(&after) {
            assert!(old.1 == new.1 || new.0 > old.0, "{name}: {old:?} {new:?}");
        }
        assert!(after.iter().all(|(stamp, _)| *stamp <= chat.talk_stamp().1));
        before = after;
    }
    let talk = Talk(&chat);
    let last = talk.entry(talk.len() - 1);
    assert!(last.took.is_some());
    assert_eq!(last.tokens, Some((10, 2)));
}

/// 换了 Agent 的新会话等启动时再续：先填上编号的话，Agent 在历史之前说的话会把历史挤掉。
#[test]
fn a_carried_session_takes_its_history_when_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    saved::use_file_for_test(Some(dir.path().join("agent-chat.json")));
    let mut from = session(Backend::Claude);
    from.dir = dir.path().to_path_buf();
    let carried = alula_agent::carry::Carried {
        id: "new".into(),
        path: dir.path().join("new.jsonl"),
        command: "codex resume new".into(),
    };
    let next = from.carried_as(Backend::Codex, &carried, None);
    assert_eq!(
        (next.session.as_deref(), next.record_id()),
        (None, Some("new"))
    );
    assert!(next.after_history.is_some());
    assert_eq!(saved::load_saved()[0].session, "new", "没启动成也留着");
    saved::use_file_for_test(None);
}

/// 手机上从一轮的末尾分叉：停在那一轮，原来的不变；正在回答、停不到时不分叉。
#[test]
fn the_phone_forks_after_an_answer_it_can_stop_at() {
    use alula_agent::chat::{Cut, Past, TurnEnd};
    let ended = |id: &str| {
        Past::Ended(TurnEnd {
            at: Some(7),
            took: None,
            id: Some(id.into()),
        })
    };
    let mut from = session(Backend::Claude);
    from.apply(Event::Session("one".into()));
    from.apply(Event::History(vec![
        Past::User("一".into()),
        Past::Assistant("答一".into()),
        ended("a"),
        Past::User("二".into()),
        Past::Assistant("答二".into()),
        ended("b"),
    ]));
    let at = (from.entries.iter())
        .position(|e| e.text == "答一")
        .unwrap();
    assert_eq!(from.phone_fork(), remote::Fork::Any);
    use remote::Conversation;
    assert_eq!(super::Talk(&from).entry(at).ended, Some(7000));

    let next = from.forked_after(at).unwrap();
    assert_eq!(next.pending_fork(), Some("one"));
    assert_eq!(next.flow.fork_cut, Some(Cut::After("a".into())));
    assert!(next.listed() && next.id != from.id);
    assert!(from.forked_after(at - 1).is_none(), "不是一轮的末尾");
    assert!(from.forked_after(999).is_none());
    from.flow.in_turn = true;
    assert!(from.forked_after(at).is_none(), "正在回答");
    from.flow.in_turn = false;
    from.backend = Backend::Antigravity;
    assert_eq!(from.phone_fork(), remote::Fork::Last);
    assert!(from.forked_after(at).is_none(), "它只能从最后一轮");
}

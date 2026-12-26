use crate::app::agent::chat::{ChatHit, EntryKind};
use alula_agent::chat::{Backend, Cut, Event, Past, TurnEnd};

#[test]
fn a_finished_turn_shows_a_copy_button_under_its_answer() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::User, "391 是质数吗");
    app.agent.chat.get_mut().flow.begin_turn();
    app.agent
        .chat
        .get_mut()
        .push(EntryKind::Agent, "不是，391 = 17 × 23。");
    app.agent_chat_event(alula_agent::chat::Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-answer-footer");
    let copy =
        (app.agent.view.hits.iter()).any(|(_, hit)| *hit == super::super::ChatHit::CopyAnswer(1));
    assert!(copy, "{:?}", app.agent.view.hits);
}

/// 续上一段两轮的会话，Agent 报来各轮的结束时间；`numbered` 是提问带着编号。
fn resumed(backend: Backend) -> crate::app::App {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    app.terminal.width = 480.0;
    app.relayout();
    app.agent.chat.get_mut().backend = backend;
    let now = alula_host::chat::saved_now();
    let mut past = Vec::new();
    for (name, ago) in [("一", 7200), ("二", 120)] {
        if backend == Backend::Codex {
            past.push(Past::Turn(format!("turn{name}")));
        }
        past.push(Past::User(format!("问{name}")));
        past.push(Past::Assistant(format!("答{name}")));
        // Antigravity 回放时什么都不说。
        if backend != Backend::Antigravity {
            past.push(Past::Ended(TurnEnd {
                at: Some(now - ago),
                took: None,
                id: (backend == Backend::Claude).then(|| format!("answer{name}")),
            }));
        }
    }
    app.agent_chat_event(Event::Session("one".into()));
    app.agent_chat_event(Event::History(past));
    app
}

fn footers(app: &crate::app::App) -> (Vec<usize>, Vec<usize>) {
    let (mut copies, mut forks) = (Vec::new(), Vec::new());
    for (_, hit) in &app.agent.view.hits {
        match hit {
            ChatHit::CopyAnswer(i) => copies.push(*i),
            ChatHit::ForkAnswer(i) => forks.push(*i),
            _ => {}
        }
    }
    (copies, forks)
}

#[test]
fn old_sessions_offer_to_fork_after_each_answer_the_agent_can_stop_at() {
    for (backend, middle) in [
        (Backend::Claude, Some(Cut::After("answer一".into()))),
        (Backend::Codex, Some(Cut::Before("turn二".into()))),
        (Backend::Antigravity, None),
    ] {
        let mut app = resumed(backend);
        let name = format!("agent-answer-fork-{}", backend.key());
        crate::app::snapshot::shoot_if_asked(&mut app, &name);
        let at = |text: &str| {
            let entries = &app.agent.chat.get().entries;
            entries.iter().position(|e| e.text == text).unwrap()
        };
        let (first, last) = (at("答一"), at("答二"));
        let forks = if middle.is_some() {
            vec![first, last]
        } else {
            vec![last]
        };
        assert_eq!(footers(&app), (vec![first, last], forks), "{backend:?}");
        // 「几分钟前」到时候会自己变。
        assert_eq!(
            app.agent.elapsed_at.is_some(),
            backend != Backend::Antigravity
        );

        let source = app.agent.chat.get().id;
        app.agent.view.input.set_text("");
        // 正在回答时不分叉。
        app.agent.chat.get_mut().flow.in_turn = true;
        app.press_agent_chat(ChatHit::ForkAnswer(last));
        assert_eq!(app.agent.chat.get().id, source);
        app.agent.chat.get_mut().flow.in_turn = false;

        let index = if middle.is_some() { first } else { last };
        app.press_agent_chat(ChatHit::ForkAnswer(index));
        let chat = app.agent.chat.get();
        assert_ne!(chat.id, source, "{backend:?}");
        assert_eq!(chat.pending_fork(), Some("one"));
        assert_eq!(chat.flow.fork_cut, middle);
        assert_eq!(app.agent.view.input.text(), "", "提问不放回");
        let hub = app.link.shared.agents.borrow();
        let old = hub.parked().find(|s| s.id == source).unwrap();
        assert!(old.entries.iter().any(|e| e.text == "答二"));
    }
}

#[test]
fn compacting_leaves_only_the_whole_session_to_fork() {
    let mut app = resumed(Backend::Claude);
    let at = |app: &crate::app::App, text: &str| {
        let entries = &app.agent.chat.get().entries;
        entries.iter().position(|e| e.text == text).unwrap()
    };
    let (first, last) = (at(&app, "答一"), at(&app, "答二"));
    app.agent_chat_event(Event::Compaction(true));
    assert!(app.agent.chat.get().fork_after(first).is_none());
    assert_eq!(app.agent.chat.get().fork_after(last).unwrap().cut, None);
}

#[test]
fn questions_sit_on_the_right_and_answers_on_the_left() {
    for dark in [false, true] {
        let mut app = crate::app::snapshot::blank_app(dark);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        let long = "把历史会话的搜索改成按标题和首条消息筛选，结果为空时写一句说明，".repeat(3);
        let mut chat = app.agent.chat.get_mut();
        chat.push(EntryKind::User, "391 是质数吗");
        chat.push(
            EntryKind::Agent,
            "**不是**，391 = 17 × 23。\n\n- 17 和 23 都是质数\n- 所以它只有这一种分解",
        );
        chat.push(EntryKind::User, long);
        chat.push(EntryKind::Agent, "先看 `history_search.rs` 现在怎么筛选。");
        chat.push(
            EntryKind::User,
            "运行 `cargo test`：\n\n```\ncargo test\n```",
        );
        let name = if dark {
            "agent-talk-dark"
        } else {
            "agent-talk"
        };
        drop(chat);
        crate::app::snapshot::shoot_if_asked(&mut app, name);
        let view = &app.agent.view;
        let (left, right) = (view.area.x + 12.0, view.area.right() - 12.0);
        let rows = |entry| view.runs.iter().filter(move |r| r.entry == entry);
        let end = |entry| rows(entry).map(|r| r.rect.right()).fold(0.0, f32::max);
        // 短的提问贴着右边，气泡跟着字收窄；长的折行，左边仍留着空。
        assert!(rows(0).all(|r| r.x > (left + right) / 2.0));
        assert!(rows(2).count() > 1);
        assert!(rows(2).all(|r| r.x > left + 20.0));
        for entry in [0, 2, 4] {
            assert!((end(entry) - (right - 14.0)).abs() < 1.0, "{entry}");
        }
        assert!(rows(1).next().is_some_and(|r| r.x == left));
    }
}

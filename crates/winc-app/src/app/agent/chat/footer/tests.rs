use crate::app::agent::chat::EntryKind;

#[test]
fn a_finished_turn_shows_a_copy_button_under_its_answer() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.saved_loaded = true;
    app.show_agent_chat_tab();
    app.agent.chat.push(EntryKind::User, "391 是质数吗");
    app.agent.chat.flow.begin_turn();
    app.agent
        .chat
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

#[test]
fn questions_sit_on_the_right_and_answers_on_the_left() {
    for dark in [false, true] {
        let mut app = crate::app::snapshot::blank_app(dark);
        app.agent.chat.saved_loaded = true;
        app.show_agent_chat_tab();
        let long = "把历史会话的搜索改成按标题和首条消息筛选，结果为空时写一句说明，".repeat(3);
        let chat = &mut app.agent.chat;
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

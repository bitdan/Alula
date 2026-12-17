//! 对着差异追问：选中的代码怎么记、追问会话和主会话互不影响、审批自动拒绝。

use winc_agent::chat::{
    Approval, ApprovalKind, Backend, Decision, Event, FileChange, Question, QuestionItem, Remember,
};
use winc_editor::diff_view::{DiffSide, DiffView, LEFT, RIGHT, ReadSelection};

use super::{Purpose, ReviewHit};
use crate::app::agent::chat::{Attachment, ChatHit, EntryKind, Session};
use crate::app::agent::hub::tests::opened;
use crate::app::snapshot::shoot_if_asked;
use crate::app::{App, Focus};

/// 打开一个目录，里面的 `a.txt` 有一份差异，差异里选中了改动后第 2、3 行。
fn diff_open(dir: &std::path::Path) -> App {
    let mut app = opened(dir);
    app.config.agent_enabled = Some(true);
    app.sync_agent_folder();
    app.agent.chat.saved_loaded = true;
    let language = winc_syntax::detect("a.txt");
    let old = DiffSide::new("HEAD", "one\ntwo\nthree\nfour\n", None, language);
    let new = DiffSide::new("工作区", "one\nTWO\nTHREE\nfour\n", None, language);
    let mut view = DiffView::new(old, new);
    view.repo_path = Some(dir.join("a.txt"));
    view.read_selection = Some(ReadSelection {
        side: RIGHT,
        range: (4, 14),
    });
    app.show_compare("a.txt", view);
    app
}

fn select(app: &mut App, side: usize, range: (usize, usize)) {
    let view = app.editor.active_mut().unwrap().diff.as_deref_mut();
    view.unwrap().read_selection = Some(ReadSelection { side, range });
}

/// 在选中的代码旁边打开输入框，写上 `question` 提交。
fn ask(app: &mut App, question: &str) {
    let (quote, anchor) = app.review_quote().unwrap();
    app.open_review_input(Purpose::Ask, quote, anchor);
    app.agent
        .review
        .input
        .as_mut()
        .unwrap()
        .field
        .set_text(question);
    app.submit_review_input();
}

fn done() -> Event {
    Event::TurnDone {
        status: "completed".into(),
        error: None,
    }
}

#[test]
fn the_selection_becomes_a_quote_with_its_side_and_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = diff_open(dir.path());
    let (quote, _) = app.review_quote().unwrap();
    // 选到第 3 行末尾的换行之后：第 4 行不算。
    assert_eq!((quote.first, quote.last), (2, 3));
    assert_eq!(quote.text, "TWO\nTHREE");
    assert!(!quote.old);
    assert_eq!(quote.side, "工作区");
    assert_eq!(quote.path, dir.path().join("a.txt"));
    assert_eq!(quote.label(), "a.txt:2–3");

    // 左侧；没有选中时是光标所在的一行。
    select(&mut app, LEFT, (9, 9));
    let (quote, _) = app.review_quote().unwrap();
    assert!(quote.old);
    assert_eq!((quote.first, quote.last), (3, 3));
    assert_eq!(quote.text, "three");
}

#[test]
fn asking_goes_to_a_side_session_and_leaves_the_main_one_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = diff_open(dir.path());
    app.agent
        .chat
        .push_for_test(EntryKind::User, "主会话的问题");
    app.agent.chat.apply(Event::TurnStarted);
    app.agent.chat.queue_for_test("排着的");
    app.agent.view.input.set_text("写到一半");
    let main = app.agent.chat.id;

    ask(&mut app, "为什么要改大写？");
    shoot_if_asked(&mut app, "agent-side-asked");
    assert!(app.agent.chat.side && app.agent.chat.id != main);
    assert!(app.agent_chat_shown());
    assert_eq!(app.focus, Focus::Editor, "焦点留在差异里");
    assert_eq!(app.agent.chat.flow.waiting_for_test().len(), 1);
    let sent = &app.agent.chat.flow.waiting_for_test()[0];
    for part in ["a.txt", "工作区", "TWO\nTHREE", "为什么要改大写？"] {
        assert!(sent.contains(part), "{part}: {sent}");
    }

    // 接着问的排在同一段里，不开第二段。
    let side = app.agent.chat.id;
    ask(&mut app, "再问一句");
    assert_eq!(app.agent.chat.id, side);
    assert_eq!(app.agent.chat.flow.waiting_for_test().len(), 2);

    // 主会话原样停放着：内容、在答的这一轮、队列都没动，总览里也只有它。
    {
        let hub = app.link.shared.agents.borrow();
        let parked = hub.parked().find(|s| s.id == main).unwrap();
        assert!(parked.busy());
        assert_eq!(parked.entries.len(), 1);
        assert_eq!(parked.flow.waiting_for_test(), ["排着的"]);
    }
    assert!(app.agent_task_row().is_none(), "追问不进总览");

    app.press_agent_chat(ChatHit::SideBack);
    assert_eq!(app.agent.chat.id, main);
    assert_eq!(app.agent.view.input.text(), "写到一半");
    assert_eq!(app.focus, Focus::Editor);
    // 再问还是原来那段追问。
    ask(&mut app, "第三句");
    assert_eq!(app.agent.chat.id, side);
}

#[test]
fn a_blank_main_session_survives_the_detour() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = diff_open(dir.path());
    let main = app.agent.chat.id;
    ask(&mut app, "问");
    app.press_agent_chat(ChatHit::SideBack);
    assert_eq!(app.agent.chat.id, main);
}

#[test]
fn the_answer_can_be_carried_into_the_main_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = diff_open(dir.path());
    let main = app.agent.chat.id;
    ask(&mut app, "问");
    let chat = &mut app.agent.chat;
    chat.push_for_test(EntryKind::User, "为什么");
    assert!(!chat.side_answered(), "还没有回答");
    chat.apply(Event::Text("因为统一风格".into()));
    chat.apply(done());
    assert!(chat.side_answered());
    app.show_agent_chat_tab();
    shoot_if_asked(&mut app, "agent-side-answered");
    app.press_agent_chat(ChatHit::SideUse);
    assert_eq!(app.agent.chat.id, main);
    let answer = Attachment::Answer {
        question: "为什么".into(),
        answer: "因为统一风格".into(),
    };
    assert_eq!(app.agent.view.attachments, [answer]);
}

#[test]
fn a_side_session_declines_every_request_by_itself_and_leaves_no_record() {
    let mut side = Session::default();
    side.side = true;
    side.push_for_test(EntryKind::User, "问");
    let kinds = [
        ApprovalKind::Command {
            command: "rm -rf .".into(),
            reason: None,
        },
        ApprovalKind::Files {
            changes: vec![FileChange {
                path: "a.txt".into(),
                kind: "update".into(),
                diff: String::new(),
                original: None,
                written: None,
            }],
            reason: None,
        },
        ApprovalKind::Tool {
            name: "Write".into(),
            detail: "a.txt".into(),
        },
    ];
    for what in kinds {
        side.apply(Event::Approval(Approval {
            id: winc_config::Json::Number(1.0),
            what,
            remember: Remember::No,
            decisions: vec![Decision::Allow, Decision::Deny],
        }));
        assert!(side.approvals.is_empty() && !side.asking(), "没有卡片可点");
    }
    side.apply(Event::Question(Question {
        id: winc_config::Json::Number(2.0),
        items: vec![QuestionItem {
            header: String::new(),
            question: "选哪个？".into(),
            options: Vec::new(),
            multi: false,
            other: true,
            key: "q".into(),
        }],
    }));
    assert!(side.questions.is_empty());
    // 会话编号、一轮结束都不写记录。
    assert!(side.apply(Event::Session("s1".into())).is_empty());
    assert!(side.apply(done()).is_empty());
    assert_eq!(side.settings().mode.as_deref(), Some("default"));
}

#[test]
fn only_claude_takes_follow_ups_and_the_input_closes_when_left_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = diff_open(dir.path());
    let (quote, anchor) = app.review_quote().unwrap();
    app.open_review_input(Purpose::Ask, quote, anchor);
    shoot_if_asked(&mut app, "agent-ask-input");
    assert_eq!(app.focus, Focus::ReviewInput);
    let card = app.agent.review.cards[0];
    assert!(app.layout.editor.contains(card.x, card.y));
    assert!(app.layout.editor.contains(card.right(), card.bottom()));
    // 空着时点「提问」什么也不发。
    let (rect, _) = *(app.agent.review.hits.iter())
        .find(|(_, hit)| *hit == ReviewHit::Submit)
        .unwrap();
    app.press_review_card(rect.x + 2.0, rect.y + 2.0);
    assert!(app.agent.review.input.is_some() && !app.agent.chat.side);
    app.set_focus(Focus::Editor);
    app.settle_review_input();
    assert!(app.agent.review.input.is_none());

    for backend in [Backend::Codex, Backend::Antigravity] {
        app.agent.chat.backend = backend;
        app.ask_about_diff();
        assert!(app.agent.review.input.is_none());
    }
}

#[test]
fn changing_folders_drops_the_side_session() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = diff_open(one.path());
    app.agent.chat.push_for_test(EntryKind::User, "一");
    let main = app.agent.chat.id;
    ask(&mut app, "问");
    app.open_folder_now(two.path());
    app.sync_agent_folder();
    assert!(!app.agent.chat.side);
    app.open_folder_now(one.path());
    app.sync_agent_folder();
    assert_eq!(app.agent.chat.id, main, "接回来的是主会话");
    assert!(!app.link.shared.agents.borrow().parked().any(|s| s.side));
}

/// 给选中的代码写一条意见。
fn comment(app: &mut App, note: &str) {
    let (quote, anchor) = app.review_quote().unwrap();
    app.open_review_input(Purpose::Comment(None), quote, anchor);
    let input = app.agent.review.input.as_mut().unwrap();
    input.field.set_text(note);
    app.submit_review_input();
}

#[test]
fn comments_are_kept_edited_and_removed_by_their_marks() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = diff_open(dir.path());
    comment(&mut app, "别用大写");
    select(&mut app, LEFT, (0, 0));
    comment(&mut app, "这行也看看");
    shoot_if_asked(&mut app, "agent-comments");
    let marks = app.agent.review.marks.clone();
    assert_eq!(marks.len(), 2);
    assert_eq!(app.review_comments().count(), 2);

    // 点标记改第一条，再删掉第二条。
    let press = |app: &mut App, id: u64| {
        let (rect, ..) = *app.agent.review.marks.iter().find(|m| m.1 == id).unwrap();
        assert!(app.over_review_card(rect.x + 2.0, rect.y + 2.0));
        app.press_review_card(rect.x + 2.0, rect.y + 2.0);
        shoot_if_asked(app, "agent-comment-edit");
    };
    press(&mut app, 1);
    let input = app.agent.review.input.as_mut().unwrap();
    assert_eq!(input.field.text(), "别用大写");
    input.field.set_text("改回小写");
    app.submit_review_input();
    press(&mut app, 2);
    let (rect, _) = *(app.agent.review.hits.iter())
        .find(|(_, hit)| *hit == ReviewHit::Delete)
        .unwrap();
    app.press_review_card(rect.x + 2.0, rect.y + 2.0);
    let notes: Vec<_> = app.review_comments().map(|c| c.note.clone()).collect();
    assert_eq!(notes, ["改回小写"]);
    assert_eq!(app.focus, Focus::Editor);
}

#[test]
fn comments_go_out_as_one_message_to_the_main_session() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "one\nTWO\nTHREE\nfour\n").unwrap();
    let mut app = diff_open(dir.path());
    let main = app.agent.chat.id;
    comment(&mut app, "第一条");
    select(&mut app, RIGHT, (14, 14));
    comment(&mut app, "第二条");
    select(&mut app, LEFT, (0, 0));
    comment(&mut app, "第三条");
    ask(&mut app, "顺便问一句");
    // 写完以后第四行变了：只有说它的那一条标上「位置可能变了」。
    std::fs::write(dir.path().join("a.txt"), "one\nTWO\nTHREE\nfive\n").unwrap();
    app.leave_side_session();
    app.queue_comments();
    assert_eq!(app.agent.chat.id, main);
    let sent = app.agent.chat.flow.waiting_for_test();
    assert_eq!(sent.len(), 1, "合成一条");
    let items: Vec<&str> = sent[0].split("\n\n").collect();
    assert_eq!(items.len(), 4);
    for (item, parts) in items[1..].iter().zip([
        ["TWO\nTHREE", "第一条", "第 2–3 行"],
        ["four", "第二条", "第 4–4 行"],
        ["one", "第三条", "HEAD"],
    ]) {
        assert!(item.contains("a.txt"));
        for part in parts {
            assert!(item.contains(part), "{part}: {item}");
        }
    }
    let moved = |i: usize| items[i].contains("位置可能变了");
    assert_eq!([moved(1), moved(2), moved(3)], [false, true, false]);
    assert_eq!(app.review_comments().count(), 0, "发出去就清掉");
}

#[test]
fn comments_stay_with_their_folder() {
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = diff_open(one.path());
    comment(&mut app, "一");
    app.open_folder_now(two.path());
    app.sync_agent_folder();
    assert_eq!(app.review_comments().count(), 0);
    app.open_folder_now(one.path());
    assert_eq!(app.review_comments().count(), 1);
    // 清空问过以后才清。
    app.review_discard_answered(false);
    assert_eq!(app.review_comments().count(), 1);
    app.review_discard_answered(true);
    assert_eq!(app.review_comments().count(), 0);
}

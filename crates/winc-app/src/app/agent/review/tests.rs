//! 对着差异追问：选中的代码怎么记、追问会话和主会话互不影响、审批自动拒绝。

use alula_agent::chat::{
    Approval, ApprovalKind, Backend, Decision, Event, FileChange, Question, QuestionItem, Remember,
};
use winc_core::Lines;
use winc_editor::diff_view::{DiffSide, DiffView, LEFT, RIGHT, ReadSelection};

use super::{Purpose, ReviewHit};
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::{Attachment, ChatHit, EntryKind, Session, Strip};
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
fn only_supported_agents_take_follow_ups_and_the_input_closes_when_left_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = diff_open(dir.path());
    let (quote, anchor) = app.review_quote().unwrap();
    app.open_review_input(Purpose::Ask, quote, anchor);
    shoot_if_asked(&mut app, "agent-ask-input");
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Review));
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

    // 测试没有事件循环，ask_about_diff 会在检查能力前返回。
    let follow_up = alula_agent::chat::Capability::ReadOnlySession;
    assert!(Backend::Claude.supports(follow_up));
    assert!(!Backend::Antigravity.supports(follow_up));
    assert_eq!(
        Backend::Codex.supports(follow_up),
        cfg!(any(windows, target_os = "linux", target_os = "macos"))
    );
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

fn edited(path: &std::path::Path, before: &str, after: &str) -> Event {
    std::fs::write(path, after).unwrap();
    Event::Files(vec![FileChange {
        path: path.display().to_string(),
        kind: if before.is_empty() { "add" } else { "update" }.into(),
        diff: String::new(),
        original: Some(before.into()),
        written: Some(after.into()),
    }])
}

/// 打开一个目录，Agent 这一轮改了 `a.txt` 的第 2 行、新建了 `b.txt`。
fn turn_done(dir: &std::path::Path) -> App {
    let mut app = opened(dir);
    app.sync_agent_folder();
    app.config.agent_enabled = Some(true);
    app.agent.chat.saved_loaded = true;
    app.agent.chat.apply(Event::TurnStarted);
    let a = dir.join("a.txt");
    app.agent
        .chat
        .apply(edited(&a, "one\ntwo\nthree\n", "one\nTWO\nthree\n"));
    app.agent
        .chat
        .apply(edited(&dir.join("b.txt"), "", "new\n"));
    app.agent.chat.apply(done());
    app
}

#[test]
fn the_turn_diff_lists_every_file_and_keeps_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = turn_done(dir.path());
    app.run_action(winc_keymap::Action::AgentTurnDiff);
    shoot_if_asked(&mut app, "agent-turn-diff");
    let tab = app.combined_tab().unwrap();
    let names = |tab: &crate::app::git::combined::CombinedTab| {
        (tab.sections.iter())
            .map(|s| {
                let name = winc_editor::display_name(&s.path).into_owned();
                (name, s.stats())
            })
            .collect::<Vec<_>>()
    };
    let (a, b) = ("a.txt".to_owned(), "b.txt".to_owned());
    assert_eq!(
        names(tab),
        [(a.clone(), Some((1, 1))), (b.clone(), Some((1, 0)))]
    );
    assert!(app.combined_active() && !app.combined_shows_changes());

    // 同一轮里又改了一次：标签跟上，左侧仍是这一轮开始时的内容。
    app.agent.chat.apply(edited(
        &dir.path().join("a.txt"),
        "one\nTWO\nthree\n",
        "one\nTWO\nthree\nfour\n",
    ));
    app.refresh_agent_turn();
    assert_eq!(
        names(app.combined_tab().unwrap()),
        [(a.clone(), Some((2, 1))), (b, Some((1, 0)))]
    );

    // 差异里照样能选代码来问。
    app.with_combined_section(0, |app| select(app, RIGHT, (4, 7)));
    app.git.combined.as_mut().unwrap().current = Some(0);
    let (quote, _) = app.review_quote().unwrap();
    assert_eq!(
        (quote.label(), quote.text),
        ("a.txt:2".into(), "TWO".into())
    );

    // 单独打开一个文件。
    app.open_combined_diff(0);
    let view = app.editor.active().unwrap().diff.as_deref().unwrap();
    assert_eq!(view.old.text.to_string(), "one\ntwo\nthree\n");

    // 只聊天的一轮不清掉上一轮的改动，改了文件的才换。
    app.agent.chat.apply(Event::TurnStarted);
    assert_eq!(app.agent.chat.turn_files(), 2);
    app.agent
        .chat
        .apply(edited(&dir.path().join("b.txt"), "new\n", "newer\n"));
    assert_eq!(app.agent.chat.turn_files(), 1);
}

#[test]
fn the_editor_marks_agent_lines_and_steps_through_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = turn_done(dir.path());
    app.open_path(&dir.path().join("a.txt"));
    app.agent_chat_tick();
    shoot_if_asked(&mut app, "agent-line-marks");
    let id = app.editor.active().unwrap().id;
    assert_eq!(app.agent_line_marks(id), [1..2]);

    // 用户在上面加一行，标记跟着走；改了那一行就不算 Agent 的了。
    app.select(0, 0);
    app.run(winc_editor::Command::Insert("zero\n".into()));
    app.agent_chat_tick();
    assert_eq!(app.agent_line_marks(id), [2..3]);

    app.select(0, 0);
    app.step_agent_change(true);
    let line = |app: &App| {
        let doc = app.editor.active().unwrap();
        (
            doc.name().into_owned(),
            doc.text().line_of(doc.selection.head),
        )
    };
    assert_eq!(line(&app), ("a.txt".to_owned(), 2));
    // 这个文件里没有了：到下一个文件，再回来。
    app.step_agent_change(true);
    assert_eq!(line(&app), ("b.txt".to_owned(), 0));
    app.step_agent_change(false);
    assert_eq!(line(&app), ("a.txt".to_owned(), 2));

    app.run(winc_editor::Command::Insert("mine ".into()));
    app.agent_chat_tick();
    assert!(app.agent_line_marks(id).is_empty());

    // 看着追问时标记还在。
    app.step_agent_change(true);
    let b = app.editor.active().unwrap().id;
    app.show_side_session();
    app.agent_chat_tick();
    assert_eq!(app.agent_line_marks(b), [0..1]);
}

/// 看本轮改动的几个操作在面板上有按钮，不用展开改动列表，也不用打开命令面板。
#[test]
fn the_panel_has_buttons_for_the_turn_changes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = turn_done(dir.path());
    app.show_agent_chat_tab();
    let press = |app: &mut App, hit: ChatHit| {
        let name = match app.agent.chat.changes.is_empty() {
            true => "agent-turn-buttons-kept",
            false => "agent-turn-buttons",
        };
        shoot_if_asked(app, name);
        let hits = &app.agent.view.hits;
        let rect = hits.iter().find(|(_, h)| *h == hit).unwrap().0;
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        assert_eq!(app.agent_chat_hit(x, y), Some(hit));
        assert!(app.agent_chat_tip(hit).is_some());
        app.on_mouse_move(x, y);
        app.on_mouse_down(winit::event::MouseButton::Left);
        app.on_mouse_up(winit::event::MouseButton::Left);
        app.settle_focus();
    };
    let at = |app: &App| {
        let doc = app.editor.active().unwrap();
        (
            doc.name().into_owned(),
            doc.text().line_of(doc.selection.head),
        )
    };
    press(&mut app, ChatHit::TurnDiff);
    assert!(app.combined_active() && !app.combined_shows_changes());
    press(&mut app, ChatHit::StepChange(true));
    assert_eq!(at(&app), ("a.txt".to_owned(), 1));
    press(&mut app, ChatHit::StepChange(true));
    assert_eq!(at(&app), ("b.txt".to_owned(), 0));
    press(&mut app, ChatHit::StepChange(false));
    assert_eq!(at(&app), ("a.txt".to_owned(), 1));

    // 面板窄时按钮单独占一行，不藏起来，也不和「改动」叠在一起。
    let width = app.terminal.width;
    let rects = |app: &mut App, name: &str| {
        app.relayout();
        shoot_if_asked(app, name);
        let find = |hit| {
            let hits = &app.agent.view.hits;
            hits.iter().find(|(_, h)| *h == hit).unwrap().0
        };
        (
            find(ChatHit::Strip(Strip::Changes)),
            find(ChatHit::TurnDiff),
        )
    };
    let (changes, open) = rects(&mut app, "agent-turn-buttons-wide");
    assert!(changes.y == open.y && changes.right() <= open.x);
    app.terminal.width = 280.0;
    let (changes, open) = rects(&mut app, "agent-turn-buttons-narrow");
    assert!(open.bottom() <= changes.y);
    app.terminal.width = width;
    app.relayout();

    // 全部保留以后「改动」没有了，本轮改了什么仍然能看。
    app.agent.chat.changes.clear();
    press(&mut app, ChatHit::TurnDiff);
    assert!(app.combined_active());
}

/// 回归：点在可以编辑的右侧以后，「写意见」「问 Agent」曾被转给右侧的文件执行，说没有选中代码。
#[test]
fn a_caret_in_the_editable_side_takes_comments() {
    use winc_keymap::Action;
    use winit::event::MouseButton;

    let dir = tempfile::tempdir().unwrap();
    for (row, single) in [(0.5, true), (1.5, true), (0.5, false)] {
        let mut app = turn_done(dir.path());
        app.run_action(Action::AgentTurnDiff);
        // 第二个文件 `b.txt` 只有一行「new」，后面是空行。
        if single {
            app.open_combined_diff(1);
        }
        shoot_if_asked(&mut app, "agent-comment-caret");
        let area = match single {
            true => app.layout.editor,
            false => app.combined_section_area(1).unwrap().0,
        };
        let parts = {
            let view = match single {
                true => app.editor.active().unwrap().diff.as_deref().unwrap(),
                false => match &app.combined_tab().unwrap().sections[1].body {
                    crate::app::git::combined::Body::Ready(view) => view,
                    _ => panic!("还没有差异"),
                },
            };
            crate::app::diff_parts(area, view, app.metrics.cell, app.diff.split_share)
        };
        let text = parts.panes[RIGHT].text;
        app.on_mouse_move(text.x + 20.0, text.y + app.fonts.line_height * row);
        for button in [MouseButton::Left, MouseButton::Right] {
            app.on_mouse_down(button);
            app.on_mouse_up(button);
        }
        app.overlays.context_menu = None;

        for action in [
            Action::AskAgent,
            Action::CommentOnDiff,
            Action::AgentTurnDiff,
            Action::NextAgentChange,
            Action::PreviousAgentChange,
        ] {
            let taken = app.in_active_diff(|app| app.diff_edit_action(action));
            assert_eq!(taken, Some(None), "{action:?} 由差异自己执行");
        }
        let (quote, _) = app.review_quote().unwrap();
        assert_eq!(
            (quote.label(), quote.text),
            ("b.txt:1".into(), "new".into())
        );
        comment(&mut app, "换个词");
        app.settle_focus();
        shoot_if_asked(&mut app, "agent-comment-caret");
        assert_eq!(app.review_comments().count(), 1);
        assert_eq!(app.agent.review.marks.len(), 1, "行号旁边有标记");
    }
}

//! 对着差异追问：选中的代码怎么记、追问会话和主会话互不影响、审批自动拒绝。

use crate::chat::{EntryKind, Session};
use alula_agent::chat::{
    Approval, ApprovalKind, Decision, Event, FileChange, Question, QuestionItem, Remember,
};

fn done() -> Event {
    Event::TurnDone {
        status: "completed".into(),
        error: None,
    }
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

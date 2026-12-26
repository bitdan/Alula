use crate::app::App;
use alula_agent::chat::{Event, ToolAction, ToolOutcome};
use winc_i18n::t;

fn command(id: &str, outcome: Option<ToolOutcome>) -> Event {
    Event::ToolActivity {
        id: id.into(),
        action: ToolAction::Command("echo".into()),
        outcome,
    }
}

fn delta(id: &str, text: &str) -> Event {
    Event::CommandDelta {
        id: id.into(),
        delta: text.into(),
    }
}

#[test]
fn identical_commands_have_distinct_live_blocks() {
    let mut app = App::for_test(Default::default(), Default::default());
    app.agent_chat_event(command("a", None));
    app.agent_chat_event(command("b", None));
    assert_eq!(app.agent.chat.get().entries.len(), 2);
    let mut chat = app.agent.chat.get_mut();
    let first = &mut chat.entries[0];
    first.tool.as_mut().unwrap().open = true;
    let revision = first.revision;
    drop(chat);
    app.agent_chat_event(delta("a", "abc \n"));
    app.agent_chat_event(delta("b", "第二个"));
    app.agent_chat_event(delta("a", "def"));
    let chat = app.agent.chat.get();
    let entries = &chat.entries;
    assert!(entries[0].revision > revision);
    assert_eq!(entries[0].tool.as_ref().unwrap().detail, "abc \ndef");
    assert_eq!(entries[1].tool.as_ref().unwrap().detail, "第二个");
    drop(chat);
    app.agent_chat_event(command(
        "b",
        Some(ToolOutcome {
            exit: Some(1),
            status: "failed".into(),
            output: String::new(),
        }),
    ));
    app.agent_chat_event(command(
        "a",
        Some(ToolOutcome {
            exit: Some(0),
            status: "completed".into(),
            output: "最终输出".into(),
        }),
    ));
    app.agent_chat_event(delta("a", "late"));
    let chat = app.agent.chat.get();
    let entries = &chat.entries;
    assert_eq!(entries.len(), 2);
    let a = entries[0].tool.as_ref().unwrap();
    let b = entries[1].tool.as_ref().unwrap();
    assert!(a.ok && a.open && !b.ok);
    assert_eq!(a.detail, "最终输出");
    assert_eq!(b.detail, "第二个");
    assert_eq!(b.result, t!("agent-chat-exit-code", code = 1));
}

#[test]
fn interrupted_commands_keep_bounded_output_and_ignore_stale_deltas() {
    let mut app = App::for_test(Default::default(), Default::default());
    app.agent_chat_event(command("a", None));
    app.agent_chat_event(delta("a", &"界".repeat(19_999)));
    app.agent_chat_event(delta("a", "文多"));
    app.agent_chat_event(command("b", None));
    app.agent_chat_event(delta("b", &"x\n".repeat(201)));
    app.agent.chat.get_mut().finish_commands();
    app.agent_chat_event(delta("a", "late"));
    let entries = &app.agent.chat.get().entries;
    let a = entries[0].tool.as_ref().unwrap();
    assert_eq!(a.detail.chars().count(), 20_002);
    assert!(a.detail.ends_with("文\n…"));
    assert!(!a.ok);
    assert_eq!(a.result, t!("agent-chat-interrupted"));
    let b = entries[1].tool.as_ref().unwrap();
    assert_eq!(b.detail.lines().count(), 201);
    assert!(b.detail.ends_with(&t!("agent-chat-more-lines", count = 1)));
}

#[test]
fn a_completion_without_a_start_still_shows_the_command() {
    let mut app = App::for_test(Default::default(), Default::default());
    app.agent_chat_event(command(
        "c",
        Some(ToolOutcome {
            exit: None,
            status: "declined".into(),
            output: String::new(),
        }),
    ));
    app.agent_chat_event(Event::CommandDone {
        command: "pwd".into(),
        exit: None,
        status: "completed".into(),
        output: "src".into(),
    });
    let entries = &app.agent.chat.get().entries;
    assert_eq!(entries.len(), 2);
    assert_eq!(
        entries[0].tool.as_ref().unwrap().result,
        t!("agent-chat-declined")
    );
    assert_eq!(entries[1].text, "$ pwd");
    assert_eq!(entries[1].tool.as_ref().unwrap().detail, "src");
}

#[test]
fn web_search_updates_the_query_in_place_and_mcp_shows_errors() {
    let mut app = App::for_test(Default::default(), Default::default());
    for (query, outcome) in [
        ("", None),
        (
            "rust std",
            Some(ToolOutcome {
                exit: None,
                status: "completed".into(),
                output: String::new(),
            }),
        ),
    ] {
        app.agent_chat_event(Event::ToolActivity {
            id: "w".into(),
            action: ToolAction::WebSearch(query.into()),
            outcome,
        });
    }
    app.agent_chat_event(Event::ToolActivity {
        id: "m".into(),
        action: ToolAction::Mcp {
            server: "docs".into(),
            tool: "read".into(),
        },
        outcome: Some(ToolOutcome {
            exit: None,
            status: "failed".into(),
            output: "timeout".into(),
        }),
    });
    let entries = &app.agent.chat.get().entries;
    assert_eq!(entries.len(), 2);
    assert!(entries[0].text.ends_with("rust std"));
    let mcp = entries[1].tool.as_ref().unwrap();
    assert!(mcp.title.contains("docs") && mcp.title.contains("read"));
    assert_eq!(mcp.detail, "timeout");
    assert!(!mcp.ok);
}

use crate::app::agent::chat::EntryKind;
use alula_agent::chat::Past;
use alula_agent::chat::{FileChange, ToolAction, ToolOutcome};

#[test]
fn a_resumed_conversation_folds_its_commands_like_a_live_one() {
    let mut app = crate::app::snapshot::blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().backend = alula_agent::chat::Backend::Codex;
    let command = |command: &str, exit: i64, output: &str| Past::Tool {
        action: ToolAction::Command(command.into()),
        outcome: ToolOutcome {
            exit: Some(exit),
            status: if exit == 0 { "completed" } else { "failed" }.into(),
            output: output.into(),
        },
    };
    app.agent.chat.get_mut().restore(vec![
        Past::User("README 末尾加一行".into()),
        command(
            r#""C:\Program Files\PowerShell\7\pwsh.exe" -Command 'Add-Content README.md x'"#,
            0,
            "ok",
        ),
        Past::Files(vec![FileChange {
            path: "README.md".into(),
            kind: "update".into(),
            diff: "@@ -1 +1,2 @@\n a\n+x\n".into(),
            original: None,
            written: None,
        }]),
        Past::Assistant("加好了。".into()),
        Past::Review { done: false },
        command("git diff", 1, "fatal"),
        Past::Review { done: true },
        Past::Assistant("没有问题。".into()),
    ]);
    let chat = app.agent.chat.get();
    let tools: Vec<(&str, bool)> = (chat.entries.iter())
        .filter_map(|e| e.tool.as_deref())
        .map(|t| (t.title.as_str(), t.ok))
        .collect();
    assert_eq!(tools.len(), 3);
    assert_eq!(tools[0], ("$ Add-Content README.md x", true));
    assert!(tools[1].0.ends_with("README.md"));
    assert_eq!(tools[2], ("$ git diff", false));
    assert!(chat.changes.is_empty(), "以前的改动不算这次的");
    let users = (chat.entries.iter()).filter(|e| e.kind == EntryKind::User);
    assert_eq!(users.count(), 1);
    drop(chat);
    app.show_agent_chat_tab();
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-restored");
}

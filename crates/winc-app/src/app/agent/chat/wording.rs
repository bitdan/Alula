//! Agent 自己给的英文（模型、模式和命令的说明，工具名）按界面语言显示。
//!
//! 说明按原文的开头对照，对不上的（用户自己的命令、Agent 新加或改了的）照原样显示，不猜；
//! 界面是英文时一律用原文。

use winc_i18n::{Locale, t};

/// 界面显示的是英文。
pub(super) fn english() -> bool {
    winc_i18n::external_tag().is_none() && winc_i18n::locale() == Locale::EnUs
}

/// Agent 给的一句说明 `text` 在界面上的写法。
pub(super) fn describe(text: &str) -> String {
    if english() {
        return text.to_owned();
    }
    // Claude 的默认模型写成「Opus 5.6 · For complex work…」：名字留着。
    if let Some((name, rest)) = text.split_once(" · ")
        && let Some(known) = known(rest)
    {
        return format!("{name} · {known}");
    }
    known(text).map_or_else(|| text.to_owned(), str::to_owned)
}

/// 模型的名字：只有「默认（推荐）」不是专名。
pub(super) fn model_name(name: &str) -> String {
    match name {
        "Default (recommended)" => t!("agent-model-recommended").to_owned(),
        _ => name.to_owned(),
    }
}

/// 工具块的标题 `text`（工具名，后面可能有参数）；不认识的工具为 `None`。
pub(super) fn tool_title(text: &str) -> Option<String> {
    let (name, rest) = text.split_once(' ').unwrap_or((text, ""));
    if let Some((server, tool)) = (name.strip_prefix("mcp__")).and_then(|n| n.split_once("__")) {
        return Some(
            format!("MCP · {server} / {tool} {rest}")
                .trim_end()
                .to_owned(),
        );
    }
    let verb = match name {
        "Read" => t!("agent-tool-read"),
        "Grep" => t!("agent-tool-grep"),
        "Glob" => t!("agent-tool-glob"),
        "WebFetch" => t!("agent-tool-fetch"),
        "WebSearch" => t!("agent-tool-search"),
        "Agent" | "Task" => t!("agent-tool-agent"),
        "Skill" => t!("agent-tool-skill"),
        "ToolSearch" => t!("agent-tool-find"),
        "TodoWrite" => t!("agent-tool-todo"),
        "TaskStop" => t!("agent-tool-stop"),
        "Edit" | "MultiEdit" | "NotebookEdit" => t!("agent-tool-edit"),
        "Write" => t!("agent-tool-write"),
        "File" => t!("agent-tool-file"),
        _ => return None,
    };
    Some(format!("{verb} {rest}").trim_end().to_owned())
}

/// 开头对得上的译文。
fn known(text: &str) -> Option<&'static str> {
    // 前面的先对：有的开头是另一条的一部分。
    let all = [
        ("Ask before edits and commands", t!("agent-known-mode-ask")),
        (
            "Approve file edits in the workspace",
            t!("agent-known-mode-edits"),
        ),
        (
            "Plan carefully before executing",
            t!("agent-known-mode-plan"),
        ),
        (
            "For complex work and everyday tasks",
            t!("agent-known-model-complex"),
        ),
        (
            "Most efficient for simpler tasks",
            t!("agent-known-model-simple"),
        ),
        (
            "For your toughest challenges",
            t!("agent-known-model-tough"),
        ),
        ("Fastest for quick answers", t!("agent-known-model-quick")),
        (
            "Our most capable and intuitive model",
            t!("agent-known-model-capable"),
        ),
        (
            "Previous generation model for complex coding",
            t!("agent-known-model-previous-pro"),
        ),
        (
            "Previous generation model for coding",
            t!("agent-known-model-previous"),
        ),
        (
            "Fast, go-to model for coding",
            t!("agent-known-model-go-to"),
        ),
        (
            "Efficient model that excels at visual",
            t!("agent-known-model-visual"),
        ),
        (
            "Legacy fast model for simpler tasks",
            t!("agent-known-model-legacy-fast"),
        ),
        ("Legacy model for coding", t!("agent-known-model-legacy")),
        (
            "Fast and affordable model",
            t!("agent-known-model-affordable"),
        ),
        (
            "Run until the specified goal",
            t!("agent-known-cmd-agy-goal"),
        ),
        (
            "Compact the conversation now",
            t!("agent-known-cmd-agy-compact"),
        ),
        (
            "Run an instruction on a recurring schedule",
            t!("agent-known-cmd-agy-schedule"),
        ),
        ("Invoke a browser agent", t!("agent-known-cmd-agy-browser")),
        (
            "Interview me to align on a plan",
            t!("agent-known-cmd-agy-grill"),
        ),
        ("Invoke a team of agents", t!("agent-known-cmd-agy-team")),
        (
            "Reflect on recent successes",
            t!("agent-known-cmd-agy-learn"),
        ),
        (
            "Invoke the Boost multi-agent",
            t!("agent-known-cmd-agy-boost"),
        ),
        (
            "Comprehensive guide and reference for the Antigravity Customization",
            t!("agent-known-cmd-agy-custom"),
        ),
        (
            "Guide and live docs workflow for Google Antigravity",
            t!("agent-known-cmd-agy-guide"),
        ),
        (
            "How to write and run a dynamic workflow",
            t!("agent-known-cmd-agy-workflow"),
        ),
        (
            "(Preview & Quota Heavy) Run a swarm",
            t!("agent-known-cmd-agy-swarm"),
        ),
        (
            "Show session token usage and account quota",
            t!("agent-known-cmd-agy-usage"),
        ),
        (
            "Free up context by summarizing",
            t!("agent-known-cmd-compact"),
        ),
        (
            "Start a new session with empty context",
            t!("agent-known-cmd-clear"),
        ),
        ("Set a goal", t!("agent-known-cmd-goal")),
        ("Show session cost, plan usage", t!("agent-known-cmd-usage")),
        (
            "Review the current diff, or a PR",
            t!("agent-known-cmd-code-review"),
        ),
        (
            "Let Claude consult a stronger model",
            t!("agent-known-cmd-advisor"),
        ),
        ("Show current context usage", t!("agent-known-cmd-context")),
        (
            "Run a prompt or slash command on a recurring interval",
            t!("agent-known-cmd-loop"),
        ),
        (
            "Pick up skills added or changed",
            t!("agent-known-cmd-reload-skills"),
        ),
        (
            "Use this skill to configure the Claude Code harness",
            t!("agent-known-cmd-update-config"),
        ),
        (
            "Verify that a code change actually does",
            t!("agent-known-cmd-verify"),
        ),
        ("Enable debug logging", t!("agent-known-cmd-debug")),
        (
            "Review the changed code for reuse",
            t!("agent-known-cmd-simplify"),
        ),
        (
            "Research and plan a large-scale change",
            t!("agent-known-cmd-batch"),
        ),
        (
            "Scan your transcripts for common read-only",
            t!("agent-known-cmd-permissions"),
        ),
        (
            "Health-check the user's Claude Code setup",
            t!("agent-known-cmd-doctor"),
        ),
        (
            "Create, update, list, or run cloud scheduled",
            t!("agent-known-cmd-schedule"),
        ),
        (
            "Launch and drive this project's app",
            t!("agent-known-cmd-run"),
        ),
        (
            "Set how full the context gets",
            t!("agent-known-cmd-autocompact"),
        ),
        ("Set the prompt bar color", t!("agent-known-cmd-color")),
        ("Set a setting by key", t!("agent-known-cmd-config")),
        ("List output styles", t!("agent-known-cmd-output-style")),
        ("Set the model's effort level", t!("agent-known-cmd-effort")),
        ("Toggle fast mode", t!("agent-known-cmd-fast")),
        ("Toggle focus view", t!("agent-known-cmd-focus")),
        ("Initialize a new CLAUDE.md", t!("agent-known-cmd-init")),
        ("Manage MCP servers", t!("agent-known-cmd-mcp")),
        (
            "Import config from another AI coding agent",
            t!("agent-known-cmd-import"),
        ),
        (
            "Set the AI model for Claude Code",
            t!("agent-known-cmd-model"),
        ),
        (
            "Activate pending plugin changes",
            t!("agent-known-cmd-reload-plugins"),
        ),
        (
            "Rename the current conversation",
            t!("agent-known-cmd-rename"),
        ),
        (
            "Start a cloud agent that finds and verifies bugs",
            t!("agent-known-cmd-ultrareview"),
        ),
        ("Complete a security review", t!("agent-known-cmd-security")),
        ("Configure usage credits", t!("agent-known-cmd-credits")),
        (
            "Generate a report analyzing your Claude Code",
            t!("agent-known-cmd-insights"),
        ),
        (
            "Generate a one-line session recap",
            t!("agent-known-cmd-recap"),
        ),
        (
            "Show which loaded skills are unused",
            t!("agent-known-cmd-skill-doctor"),
        ),
        (
            "List subagents, teammates",
            t!("agent-known-cmd-list-agents"),
        ),
        (
            "Help teammates ramp on Claude Code",
            t!("agent-known-cmd-onboarding"),
        ),
        ("Dump the JS heap", t!("agent-known-cmd-heapdump")),
        (
            "(codex) Run a Codex review that challenges",
            t!("agent-known-cmd-codex-challenge"),
        ),
        (
            "(codex) Cancel an active background",
            t!("agent-known-cmd-codex-cancel"),
        ),
        (
            "(codex) Delegate investigation",
            t!("agent-known-cmd-codex-rescue"),
        ),
        (
            "(codex) Show the stored final output",
            t!("agent-known-cmd-codex-result"),
        ),
        (
            "(codex) Run a Codex code review",
            t!("agent-known-cmd-codex-review"),
        ),
        (
            "(codex) Check whether the local Codex CLI",
            t!("agent-known-cmd-codex-setup"),
        ),
        (
            "(codex) Show active and recent Codex jobs",
            t!("agent-known-cmd-codex-status"),
        ),
    ];
    (all.into_iter())
        .find(|(start, _)| text.starts_with(start))
        .map(|(_, shown)| shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_texts_are_translated_and_the_rest_kept() {
        assert_eq!(
            describe("Plan carefully before executing a task."),
            t!("agent-known-mode-plan")
        );
        let shown = describe("Opus 5.6 · For complex work and everyday tasks");
        assert_eq!(
            shown,
            format!("Opus 5.6 · {}", t!("agent-known-model-complex"))
        );
        assert_eq!(describe("Deploy to staging"), "Deploy to staging");
        assert_eq!(model_name("Opus 5.6"), "Opus 5.6");
    }

    #[test]
    fn tool_names_keep_their_arguments() {
        let read = tool_title("Read src/a b.rs").unwrap();
        assert_eq!(read, format!("{} src/a b.rs", t!("agent-tool-read")));
        assert_eq!(tool_title("Read").unwrap(), t!("agent-tool-read"));
        assert_eq!(
            tool_title("mcp__docs__read_page").unwrap(),
            "MCP · docs / read_page"
        );
        assert_eq!(tool_title("Whatever x"), None);
    }
}

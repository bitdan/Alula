//! 输入框上方的状态条：计划（Agent 的待办）、子代理、本次会话的改动，各一个按钮，没有内容的不
//! 显示；点一个按钮在状态条上方展开它的列表，同一时间只展开一个。
//!
//! 还有续上历史会话时把已有的消息放回对话里，样子和正在对话时一样。

use alula_agent::chat::{Past, PlanStep, StepStatus};
use winc_i18n::t;

use super::{EntryKind, Session};
use crate::app::App;

/// 状态条上的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Strip {
    /// 计划。
    Plan,
    /// 子代理。
    Agents,
    /// 改动。
    Changes,
}

/// 一个子代理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentRun {
    /// 编号。
    pub id: String,
    /// 交给它的事。
    pub title: String,
    /// 结束时是否成功；还在跑时为 `None`。
    pub done: Option<bool>,
}

impl Session {
    /// 状态条上要显示的各项。
    pub(crate) fn strip_items(&self) -> Vec<Strip> {
        let mut out = Vec::new();
        if !self.plan.is_empty() {
            out.push(Strip::Plan);
        }
        if !self.agents.is_empty() {
            out.push(Strip::Agents);
        }
        if !self.changes.is_empty() {
            out.push(Strip::Changes);
        }
        out
    }

    /// 状态条上 `item` 按钮的字。
    pub(crate) fn strip_label(&self, item: Strip) -> String {
        match item {
            Strip::Plan => {
                let done = (self.plan.iter())
                    .filter(|s| s.status == StepStatus::Done)
                    .count();
                t!("agent-strip-plan", done = done, total = self.plan.len())
            }
            Strip::Agents => {
                let running = self.agents.iter().filter(|a| a.done.is_none()).count();
                if running > 0 {
                    t!("agent-strip-agents-running", count = running)
                } else {
                    t!("agent-strip-agents", count = self.agents.len())
                }
            }
            Strip::Changes => {
                let (added, deleted) =
                    (self.changes.iter()).fold((0, 0), |(a, d), c| (a + c.added, d + c.deleted));
                t!(
                    "agent-strip-changes",
                    count = self.changes.len(),
                    added = added,
                    deleted = deleted
                )
            }
        }
    }

    /// 面板上展开的是 `strip` 时要画的列表；它已经没有内容时为 `None`。
    pub(crate) fn open_strip(&self, strip: Option<Strip>) -> Option<Strip> {
        strip.filter(|s| self.strip_items().contains(s))
    }

    /// 新的计划。
    pub(super) fn set_plan(&mut self, plan: Vec<PlanStep>) {
        self.plan = plan;
    }

    /// 子代理开始或结束。
    pub(super) fn agent_run(&mut self, id: String, title: String, done: Option<bool>) {
        match self.agents.iter_mut().find(|a| a.id == id) {
            Some(run) => {
                run.done = done;
                if !title.is_empty() {
                    run.title = title;
                }
            }
            None => self.agents.push(AgentRun {
                title: if title.is_empty() { id.clone() } else { title },
                id,
                done,
            }),
        }
    }

    /// 续上的会话里已有的消息放回对话里。
    pub(super) fn restore(&mut self, past: Vec<Past>) {
        let mut turn = None;
        for item in past {
            match item {
                Past::Turn(id) => turn = Some(id),
                Past::User(text) => {
                    self.push_report_or_user(text);
                    let turn = turn.take();
                    if let Some(entry) = self.entries.last_mut()
                        && entry.kind == EntryKind::User
                    {
                        entry.turn = turn;
                    }
                }
                Past::Proposal { text, actionable } => self.restore_proposal(text, actionable),
                Past::Assistant(text) => {
                    self.push(EntryKind::Agent, text);
                    self.push(EntryKind::Note, String::new());
                }
                Past::Tool { action, outcome } => {
                    self.tool_activity(String::new(), action, Some(outcome));
                }
                Past::Step { text, ok, output } => self.step_done(text, ok, &output),
                Past::Files(changes) => self.past_files(&changes),
                Past::Review { done } => {
                    let label = if done {
                        t!("agent-chat-review-ended")
                    } else {
                        t!("agent-chat-review-started")
                    };
                    self.push(EntryKind::Note, label.to_owned());
                }
            }
        }
        self.push(EntryKind::Note, t!("agent-chat-resumed"));
    }
}

/// 多久以前。
pub(crate) fn ago(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => t!("git-time-just-now").to_owned(),
        60..3600 => t!("git-time-minutes-ago", count = secs / 60),
        3600..86_400 => t!("agent-time-hours-ago", count = secs / 3600),
        _ => t!("agent-time-days-ago", count = secs / 86_400),
    }
}

impl App {
    /// 点了状态条上的 `item`：展开着的是它时收起，否则展开它。
    pub(super) fn toggle_agent_strip(&mut self, item: Strip) {
        let view = &mut self.agent.view;
        view.strip = if self.agent.chat.open_strip(view.strip) == Some(item) {
            None
        } else {
            Some(item)
        };
        view.confirm_discard = false;
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use alula_agent::chat::{FileChange, ToolAction, ToolOutcome};

    use super::*;

    #[test]
    fn unnamed_codex_agent_uses_its_id_until_it_gets_a_title() {
        let mut chat = Session::default();
        chat.agent_run("worker".into(), String::new(), None);
        assert_eq!(chat.agents[0].title, "worker");
        chat.agent_run("worker".into(), "build".into(), None);
        chat.agent_run("worker".into(), String::new(), Some(true));
        assert_eq!(chat.agents[0].title, "build");
    }

    #[test]
    fn sub_agents_update_in_place_and_the_strip_shows_what_has_content() {
        let mut chat = Session::default();
        assert!(chat.strip_items().is_empty());
        chat.agent_run("a".into(), "查".into(), None);
        chat.agent_run("a".into(), String::new(), Some(true));
        assert_eq!(chat.agents.len(), 1);
        assert_eq!(chat.agents[0].title, "查");
        assert_eq!(chat.agents[0].done, Some(true));
        chat.set_plan(vec![PlanStep {
            text: "x".into(),
            status: StepStatus::Done,
        }]);
        assert_eq!(chat.strip_items(), vec![Strip::Plan, Strip::Agents]);
        assert_eq!(chat.open_strip(Some(Strip::Changes)), None);
        assert_eq!(chat.open_strip(Some(Strip::Plan)), Some(Strip::Plan));
    }

    #[test]
    fn a_resumed_conversation_folds_its_commands_like_a_live_one() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.agent.chat.backend = alula_agent::chat::Backend::Codex;
        let command = |command: &str, exit: i64, output: &str| Past::Tool {
            action: ToolAction::Command(command.into()),
            outcome: ToolOutcome {
                exit: Some(exit),
                status: if exit == 0 { "completed" } else { "failed" }.into(),
                output: output.into(),
            },
        };
        app.agent.chat.restore(vec![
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
        let chat = &app.agent.chat;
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
        app.show_agent_chat_tab();
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-restored");
    }

    #[test]
    fn ago_counts_minutes_hours_and_days() {
        assert!(ago(1000, 1000 - 120).contains('2'));
        assert!(ago(100_000, 100_000 - 7200).contains('2'));
        assert!(ago(1_000_000, 1_000_000 - 3 * 86_400).contains('3'));
    }
}

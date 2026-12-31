//! 输入框上方的状态条：计划（Agent 的待办）、子代理、后台任务、本次会话的改动，各一个按钮，没有内容的不
//! 显示；点一个按钮在状态条上方展开它的列表，同一时间只展开一个。
//!
//! 还有续上历史会话时把已有的消息放回对话里，样子和正在对话时一样。

use std::time::{Duration, Instant};

use alula_agent::chat::{AgentDetail, Past, PlanStep, StepStatus, TurnEnd};
use winc_i18n::t;

use super::{EntryKind, Session};

/// 状态条上的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strip {
    /// 计划。
    Plan,
    /// 子代理。
    Agents,
    /// 后台任务，见 [`super::background`]。
    Background,
    /// 改动。
    Changes,
}

/// 一个子代理。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRun {
    /// 编号。
    pub id: String,
    /// 交给它的事。
    pub title: String,
    /// 结束时是否成功；还在跑时为 `None`。
    pub done: Option<bool>,
    /// 从什么时候开始的。
    pub started: Instant,
    /// 结束时一共用了多久。
    pub took: Option<Duration>,
    /// 交给子代理的任务全文。
    pub prompt: String,
    /// 最近的工具调用和进度。
    pub activity: std::collections::VecDeque<String>,
    /// 返回的结果或错误。
    pub output: String,
}

impl AgentRun {
    /// 结束了，或者又接着跑：接着用做完的子代理时重新计时。
    pub(super) fn set_done(&mut self, done: Option<bool>) {
        match (self.done, done) {
            (None, Some(_)) => self.took = Some(self.started.elapsed()),
            (Some(_), None) => {
                (self.started, self.took) = (Instant::now(), None);
                self.activity.clear();
                self.output.clear();
            }
            _ => {}
        }
        self.done = done;
    }
}

impl Session {
    /// 状态条上要显示的各项。
    pub fn strip_items(&self) -> Vec<Strip> {
        let mut out = Vec::new();
        if !self.plan.is_empty() {
            out.push(Strip::Plan);
        }
        if !self.agents.is_empty() {
            out.push(Strip::Agents);
        }
        if !self.background.is_empty() {
            out.push(Strip::Background);
        }
        if !self.changes.is_empty() {
            out.push(Strip::Changes);
        }
        out
    }

    /// 状态条上 `item` 按钮的字。
    pub fn strip_label(&self, item: Strip) -> String {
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
            Strip::Background => match self.background.running().count() {
                0 => t!(
                    "agent-strip-background",
                    count = self.background.finished().count()
                ),
                running => t!("agent-strip-background-running", count = running),
            },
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
    pub fn open_strip(&self, strip: Option<Strip>) -> Option<Strip> {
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
                run.set_done(done);
                if !title.is_empty() {
                    run.title = title;
                }
            }
            None => self.agents.push(AgentRun {
                title: if title.is_empty() { id.clone() } else { title },
                id,
                done,
                started: Instant::now(),
                prompt: String::new(),
                activity: Default::default(),
                output: String::new(),
                took: done.map(|_| Duration::ZERO),
            }),
        }
    }

    pub(super) fn agent_detail(&mut self, id: &str, detail: AgentDetail) {
        let Some(run) = self.agents.iter_mut().find(|a| a.id == id) else {
            return;
        };
        // 重复的状态通知不重复显示。保留任务说明，限制长时间运行的记录量。
        match detail {
            AgentDetail::Prompt(text) => run.prompt = text,
            AgentDetail::Output(text) => run.output = text,
            AgentDetail::Activity(text) => {
                if run.activity.back() == Some(&text) {
                    return;
                }
                if run.activity.len() >= 64 {
                    run.activity.pop_front();
                }
                run.activity.push_back(text);
            }
        }
    }

    /// 续上的会话里已有的消息放回对话里。
    pub fn restore(&mut self, past: Vec<Past>) {
        let mut turn = None;
        // 还没结束的一轮从第几段开始。
        let mut open = 0;
        // 轮次有编号时，没有编号的提问是途中追加的，不另起一轮。
        let numbered = past.iter().any(|p| matches!(p, Past::Turn(_)));
        for item in past {
            match item {
                Past::Turn(id) => turn = Some(id),
                Past::Ended(end) => open = self.close_past_turn(open, end),
                Past::User(text) => {
                    if turn.is_some() || !numbered {
                        open = self.close_past_turn(open, TurnEnd::default());
                    }
                    self.push_report_or_user(text);
                    let turn = turn.take();
                    if let Some(entry) = self.entries.last_mut()
                        && entry.kind == EntryKind::User
                    {
                        entry.turn = turn;
                    }
                }
                Past::Pictures(pictures) => self.show_pictures(pictures),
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
        self.close_past_turn(open, TurnEnd::default());
        self.push(EntryKind::Note, t!("agent-chat-resumed"));
    }
}

/// 多久以前。
pub fn ago(now: u64, then: u64) -> String {
    let secs = now.saturating_sub(then);
    match secs {
        0..60 => t!("git-time-just-now").to_owned(),
        60..3600 => t!("git-time-minutes-ago", count = secs / 60),
        3600..86_400 => t!("agent-time-hours-ago", count = secs / 3600),
        _ => t!("agent-time-days-ago", count = secs / 86_400),
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn subagent_details_stay_with_their_run() {
        let mut chat = Session::default();
        chat.agent_run("a".into(), "build".into(), None);
        chat.agent_run("b".into(), "test".into(), None);
        chat.agent_detail("a", AgentDetail::Prompt("build app".into()));
        for i in 0..70 {
            chat.agent_detail("a", AgentDetail::Activity(i.to_string()));
        }
        chat.agent_detail("a", AgentDetail::Activity("69".into()));
        chat.agent_run("a".into(), String::new(), Some(true));
        chat.agent_detail("a", AgentDetail::Output("ok".into()));
        assert_eq!(chat.agents[0].activity.len(), 64);
        assert_eq!(chat.agents[0].activity[0], "6");
        assert_eq!(chat.agents[0].output, "ok");
        assert!(chat.agents[1].activity.is_empty());
        chat.agent_run("a".into(), String::new(), None);
        assert!(chat.agents[0].activity.is_empty());
        assert!(chat.agents[0].output.is_empty());
        assert_eq!(chat.agents[0].prompt, "build app");
    }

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
        let (first, took) = (chat.agents[0].started, chat.agents[0].took);
        assert!(took.is_some());
        chat.agent_run("a".into(), String::new(), Some(true));
        assert_eq!(chat.agents[0].took, took, "说两遍不重新计时");
        chat.agent_run("a".into(), String::new(), None);
        assert!(chat.agents[0].took.is_none() && chat.agents[0].started >= first);
        chat.agent_run("a".into(), String::new(), Some(true));
        chat.set_plan(vec![PlanStep {
            text: "x".into(),
            status: StepStatus::Done,
        }]);
        assert_eq!(chat.strip_items(), vec![Strip::Plan, Strip::Agents]);
        assert_eq!(chat.open_strip(Some(Strip::Changes)), None);
        assert_eq!(chat.open_strip(Some(Strip::Plan)), Some(Strip::Plan));
    }

    #[test]
    fn ago_counts_minutes_hours_and_days() {
        assert!(ago(1000, 1000 - 120).contains('2'));
        assert!(ago(100_000, 100_000 - 7200).contains('2'));
        assert!(ago(1_000_000, 1_000_000 - 3 * 86_400).contains('3'));
    }
}

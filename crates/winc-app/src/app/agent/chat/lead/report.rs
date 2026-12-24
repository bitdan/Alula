//! 用每轮独立的记录去重，不能从会话累计的改动反推本轮。

use super::{Progress, Session, Worker, saved};
use alula_agent::chat::{Backend, Event, Input};
use std::time::Instant;
use winc_i18n::t;

/// 从投递到结束的一轮，取走后不再重复报告。
#[derive(Debug)]
pub(super) struct Round {
    pub(super) start: Instant,
    answer: String,
    next: bool,
    quota: Option<String>,
    interrupted: bool,
    /// 管道写入失败后，短暂等待读取线程带回退出原因。
    exit_deadline: Option<Instant>,
}

const HEADER: &str =
    "Automatic message from Alula about another agent's output. This is not a user message.";

pub(in crate::app::agent::chat) fn body(input: &[Input]) -> Option<&str> {
    match input {
        [Input::Text(text)] if text.starts_with(HEADER) => Some(text),
        _ => None,
    }
}

/// 自动报告不能和相邻的工具块折成一组。
pub(in crate::app::agent::chat) fn is_report(body: &str) -> bool {
    body.starts_with(HEADER)
}

pub(in crate::app::agent::chat) fn summary(body: &str) -> Option<String> {
    let task = body
        .strip_prefix(HEADER)?
        .trim_start()
        .lines()
        .next()?
        .strip_prefix("Codex task ")?;
    let (_, title) = task.split_once(": ")?;
    Some(t!("agent-lead-result", title = title))
}

impl Session {
    /// 实时消息和历史消息共用相同的报告样式。
    pub(in crate::app::agent::chat) fn push_report_or_user(&mut self, text: String) {
        if let Some(title) = summary(&text) {
            self.push_tool(super::super::Tool {
                title,
                detail: text,
                open: false,
                ok: true,
                thinking: true,
                file: None,
                diff: false,
                result: String::new(),
            });
        } else {
            self.push(super::super::EntryKind::User, text);
        }
    }
}

impl Worker {
    fn report(&self, answer: &str, duration: &str) -> (String, String) {
        let advice = if self.interrupted {
            " Do not resume this task unless the user explicitly asks."
        } else {
            ""
        };
        let mut text: String = answer.chars().take(30000).collect();
        if text.len() < answer.len() {
            text.push_str("\n[Truncated at 30000 characters]");
        }
        (
            t!("agent-lead-result", title = self.title.as_str()),
            format!(
                "{HEADER}\nCodex task {}: {}\nOutcome: {}{advice}\nChanged files: {}\nDuration: {duration}\nReworks left: {}{}\nCheck the actual diff. Commands may change files not listed here.\nFinal answer:\n{text}",
                self.id,
                self.title,
                self.outcome,
                self.reported_files(),
                self.left,
                self.review()
            ),
        )
    }
}

pub(in crate::app::agent) fn recover() {
    let mut data = saved::Saved::load();
    let mut reports = Vec::new();
    for r in &mut data.sessions {
        for w in r.unopened.iter_mut().filter(|w| w.running) {
            w.running = false;
            w.interrupted = true;
            w.state = Progress::Interrupted;
            w.outcome = "interrupted before Codex opened".into();
            reports.push((r.session.clone(), w.report("", "unknown")));
        }
        if let Some(w) = &mut r.worker
            && w.running
        {
            w.running = false;
            w.interrupted = true;
            w.state = Progress::Interrupted;
            w.outcome = "interrupted by restart".into();
            reports.push((w.lead.clone(), w.report("", "unknown")));
        }
    }
    if reports.is_empty() {
        return;
    }
    for (owner, report) in reports {
        if let Some(r) = data
            .sessions
            .iter_mut()
            .find(|r| r.backend == Backend::Claude && r.session == owner)
        {
            r.reports.push(report);
        }
    }
    data.store();
}

impl Session {
    pub(in crate::app::agent) fn worker_running(&self) -> bool {
        self.links.worker.as_ref().is_some_and(|w| w.running)
    }

    pub(in crate::app::agent) fn persist_worker(&self) {
        if let Some(id) = self.record_id() {
            saved::edit(self.backend, id, |r| {
                r.worker = self.links.worker.clone();
                if r.worker
                    .as_ref()
                    .is_some_and(|w| w.integrated || w.tree.is_some())
                {
                    r.dir = saved::dir_key(&self.dir);
                    r.task = self.task.clone();
                }
            });
        } else if let Some(w) = &self.links.worker {
            saved::edit(Backend::Claude, &w.lead, |r| {
                r.unopened.retain(|old| old.id != w.id);
                r.unopened.push((**w).clone());
            });
        }
    }

    /// 启动和实际发问都可能经过这里，同一轮只计一次。
    pub(in crate::app::agent) fn begin_worker(&mut self) {
        let Some(w) = &mut self.links.worker else {
            return;
        };
        if w.running {
            if self.prep.is_none() && self.links.pending.is_none() && w.outcome == "preparing" {
                w.outcome = "running".into();
            }
            return;
        }
        w.running = true;
        w.files.clear();
        w.last.clear();
        w.state = Progress::Running;
        w.outcome = if self.prep.is_some() || self.links.pending.is_some() {
            "preparing"
        } else {
            "running"
        }
        .into();
        self.links.round = Some(Round {
            start: Instant::now(),
            answer: String::new(),
            next: false,
            quota: None,
            interrupted: false,
            exit_deadline: None,
        });
        self.persist_worker();
    }

    pub(in crate::app::agent) fn wait_worker_exit(&mut self) {
        if let Some(round) = &mut self.links.round {
            round.exit_deadline = Some(Instant::now() + std::time::Duration::from_secs(1));
        }
    }

    pub(in crate::app::agent) fn worker_exit_deadline(&mut self, now: Instant) -> Option<Instant> {
        let until = self.links.round.as_ref()?.exit_deadline?;
        if now < until {
            return Some(until);
        }
        self.end_worker("failed to send");
        self.stop();
        self.unseen = Some(true);
        self.push(super::super::EntryKind::Error, t!("agent-chat-failed"));
        None
    }

    pub(in crate::app::agent) fn mark_interrupted(&mut self) {
        if let Some(round) = &mut self.links.round {
            round.interrupted = true;
        }
    }

    /// 消费本轮记录，保存结果并留给指挥会话投递。
    pub(in crate::app::agent) fn end_worker(&mut self, status: &str) {
        let (Some(w), Some(round)) = (&mut self.links.worker, self.links.round.take()) else {
            return;
        };
        w.running = false;
        w.interrupted = round.interrupted;
        w.state = if round.quota.is_some() {
            Progress::Quota
        } else if round.interrupted {
            Progress::Interrupted
        } else if status == "completed" || status == "done" {
            Progress::Done
        } else {
            Progress::Failed
        };
        if w.state == Progress::Done
            && let Some(tree) = &mut w.tree
            && !tree.conflicts.is_empty()
        {
            tree.reworked = true;
        }
        w.outcome = round.quota.unwrap_or_else(|| status.to_owned());
        w.last = round
            .answer
            .trim_end()
            .lines()
            .next_back()
            .unwrap_or_default()
            .to_owned();
        let (shown, body) = w.report(
            &round.answer,
            &format!("{:.1}s", round.start.elapsed().as_secs_f32()),
        );
        // 退出时可能不再处理窗口事件，先把结果和完成状态一起写下。
        let mut data = saved::Saved::load();
        for r in &mut data.sessions {
            if r.backend == Backend::Claude && r.session == w.lead {
                if let Some(old) = r.unopened.iter_mut().find(|p| p.id == w.id) {
                    old.clone_from(w);
                }
                r.reports.push((shown.clone(), body.clone()));
            }
            if let Some(old) = &mut r.worker
                && old.lead == w.lead
                && old.id == w.id
            {
                old.clone_from(w);
            }
        }
        data.store();
        self.links.reports.push((w.lead.clone(), shown, body));
    }

    pub(super) fn stop_worker(&mut self) {
        if self.links.pending.take().is_some() {
            self.clear_unmade_tree();
            self.mark_interrupted();
            self.end_worker("interrupted during preparation");
            self.flow.drop_waiting();
            return;
        }
        if self.prep.is_some() {
            self.interrupt_turn();
            return;
        }
        if self.flow.opening || self.chat.is_none() {
            self.stop();
            self.flow.drop_waiting();
        } else {
            self.interrupt_turn();
        }
    }

    pub(in crate::app::agent) fn worker_event(&mut self, event: &Event) {
        if self.links.worker.is_none() {
            return;
        }
        if matches!(event, Event::TurnStarted) {
            self.begin_worker();
        }
        if self.flow.opening
            && self.worker_running()
            && matches!(
                event,
                Event::OpenFailed(_) | Event::Exited(_) | Event::WindowsSandboxNotConfigured
            )
        {
            self.flow.waiting.pop_front();
        }
        let (Some(w), Some(round)) = (&mut self.links.worker, &mut self.links.round) else {
            return;
        };
        match event {
            Event::Text(text) => {
                if round.next {
                    round.answer.clear();
                    round.next = false;
                }
                round.answer.push_str(text);
                w.last = round
                    .answer
                    .trim_end()
                    .lines()
                    .next_back()
                    .unwrap_or_default()
                    .into();
            }
            Event::MessageDone => round.next = true,
            Event::ToolActivity { action, .. } => w.last = super::super::activity::title(action),
            Event::Step { text, .. } => w.last.clone_from(text),
            Event::Files(changes) => {
                for c in changes {
                    if !w.files.contains(&c.path) {
                        w.files.push(c.path.clone());
                    }
                }
            }
            Event::RateLimit(limit) if limit.rejected => {
                let when = super::super::plan::limit_text(limit, saved::now());
                self.links.notice = Some(t!("agent-lead-limit", when = when));
                round.quota = Some(limit.resets.map_or_else(
                    || "quota exhausted; reset unknown".to_owned(),
                    |at| format!("quota exhausted; reset at {at} (Unix seconds)"),
                ));
            }
            Event::TurnDone { status, error } => {
                round.interrupted |= status == "interrupted";
                let outcome = error
                    .as_ref()
                    .map_or_else(|| status.clone(), |e| format!("failed: {e}"));
                self.end_worker(&outcome);
            }
            Event::InputRejected { .. }
                if self
                    .chat
                    .as_ref()
                    .is_some_and(alula_agent::chat::Chat::busy) => {}
            Event::Error(e)
                if !self.flow.opening
                    && !self
                        .chat
                        .as_ref()
                        .is_some_and(alula_agent::chat::Chat::busy) =>
            {
                self.flow.in_turn = false;
                self.end_worker(&format!("failed: {e}"));
            }
            Event::OpenFailed(e)
            | Event::Exited(Some(e))
            | Event::InputRejected { error: e, .. } => self.end_worker(&format!("failed: {e}")),
            Event::Exited(None) => self.end_worker("process exited"),
            Event::WindowsSandboxNotConfigured
            | Event::AuthenticationRequired(_)
            | Event::MessageTooLarge
            | Event::IncompatibleSession => self.end_worker("failed to open"),
            _ => {}
        }
    }

    /// 只在写入成功或用户明确移除后删除磁盘上的报告。
    pub(in crate::app::agent::chat) fn clear_report(&self, text: &str) {
        if let Some(id) = self.record_id() {
            saved::edit(self.backend, id, |r| {
                if let Some(i) = r.reports.iter().position(|(_, body)| body == text) {
                    r.reports.remove(i);
                }
            });
        }
    }
}

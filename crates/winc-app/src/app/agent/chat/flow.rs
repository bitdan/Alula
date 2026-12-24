//! 计划正文、继续补充与排队发送。

use alula_agent::chat::Input;
use winc_i18n::t;

use super::remote::{Launcher, Op, PlanReply, Refused};
use super::{EntryKind, Session};
use crate::app::agent::AgentFocus;
use crate::app::{App, Focus};

/// 入队时固定选区、路径和图片，发出时活动文档可能已经变了。
#[derive(Debug, Clone)]
pub(super) struct Submission {
    pub(super) shown: String,
    pub(super) input: Vec<Input>,
    /// 见 [`super::Entry::sent`]。
    pub(super) sent: Option<String>,
}

#[derive(Debug)]
struct Proposal {
    id: String,
    entry: usize,
    complete: bool,
    ready: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
enum Delivery {
    #[default]
    Automatic,
    Restored,
    Paused,
    SendOne,
}

#[derive(Debug, Default)]
pub(crate) struct Flow {
    pub(super) waiting: std::collections::VecDeque<Submission>,
    delivery: Delivery,
    pub(in crate::app::agent) opening: bool,
    /// 分叉来源不是本会话的编号，重启时只在尚未拿到新编号前使用。
    pub(in crate::app::agent) fork_source: Option<String>,
    /// 分叉时只要这一轮之前的历史，见 `rewind`；和 `fork_source` 一起用。
    pub(in crate::app::agent) fork_before: Option<String>,
    /// 刚发出的提问是第几段，等着它那一轮的编号。
    pub(super) asking: Option<usize>,
    pub(in crate::app::agent) resume: Option<String>,
    pub(in crate::app::agent) restore_history: bool,
    /// `resume` 是打开面板时自动挑的（本目录最近的一段），不是用户选的：续不上就另起一段。
    pub(in crate::app::agent) auto_resume: bool,
    pub(super) in_turn: bool,
    /// 这一轮开始的时刻，见 `footer`。
    pub(super) started: Option<std::time::Instant>,
    /// 这一轮用掉的 token（Agent 在结束前报来），见 `footer`。
    pub(super) tokens: Option<alula_agent::chat::TurnUsage>,
    /// 用完了、等着重置的额度，见 `resume`。
    pub(super) limit: Option<alula_agent::chat::RateLimit>,
    /// 勾了「重置后自动继续」：到点的 Unix 秒。
    pub(super) continue_at: Option<u64>,
    pub failed: bool,
    /// 最近发出的一条没能写进进程。
    pub(super) unsent: bool,
    /// 第几轮，每开始一轮加一。
    turn: u64,
    proposal: Option<Proposal>,
}

impl Flow {
    /// 丢掉排着的问题。
    pub(in crate::app::agent) fn drop_waiting(&mut self) {
        self.waiting.clear();
    }

    /// 排着的各条要发出的文字。
    #[cfg(test)]
    pub(in crate::app::agent) fn waiting_for_test(&self) -> Vec<String> {
        let text = |input: &Input| match input {
            Input::Text(text) => text.clone(),
            _ => String::new(),
        };
        (self.waiting.iter())
            .map(|next| next.input.iter().map(text).collect())
            .collect()
    }

    /// 排在最前面的一条要发出的内容。
    #[cfg(test)]
    pub(in crate::app::agent) fn waiting_input_for_test(&self) -> Vec<Input> {
        self.waiting
            .front()
            .map_or(Vec::new(), |next| next.input.clone())
    }

    pub(in crate::app::agent) fn enqueue(&mut self, shown: String, input: Vec<Input>) {
        self.waiting.push_back(Submission {
            shown,
            input,
            sent: None,
        });
    }

    /// 保留其他原因造成的暂停。
    pub(super) fn pause_restored(&mut self) {
        if self.automatic() {
            self.delivery = Delivery::Restored;
        }
    }

    pub(super) fn question(&mut self, shown: String, input: Vec<Input>) {
        self.asked(Submission {
            shown,
            input,
            sent: None,
        });
    }

    /// 只有用户主动发问才能放行恢复的报告。
    pub(super) fn asked(&mut self, submission: Submission) {
        if self.delivery == Delivery::Restored {
            self.deliver();
        }
        self.waiting.push_back(submission);
    }

    pub(super) fn automatic(&self) -> bool {
        self.delivery == Delivery::Automatic
    }

    pub(super) fn take_next(&mut self) -> Option<Submission> {
        if self.opening
            || matches!(self.delivery, Delivery::Paused | Delivery::Restored)
            || self.failed
            || self.in_turn
        {
            return None;
        }
        let next = self.waiting.pop_front()?;
        if self.delivery == Delivery::SendOne {
            self.pause();
        }
        Some(next)
    }

    pub(crate) fn next_label(&self) -> Option<String> {
        let next = self.waiting.front()?;
        let text: String = next
            .shown
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(65)
            .collect();
        Some(t!(
            "agent-chat-queued",
            count = self.waiting.len(),
            text = text
        ))
    }

    pub(crate) fn can_resume(&self) -> bool {
        self.held() && !self.opening && !self.failed
    }

    /// 有消息排着，但停住了，要用户放行。
    pub(super) fn held(&self) -> bool {
        matches!(self.delivery, Delivery::Paused | Delivery::Restored) && !self.waiting.is_empty()
    }

    /// 排在最前面的已经放行，还没发出去。
    pub(super) fn released(&self) -> bool {
        self.delivery == Delivery::SendOne && !self.waiting.is_empty()
    }

    pub(super) fn send_one(&mut self) {
        self.delivery = Delivery::SendOne;
    }

    pub(super) fn remove_next(&mut self) {
        self.waiting.pop_front();
        if self.waiting.is_empty() || self.delivery == Delivery::SendOne {
            self.pause();
        }
    }

    /// 排着的问题照常按顺序发出。
    pub(in crate::app::agent) fn deliver(&mut self) {
        self.delivery = Delivery::Automatic;
    }

    pub(in crate::app::agent) fn pause(&mut self) {
        self.delivery = if self.waiting.is_empty() {
            Delivery::Automatic
        } else {
            Delivery::Paused
        };
    }

    pub(super) fn stop(&mut self) {
        self.in_turn = false;
        self.started = None;
        self.opening = false;
        self.pause();
        if self.proposal.as_ref().is_some_and(|p| !p.ready) {
            self.proposal = None;
        }
    }

    /// 第 `at` 段和以后的去掉了。
    pub(super) fn forget_after(&mut self, at: usize) {
        self.asking = None;
        self.proposal.take_if(|p| p.entry >= at);
    }

    /// 现在、或者刚结束的是第几轮。
    pub(in crate::app::agent) fn turn(&self) -> u64 {
        self.turn
    }

    pub(super) fn begin_turn(&mut self) {
        if !self.in_turn {
            self.turn += 1;
        }
        self.in_turn = true;
        self.started.get_or_insert_with(std::time::Instant::now);
        self.proposal = None;
    }
}

impl Session {
    pub(super) fn reset_conversation(&mut self) {
        self.cancel_carry(t!("agent-chat-carry-stale-session"));
        self.links = Default::default();
        self.flow = Flow::default();
        self.commands_watch.reset();
        self.reset_faults();
        self.reset_session_options();
        self.changes.clear();
        self.plan.clear();
        self.agents.clear();
        self.session = None;
        self.context = None;
        self.own_mode = None;
        self.raised_by = None;
        self.configured = None;
        self.after_history = None;
    }

    pub(super) fn propose(&mut self, id: &str, text: &str, done: bool) {
        if let Some(p) = &mut self.flow.proposal
            && p.id == id
            && let Some(entry) = self.entries.get_mut(p.entry)
        {
            if done {
                text.clone_into(&mut entry.text);
            } else if !p.complete {
                entry.text.push_str(text);
            }
            p.complete |= done;
            self.next_revision += 1;
            entry.revision = self.next_revision;
            return;
        }
        self.push(EntryKind::Proposal, text);
        self.flow.proposal = Some(Proposal {
            id: id.to_owned(),
            entry: self.entries.len() - 1,
            complete: done,
            ready: false,
        });
    }

    pub(super) fn restore_proposal(&mut self, text: String, actionable: bool) {
        self.push(EntryKind::Proposal, text);
        self.flow.proposal = actionable.then(|| Proposal {
            id: String::new(),
            entry: self.entries.len() - 1,
            complete: true,
            ready: true,
        });
    }

    pub(super) fn finish_turn(&mut self, status: &str) {
        self.flow.in_turn = false;
        self.commands_watch.end();
        self.flow.asking = None;
        self.record_took();
        if status != "completed" {
            self.flow.pause();
            self.flow.proposal = None;
        } else if let Some(p) = &mut self.flow.proposal {
            p.ready = p.complete;
        }
    }

    pub(crate) fn can_use_proposal(&self) -> bool {
        self.backend
            .supports(alula_agent::chat::Capability::Proposal)
            && !self.busy()
            && !self.flow.opening
            && !self.flow.failed
            && self.flow.waiting.is_empty()
            && self.questions.is_empty()
            && self.approvals.is_empty()
            && self.flow.proposal.as_ref().is_some_and(|p| {
                p.ready
                    && self
                        .entries
                        .get(p.entry)
                        .is_some_and(|e| !e.text.trim().is_empty())
            })
    }

    /// Codex 的计划那一段现在的 `revision`。
    pub(super) fn proposal_revision(&self) -> Option<u64> {
        let proposal = self.flow.proposal.as_ref()?;
        self.entries.get(proposal.entry).map(|e| e.revision)
    }

    /// 上次没打开成，再打开一次，续的还是那段会话。
    pub(super) fn retry_open(&mut self, launcher: &Launcher) -> Result<(), Refused> {
        let resume = self.flow.resume.clone();
        // 不把原会话的指令自动交给另一个会话，保留队列供用户确认。
        self.flow.pause();
        let retry_login = self.login_required;
        launcher.start(self, resume.as_deref())?;
        if retry_login {
            self.flow.deliver();
        }
        Ok(())
    }

    /// 发出排队的下一条，返回是否发了。正在回答、有审批或问题没答时不发。
    pub(in crate::app::agent) fn send_waiting(&mut self) -> bool {
        if self.links.blocked
            || self.busy()
            || self.chat.is_none()
            || !self.questions.is_empty()
            || !self.approvals.is_empty()
        {
            return false;
        }
        self.send_next(|s, input, note| {
            s.chat
                .as_ref()
                .is_some_and(|chat| chat.ask_with_note(input, note))
        })
    }

    pub(super) fn send_next(
        &mut self,
        send: impl FnOnce(&Self, Vec<Input>, Option<alula_agent::chat::LeadNote>) -> bool,
    ) -> bool {
        let Some(submission) = self.flow.take_next() else {
            return false;
        };
        if self.summing.is_some() {
            self.cancel_carry(t!("agent-chat-carry-stale-asked"));
        }
        self.links.stopped = false;
        self.fault_asked(&submission);
        self.begin_worker();
        self.flow.begin_turn();
        self.watch_turn();
        self.flow.asking = None;
        let report = super::lead::report::body(&submission.input).map(str::to_owned);
        if let Some(text) = &report {
            self.push_report_or_user(text.clone());
        } else {
            self.push_asked(submission.shown, submission.sent);
            self.flow.asking = Some(self.entries.len() - 1);
        }
        let note = self.lead_note(&submission.input);
        let sent = send(self, submission.input, note);
        self.links.note_failed = !sent && note.is_some();
        self.flow.unsent = !sent;
        if !sent {
            // 消息已经出队。普通会话照旧等 Exited，执行者另设兜底期限。
            self.wait_worker_exit();
        } else {
            if let Some(note) = note {
                self.note_sent(note);
            }
            if let Some(body) = report {
                self.clear_report(&body);
            }
        }
        true
    }

    /// 在对话末尾加一条提问，`sent` 见 [`super::Entry::sent`]。
    pub(super) fn push_asked(&mut self, shown: String, sent: Option<String>) {
        self.push(EntryKind::User, shown);
        if let Some(entry) = self.entries.last_mut() {
            entry.sent = sent;
        }
    }

    pub(super) fn rejected(&mut self, input: Vec<Input>, error: &str) {
        self.flow.in_turn = self
            .chat
            .as_ref()
            .is_some_and(alula_agent::chat::Chat::busy);
        let shown = input
            .iter()
            .find_map(|i| match i {
                Input::Text(text) => Some(text.lines().next().unwrap_or_default().to_owned()),
                Input::Image(_) | Input::Skill { .. } => None,
            })
            .unwrap_or_default();
        // 这条提问已经在对话里带着编号了。
        self.flow.waiting.push_front(Submission {
            shown,
            input,
            sent: None,
        });
        self.flow.pause();
        self.push(
            EntryKind::Error,
            t!("agent-chat-send-failed", error = error),
        );
    }
}

impl App {
    /// 在取完一批事件后发送排队的下一条，见 [`Session::send_waiting`]。
    pub(in crate::app::agent) fn flush_agent_queue(&mut self) {
        if self.agent.chat.send_waiting() {
            self.agent.view.follow = true;
        }
    }

    pub(super) fn retry_agent_open(&mut self, new: bool) {
        if !self.agent.chat.flow.failed {
            return;
        }
        if new {
            let waiting = std::mem::take(&mut self.agent.chat.flow.waiting);
            self.new_agent_chat();
            self.agent.chat.flow.waiting = waiting;
        }
        self.reopen_agent_chat();
    }

    pub(super) fn act_on_proposal(&mut self, execute: bool) {
        let Some(revision) = self.agent.chat.proposal_card() else {
            return;
        };
        let reply = if execute {
            PlanReply::Execute
        } else {
            PlanReply::Revise(None)
        };
        let done = self.run_agent_op(Op::Proposal { revision, reply });
        self.set_focus(Focus::Agent(AgentFocus::Input));
        if !execute {
            self.flash(t!("agent-chat-revise-hint"));
        } else if done.is_ok() {
            self.agent.view.follow = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Backend, ChatHit, EntryKind, Input, Session};
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    use alula_agent::chat::{Event, Past};

    #[test]
    fn codex_panel_offers_actions_only_for_the_matching_state() {
        let mut app = blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.agent.chat.backend = Backend::Codex;
        app.show_agent_chat_tab();
        app.agent.chat.saved_loaded = false;
        app.agent
            .chat
            .push(EntryKind::User, "为历史会话增加搜索，先给我计划");
        app.agent_chat_event(Event::TurnStarted);
        app.agent_chat_event(Event::Proposal {
            id: "p".into(),
            text: "### 搜索历史会话\n\n1. 在历史菜单里加入搜索框。\n2. 按标题和首条消息筛选。\n3. 测试中文和空结果。".into(),
            done: true,
        });
        let has = |app: &super::App, action| {
            app.agent.view.hits.iter().any(|(rect, hit)| {
                *hit == action
                    && rect.w > 2.0
                    && rect.h > 2.0
                    && app.agent_chat_hit(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
                        == Some(action)
            })
        };
        app.agent.view.input.set_text("也要支持英文");
        shoot_if_asked(&mut app, "codex-queue");
        assert!(has(&app, ChatHit::Steer) && has(&app, ChatHit::Queue));
        assert!(!has(&app, ChatHit::ExecutePlan));
        app.agent_chat_event(Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        shoot_if_asked(&mut app, "codex-plan");
        assert!(has(&app, ChatHit::RevisePlan) && has(&app, ChatHit::ExecutePlan));
        app.press_agent_chat(ChatHit::RevisePlan);
        assert_eq!(app.agent.chat.mode().as_deref(), Some("plan"));
        assert_eq!(app.agent.view.input.text(), "也要支持英文");
        app.agent_chat_event(Event::OpenFailed("thread not found".into()));
        shoot_if_asked(&mut app, "codex-retry");
        assert!(has(&app, ChatHit::RetryOpen) && has(&app, ChatHit::FreshSession));
        assert!(!has(&app, ChatHit::ExecutePlan));
    }

    #[test]
    fn claude_can_queue_or_steer_while_answering() {
        let mut app = blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.agent.chat.backend = Backend::Claude;
        app.show_agent_chat_tab();
        app.agent.chat.saved_loaded = false;
        app.agent.chat.flow.begin_turn();
        app.agent.view.input.set_text("再加一个测试");
        shoot_if_asked(&mut app, "claude-queue");
        let hits: Vec<ChatHit> = app.agent.view.hits.iter().map(|(_, hit)| *hit).collect();
        assert!(hits.contains(&ChatHit::Queue), "{hits:?}");
        assert!(hits.contains(&ChatHit::Steer));

        app.agent
            .chat
            .flow
            .enqueue("再加一个测试".into(), vec![Input::Text("x".into())]);
        app.flush_agent_queue();
        assert!(
            app.agent.chat.flow.next_label().is_some(),
            "waits for the turn"
        );
    }

    #[test]
    fn failed_resume_keeps_its_target_and_draft_when_browsing_menus() {
        let mut app = blank_app(false);
        app.agent.chat.backend = Backend::Codex;
        app.agent.chat.flow.resume = Some("gone".into());
        app.agent
            .view
            .input
            .set_text("do not send to a different thread");
        app.agent_chat_event(Event::OpenFailed("not found".into()));
        let anchor = cpui_render::Rect::new(0.0, 0.0, 1.0, 1.0);
        app.toggle_agent_menu(super::super::MenuKind::Agent, anchor);
        assert!(app.agent.view.menu.is_some());
        assert_eq!(app.agent.chat.flow.resume.as_deref(), Some("gone"));
        assert!(app.agent.chat.flow.failed);
        assert_eq!(
            app.agent.view.input.text(),
            "do not send to a different thread"
        );
    }

    #[test]
    fn after_a_pause_send_next_does_not_approve_the_entire_queue() {
        let mut chat = Session::default();
        for text in ["one", "two"] {
            chat.flow
                .enqueue(text.into(), vec![Input::Text(text.into())]);
        }
        chat.flow.pause();
        chat.flow.send_one();
        assert_eq!(chat.flow.take_next().unwrap().shown, "one");
        chat.finish_turn("completed");
        assert!(chat.flow.take_next().is_none());
    }

    #[test]
    fn final_proposal_replaces_the_draft_and_requires_a_successful_turn() {
        let mut chat = Session {
            backend: Backend::Codex,
            ..Default::default()
        };
        chat.propose("p", "first ", false);
        chat.propose("p", "draft", false);
        assert_eq!(chat.entries[0].text, "first draft");
        chat.propose("p", "final", true);
        assert_eq!(chat.entries.len(), 1);
        assert_eq!(chat.entries[0].kind, EntryKind::Proposal);
        assert_eq!(chat.entries[0].text, "final");
        assert!(!chat.can_use_proposal());
        chat.finish_turn("completed");
        assert!(chat.can_use_proposal());
        chat.propose("next", "partial", true);
        chat.finish_turn("interrupted");
        assert!(!chat.can_use_proposal());
    }

    #[test]
    fn historical_plan_is_readable_but_only_the_last_can_be_executed() {
        let mut chat = Session {
            backend: Backend::Codex,
            ..Default::default()
        };
        chat.restore(vec![Past::Proposal {
            text: "old".into(),
            actionable: false,
        }]);
        assert_eq!(chat.entries[0].text, "old");
        assert!(!chat.can_use_proposal());
        chat.restore(vec![Past::Proposal {
            text: "new".into(),
            actionable: true,
        }]);
        assert!(chat.can_use_proposal());
        chat.reset_conversation();
        assert!(!chat.can_use_proposal());
    }

    #[test]
    fn failed_or_cancelled_turn_keeps_the_queue_paused_until_explicit_send() {
        let mut chat = Session::default();
        for text in ["first", "second"] {
            chat.flow
                .enqueue(text.into(), vec![Input::Text(text.into())]);
        }
        chat.finish_turn("failed");
        assert!(chat.flow.take_next().is_none());
        assert_eq!(chat.flow.waiting.len(), 2);
        chat.flow.send_one();
        assert_eq!(chat.flow.take_next().unwrap().shown, "first");
        chat.finish_turn("interrupted");
        assert!(chat.flow.take_next().is_none());
        chat.flow.send_one();
        assert_eq!(chat.flow.take_next().unwrap().shown, "second");
    }
}

//! 计划正文、继续补充与排队发送。

use alula_agent::chat::{Input, PastPicture};
use winc_i18n::t;

use super::remote::{Launcher, Refused};
use super::{EntryKind, Session};

/// 入队时固定选区、路径和图片，发出时活动文档可能已经变了。
#[derive(Debug, Clone)]
pub struct Submission {
    /// 对话里显示的字。
    pub shown: String,
    /// 发给 Agent 的内容。
    pub input: Vec<Input>,
    /// 见 [`super::Entry::sent`]。
    pub sent: Option<String>,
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

/// 消息的排队、发送和会话的打开。
#[derive(Debug, Default)]
pub struct Flow {
    /// 排着的消息，先发的在前。
    pub waiting: std::collections::VecDeque<Submission>,
    delivery: Delivery,
    /// 正在打开会话，还不能发消息。
    pub opening: bool,
    /// 分叉来源不是本会话的编号，重启时只在尚未拿到新编号前使用。
    pub(crate) fork_source: Option<String>,
    /// 分叉时只带走一部分历史，见 `rewind`；和 `fork_source` 一起用。
    pub fork_cut: Option<alula_agent::chat::Cut>,
    /// 刚发出的提问是第几段，等着它那一轮的编号。
    pub(super) asking: Option<usize>,
    /// 要续上的会话编号。
    pub resume: Option<String>,
    /// 续上以后要把以前的对话读回来。
    pub restore_history: bool,
    /// `resume` 是打开面板时自动挑的（本目录最近的一段），不是用户选的：续不上就另起一段。
    pub auto_resume: bool,
    /// 正在回答一轮。
    pub in_turn: bool,
    /// 这一轮开始的时刻，见 `footer`。
    pub(super) started: Option<std::time::Instant>,
    /// 这一轮用掉的 token（Agent 在结束前报来），见 `footer`。
    pub(super) tokens: Option<alula_agent::chat::TurnUsage>,
    /// 这一轮最后一条回答的编号（Agent 在结束前报来），见 `footer`。
    pub(super) answer: Option<String>,
    /// 用完了、等着重置的额度，见 `resume`。
    pub(super) limit: Option<alula_agent::chat::RateLimit>,
    /// 勾了「重置后自动继续」：到点的 Unix 秒。
    pub continue_at: Option<u64>,
    /// 上次没打开成。
    pub failed: bool,
    /// 最近发出的一条没能写进进程。
    pub(super) unsent: bool,
    /// 第几轮，每开始一轮加一。
    turn: u64,
    proposal: Option<Proposal>,
}

impl Flow {
    /// 丢掉排着的问题。
    pub fn drop_waiting(&mut self) {
        self.waiting.clear();
    }

    /// 排着的各条要发出的文字。
    #[cfg(any(test, feature = "test-support"))]
    pub fn waiting_for_test(&self) -> Vec<String> {
        let text = |input: &Input| match input {
            Input::Text(text) => text.clone(),
            _ => String::new(),
        };
        (self.waiting.iter())
            .map(|next| next.input.iter().map(text).collect())
            .collect()
    }

    /// 排在最前面的一条要发出的内容。
    #[cfg(any(test, feature = "test-support"))]
    pub fn waiting_input_for_test(&self) -> Vec<Input> {
        self.waiting
            .front()
            .map_or(Vec::new(), |next| next.input.clone())
    }

    /// 排上一条，不改变是否暂停。
    pub fn enqueue(&mut self, shown: String, input: Vec<Input>) {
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

    /// 排上用户主动问的一条。
    pub fn question(&mut self, shown: String, input: Vec<Input>) {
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

    /// 排着的消息会自己按顺序发出。
    pub fn automatic(&self) -> bool {
        self.delivery == Delivery::Automatic
    }

    /// 取出现在可以发的下一条；停住了、还没打开或正在回答时为 `None`。
    pub fn take_next(&mut self) -> Option<Submission> {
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

    /// 排着几条、下一条是什么，一句话；没有时为 `None`。
    pub fn next_label(&self) -> Option<String> {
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

    /// 排着的消息停住了，现在可以放行。
    pub fn can_resume(&self) -> bool {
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

    /// 只放行下一条，发出后又停住。
    pub fn send_one(&mut self) {
        self.delivery = Delivery::SendOne;
    }

    /// 去掉下一条，其余的先不发。
    pub fn remove_next(&mut self) {
        self.waiting.pop_front();
        if self.waiting.is_empty() || self.delivery == Delivery::SendOne {
            self.pause();
        }
    }

    /// 排着的问题照常按顺序发出。
    pub fn deliver(&mut self) {
        self.delivery = Delivery::Automatic;
    }

    /// 排着的消息先不发，等用户放行。
    pub fn pause(&mut self) {
        self.delivery = if self.waiting.is_empty() {
            Delivery::Automatic
        } else {
            Delivery::Paused
        };
    }

    /// 进程停了：这一轮结束，排着的消息先不发。
    pub fn stop(&mut self) {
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
    pub fn turn(&self) -> u64 {
        self.turn
    }

    /// 开始一轮；已经在一轮里时不另算。
    pub fn begin_turn(&mut self) {
        if !self.in_turn {
            self.turn += 1;
        }
        self.in_turn = true;
        self.started.get_or_insert_with(std::time::Instant::now);
        self.proposal = None;
    }
}

impl Session {
    /// 清掉只属于这段对话的状态，换成新的一段时用。
    pub fn reset_conversation(&mut self) {
        self.cancel_carry(t!("agent-chat-carry-stale-session"));
        self.links = Default::default();
        self.flow = Flow::default();
        self.touched = None;
        self.commands_watch.reset();
        self.reset_faults();
        self.reset_session_options();
        self.changes.clear();
        self.plan.clear();
        self.background = Default::default();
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

    /// Codex 的计划写好了，现在可以执行或修改。
    pub fn can_use_proposal(&self) -> bool {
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
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    pub fn retry_open(&mut self, launcher: &Launcher) -> Result<(), Refused> {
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
    pub fn send_waiting(&mut self) -> bool {
        if self.links.blocked
            || self.busy()
            || self.chat.is_none()
            || !self.questions.is_empty()
            || !self.approvals.is_empty()
        {
            return false;
        }
        if matches!(self.flow.delivery, Delivery::Automatic | Delivery::SendOne)
            && !self.flow.waiting.is_empty()
            && !self.workspace_valid()
        {
            self.flow.pause();
            self.push(EntryKind::Error, t!("workspace-mismatch"));
            return false;
        }
        self.send_next(|s, input, note| {
            s.chat
                .as_ref()
                .is_some_and(|chat| chat.ask_with_note(input, note))
        })
    }

    /// 用 `send` 发出下一条，返回是否发了；没能写进进程的放回队伍并停住。
    pub fn send_next(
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
            let images = super::pictures::sent(&submission.input);
            self.push_asked(submission.shown, submission.sent, images);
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
            self.touched = Some(super::saved::now());
            if let Some(note) = note {
                self.note_sent(note);
            }
            if let Some(body) = report {
                self.clear_report(&body);
            }
        }
        true
    }

    /// 在对话末尾加一条带着 `images` 的提问，`sent` 见 [`super::Entry::sent`]。
    pub(super) fn push_asked(
        &mut self,
        shown: String,
        sent: Option<String>,
        images: Vec<PastPicture>,
    ) {
        self.push(EntryKind::User, shown);
        if let Some(entry) = self.entries.last_mut() {
            entry.sent = sent;
        }
        self.show_pictures(images);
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

impl Session {
    /// 排上设备发来的第一条消息：工作树建好后发出去。
    pub(crate) fn queue_first(&mut self, message: super::remote::Message) {
        let text = &message.text;
        let mut input = message.input;
        input.extend(self.skill_input(text));
        self.saved_title = text.trim().lines().next().map(str::to_owned);
        self.flow.asked(Submission {
            shown: message.shown,
            input,
            sent: message.sent,
        });
    }

    /// 工作树没建成：设备发来的消息放进对话。设备那边已经当成发出去了，不放的话就找不回来。返回
    /// 有没有这样的消息。
    pub(crate) fn keep_unsent(&mut self) -> bool {
        let waiting: Vec<Submission> = (self.flow.waiting.iter())
            .filter(|message| message.sent.is_some())
            .cloned()
            .collect();
        let any = !waiting.is_empty();
        for message in waiting {
            let images = super::pictures::sent(&message.input);
            self.push_asked(message.shown, message.sent, images);
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::super::{EntryKind, Session};
    use alula_agent::chat::{Backend, Input, Past};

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

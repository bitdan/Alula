//! 会话在手机上的样子，和手机上的操作对应成什么（约定见 `alula-remote` 的 `protocol/README.md`）。
//!
//! 这里只在会话和约定之间翻译，不碰服务；服务见 [`crate::phone`]。

pub(crate) mod progress;
pub(crate) mod start;

use std::borrow::Cow;
use std::time::Instant;

use alula_agent::chat::{
    ApprovalKind, Backend, Capability, Decision, Permission, Remember, Settings,
};
use alula_remote as remote;
use alula_remote::{Code, Failure};
use winc_i18n::t;

use super::options::{OptionKind, mode_text};
use super::question::Reply;
use super::remote::{Done, Op, PlanReply, Refused, Written};
use super::unasked::{is_full_auto, safe_mode};
use super::{Asking, Entry, EntryKind, Picture, PictureState, Session, Tool, acp};
use crate::media::Lost;
use crate::tasks::{SetupState, TaskState};

/// 「按 Agent 自己的配置」（只有 Codex 有）在约定里的编号。
const CONFIGURED: &str = "config";

impl Session {
    /// 切到约定里编号为 `mode` 的模式以后是全自动，或者拿不准。
    pub(crate) fn phone_mode_unasked(&self, mode: &str) -> bool {
        match mode {
            CONFIGURED => self.config_unasked(),
            mode => is_full_auto(self.backend, mode),
        }
    }

    /// 能切换到的权限模式。执行者的是固定的。
    fn phone_modes(&self) -> Vec<remote::Mode> {
        if self.side || self.links.worker.is_some() {
            return Vec::new();
        }
        let mode = |id: &str, name: String| remote::Mode {
            id: id.to_owned(),
            name,
            full_auto: self.phone_mode_unasked(id),
        };
        if self.dynamic_options() {
            return (self.options.modes.iter())
                .map(|choice| mode(&choice.value, acp::option_text(OptionKind::Mode, choice).0))
                .collect();
        }
        let configured = (self.backend.supports(Capability::ConfiguredMode))
            .then(|| mode(CONFIGURED, t!("agent-mode-config").to_owned()));
        let modes = (self.modes().into_iter()).map(|id| mode(id, mode_text(id).0));
        configured.into_iter().chain(modes).collect()
    }

    /// 现在的权限模式在约定里的编号；不知道时为空。
    fn phone_mode(&self) -> String {
        match self.mode() {
            Some(mode) => mode,
            None if self.backend.supports(Capability::ConfiguredMode) => CONFIGURED.to_owned(),
            None => String::new(),
        }
    }

    /// 它的记录：Agent 和会话编号。
    pub fn record_key(&self) -> Option<(Backend, String)> {
        Some((self.backend, self.record_id()?.to_owned()))
    }

    /// 撤销了把它切到全自动的设备：要切回的模式。
    pub(crate) fn mode_after_revoke(&self) -> Op {
        let usual = self.settings.get(&self.backend);
        let usual = usual.and_then(|settings: &Settings| settings.mode.clone());
        Op::Mode(safe_mode(self.backend, usual, !self.config_unasked()))
    }

    /// 会话现在的样子，不含对话内容。`millis` 把时刻换成 Unix 毫秒。
    pub(crate) fn phone_view(&self, millis: &dyn Fn(Instant) -> u64) -> remote::Session {
        let place = (self.task.as_ref()).map_or(&self.dir, |task| &task.repo);
        let waiting = self.flow.waiting.iter();
        let (model, effort) = self.phone_model();
        remote::Session {
            id: phone_id(self.id),
            record: (self.record_id()).map(|id| record_out(self.backend, id)),
            title: (self.title()).unwrap_or_else(|| t!("agent-chat-title-new").to_owned()),
            agent: self.backend.key().to_owned(),
            folder: winc_editor::display_name(place).into_owned(),
            // 先按目录，查到仓库以后再换（见 `crate::phone::homes`）。
            project: Some(start::project(place)),
            branch: self.task.as_ref().map(|task| task.branch.clone()),
            state: match self.task_state() {
                TaskState::Asking => remote::State::Asking,
                TaskState::Failed => remote::State::Failed,
                TaskState::Preparing => remote::State::Preparing,
                TaskState::Running => remote::State::Running,
                TaskState::Done => remote::State::Done,
                TaskState::Idle => remote::State::Idle,
            },
            brief: self.brief(),
            since: (self.worker_started().or_else(|| self.turn_started())).map(millis),
            touched: self.touched.map_or(0, alula_remote::utc::from_seconds),
            result_at: self.result_at.filter(|_| self.unseen.is_some()).map(millis),
            quiet_done: false,
            mode: self.phone_mode(),
            full_auto: self.runs_unasked(),
            modes: self.phone_modes(),
            model,
            effort,
            carry: self.phone_carry(),
            steer: self.can_steer(),
            fork: self.phone_fork(),
            // 要看记录和别的会话，由 `crate::phone` 填。
            can: Vec::new(),
            pinned: false,
            unread: false,
            background: self.background_running(),
            pulls: None,
            queue: waiting
                .map(|next| remote::Queued {
                    text: next.shown.clone(),
                    sent: next.sent.clone(),
                    images: super::pictures::sent(&next.input).len(),
                })
                .collect(),
            held: self.queue_held(),
            cards: self.phone_cards(),
        }
    }

    pub(crate) fn can_steer(&self) -> bool {
        self.backend.supports(Capability::Steer)
    }

    /// 对话变了就会变的数：条目的 `revision` 都不会超过它。
    pub(crate) fn talk_stamp(&self) -> (usize, u64) {
        (self.entries.len(), self.next_revision)
    }

    // ---- 卡片 ----

    /// 最前面的审批在约定里的编号。每换一张卡片 `cards` 都变，所以不会重复。
    fn approval_name(&self) -> String {
        format!("{}-{}-a", phone_id(self.id), self.cards)
    }

    /// 最前面的一组问题。电脑上答了其中一个，剩下的就是另一张卡片。
    fn question_name(&self, asking: &Asking) -> String {
        format!("{}-{}-q{}", phone_id(self.id), self.cards, asking.step)
    }

    fn proposal_name(&self, revision: u64) -> String {
        format!("{}-p{revision}", phone_id(self.id))
    }

    /// 等着答复的卡片。审批和问题各只给最前面的一张：和电脑上一样，答完才轮到下一张。
    fn phone_cards(&self) -> Vec<remote::Card> {
        let mut cards = Vec::new();
        if let Some(approval) = self.approvals.front() {
            cards.push(remote::Card {
                id: self.approval_name(),
                what: self.approval_kind(&approval.what),
                decisions: approval
                    .decisions
                    .iter()
                    .map(|&d| decision_out(d))
                    .collect(),
                remember: match approval.remember {
                    Remember::No => None,
                    Remember::Session => Some(remote::Remember::Session),
                    Remember::Always => Some(remote::Remember::Always),
                },
            });
        }
        if let Some(asking) = self.questions.front() {
            let left = asking.question.items.get(asking.step..).unwrap_or(&[]);
            let questions = (left.iter())
                .map(|item| remote::Question {
                    header: item.header.clone(),
                    question: item.question.clone(),
                    options: (item.options.iter())
                        .map(|option| remote::QuestionOption {
                            label: option.label.clone(),
                            description: option.description.clone(),
                        })
                        .collect(),
                    multi: item.multi,
                    other: item.other,
                })
                .collect();
            cards.push(remote::Card {
                id: self.question_name(asking),
                what: remote::CardKind::Question { questions },
                decisions: Vec::new(),
                remember: None,
            });
        }
        if let Some(revision) = self.proposal_card() {
            cards.push(remote::Card {
                id: self.proposal_name(revision),
                what: self.plan_text(),
                decisions: vec![remote::Decision::Allow, remote::Decision::Deny],
                remember: None,
            });
        }
        cards
    }

    /// 对话里最近的一份计划；找不到正文时要到电脑上看。
    fn plan_text(&self) -> remote::CardKind {
        let plan = (self.entries.iter().rev()).find(|e| e.kind == EntryKind::Proposal);
        match plan {
            Some(plan) if !plan.text.trim().is_empty() => remote::CardKind::Plan {
                text: plan.text.clone(),
            },
            _ => on_computer(),
        }
    }

    fn approval_kind(&self, what: &ApprovalKind) -> remote::CardKind {
        let text = |text: &Option<String>| text.clone().unwrap_or_default();
        match what {
            // 没说要运行什么，或者说明在电脑这边就不完整，不能让人在手机上批准。
            ApprovalKind::Command { command, .. } if command.trim().is_empty() => on_computer(),
            ApprovalKind::Tool { detail, .. } if detail.ends_with('…') => on_computer(),
            ApprovalKind::Command { command, reason } => remote::CardKind::Command {
                command: command.clone(),
                folder: self.dir.display().to_string(),
                reason: text(reason),
            },
            ApprovalKind::Files { reason, changes } => remote::CardKind::Files {
                reason: text(reason),
                files: (changes.iter())
                    .map(|change| remote::CardFile {
                        path: change.path.clone(),
                        change: match change.kind.as_str() {
                            "add" => remote::Change::Add,
                            "delete" => remote::Change::Delete,
                            _ => remote::Change::Update,
                        },
                        diff: change.diff.clone(),
                    })
                    .collect(),
            },
            ApprovalKind::Permissions {
                permissions,
                reason,
            } => remote::CardKind::Permissions {
                reason: text(reason),
                permissions: (permissions.iter())
                    .map(|permission| match permission {
                        Permission::Network => remote::Permission::Network,
                        Permission::Read(path) => remote::Permission::Read(path.clone()),
                        Permission::Write(path) => remote::Permission::Write(path.clone()),
                    })
                    .collect(),
            },
            ApprovalKind::Tool { name, detail } => remote::CardKind::Tool {
                name: name.clone(),
                detail: detail.clone(),
            },
            ApprovalKind::Delegation {
                title,
                text,
                folder,
                worktree,
                mode,
            } => remote::CardKind::Delegation {
                title: title.clone(),
                text: text.clone(),
                folder: folder.clone(),
                worktree: *worktree,
                mode: mode.clone(),
            },
            ApprovalKind::Setup {
                command,
                folder,
                repo,
                env,
            } => remote::CardKind::Setup {
                command: command.clone(),
                folder: folder.clone(),
                repo: repo.clone(),
                env: (env.iter())
                    .map(|(key, value)| format!("{key}={value}"))
                    .collect(),
            },
            ApprovalKind::Plan => self.plan_text(),
        }
    }

    /// 对卡片 `card` 的答复是哪个操作。
    ///
    /// # Errors
    ///
    /// 卡片已经不在了，或者答复和它对不上时返回原因。
    pub(crate) fn phone_answer(&self, card: &str, answer: remote::Answer) -> Result<Op, Refused> {
        use remote::Answer;
        if let Some(request) = (self.approval_card()).filter(|_| self.approval_name() == card) {
            return match answer {
                Answer::Decide {
                    decision: remote::Decision::Deny,
                    feedback: Some(text),
                } if self.plan_waiting() => Ok(Op::Revise {
                    card: request,
                    text,
                }),
                Answer::Decide { decision, .. } => Ok(Op::Approve {
                    card: request,
                    decision: decision_in(decision),
                }),
                _ => Err(Refused::Invalid),
            };
        }
        let asking = self.questions.front();
        if asking.is_some_and(|asking| self.question_name(asking) == card)
            && let Some(card) = self.question_card()
        {
            return match answer {
                Answer::Skip => Ok(Op::Answer {
                    card,
                    reply: Reply::Skip,
                }),
                Answer::Choices(choices) => Ok(Op::AnswerAll {
                    card,
                    answers: (choices.into_iter())
                        .map(|choice| Written {
                            options: choice.options,
                            text: choice.text,
                        })
                        .collect(),
                }),
                Answer::Decide { .. } => Err(Refused::Invalid),
            };
        }
        let revision = (self.proposal_card()).filter(|&r| self.proposal_name(r) == card);
        let revision = revision.ok_or(Refused::Handled)?;
        let reply = match answer {
            Answer::Decide {
                decision: remote::Decision::Allow,
                ..
            } => PlanReply::Execute,
            Answer::Decide {
                decision: remote::Decision::Deny,
                feedback,
            } => PlanReply::Revise(feedback),
            _ => return Err(Refused::Invalid),
        };
        Ok(Op::Proposal { revision, reply })
    }

    /// 做不了的事要先在电脑上处理：准备命令失败了等着选，或者要登录。
    pub(crate) fn needs_computer(&self) -> bool {
        self.login_required || self.setup_state() == Some(SetupState::Stuck)
    }

    /// 用户在手机上看过了，手动标的未读也清掉。
    pub(crate) fn seen_on_phone(&mut self) {
        self.unseen = None;
        if let Some(id) = self.record_id() {
            super::saved::edit(self.backend, id, |r| {
                if r.unread {
                    r.set_unread(false);
                }
            });
        }
    }
}

/// 会话在约定里的编号。
pub(crate) fn phone_id(id: u64) -> String {
    format!("s{id}")
}

/// [`phone_id`] 的反面。
pub(crate) fn session_id(id: &str) -> Option<u64> {
    id.strip_prefix('s')?.parse().ok()
}

/// 会话记录在约定里的编号。
pub(crate) fn record_out(backend: Backend, id: &str) -> String {
    format!("{}:{id}", backend.key())
}

/// [`record_out`] 的反面。
pub(crate) fn record_in(name: &str) -> Option<(Backend, String)> {
    let (agent, id) = name.split_once(':')?;
    let backend = Backend::ALL.into_iter().find(|b| b.key() == agent)?;
    Some((backend, id.to_owned()))
}

/// 约定里的模式编号是哪个权限模式。
pub(crate) fn mode_in(id: &str) -> Option<String> {
    (id != CONFIGURED).then(|| id.to_owned())
}

fn on_computer() -> remote::CardKind {
    remote::CardKind::Computer {
        text: t!("agent-phone-on-computer").to_owned(),
    }
}

fn decision_out(decision: Decision) -> remote::Decision {
    match decision {
        Decision::Allow => remote::Decision::Allow,
        Decision::AllowAndRemember => remote::Decision::AllowAndRemember,
        Decision::Deny => remote::Decision::Deny,
        Decision::Cancel => remote::Decision::Cancel,
    }
}

fn decision_in(decision: remote::Decision) -> Decision {
    match decision {
        remote::Decision::Allow => Decision::Allow,
        remote::Decision::AllowAndRemember => Decision::AllowAndRemember,
        remote::Decision::Deny => Decision::Deny,
        remote::Decision::Cancel => Decision::Cancel,
    }
}

/// 做成了，怎么答复。只有发消息和放行要说是怎么发的，由调用方决定用不用。
pub(crate) fn sent_out(done: Done) -> remote::Sent {
    match done {
        Done::Steered => remote::Sent::Steered,
        Done::Queued => remote::Sent::Queued,
        Done::Held => remote::Sent::Held,
        Done::Sent | Done::Applied | Done::NextQuestion => remote::Sent::Sent,
    }
}

/// 没做成，回哪个错误码。`computer` 是 [`Session::needs_computer`]。说明是给开发者看的，不带原因里的
/// 路径和内容。
pub(crate) fn refused_out(refused: &Refused, computer: bool) -> Failure {
    let (code, why) = match refused {
        Refused::NoSession => (Code::NotFound, "no such session"),
        Refused::Handled => (Code::AlreadyHandled, "already handled"),
        Refused::Changed => (Code::AlreadyHandled, "the card was replaced"),
        Refused::Gone => (Code::AlreadyHandled, "the agent took the request back"),
        Refused::Invalid => (Code::BadRequest, "not a valid choice"),
        Refused::Unavailable if computer => (Code::NeedsComputer, "waiting for the computer"),
        Refused::Unavailable => (Code::NotPossible, "the session is not ready"),
        Refused::NotBusy => (Code::NotPossible, "not answering"),
        Refused::Busy => (Code::NotPossible, "still answering"),
        Refused::Asking => (Code::NotPossible, "waiting for an answer"),
        Refused::NothingHeld => (Code::NotPossible, "nothing is held"),
        Refused::NotSteerable => (Code::NotPossible, "this turn takes no more input"),
        Refused::Fixed => (Code::NotPossible, "the mode is fixed"),
        Refused::Off => (Code::NotPossible, "agents are off"),
        Refused::NotStarted(_) => (Code::Failed, "the agent did not start"),
        Refused::Lost => (Code::Failed, "the agent had just exited"),
        Refused::Unsaved => (Code::Failed, "could not save who turned it on"),
    };
    Failure::new(code, why)
}

/// 一段对话，借给远程服务看。
pub(crate) struct Talk<'a>(pub(crate) &'a Session);

impl remote::Conversation for Talk<'_> {
    fn len(&self) -> usize {
        self.0.entries.len()
    }

    fn stamp(&self, at: usize) -> u64 {
        self.0.entries[at].revision
    }

    fn entry(&self, at: usize) -> remote::Entry<'_> {
        let entry = &self.0.entries[at];
        remote::Entry {
            kind: match entry.kind {
                EntryKind::User => remote::EntryKind::User,
                EntryKind::Agent => remote::EntryKind::Agent,
                EntryKind::Proposal => remote::EntryKind::Plan,
                EntryKind::Note => remote::EntryKind::Note,
                EntryKind::Tool => remote::EntryKind::Tool,
                EntryKind::Error => remote::EntryKind::Error,
            },
            // 工具块的文字就是标题。
            text: match entry.tool {
                Some(_) => Cow::Borrowed(""),
                None => match self.0.phone_advice(entry.revision) {
                    Some(advice) => Cow::Owned(format!("{}\n\n{advice}", entry.text)),
                    None => Cow::Borrowed(&entry.text),
                },
            },
            sent: entry.sent.as_deref().map(Cow::Borrowed),
            tool: (entry.tool.as_deref()).map(|tool| self.tool(at, tool)),
            took: took(entry),
            tokens: entry.tokens.as_ref().map(|t| (t.input, t.output)),
            ended: (entry.end.as_ref())
                .map(|end| alula_remote::utc::from_seconds(end.at.unwrap_or_default())),
            revert: self.0.reverts() && self.0.rewind_at(at).is_some(),
            images: entry.images.iter().map(image).collect(),
        }
    }
}

fn image(picture: &Picture) -> remote::EntryImage {
    use remote::EntryImage;
    match &picture.state {
        PictureState::Loading(size) => EntryImage::Coming(*size),
        PictureState::Ready(stored) => EntryImage::Here {
            id: stored.id.clone(),
            width: stored.width,
            height: stored.height,
            bytes: stored.bytes,
        },
        PictureState::Lost(why) => EntryImage::Missing(missing(*why)),
    }
}

/// 图片取不到的原因在约定里是哪个。
pub(crate) fn missing(why: Lost) -> remote::Missing {
    match why {
        Lost::Gone => remote::Missing::Gone,
        Lost::Broken => remote::Missing::Broken,
    }
}

fn took(entry: &Entry) -> Option<u64> {
    let took = entry.took?.as_millis();
    Some(u64::try_from(took).unwrap_or(u64::MAX))
}

impl Talk<'_> {
    fn tool<'a>(&self, at: usize, tool: &'a Tool) -> remote::Tool<'a> {
        let session = self.0;
        let running = session.thinking.is_some_and(|(index, _)| index == at)
            || session.live_commands.values().any(|live| live.index == at);
        remote::Tool {
            title: Cow::Borrowed(&tool.title),
            result: Cow::Borrowed(&tool.result),
            state: match (running, tool.ok) {
                (true, _) => remote::ToolState::Running,
                (false, true) => remote::ToolState::Ok,
                (false, false) => remote::ToolState::Failed,
            },
            detail: Cow::Borrowed(&tool.detail),
            format: match (tool.thinking, tool.diff) {
                (true, _) => remote::Format::Thinking,
                (false, true) => remote::Format::Diff,
                (false, false) => remote::Format::Output,
            },
            file: (tool.edits.as_deref())
                .and_then(|path| session.phone_place().name(path))
                .map(Cow::Owned),
        }
    }
}

#[cfg(test)]
mod tests;

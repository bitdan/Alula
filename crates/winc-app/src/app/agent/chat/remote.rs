//! 按会话执行的操作：发消息、停止、答复审批、计划和问题、换权限模式。
//!
//! 只改会话，不读也不改窗口的输入框、附件和滚动位置，所以窗口里的和停放着的会话都能用。窗口自己
//! 的按钮也走这里（[`App::run_agent_op`]），按编号的入口是 `Winc::agent_op`（见
//! `crate::winc::agents`）。每个操作都返回做成了什么（[`Done`]）或为什么没做（[`Refused`]）。
//!
//! 卡片上的请求用 [`Card`] 指明。两边同时答复时先到的算数，后到的得到 [`Refused::Handled`]，不会落到
//! 后面的另一个请求上。

use std::path::PathBuf;

use alula_agent::chat::{Backend, Capability, Decision, Input, Settings};
use winc_config::Json;
use winc_i18n::t;

use super::flow::Submission;
use super::question::Reply;
use super::{Asking, Restore, Session};
use crate::app::App;
use crate::app::agent::hub::AgentHub;
use crate::app::agent::tasks::{Wake, wake_session};
use crate::app::lifecycle::notice::NoticeKind;

/// 对一段会话做的事。
#[derive(Debug)]
pub(crate) enum Op {
    /// 发一条消息：空闲时马上发，正在回答时排队，进程没在运行时先启动。
    Send(Message),
    /// 放行停住的队伍里最前面的一条，和桌面的「发送下一条」相同；后面的仍停着，要再放行。
    SendNext,
    /// 停下正在回答的这一轮，排着的消息先不发。
    Stop,
    /// 答复审批，包括批准 Claude 的计划。
    Approve { card: Card, decision: Decision },
    /// 退回 Claude 的计划，附上修改意见。
    Revise { card: Card, text: String },
    /// 处理 Codex 写好的计划，`revision` 见 [`Session::proposal_card`]。
    Proposal { revision: u64, reply: PlanReply },
    /// 回答 Agent 的问题。
    Answer { card: Card, reply: Reply },
    /// 一次答完一组问题里剩下的；有一个答案不对就一个也不答。
    AnswerAll { card: Card, answers: Vec<Written> },
    /// 换权限模式；`None` 是按 Agent 自己的配置（只有 Codex 有）。
    Mode(Option<String>),
    /// 换模型或思考强度，没有的不变；新模型不支持原来的强度时换回它的默认。
    Model {
        model: Option<String>,
        effort: Option<String>,
    },
    /// 设备（手机远程）换到全自动的模式：先记下是哪台设备开的，记不下就不换。
    Raise {
        mode: Option<String>,
        device: String,
    },
}

impl Op {
    /// 答复的是卡片：答完以后排着的消息可能就能发了。
    fn on_card(&self) -> bool {
        matches!(
            self,
            Op::Approve { .. } | Op::Revise { .. } | Op::Answer { .. } | Op::AnswerAll { .. }
        )
    }
}

/// 要发的一条消息。
#[derive(Debug)]
pub(crate) struct Message {
    /// 用户写的原文；以 Codex 的 Skill（`/名字`）开头时据此带上它。
    pub text: String,
    /// 对话里显示的。
    pub shown: String,
    /// 交给 Agent 的。
    pub input: Vec<Input>,
    /// 追加到正在回答的这一轮；Agent 不支持时照常排队。
    pub steer: bool,
    /// 见 [`super::Entry::sent`]。
    pub sent: Option<String>,
}

/// 对一个问题的完整回答，见 [`Op::AnswerAll`]。
#[derive(Debug)]
pub(crate) struct Written {
    /// 选了哪几项。
    pub options: Vec<usize>,
    /// 自己写的，没写时为空。
    pub text: String,
}

impl Message {
    /// 只有文字的消息。
    pub(crate) fn plain(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            shown: text.to_owned(),
            input: vec![Input::Text(text.to_owned())],
            steer: false,
            sent: None,
        }
    }
}

/// 怎么处理 Codex 写好的计划。
#[derive(Debug)]
pub(crate) enum PlanReply {
    /// 照计划做。
    Execute,
    /// 接着规划；有意见时一起发出，`None` 是只换回规划模式。
    Revise(Option<String>),
}

/// 卡片上的一个请求。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Card {
    /// 会话的 `cards`：还是它，答复的才是画出来的那个。只比 `id` 不够，进程重新启动后编号会重复。
    pub cards: u64,
    /// 请求的编号。
    pub id: Json,
    /// 一组问题里的第几个，审批为 0。
    pub step: usize,
}

/// 做成了什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Done {
    /// 消息发出去了。
    Sent,
    /// 消息追加到了正在回答的这一轮。
    Steered,
    /// 消息排着队，轮到时自动发出。
    Queued,
    /// 消息排着队，但队伍停着，要用户放行（[`Op::SendNext`]）。
    Held,
    /// 做完了。
    Applied,
    /// 答了这个问题，同一组里还有下一个。
    NextQuestion,
}

/// 为什么没做。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refused {
    /// 没有这段会话。
    NoSession,
    /// 没有在回答。
    NotBusy,
    /// 正在回答，答完再来。
    Busy,
    /// 这一轮在等用户答复审批或问题，答完再来。
    Asking,
    /// 没有停住的消息。
    NothingHeld,
    /// 已经处理过。
    Handled,
    /// 请求还在，但卡片换过了，要重新看过再答。
    Changed,
    /// Agent 收回了请求，或者进程已经退出。
    Gone,
    /// 内容不对：空的消息、没有的选项或模式。
    Invalid,
    /// 这一轮已经不能追加。
    NotSteerable,
    /// 权限模式是固定的（执行者和追问）。
    Fixed,
    /// 会话现在做不了这件事，例如还在准备工作树、正在移除。
    Unavailable,
    /// Agent 关着，或者应用正在退出。
    Off,
    /// 启动不了，附上原因。
    NotStarted(String),
    /// 消息没能写进进程，它刚退出。
    Lost,
    /// 要先存下来的没存下，什么都没改。
    Unsaved,
}

/// 启动会话的进程要用的东西，从窗口取出来，会话自己不碰窗口。
#[derive(Default)]
pub(crate) struct Launcher {
    /// 按会话编号做出唤醒主线程的函数；没有时不能启动。
    pub(super) wake: Option<Box<dyn Fn(u64) -> Wake>>,
    /// 设置里指定的各 Agent 的程序。
    pub(super) programs: Vec<(Backend, Option<PathBuf>)>,
    /// 窗口打开的目录；停放着的会话留在自己的目录里，为 `None`。
    cwd: Option<PathBuf>,
    /// 放新工作树的目录设置和用户目录，见 [`Session::configure_lead`]。
    worktrees: (Option<String>, Option<PathBuf>),
    /// 续上会话记录里的那段对话。窗口自己的按钮不用：打开面板时已经续过了。
    pub(super) follow_record: bool,
    /// 选的权限模式也记成这个 Agent 平时用的。只有窗口自己的菜单和按钮这样，按编号的只改那一段
    /// 会话。
    usual: bool,
    /// 现在不许启动的原因。
    pub(super) denied: Option<Refused>,
}

impl Launcher {
    /// 现在能启动 `session` 的进程时，返回做唤醒函数的函数。
    fn ready(&self, session: &Session) -> Result<&dyn Fn(u64) -> Wake, Refused> {
        if let Some(denied) = &self.denied {
            return Err(denied.clone());
        }
        // 工作树未建成时不能在原目录启动；准备成功后自动启动（见 `tasks::new`）。
        if session.prep.is_some()
            || session.links.blocked
            || (session.links.worker.as_ref()).is_some_and(|w| w.tree_failed)
        {
            return Err(Refused::Unavailable);
        }
        self.wake.as_deref().ok_or(Refused::Off)
    }

    /// 启动 `session` 的进程，`resume` 是要续上的历史会话。
    ///
    /// # Errors
    ///
    /// 不能启动时返回原因；启动失败的话已经写进对话。
    pub(super) fn start(&self, session: &mut Session, resume: Option<&str>) -> Result<(), Refused> {
        let wake = self.ready(session)?;
        if session.task.is_none()
            && session.links.worker.is_none()
            && let Some(cwd) = &self.cwd
        {
            session.dir.clone_from(cwd);
        }
        let program = (self.programs.iter())
            .find(|(backend, _)| *backend == session.backend)
            .and_then(|(_, program)| program.clone());
        let (root, home) = &self.worktrees;
        session.configure_lead(root.as_deref(), home.as_deref());
        let follow = self.follow_record && !session.side && session.pending_fork().is_none();
        let resume = (resume.or_else(|| session.record_id().filter(|_| follow))).map(str::to_owned);
        session
            .launch(wake(session.id), program, resume.as_deref())
            .map_err(Refused::NotStarted)?;
        if follow {
            // 续的就是选的那段，续不上时不能悄悄另起一段。
            session.flow.auto_resume = false;
            if matches!(session.restore, Restore::Id(_)) {
                session.restore = Restore::Nothing;
            }
        }
        Ok(())
    }
}

impl Session {
    /// 做 `op`。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub(super) fn run(&mut self, op: Op, launcher: &Launcher) -> Result<Done, Refused> {
        match op {
            Op::Send(message) => self.send_message(message, launcher),
            Op::SendNext => self.release_next(launcher),
            Op::Stop if self.interrupt_turn() => Ok(Done::Applied),
            Op::Stop => Err(Refused::NotBusy),
            Op::Approve { card, decision } => {
                self.check_approval(&card)?;
                if !(self.approvals.front()).is_some_and(|a| a.decisions.contains(&decision)) {
                    return Err(Refused::Invalid);
                }
                applied(self.approve(decision))
            }
            Op::Revise { card, text } => {
                self.check_approval(&card)?;
                if !self.plan_waiting() || text.trim().is_empty() {
                    return Err(Refused::Invalid);
                }
                applied(self.revise_plan(&text))
            }
            Op::Proposal { revision, reply } => self.reply_proposal(revision, reply, launcher),
            Op::Answer { card, reply } => {
                self.check_question(&card)?;
                self.reply_question(reply)
            }
            Op::AnswerAll { card, answers } => {
                self.check_question(&card)?;
                self.reply_all(answers)
            }
            Op::Mode(mode) => self.choose_mode(mode, None, launcher),
            Op::Model { model, effort } => self.choose_model(model, effort, launcher),
            Op::Raise { mode, device } => self.choose_mode(mode, Some(device), launcher),
        }
    }

    /// 按编号做 `op`：没有窗口接着处理，答复了卡片以后自己发出排着的消息。
    fn run_by_id(&mut self, op: Op, launcher: &Launcher) -> Result<Done, Refused> {
        let on_card = op.on_card();
        self.keep_usual_mode(&op);
        let result = self.run(op, launcher);
        if on_card && matches!(result, Ok(_) | Err(Refused::Gone)) {
            self.send_waiting();
        }
        result
    }

    /// 批准计划、「允许并记住」会让 Agent 自己换权限模式，会话跟着变（见 `mode_changed`）。先把现在
    /// 的模式记成这段会话自己的，不然平时用的也跟着改了。
    fn keep_usual_mode(&mut self, op: &Op) {
        let Op::Approve { card, decision } = op else {
            return;
        };
        let changes = *decision == Decision::AllowAndRemember
            || *decision == Decision::Allow && self.plan_waiting();
        if changes && self.own_mode.is_none() && self.approval_card().as_ref() == Some(card) {
            let mode = self.settings.get(&self.backend);
            self.own_mode = mode.and_then(|s| s.mode.clone()).map(Some);
        }
    }

    /// 排着的消息停住了，要用户放行（[`Op::SendNext`]）。
    pub(crate) fn queue_held(&self) -> bool {
        self.flow.held()
    }

    /// 做 `op` 要先启动进程：空的消息、追加和没有停住的消息时不启动。
    fn needs_process(&self, op: &Op) -> bool {
        match op {
            Op::Send(message) => !message.steer && !message.text.trim().is_empty(),
            Op::SendNext => self.queue_held() && !self.flow.failed,
            _ => false,
        }
    }

    /// 放行最前面的一条。
    fn release_next(&mut self, launcher: &Launcher) -> Result<Done, Refused> {
        if self.flow.released() {
            return Err(Refused::Handled);
        }
        if !self.queue_held() {
            return Err(Refused::NothingHeld);
        }
        if self.busy() {
            return Err(if self.asking() {
                Refused::Asking
            } else {
                Refused::Busy
            });
        }
        if self.flow.failed {
            return Err(Refused::Unavailable);
        }
        if self.chat.is_none() {
            launcher.start(self, None)?;
        }
        self.flow.send_one();
        // 还在打开，或者有不属于这一轮的问题没答：放行了，能发时自动发出。
        if !self.send_waiting() {
            return Ok(Done::Queued);
        }
        if self.flow.unsent {
            Err(Refused::Lost)
        } else {
            Ok(Done::Sent)
        }
    }

    /// 最前面的审批。
    pub(crate) fn approval_card(&self) -> Option<Card> {
        self.approvals.front().map(|approval| Card {
            cards: self.cards,
            id: approval.id.clone(),
            step: 0,
        })
    }

    /// 最前面的问题。
    pub(crate) fn question_card(&self) -> Option<Card> {
        self.questions.front().map(|asking| Card {
            cards: self.cards,
            id: asking.question.id.clone(),
            step: asking.step,
        })
    }

    fn check_approval(&self, card: &Card) -> Result<(), Refused> {
        if self.approval_card().as_ref() == Some(card) {
            return Ok(());
        }
        let waiting = self.approvals.iter().any(|a| a.id == card.id);
        Err(stale(waiting))
    }

    fn check_question(&self, card: &Card) -> Result<(), Refused> {
        if self.question_card().as_ref() == Some(card) {
            return Ok(());
        }
        let same = |asking: &Asking| asking.question.id == card.id && asking.step == card.step;
        Err(stale(self.questions.iter().any(same)))
    }

    /// 进程没在运行时启动它，返回是否刚启动。还在准备工作树、等着并入的不启动，消息先排着。
    fn ensure_open(&mut self, launcher: &Launcher) -> Result<bool, Refused> {
        if self.chat.is_some() || self.prep.is_some() || self.links.blocked {
            return Ok(false);
        }
        if self.flow.failed {
            self.retry_open(launcher)?;
        } else {
            launcher.start(self, None)?;
        }
        Ok(true)
    }

    fn send_message(&mut self, mut message: Message, launcher: &Launcher) -> Result<Done, Refused> {
        if message.text.trim().is_empty() {
            return Err(Refused::Invalid);
        }
        message.input.extend(self.skill_input(&message.text));
        if message.steer && self.backend.supports(Capability::Steer) {
            if !(self.chat.as_ref()).is_some_and(|chat| chat.steer(&message.input)) {
                return Err(Refused::NotSteerable);
            }
            self.push_asked(message.shown, message.sent);
            return Ok(Done::Steered);
        }
        self.ensure_open(launcher)?;
        self.flow.asked(Submission {
            shown: message.shown,
            input: message.input,
            sent: message.sent,
        });
        self.send_waiting();
        match (self.flow.waiting.is_empty(), self.flow.automatic()) {
            (true, _) if self.flow.unsent => Err(Refused::Lost),
            (true, _) => Ok(Done::Sent),
            (false, true) => Ok(Done::Queued),
            (false, false) => Ok(Done::Held),
        }
    }

    /// 问题以 Codex 的某个 Skill（`/名字`）开头时，随消息带上的 Skill。
    pub(super) fn skill_input(&self, text: &str) -> Option<Input> {
        let name = text.strip_prefix('/')?.split_whitespace().next()?;
        let (backend, commands) = self.commands.as_ref()?;
        if *backend != self.backend {
            return None;
        }
        let command = commands.iter().find(|c| c.name == name)?;
        Some(Input::Skill {
            name: command.name.clone(),
            path: command.skill.clone()?,
        })
    }

    /// 换模型和思考强度。
    fn choose_model(
        &mut self,
        model: Option<String>,
        effort: Option<String>,
        launcher: &Launcher,
    ) -> Result<Done, Refused> {
        if self.dynamic_options() {
            let has = |choices: &[alula_agent::chat::Choice], value: &Option<String>| {
                (value.as_ref()).is_none_or(|value| choices.iter().any(|c| c.value == *value))
            };
            let chat = self.chat.as_ref().ok_or(Refused::Unavailable)?;
            if !has(&self.options.models, &model) || !has(&self.options.efforts, &effort) {
                return Err(Refused::Invalid);
            }
            chat.configure(&Settings {
                model,
                effort,
                ..Settings::default()
            });
            return Ok(Done::Applied);
        }
        let picked = match &model {
            Some(id) => self.models.iter().find(|m| m.id == *id),
            None => self.model_info(),
        };
        let efforts = picked.ok_or(Refused::Invalid)?.efforts.clone();
        if (effort.as_ref()).is_some_and(|effort| !efforts.contains(effort)) {
            return Err(Refused::Invalid);
        }
        let settings = self.settings.entry(self.backend).or_default();
        if model.is_some() {
            settings.model = model;
        }
        settings.effort = effort.or_else(|| settings.effort.take().filter(|e| efforts.contains(e)));
        if let Some(chat) = &self.chat {
            chat.configure(&self.settings());
        }
        self.save_choices(launcher.usual);
        Ok(Done::Applied)
    }

    /// 换权限模式，`device` 是把它换到全自动的设备。
    fn choose_mode(
        &mut self,
        mode: Option<String>,
        device: Option<String>,
        launcher: &Launcher,
    ) -> Result<Done, Refused> {
        if self.side || self.links.worker.is_some() {
            return Err(Refused::Fixed);
        }
        // 已经选着它、又选一次的不算这台设备开的。
        let chosen = match &mode {
            Some(_) => self.mode() == mode,
            None => self.settings().mode.is_none(),
        };
        let raiser = match device {
            Some(_) if chosen => self.raiser().map(str::to_owned),
            device => device,
        };
        if self.dynamic_options() {
            // 它的权限模式只在这次连接里有效，不存。
            let done = self.choose_session_mode(mode.as_deref())?;
            self.raised_by = raiser;
            return Ok(done);
        }
        let known = match &mode {
            Some(mode) => self.modes().contains(&mode.as_str()),
            None => self.backend.supports(Capability::ConfiguredMode),
        };
        if !known {
            return Err(Refused::Invalid);
        }
        // 先存下再换：中途崩溃时，记录里可能多出一段没开成的，不会有开了却没人记得的。
        if let Some(device) = &raiser {
            (self.save_raise(mode.as_deref(), device)).map_err(|_| Refused::Unsaved)?;
        }
        // 改了授权范围后，已排队的消息要让用户重新确认发送。
        if self.settings().mode != mode {
            self.flow.pause();
        }
        self.set_mode_by(mode, raiser, launcher);
        Ok(Done::Applied)
    }

    /// 记下权限模式并告诉 Agent；改不改这个 Agent 平时用的，见 [`Launcher`] 的 `usual`。
    pub(super) fn set_mode(&mut self, mode: Option<String>, launcher: &Launcher) {
        self.set_mode_by(mode, None, launcher);
    }

    fn set_mode_by(&mut self, mode: Option<String>, by: Option<String>, launcher: &Launcher) {
        self.raised_by = by;
        if launcher.usual {
            self.own_mode = None;
            self.settings.entry(self.backend).or_default().mode = mode;
        } else {
            self.own_mode = Some(mode);
        }
        if let Some(chat) = &self.chat {
            chat.configure(&self.settings());
        }
        self.save_choices(launcher.usual);
    }

    /// 能处理的 Codex 计划：它那一段的 `revision`。
    pub(crate) fn proposal_card(&self) -> Option<u64> {
        self.proposal_revision().filter(|_| self.can_use_proposal())
    }

    fn reply_proposal(
        &mut self,
        revision: u64,
        reply: PlanReply,
        launcher: &Launcher,
    ) -> Result<Done, Refused> {
        match self.proposal_revision() {
            None => return Err(Refused::Handled),
            Some(now) if now != revision => return Err(Refused::Changed),
            // 已经有了后面的消息：这份计划处理过了。
            Some(_) if self.busy() || !self.flow.waiting.is_empty() => {
                return Err(Refused::Handled);
            }
            Some(_) if !self.can_use_proposal() => return Err(Refused::Unavailable),
            Some(_) => {}
        }
        // 启动不了就什么都不改，免得只放宽了权限。
        if self.chat.is_none() && !matches!(reply, PlanReply::Revise(None)) {
            launcher.ready(self)?;
        }
        let execute = matches!(reply, PlanReply::Execute);
        if self.dynamic_options() {
            self.own_mode = None;
            self.raised_by = None;
            // 权限只在这次连接里有效，不记进设置。不在「计划」里写的计划，执行时权限照旧。
            let mode = match (execute, self.mode().as_deref()) {
                (true, Some("plan")) => Some("default"),
                (true, _) => None,
                (false, _) => Some("plan"),
            };
            if let Some((chat, mode)) = self.chat.as_ref().zip(mode) {
                chat.configure(&Settings {
                    mode: Some(mode.into()),
                    ..Settings::default()
                });
            }
            self.save_choices(launcher.usual);
        } else {
            let mode = match execute {
                true => "auto",
                false if self.lacks_plan() => super::no_plan::INSTEAD,
                false => "plan",
            };
            self.set_mode(Some(mode.into()), launcher);
        }
        let text = match reply {
            // 执行只携带确认指令，保留用户的草稿和未发送的附件。
            PlanReply::Execute => t!("agent-chat-execute-prompt").to_owned(),
            PlanReply::Revise(Some(text)) => text,
            PlanReply::Revise(None) => return Ok(Done::Applied),
        };
        if self.chat.is_none() {
            launcher.start(self, None)?;
        }
        self.send_message(Message::plain(&text), launcher)
    }
}

/// 卡片换过以后，那个请求是还等着还是答过了。
fn stale(waiting: bool) -> Refused {
    if waiting {
        Refused::Changed
    } else {
        Refused::Handled
    }
}

/// 答复发出去了没有。
pub(super) fn applied(sent: bool) -> Result<Done, Refused> {
    if sent {
        Ok(Done::Applied)
    } else {
        Err(Refused::Gone)
    }
}

impl AgentHub {
    /// 停放着的会话 `id` 做 `op`。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub(crate) fn run_op(&mut self, id: u64, op: Op, launcher: &Launcher) -> Result<Done, Refused> {
        let session = self.parked_mut().find(|s| s.id == id);
        session.ok_or(Refused::NoSession)?.run_by_id(op, launcher)
    }

    /// 停放着的会话 `id` 要做 `op`，进程没在运行时先启动它，返回是否刚启动。
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    pub(crate) fn open_parked(
        &mut self,
        id: u64,
        op: &Op,
        launcher: &Launcher,
    ) -> Result<bool, Refused> {
        let session = self.parked_mut().find(|s| s.id == id);
        let session = session.ok_or(Refused::NoSession)?;
        Ok(session.needs_process(op) && session.ensure_open(launcher)?)
    }

    /// 停放着的会话 `id` 没有进程时启动它。
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    pub(crate) fn warm_parked(&mut self, id: u64, launcher: &Launcher) -> Result<(), Refused> {
        let session = self.parked_mut().find(|s| s.id == id);
        (session.ok_or(Refused::NoSession)?.ensure_open(launcher)).map(drop)
    }

    /// 会话 `id` 的工作树正在移除。
    pub(crate) fn is_removing(&self, id: u64) -> bool {
        self.removing.iter().any(|r| r.id == id)
    }
}

impl App {
    fn agent_launcher(&self) -> Launcher {
        self.lend_git();
        let proxy = self.link.proxy.clone();
        Launcher {
            wake: proxy.map(|proxy| {
                Box::new(move |id| wake_session(proxy.clone(), id)) as Box<dyn Fn(u64) -> Wake>
            }),
            programs: (Backend::ALL.iter())
                .map(|&backend| (backend, self.agent_program(backend)))
                .collect(),
            cwd: Some(self.agent_cwd()),
            worktrees: (self.config.git_worktree_root.clone(), self.git.home.clone()),
            follow_record: false,
            usual: true,
            denied: None,
        }
    }

    /// 停放着的会话用的；`denied` 是现在不许启动的原因。
    pub(crate) fn parked_agent_launcher(&self, denied: Option<Refused>) -> Launcher {
        Launcher {
            cwd: None,
            follow_record: true,
            usual: false,
            denied,
            ..self.agent_launcher()
        }
    }

    /// 启动选中的 Agent，`resume` 是要续上的历史会话；失败时提示，返回是否启动了。
    pub(in crate::app::agent) fn start_agent_chat(&mut self, resume: Option<&str>) -> bool {
        let launcher = self.agent_launcher();
        let started = launcher.start(&mut self.agent.chat, resume);
        self.tell_agent_not_started(&started);
        started.is_ok()
    }

    /// 上次没打开成，再打开一次。
    pub(super) fn reopen_agent_chat(&mut self) {
        let launcher = self.agent_launcher();
        let started = self.agent.chat.retry_open(&launcher);
        self.tell_agent_not_started(&started);
    }

    /// 启动失败时提示；面板开着时卡片已经说了。
    fn tell_agent_not_started<T>(&mut self, result: &Result<T, Refused>) {
        if let Err(Refused::NotStarted(message)) = result
            && !self.agent_chat_shown()
        {
            self.notify(NoticeKind::Error, message.clone());
        }
    }

    /// 窗口自己的按钮和输入框：对正在看的会话做 `op`。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub(super) fn run_agent_op(&mut self, op: Op) -> Result<Done, Refused> {
        let launcher = self.agent_launcher();
        let result = self.agent.chat.run(op, &launcher);
        self.tell_agent_not_started(&result);
        self.request_redraw();
        result
    }

    /// 按编号的操作落在这个窗口的会话上。不动输入框、附件和滚动位置。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub(crate) fn run_agent_op_by_id(
        &mut self,
        op: Op,
        denied: Option<Refused>,
    ) -> Result<Done, Refused> {
        if matches!(op, Op::Mode(_)) {
            self.load_agent_saved_if_blank();
        }
        let launcher = self.agent_launcher_by_id(denied);
        let result = self.agent.chat.run_by_id(op, &launcher);
        self.request_redraw();
        result
    }

    /// 窗口的会话要做 `op`，进程没在运行时先按它的记录启动，返回是否刚启动。
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    pub(crate) fn open_agent_by_id(
        &mut self,
        op: &Op,
        denied: Option<Refused>,
    ) -> Result<bool, Refused> {
        if !self.agent.chat.needs_process(op) {
            return Ok(false);
        }
        self.load_agent_saved_if_blank();
        let launcher = self.agent_launcher_by_id(denied);
        self.request_redraw();
        self.agent.chat.ensure_open(&launcher)
    }

    fn agent_launcher_by_id(&self, denied: Option<Refused>) -> Launcher {
        Launcher {
            follow_record: true,
            usual: false,
            denied,
            ..self.agent_launcher()
        }
    }

    /// 面板还没打开过的空白会话：先读出记下来的 Agent 和权限，不然会用上默认的。
    fn load_agent_saved_if_blank(&mut self) {
        let chat = &self.agent.chat;
        if chat.entries.is_empty() && chat.chat.is_none() && chat.record_id().is_none() {
            self.load_agent_saved();
        }
    }
}

#[cfg(test)]
mod tests;

//! 出错诊断卡片：Agent 启动失败、一轮出错、中途退出，或一直连不上在重试时，输入框上方一张卡片写
//! 原因和怎么处理，按原因给按钮，原始错误能展开、复制（见 `alula_agent::failure`）。
//!
//! 同一时间最多一张。卡片显示着时，对话里说同一件事的那一段先不画；卡片消失后它还在，留作记录。
//!
//! 「重试」从不重发上一个问题：三家都把没答成的问题留在自己的会话里（实测过，重新启动续上也在），
//! 所以只发一句「继续」。会话续不上，或进程在回答途中退出、分不清问题有没有收到时，问题放回待发，
//! 由用户自己决定要不要再发。

use alula_agent::chat::{Backend, Event, Input};
use alula_agent::failure::{Cause, redact};
use winc_i18n::t;

use super::flow::Submission;
use super::handoff::MoreAction;
use super::{ChatHit, EntryKind, MenuKind, Session};
use crate::app::App;

/// 连着重试这么多次还没连上才出卡片：偶尔断一下不打扰。
const RETRIES: u32 = 2;

/// 卡片上能点的地方；「重置后自动继续」「打开终端登录」等沿用已有的 [`ChatHit`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FaultHit {
    /// 重试，见模块说明。
    Retry,
    /// 不等自动重试了，停止这一轮。
    Stop,
    /// 打开设置里这个 Agent 的程序路径。
    Settings,
    /// 打开模型列表。
    Model,
    /// 压缩上下文。
    Compact,
    /// 另开一段会话。
    New,
    /// 换另一个 Agent 继续。
    Carry(Backend),
    /// 展开或收起原始错误。
    Details,
    /// 复制原始错误。
    Copy,
    /// 关掉卡片。
    Close,
}

/// 错误发生在什么时候。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app::agent) enum Stage {
    /// 启动、建立会话。
    Open,
    /// 一轮回答。
    Turn,
    /// 进程退出了。
    Exit,
    /// 还在自动重试。
    Retrying,
}

/// 显示着的一张卡片。
#[derive(Debug)]
pub(crate) struct Fault {
    /// 原因；认不出时为 `None`，照原文显示。
    pub cause: Option<Cause>,
    stage: Stage,
    /// 原始错误，隐去了密钥；没有时为空。
    pub raw: String,
    /// 展开着原始错误。
    pub open: bool,
    /// 对话里说同一件事的那一段的版本。
    entry: Option<u64>,
    /// 分不清有没有收到的问题。
    question: Option<Submission>,
    /// 没成的是压缩：重试就再压缩一次，没有要接着答的问题。
    compacting: bool,
}

/// 会话的出错情况。
#[derive(Debug, Default)]
pub(in crate::app::agent) struct Faults {
    /// 协议刚说的原因，属于紧接着的那个事件。
    cause: Option<Cause>,
    shown: Option<Fault>,
    /// 连着重试了几次。
    retries: u32,
    /// 这次启动以后收到过事件。
    alive: bool,
    /// 这次启动以后读到过历史，或 Agent 答复过握手：要续的会话还在。
    resumed: bool,
    /// 最近发出的问题。
    last: Option<Submission>,
    /// 正在进行的这一轮是压缩。
    compacting: bool,
}

/// 处理事件之前看出来的错误，处理完再出卡片。
pub(super) struct Noted {
    cause: Option<Cause>,
    stage: Stage,
    raw: Option<String>,
    question: Option<Submission>,
}

impl Session {
    /// 处理事件之前：是出错时记下来，交给 [`Session::raise_fault`]。
    pub(super) fn note_fault(&mut self, event: &Event) -> Option<Noted> {
        let cause = self.faults.cause.take();
        let alive = std::mem::replace(&mut self.faults.alive, true);
        self.faults.resumed |= matches!(
            event,
            Event::History(_) | Event::Models(_) | Event::Commands(_)
        );
        if !matches!(
            event,
            Event::Cause(_) | Event::Retrying(_) | Event::Quota(_) | Event::Context(_)
        ) {
            self.faults.retries = 0;
            // 又连上了，或这一轮结束了。
            if self.fault_stage() == Some(Stage::Retrying) {
                self.close_fault();
            }
        }
        match event {
            // 新的一轮，或好好答完了。
            Event::TurnStarted => self.close_fault(),
            Event::TurnDone { error: None, .. } => self.close_fault(),
            Event::Compaction(true) if self.fault_cause() == Some(Cause::Context) => {
                self.close_fault();
            }
            _ => {}
        }
        let (stage, cause, raw) = match event {
            Event::Cause(cause) => {
                self.faults.cause = Some(*cause);
                return None;
            }
            Event::Retrying(error) if cause == Some(Cause::Network) => {
                self.faults.retries += 1;
                if self.faults.retries < RETRIES {
                    return None;
                }
                (Stage::Retrying, cause, Some(error))
            }
            Event::TurnDone { status, error } if status != "interrupted" => {
                (Stage::Turn, cause, Some(error.as_ref()?))
            }
            // 认不出的只在对话里说：多半和回答无关（例如改设置没成）。
            Event::Error(error) => (Stage::Turn, Some(cause?), Some(error)),
            Event::OpenFailed(error) => (Stage::Open, cause, Some(error)),
            Event::AuthenticationRequired(_) => (Stage::Open, Some(Cause::SignIn), None),
            Event::IncompatibleSession
            | Event::MessageTooLarge
            | Event::WindowsSandboxNotConfigured => (Stage::Open, cause, None),
            // 闲着时正常退出不算出错，下次提问会再启动。
            Event::Exited(error)
                if self.flow.opening || self.flow.in_turn || (!alive && error.is_some()) =>
            {
                (Stage::Exit, Some(Cause::Exited), error.as_ref())
            }
            _ => return None,
        };
        // 已经有回答或用过工具：问题肯定收到了。
        let asked = (self.entries.iter()).rposition(|e| e.kind == EntryKind::User);
        let unanswered = asked.is_some_and(|at| {
            (self.entries[at + 1..].iter())
                .all(|e| matches!(e.kind, EntryKind::Note | EntryKind::Error))
        });
        let question = (stage == Stage::Exit && self.flow.in_turn && unanswered)
            .then(|| self.faults.last.take())
            .flatten();
        Some(Noted {
            cause,
            stage,
            raw: raw.map(|raw| redact(raw)),
            question,
        })
    }

    /// 处理完出错的事件：出卡片，换掉原来的。
    pub(super) fn raise_fault(&mut self, noted: Noted) {
        // Codex 的同一个错误说两遍（`error` 和 `turn/completed`），第二遍对话里没有新加的。
        let since = (self.entries.iter())
            .rposition(|e| e.kind == EntryKind::User)
            .map_or(0, |i| i + 1);
        let said = |e: &super::Entry| {
            e.kind == EntryKind::Error || (noted.stage == Stage::Exit && e.kind == EntryKind::Note)
        };
        let entry = (self.entries[since.min(self.entries.len())..].iter())
            .rposition(|e| said(e) && !e.text.is_empty())
            .map(|at| at + since)
            .filter(|_| noted.stage != Stage::Retrying);
        let raw = match (noted.raw, entry) {
            (Some(raw), _) => raw,
            (None, Some(at)) if noted.stage != Stage::Exit => self.entries[at].text.clone(),
            _ => String::new(),
        };
        self.show_fault(noted.cause, noted.stage, raw, entry, noted.question);
    }

    /// 没能启动 `program`：`error` 是写进对话的那句话。
    pub(in crate::app::agent) fn start_fault(&mut self, error: &std::io::Error) {
        let cause = alula_agent::launch::not_found(error).map(|_| Cause::NotInstalled);
        let entry = self.entries.len().checked_sub(1);
        let raw = entry.map(|at| self.entries[at].text.clone());
        self.show_fault(cause, Stage::Open, raw.unwrap_or_default(), entry, None);
    }

    /// 打开时就知道没登录：不等第一个问题出错。已经有卡片时不顶掉它，那张说得更具体。
    pub(super) fn signed_out_fault(&mut self) {
        if self.faults.shown.is_none() {
            self.show_fault(Some(Cause::SignIn), Stage::Open, String::new(), None, None);
        }
    }

    fn show_fault(
        &mut self,
        cause: Option<Cause>,
        stage: Stage,
        raw: String,
        entry: Option<usize>,
        question: Option<Submission>,
    ) {
        // 额度通知先到，这一轮再出错：是同一件事。
        let cause = match cause {
            None | Some(Cause::Busy) if stage == Stage::Turn && self.limit_hit().is_some() => {
                Some(Cause::Quota)
            }
            cause => cause,
        };
        let open = match &self.faults.shown {
            Some(old) if old.stage == Stage::Retrying && stage == Stage::Retrying => old.open,
            // 认不出的直接给原文看。
            _ => cause.is_none(),
        };
        self.close_fault();
        let entry = entry.map(|at| self.settle_error(at));
        self.faults.shown = Some(Fault {
            cause,
            stage,
            raw,
            open,
            entry,
            question,
            compacting: stage == Stage::Turn && self.faults.compacting,
        });
        self.cards_changed();
    }

    /// 卡片说着第 `at` 段，返回它的版本。重试又遇到同样的错误时只留一段，不一段段堆下去。
    fn settle_error(&mut self, at: usize) -> u64 {
        let mut at = at;
        if at > 0
            && at + 1 == self.entries.len()
            && self.entries[at - 1].kind == self.entries[at].kind
            && self.entries[at - 1].text == self.entries[at].text
        {
            self.entries.pop();
            at -= 1;
        }
        // 换个版本，已经画过的也重新排。
        self.next_revision += 1;
        self.entries[at].revision = self.next_revision;
        self.next_revision
    }

    /// 关掉卡片；对话里的那一段照常显示。
    pub(in crate::app::agent) fn close_fault(&mut self) {
        let Some(fault) = self.faults.shown.take() else {
            return;
        };
        if let Some(revision) = fault.entry
            && let Some(entry) = self.entries.iter_mut().find(|e| e.revision == revision)
        {
            self.next_revision += 1;
            entry.revision = self.next_revision;
        }
        self.cards_changed();
    }

    /// 换了一段对话。
    pub(super) fn reset_faults(&mut self) {
        self.close_fault();
        self.faults = Faults::default();
    }

    /// 启动好了：之前的错误不算了。
    pub(in crate::app::agent) fn fault_launched(&mut self) {
        self.close_fault();
        self.faults.alive = false;
        self.faults.resumed = false;
        self.faults.retries = 0;
    }

    /// 发出了一个问题。
    pub(super) fn fault_asked(&mut self, question: &Submission) {
        self.close_fault();
        self.faults.retries = 0;
        // 自己输入命令也一样。
        self.faults.compacting = question.shown.trim() == "/compact";
        // 重试时再发的是另一条。
        self.faults.last = Some(Submission {
            sent: None,
            ..question.clone()
        });
    }

    /// 发出了压缩请求。
    pub(super) fn fault_compacting(&mut self) {
        self.close_fault();
        self.faults.compacting = true;
    }

    /// 要显示的卡片。审批和提问优先。
    pub(crate) fn fault(&self) -> Option<&Fault> {
        let quiet = self.questions.is_empty() && self.approvals.is_empty();
        (self.faults.shown.as_ref())
            .filter(|f| quiet && (f.stage == Stage::Retrying || !self.busy()))
    }

    fn fault_cause(&self) -> Option<Cause> {
        self.faults.shown.as_ref().and_then(|f| f.cause)
    }

    fn fault_stage(&self) -> Option<Stage> {
        self.faults.shown.as_ref().map(|f| f.stage)
    }

    /// 卡片正说着对话里的这一段：先不画它。
    pub(crate) fn fault_hides(&self, revision: u64) -> bool {
        (self.faults.shown.as_ref()).is_some_and(|f| f.entry == Some(revision))
    }

    /// 出错的这句已经写进这一轮的对话了。
    pub(super) fn fault_said(&self, error: &str) -> bool {
        (self.entries.iter().rev())
            .take_while(|e| e.kind != EntryKind::User)
            .any(|e| e.kind == EntryKind::Error && e.text.contains(error))
    }

    /// 卡片的标题和怎么处理。
    pub(crate) fn fault_text(&self, fault: &Fault) -> (String, String) {
        let agent = self.backend.name();
        let (title, advice): (String, String) = match fault.cause {
            Some(Cause::NotInstalled) => (
                t!("agent-fault-missing", agent = agent),
                t!("agent-fault-missing-do").into(),
            ),
            // 会话建好了，只是没登录。
            Some(Cause::SignIn) if fault.stage == Stage::Open && fault.raw.is_empty() => (
                t!("agent-fault-signed-out", agent = agent),
                t!(
                    "agent-fault-signed-out-do",
                    command = super::acp::login_command(self.backend, None)
                ),
            ),
            Some(Cause::SignIn) => (
                t!("agent-fault-sign-in", agent = agent),
                t!("agent-fault-sign-in-do").into(),
            ),
            Some(Cause::Quota) => match self.limit_hit() {
                // 知道什么时候重置时说得更准。
                Some(limit) => (
                    super::limit_row_text(limit, self.auto_resume_at(), super::saved_now()),
                    t!("agent-fault-quota-do").into(),
                ),
                None => (
                    t!("agent-fault-quota").into(),
                    t!("agent-fault-quota-do").into(),
                ),
            },
            Some(Cause::Busy) => (
                t!("agent-fault-busy").into(),
                t!("agent-fault-busy-do").into(),
            ),
            Some(Cause::Network) => (
                t!("agent-fault-network", agent = agent),
                if fault.stage == Stage::Retrying {
                    t!("agent-fault-network-wait").into()
                } else {
                    t!("agent-fault-network-do").into()
                },
            ),
            Some(Cause::Model) => (
                t!("agent-fault-model").into(),
                t!("agent-fault-model-do").into(),
            ),
            Some(Cause::Forbidden) => (
                t!("agent-fault-forbidden").into(),
                t!("agent-fault-forbidden-do").into(),
            ),
            Some(Cause::Context) => (
                t!("agent-fault-context").into(),
                t!("agent-fault-context-do").into(),
            ),
            Some(Cause::Exited) => (
                t!("agent-fault-exited", agent = agent),
                if fault.question.is_some() {
                    t!("agent-fault-exited-unsure").into()
                } else {
                    t!("agent-fault-exited-do").into()
                },
            ),
            None if fault.stage == Stage::Open => (
                t!("agent-fault-open", agent = agent),
                t!("agent-fault-open-do").into(),
            ),
            None => (
                t!("agent-fault-unknown").into(),
                t!("agent-fault-unknown-do").into(),
            ),
        };
        (title, advice)
    }

    /// 卡片上的按钮，第一个是推荐的。只给现在真的能用的。
    pub(crate) fn fault_buttons(&self, fault: &Fault) -> Vec<ChatHit> {
        use FaultHit as F;
        let hit = ChatHit::Fault;
        if fault.stage == Stage::Retrying {
            return vec![hit(F::Stop)];
        }
        // 执行者的任务由指挥会话安排，不在这里续。
        let worker = self.links.worker.is_some();
        let retry = if self.flow.failed {
            Some(ChatHit::RetryOpen)
        } else {
            (!worker).then_some(hit(F::Retry))
        };
        let more = if worker {
            Vec::new()
        } else {
            self.more_actions()
        };
        let model = self.offers(MenuKind::Model).then_some(hit(F::Model));
        let mut out = Vec::new();
        match fault.cause {
            Some(Cause::NotInstalled) => {
                out.push(hit(F::Settings));
                out.extend(retry);
            }
            Some(Cause::SignIn) => {
                out.push(ChatHit::Login);
                out.extend(retry);
            }
            Some(Cause::Quota) => {
                out.extend(self.limit_hit().map(|_| ChatHit::AutoResume));
                out.extend(retry);
            }
            Some(Cause::Model) => {
                out.extend(model);
                out.extend(retry);
            }
            Some(Cause::Forbidden) => {
                out.extend(retry);
                out.push(ChatHit::Login);
                out.extend(model);
            }
            Some(Cause::Context) => {
                // 只有一问一答时没有可压缩的。
                let asked = (self.entries.iter())
                    .filter(|e| e.kind == EntryKind::User)
                    .count();
                if asked > 1 && self.chat.is_some() && more.contains(&MoreAction::Compact) {
                    out.push(hit(F::Compact));
                }
                if !worker && !self.side {
                    out.push(hit(F::New));
                }
            }
            Some(Cause::Busy | Cause::Network | Cause::Exited) | None => {
                out.extend(retry);
                if self.flow.failed {
                    out.push(ChatHit::FreshSession);
                }
            }
        }
        // 换一个 Agent 能绕过去的。Antigravity 的对话要启动它才读得出来。
        let elsewhere = match fault.cause {
            Some(Cause::Quota | Cause::Busy | Cause::Network | Cause::Forbidden) => true,
            Some(Cause::SignIn | Cause::NotInstalled) => self.backend != Backend::Antigravity,
            _ => false,
        };
        if elsewhere {
            out.extend(more.iter().filter_map(|action| match action {
                MoreAction::Carry(to) => Some(hit(F::Carry(*to))),
                _ => None,
            }));
        }
        out
    }

    /// 按钮 `hit` 的文字。
    pub(crate) fn fault_label(&self, hit: ChatHit) -> String {
        match hit {
            ChatHit::Login => t!("agent-acp-login").into(),
            ChatHit::FreshSession | ChatHit::Fault(FaultHit::New) => {
                t!("agent-chat-start-new").into()
            }
            ChatHit::AutoResume => format!(
                "{} {}",
                if self.auto_resume_at().is_some() {
                    "☑"
                } else {
                    "☐"
                },
                t!("agent-limit-auto")
            ),
            ChatHit::Fault(FaultHit::Stop) => t!("agent-chat-tip-stop").into(),
            ChatHit::Fault(FaultHit::Settings) => t!("agent-fault-settings").into(),
            ChatHit::Fault(FaultHit::Model) => t!("agent-fault-switch-model").into(),
            ChatHit::Fault(FaultHit::Compact) => t!("agent-chat-compact").into(),
            ChatHit::Fault(FaultHit::Carry(to)) => t!("agent-chat-carry", agent = to.name()),
            ChatHit::Fault(FaultHit::Details) => t!("agent-fault-details").into(),
            ChatHit::Fault(FaultHit::Copy) => t!("agent-chat-copy-answer").into(),
            _ => t!("agent-chat-retry").into(),
        }
    }

    /// 按钮 `hit` 的悬停说明；不是这张卡片上的为 `None`。
    pub(crate) fn fault_tip(&self, hit: ChatHit) -> Option<String> {
        let agent = self.backend.name();
        Some(match hit {
            ChatHit::RetryOpen => t!("agent-fault-tip-open", agent = agent),
            ChatHit::FreshSession => t!("agent-fault-tip-fresh").into(),
            ChatHit::Login => t!("agent-fault-tip-login").into(),
            ChatHit::AutoResume => t!("agent-fault-tip-auto").into(),
            ChatHit::Fault(FaultHit::Retry) => match self.faults.shown.as_ref()? {
                f if f.stage == Stage::Exit && f.question.is_some() => {
                    t!("agent-fault-tip-unsure", agent = agent)
                }
                f if f.stage != Stage::Turn || (f.compacting && self.fault_restarts()) => {
                    t!("agent-fault-tip-open", agent = agent)
                }
                f if f.compacting => t!("agent-chat-compact-detail").into(),
                _ if self.fault_restarts() && !self.keeps_question() => {
                    t!("agent-fault-tip-unsure", agent = agent)
                }
                _ => t!("agent-fault-tip-continue").into(),
            },
            ChatHit::Fault(FaultHit::Stop) => t!("agent-fault-tip-stop").into(),
            ChatHit::Fault(FaultHit::Settings) => t!("agent-fault-tip-settings", agent = agent),
            ChatHit::Fault(FaultHit::Model) => t!("agent-fault-tip-model").into(),
            ChatHit::Fault(FaultHit::Compact) => t!("agent-chat-compact-detail").into(),
            ChatHit::Fault(FaultHit::New) => t!("agent-chat-tip-new").into(),
            ChatHit::Fault(FaultHit::Carry(to)) => {
                t!("agent-chat-carry-detail", agent = to.name())
            }
            ChatHit::Fault(FaultHit::Details) => t!("agent-fault-tip-details").into(),
            ChatHit::Fault(FaultHit::Copy) => t!("agent-fault-tip-copy").into(),
            ChatHit::Fault(FaultHit::Close) => t!("agent-fault-tip-close").into(),
            _ => return None,
        })
    }

    /// 重试前要重新启动：登录是启动时读的，或者进程已经不在了。
    fn fault_restarts(&self) -> bool {
        let sign_in = matches!(&self.faults.shown, Some(f) if f.cause == Some(Cause::SignIn));
        self.chat.is_none() || sign_in
    }

    /// 这次启动要续的会话还在，不是一启动就续不上。建立会话时就停下的（Codex、Antigravity）不算。
    pub(super) fn resumed_once(&self) -> bool {
        self.faults.resumed && !self.flow.failed
    }

    /// 重新启动后续上的会话里有上一个问题：没报过编号时，问题不一定进了要续的那段。
    fn keeps_question(&self) -> bool {
        self.session.is_some() && self.restart_id().is_some()
    }

    /// 重试时先发哪一句，在重新启动之前决定：能接着原来的会话时是「继续」，返回真；否则把问题放回
    /// 待发，返回假。
    pub(super) fn prepare_retry(&mut self) -> bool {
        let restarts = self.fault_restarts();
        let continues = !restarts || self.keeps_question();
        let Some(fault) = &mut self.faults.shown else {
            return false;
        };
        let question = match fault.stage {
            // 最近的问题早就答过了，不能再发一遍。
            Stage::Turn if fault.compacting => None,
            Stage::Turn if continues => {
                let text = t!("agent-limit-continue-prompt").to_owned();
                self.flow.waiting.push_front(Submission {
                    sent: None,
                    shown: text.clone(),
                    input: vec![Input::Text(text)],
                });
                self.flow.pause();
                return true;
            }
            Stage::Turn => self.faults.last.take(),
            Stage::Exit => fault.question.take(),
            Stage::Open | Stage::Retrying => None,
        };
        if let Some(question) = question {
            self.flow.waiting.push_front(question);
            self.flow.pause();
        }
        false
    }
}

impl App {
    /// 点了卡片上的 `hit`。
    pub(super) fn press_agent_fault(&mut self, hit: FaultHit) {
        match hit {
            FaultHit::Retry => self.retry_agent_fault(),
            FaultHit::Stop => self.stop_agent(),
            FaultHit::Settings => {
                use winc_layout::{AgentSetting, Setting};
                let setting = match self.agent.chat.backend {
                    Backend::Claude => Setting::Agent(AgentSetting::ClaudePath),
                    Backend::Codex => Setting::Agent(AgentSetting::CodexPath),
                    Backend::Antigravity => Setting::Agent(AgentSetting::AntigravityPath),
                };
                self.open_settings_target(crate::winc::SettingsTarget::Setting(setting));
            }
            FaultHit::Model => {
                let menu = ChatHit::Menu(MenuKind::Model);
                if let Some(anchor) = self.agent_hit_rect(menu) {
                    self.toggle_agent_menu(MenuKind::Model, anchor);
                }
            }
            FaultHit::Compact => self.compact_agent_chat(),
            FaultHit::New if self.agent.chat.flow.failed => self.retry_agent_open(true),
            FaultHit::New => self.new_agent_session(),
            FaultHit::Carry(to) => {
                let action = MoreAction::Carry(to);
                if self.agent.chat.more_actions().contains(&action) {
                    self.run_more(action);
                }
            }
            FaultHit::Details => {
                if let Some(fault) = &mut self.agent.chat.faults.shown {
                    fault.open = !fault.open;
                }
            }
            FaultHit::Copy => {
                if let Some(raw) = self.agent.chat.fault().map(|f| f.raw.clone()) {
                    self.set_clipboard(raw, false);
                    self.flash(t!("agent-fault-copied"));
                }
            }
            FaultHit::Close => self.agent.chat.close_fault(),
        }
    }

    fn retry_agent_fault(&mut self) {
        if self.agent.chat.busy() || self.agent.chat.fault().is_none() {
            return;
        }
        let restarts = self.agent.chat.fault_restarts();
        let compacting = (self.agent.chat.fault()).is_some_and(|f| f.compacting);
        if compacting && !restarts {
            self.compact_agent_chat();
            self.request_redraw();
            return;
        }
        let continues = self.agent.chat.prepare_retry();
        if restarts {
            self.agent.chat.stop();
            if !self.start_agent_chat(None) {
                return;
            }
        }
        if continues {
            self.agent.chat.flow.send_one();
            self.flush_agent_queue();
        }
        self.agent.view.follow = true;
    }
}

#[cfg(test)]
mod tests;

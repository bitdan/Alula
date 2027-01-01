//! 一段 Agent 会话：进程、对话、审批和问题、排队的消息、改过的文件和设置。
//!
//! 这里不碰窗口。Agent 的事件由 [`Session::apply`] 处理，只改会话自己的状态；要窗口做的事作为
//! [`Effect`] 返回，由持有会话的一方去做。面板怎么显示它（滚动、菜单、选中的字）在
//! [`super::ChatView`]。

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use alula_agent::chat::{
    Access, Approval, Backend, Chat, Decision, Event, ModelInfo, PlanStep, Remember, Settings,
};
use alula_agent::commands::SlashCommand;
use alula_agent::failure::redact;
use winc_i18n::t;

use super::draft::Draft;
use super::{AgentRun, Asking, Entry, EntryKind, activity, approval_text, flow, tools};

/// 会话的名字最多这么多字符。
const NAME_LIMIT: usize = 100;

/// 用户起的名字：只要第一行，去掉两头的空白；空的是 `None`。
pub(crate) fn clean_name(name: &str) -> Option<String> {
    let line = name.trim().lines().next().unwrap_or_default().trim();
    let name: String = line.chars().take(NAME_LIMIT).collect();
    Some(name).filter(|n| !n.is_empty())
}

/// 一段会话。
#[derive(Debug)]
pub struct Session {
    /// 在本进程里的编号：Agent 的事件靠它找到会话，停下再启动、换窗口都不变。
    pub id: u64,
    /// 指挥和执行的状态，见 `lead`。
    pub links: super::lead::Links,
    /// 选中的 Agent。
    pub backend: Backend,
    /// 运行中的进程；还没提问或已退出时为 `None`。
    pub chat: Option<Chat>,
    /// Agent 工作的目录。
    pub dir: PathBuf,
    /// 停放期间留着的草稿；窗口在看时草稿在 `ChatView` 里，这里为 `None`。
    pub draft: Option<Draft>,
    /// 从什么时候起闲着没人看，见 `hub`。
    pub idle_since: Option<Instant>,
    /// 第一次启动 Agent 时续上哪段记下来的会话。
    pub restore: Restore,
    /// 用户起的名字，比第一个问题优先。
    pub name: Option<String>,
    /// 改了名还没告诉 Agent，见 `sync`。
    pub name_unsent: bool,
    /// 记录里的标题：续上的对话还没读回来时显示它。
    pub saved_title: Option<String>,
    /// 记录里最后一段回答的开头：续上的对话还没读回来时显示它，见 `brief`。
    pub saved_brief: Option<String>,
    /// 一轮结束或出错以后用户还没看过：`Some(true)` 是出错，`Some(false)` 是答完了。见 `tasks`。
    pub unseen: Option<bool>,
    /// 本轮结果的时刻，后续状态变化不改它，供手机重连时区分轮次。
    pub result_at: Option<Instant>,
    /// 定时任务首轮的结果，查看会话清除未读标记时保留。
    pub scheduled: Option<crate::schedule::Outcome>,
    /// 最近一次对话活动的 Unix 秒，续上时沿用记录里的时间。
    pub touched: Option<u64>,
    /// 这段会话是工作树任务：在哪个仓库、哪个分支，见 `tasks::new`。
    pub task: Option<crate::tasks::TaskInfo>,
    /// 新聊天卡片选定的隔离方式；跨窗口传递，到首问为止。
    pub workspace_isolate: Option<bool>,
    /// 新聊天选定的已有工作树和分支，首问前再次核对。
    pub existing_tree: Option<(PathBuf, String)>,
    /// 用户选择在当前工作树里开始时的状态，随会话停放。
    pub workspace_start: Option<(PathBuf, std::sync::Arc<alula_workspace::Snapshot>)>,
    /// 这是对着差异的「追问」：只读，不进记录和总览，审批一律拒绝。见 `review::side`。
    pub side: bool,
    /// 正在准备工作树。
    pub prep: Option<crate::tasks::Prep>,
    /// 排队和打开的状态，见 `flow`。
    pub flow: flow::Flow,
    /// 出错诊断卡片，见 `fault`。
    pub faults: super::fault::Faults,
    /// 要先登录才能用。
    pub login_required: bool,
    /// Agent 在会话开始时给的选项，见 `acp`。
    pub options: alula_agent::chat::SessionOptions,
    /// Agent 给会话起的标题。
    pub agent_title: Option<String>,
    /// 对话。
    pub entries: Vec<Entry>,
    /// 等待答复的审批，最前面的显示在卡片上。
    pub approvals: VecDeque<Approval>,
    /// Agent 问的、还没答的问题，最前面的显示在卡片上。
    pub questions: VecDeque<Asking>,
    /// 审批、问题的卡片换过几次：面板据此判断画着的按钮是不是还对着现在的请求。
    pub cards: u64,
    /// 正在写的思考块：第几段、什么时候开始的。
    pub thinking: Option<(usize, Instant)>,
    /// 尚未完成的工具，按条目编号查找对应的工具块。
    pub live_commands: HashMap<String, activity::LiveCommand>,
    /// Agent 用的模型；会话建立后才知道。
    pub model: Option<String>,
    /// 各 Agent 的设置。
    pub settings: HashMap<Backend, Settings>,
    /// 现在这个 Agent 能选的模型：先是上次记下的，Agent 给出最新的后换掉。
    pub models: Vec<ModelInfo>,
    /// `models` 是这次 Agent 给出的最新列表。
    pub models_fresh: bool,
    /// 已经读出记下来的选择（第一次打开面板时读）。
    pub saved_loaded: bool,
    /// 这段对话的会话编号：会话停下后再提问时续上它。
    pub session: Option<String>,
    /// 正在后台读对话、准备换 Agent 继续的请求，见 `handoff`。
    pub carrying: Option<super::handoff::PendingCarry>,
    /// 正在请 Agent 写交接摘要；放掉它后台就停下，见 `summary`。
    pub summing: Option<std::sync::Arc<()>>,
    /// 正等着从别的会话接过来的对话，见 `pass`。
    pub incoming: Option<Box<super::pass::Incoming>>,
    /// 这个会话最近一次上报的上下文用量。
    pub context: Option<Box<alula_agent::chat::ContextUsage>>,
    /// Agent 说的现在的权限模式。
    pub agent_mode: Option<String>,
    /// 只用于这段会话的权限模式，优先于 `settings` 里的，也不记成用户给这个 Agent 选的：换 Agent
    /// 继续时收紧的（见 `handoff`）、按编号换的（见 `remote`）。`Some(None)` 是这段会话按 Agent
    /// 自己的配置。
    pub own_mode: Option<Option<String>>,
    /// 哪台设备（手机远程，`alula_remote::Device::id`）把它切到了全自动：撤销那台设备时要切回来。
    /// 只在仍是全自动时算数，见 [`Session::raiser`]。
    pub raised_by: Option<String>,
    /// 没选权限模式时，Agent 按自己的配置有多宽。
    pub configured: Option<Access>,
    /// Codex 说了它没有「规划」模式，见 `no_plan`。
    pub no_plan: bool,
    /// 这个会话能回退，见 `rewind`。
    pub can_revert: bool,
    /// 手机要的回退。
    pub phone_revert: Option<super::rewind::PhoneRevert>,
    /// 历史读回来以后接着说的一句。
    pub after_history: Option<String>,
    /// Agent 说的现在的思考强度。
    pub agent_effort: Option<String>,
    /// Agent 送来的 `/` 命令列表，属于哪个 Agent。
    pub commands: Option<(Backend, Vec<SlashCommand>)>,
    /// 本次运行里开的 PR，见 `pulls`；以前开的在记录里。
    pub pulls: Vec<crate::pulls::PullLink>,
    /// 本次会话改过的文件。
    pub changes: Vec<tools::SessionChange>,
    /// 最近一次改过文件的那一轮里的改动。
    pub turn: crate::review::turn::Turn,
    /// 找这一轮里命令改的文件。
    pub commands_watch: crate::review::turn::commands::CommandWatch,
    /// Agent 现在的计划。
    pub plan: Vec<PlanStep>,
    /// 后台任务，见 `background`。
    pub background: super::BackgroundTasks,
    /// 这次会话的子代理。
    pub agents: Vec<AgentRun>,
    /// 对话里的图片在后台存，见 `pictures`。
    pub pictures: super::pictures::Pictures,
    /// 下一次改动用的 `revision`。
    pub next_revision: u64,
}

impl Default for Session {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            links: Default::default(),
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            backend: Backend::Claude,
            chat: None,
            dir: PathBuf::new(),
            draft: None,
            idle_since: None,
            restore: Restore::Latest,
            name: None,
            name_unsent: false,
            saved_title: None,
            saved_brief: None,
            unseen: None,
            result_at: None,
            scheduled: None,
            touched: None,
            task: None,
            workspace_isolate: None,
            existing_tree: None,
            workspace_start: None,
            side: false,
            prep: None,
            flow: flow::Flow::default(),
            faults: Default::default(),
            login_required: false,
            options: Default::default(),
            agent_title: None,
            entries: Vec::new(),
            approvals: VecDeque::new(),
            questions: VecDeque::new(),
            cards: 0,
            thinking: None,
            live_commands: HashMap::new(),
            model: None,
            settings: HashMap::new(),
            models: Vec::new(),
            models_fresh: false,
            saved_loaded: false,
            session: None,
            carrying: None,
            summing: None,
            incoming: None,
            context: None,
            agent_mode: None,
            own_mode: None,
            raised_by: None,
            configured: None,
            no_plan: false,
            can_revert: false,
            phone_revert: None,
            after_history: None,
            agent_effort: None,
            commands: None,
            pulls: Vec::new(),
            changes: Vec::new(),
            turn: Default::default(),
            commands_watch: Default::default(),
            plan: Vec::new(),
            background: Default::default(),
            agents: Vec::new(),
            pictures: Default::default(),
            next_revision: 0,
        }
    }
}

/// 会话第一次启动 Agent 时续上哪段记下来的会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Restore {
    /// 这个目录最近的一段（Agent 是选的那个时）：窗口打开一个目录时的会话。
    Latest,
    /// 在会话列表里选的那段。
    Id(String),
    /// 不续：点「＋」新开的，或者已经启动过。
    Nothing,
}

/// 处理一个事件之后要窗口做的事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// 在状态栏说一句。
    Flash(String),
    /// 提醒用户有件事没做成；没有窗口在看时也要说。
    Warn(String),
    /// 回退掉的提问放回输入框。
    PutBack(String),
    /// 手机上回退了：提问放回那边，这里只是对话少了一截。
    Rewound,
    /// 对话接上了历史：滚到最底下。
    Follow,
    /// 改动列表变了：「全部丢弃」要重新确认。
    ChangesRecorded,
    /// 模型列表到了：开着的菜单跟着更新。
    ModelsChanged,
    /// 记下这段会话（标题、最后用过的时刻）；它接替了 Agent 的另一个会话时带着那个编号。
    Remember(Option<String>),
    /// Agent 的这个会话续不上了：忘掉它。
    Forget(Backend, String),
    /// 自动续上的会话续不上（例如 Codex 预先建好、还没问过问题的会话没写进文件）：另起一段，
    /// 排着的问题发到新的里去。
    StartFresh,
    /// 选项（权限模式）随 Agent 变了：存下来，下次打开不回到旧的。
    ChoicesChanged,
}

impl Session {
    /// 另起一段空白的会话，Agent 和各项选择同这一段。
    pub fn fresh(&self) -> Self {
        Self {
            backend: self.backend,
            settings: self.settings.clone(),
            models: self.models.clone(),
            saved_loaded: self.saved_loaded,
            no_plan: self.no_plan,
            ..Self::default()
        }
    }

    /// 标题：用户起的名字，没有时是第一个问题。
    pub fn title(&self) -> Option<String> {
        if self.side {
            return Some(t!("agent-side-title").to_owned());
        }
        self.name.clone().or_else(|| self.default_title())
    }

    /// 用户改名；空的是改回第一个问题。有记录时一起改。
    pub fn rename(&mut self, name: &str) {
        self.name = clean_name(name);
        self.name_unsent = true;
        // 选了历史会话、还没启动 Agent 时也改它的记录。
        if let Some(id) = self.record_id() {
            super::saved::rename(self.backend, id, self.name.clone());
        }
    }

    /// Agent 给了标题。它只当默认标题，用户起的名字优先；和用户起的一样时是我们告诉它的，不记，
    /// 免得用户去掉名字以后又显示它。
    fn titled(&mut self, title: String) {
        if self.name.is_some() && self.name == clean_name(&title) {
            return;
        }
        self.agent_title = Some(title);
        if let (Some(id), Some(title)) = (self.record_id(), self.default_title()) {
            super::saved::edit(self.backend, id, |r| r.title = title);
        }
    }

    pub(super) fn default_title(&self) -> Option<String> {
        self.links
            .worker
            .as_ref()
            .map(|w| w.title.clone())
            .or_else(|| self.agent_title.clone())
            .or_else(|| self.first_question())
    }

    /// 第一个问题的第一行；还没问过时为记录里的标题。
    fn first_question(&self) -> Option<String> {
        (self.entries.iter())
            .find(|e| e.kind == EntryKind::User)
            .and_then(|e| {
                // 指挥会话移除后，仍能从委派消息里取回任务标题。
                let text = e
                    .text
                    .strip_prefix(super::lead::PREAMBLE)
                    .map_or(e.text.as_str(), str::trim_start);
                text.lines().next()
            })
            .map(str::to_owned)
            .or_else(|| self.saved_title.clone())
            .filter(|t| !t.trim().is_empty())
    }

    /// 取走 Agent 送来、还没处理的事件。
    pub fn received(&self) -> Vec<Event> {
        (self.chat.iter())
            .flat_map(|chat| std::iter::from_fn(|| chat.try_recv()))
            .collect()
    }

    /// 是否正在回答。
    pub fn busy(&self) -> bool {
        self.flow.in_turn || self.chat.as_ref().is_some_and(Chat::busy)
    }

    /// 在对话末尾加一段。
    pub fn push(&mut self, kind: EntryKind, text: impl Into<String>) {
        self.next_revision += 1;
        self.entries.push(Entry {
            kind,
            text: text.into(),
            revision: self.next_revision,
            tool: None,
            took: None::<Duration>,
            tokens: None,
            end: None,
            turn: None,
            unfolded: false,
            sent: None,
            images: Vec::new(),
        });
    }

    /// 新的版本号：段改过以后记上它，绘制时重新排。
    pub fn bump_revision(&mut self) -> u64 {
        self.next_revision += 1;
        self.next_revision
    }

    /// 接在 Agent 的回答后面；最后一段不是回答时另起一段。
    pub(super) fn append_answer(&mut self, text: &str) {
        self.next_revision += 1;
        match self.entries.last_mut() {
            Some(last) if last.kind == EntryKind::Agent => {
                last.text.push_str(text);
                last.revision = self.next_revision;
            }
            _ => self.push(EntryKind::Agent, text),
        }
    }

    /// 结束当前会话（换 Agent、新对话、设置关掉）。
    pub fn stop(&mut self) {
        if self.worker_running() && self.flow.opening {
            self.flow.waiting.pop_front();
        }
        self.withdraw_setup();
        self.mark_interrupted();
        self.end_worker("interrupted");
        self.links.calls.clear();
        self.links.reminded = false;
        self.finish_commands();
        self.interrupt_background();
        self.flow.stop();
        self.commands_watch.end();
        for agent in &mut self.agents {
            if agent.done.is_none() {
                agent.set_done(Some(false));
            }
        }
        self.chat = None;
        self.context = None;
        self.options = Default::default();
        if self.dynamic_options() {
            self.commands = None;
        }
        self.approvals.clear();
        self.questions.clear();
        self.cards_changed();
        self.thought();
        self.model = None;
    }

    /// 处理 Agent 的一个事件，返回要窗口做的事。
    pub fn apply(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = Vec::new();
        let fault = self.note_fault(&event);
        self.commands_watch.saw(&event);
        self.saw_pulls(&event, &mut effects);
        self.worker_event(&event);
        // 续上时的历史、配置和就绪通知不算新消息。
        if self.flow.in_turn
            || matches!(
                event,
                Event::TurnStarted
                    | Event::TurnDone { .. }
                    | Event::Text(_)
                    | Event::Approval(_)
                    | Event::Question(_)
            )
        {
            self.touched = Some(super::saved::now());
        }
        match &event {
            Event::TurnStarted => {
                self.links.stopped = false;
                self.result_at = None;
                self.unseen = None;
            }
            Event::TurnDone { status, error } => {
                if self.backend == Backend::Claude && (status != "completed" || error.is_some()) {
                    self.links.stopped = true;
                }
                self.result_at = Some(Instant::now());
                self.unseen = match (status.as_str(), error) {
                    ("interrupted", _) => None,
                    (_, Some(_)) => Some(true),
                    ("completed", _) => Some(false),
                    _ => Some(true),
                };
            }
            Event::OpenFailed(_) | Event::WindowsSandboxNotConfigured | Event::Exited(Some(_)) => {
                self.result_at = Some(Instant::now());
                self.unseen = Some(true);
            }
            _ => {}
        }
        if let Some(result) = &mut self.scheduled {
            result.observe(&event);
        }
        // 回答、工具、审批、问题、这一轮结束都说明这段思考结束了（模型列表之类不算）。
        if matches!(
            event,
            Event::Text(_)
                | Event::Proposal { .. }
                | Event::ToolActivity { .. }
                | Event::CommandDone { .. }
                | Event::Step { .. }
                | Event::Files(_)
                | Event::Approval(_)
                | Event::Question(_)
                | Event::TurnDone { .. }
                | Event::Error(_)
        ) {
            self.thought();
        }
        match event {
            Event::Suggestion(_) => {}
            // `note_fault` 记下了，属于下一个事件。
            Event::Cause(_) => {}
            Event::Context(usage) => self.context = Some(usage),
            Event::TurnUsage(usage) => self.flow.tokens = Some(usage),
            Event::Quota(limits) => crate::quota::record(self.backend, limits),
            Event::SessionOptions(options) => {
                self.install_options(*options);
                effects.push(Effect::ModelsChanged);
            }
            Event::CanRevert => self.can_revert = true,
            Event::TurnId(turn) => self.turn_named(turn),
            Event::AnswerId(id) => self.flow.answer = Some(id),
            Event::Reverted(turn) => effects.extend(self.reverted(&turn)),
            Event::RevertFailed(error) => {
                if self.revert_failed() {
                    effects.push(Effect::Warn(t!(
                        "agent-chat-revert-failed",
                        error = redact(&error)
                    )));
                }
            }
            Event::SessionTitle(title) => self.titled(title),
            Event::RenameFailed(error) => effects.push(Effect::Warn(t!(
                "agent-session-rename-local",
                agent = self.backend.name(),
                error = redact(&error)
            ))),
            Event::AuthenticationRequired(input) => self.require_login(input),
            Event::SignedOut => self.signed_out_fault(),
            Event::IncompatibleSession => self.protocol_failure(t!("agent-acp-incompatible")),
            Event::MessageTooLarge => self.protocol_failure(t!("agent-acp-too-large")),
            Event::Ready { model } => {
                self.flow.opening = false;
                self.can_revert = false;
                self.model = Some(model).filter(|m| !m.is_empty());
            }
            Event::OpenFailed(_) | Event::WindowsSandboxNotConfigured => {
                // 打开面板时自动续的会话续不上（多半是 Codex 预先建好、没问过问题、没写进文件
                // 的）：忘掉它，另起一段，用户不用管。用户自己选的会话续不上时照旧停下，
                // 不把问题发到别的会话里。
                let talked = (self.entries.iter())
                    .any(|e| matches!(e.kind, EntryKind::User | EntryKind::Agent));
                let stale = (self.links.worker.is_none()
                    && self.session.is_none()
                    && self.flow.auto_resume
                    && !talked)
                    .then(|| self.flow.resume.take())
                    .flatten();
                let paused = !self.flow.automatic();
                self.stop();
                if let Some(id) = stale {
                    self.flow.auto_resume = false;
                    self.links = Default::default();
                    if !paused {
                        self.flow.deliver();
                    }
                    effects.push(Effect::Forget(self.backend, id));
                    self.push(EntryKind::Note, t!("agent-chat-resume-lost"));
                    effects.push(Effect::StartFresh);
                    return effects;
                }
                self.flow.failed = true;
                let message = if let Event::OpenFailed(error) = event {
                    t!("agent-chat-open-failed", error = redact(&error))
                } else {
                    t!("agent-side-windows-sandbox").to_owned()
                };
                let message = self.open_error(message);
                self.push(EntryKind::Error, message);
            }
            Event::InputRejected { input, error } => self.rejected(input, &error),
            Event::Proposal { id, text, done } => self.propose(&id, &text, done),
            Event::Commands(commands) => {
                self.commands = Some((self.backend, commands));
                if self.dynamic_options() {
                    effects.push(Effect::ModelsChanged);
                }
            }
            Event::Models(models) => {
                self.fresh_models(models);
                effects.push(Effect::ModelsChanged);
            }
            Event::PlanMode(supported) => effects.extend(self.plan_mode_known(supported)),
            Event::Mode(mode) => self.agent_mode = Some(mode),
            Event::ConfiguredAccess(access) => self.configured = Some(access),
            Event::Effort(effort) => self.agent_effort = Some(effort),
            Event::TurnStarted => {
                self.flow.begin_turn();
                self.watch_turn();
            }
            Event::Text(text) => self.append_answer(&text),
            Event::Thinking(text) => self.think(&text),
            Event::ThinkingDone => self.thought(),
            Event::Question(question) if self.side => self.skip_side_question(&question),
            Event::Question(question) => self.ask_user(question),
            Event::Resolved(id) => self.resolve_request(&id),
            Event::Compaction(done) => {
                if done {
                    self.links.reminded = false;
                    self.forget_answer_ids();
                }
                self.push(
                    EntryKind::Note,
                    if done && self.dynamic_options() {
                        // 它在下次回答时才报压缩后的用量。
                        t!("agent-chat-compacted-later")
                    } else if done {
                        t!("agent-chat-compacted")
                    } else {
                        t!("agent-chat-compacting")
                    },
                );
            }
            Event::Review { done, text } => {
                let label = if done {
                    t!("agent-chat-review-ended")
                } else {
                    t!("agent-chat-review-started")
                };
                self.push(EntryKind::Note, label.to_owned());
                if !text.is_empty() {
                    if done {
                        self.append_answer(&text);
                        self.push(EntryKind::Note, String::new());
                    } else {
                        self.push(EntryKind::Note, text);
                    }
                }
            }
            Event::Hint(text) => self.push(EntryKind::Note, text),
            Event::ModelRerouted(model) => {
                self.push(EntryKind::Note, t!("agent-chat-rerouted", model = model))
            }
            Event::McpStartupFailed(server) => self.push(
                EntryKind::Note,
                t!("agent-chat-mcp-failed", server = server),
            ),
            Event::HostToolCall {
                id,
                name,
                arguments,
            } => self.host_call(id, name, arguments),
            Event::ElicitationUnsupported => {
                self.push(EntryKind::Note, t!("agent-chat-elicitation-unsupported"))
            }
            Event::SecretSkipped => self.push(EntryKind::Note, t!("agent-chat-secret-skipped")),
            Event::ApprovalUnsupported => {
                self.push(EntryKind::Note, t!("agent-chat-approval-unsupported"));
            }
            // 下一段回答另起：中间可能隔着工具。
            Event::MessageDone => self.push(EntryKind::Note, String::new()),
            Event::ToolActivity {
                id,
                action,
                outcome,
            } => self.tool_activity(id, action, outcome),
            Event::CommandDelta { id, delta } => {
                self.background_delta(&id, &delta);
                self.command_delta(&id, &delta);
            }
            Event::CommandDone {
                command,
                exit,
                status,
                output,
            } => self.tool_activity(
                String::new(),
                alula_agent::chat::ToolAction::Command(command),
                Some(alula_agent::chat::ToolOutcome {
                    exit,
                    status,
                    output,
                }),
            ),
            Event::Step { text, ok, output } => self.step_done(text, ok, &output),
            Event::Files(changes) => {
                self.files_changed(&changes);
                effects.push(Effect::ChangesRecorded);
            }
            Event::Approval(approval) if self.side => self.refuse_side_approval(&approval),
            Event::Approval(approval) => self.approvals.push_back(approval),
            Event::TurnDone { status, error } => {
                if status == "completed" && error.is_none() {
                    self.limit_cleared();
                }
                self.finish_turn_commands();
                self.clear_turn_requests();
                self.finish_turn(&status);
                match (status.as_str(), error) {
                    ("interrupted", _) if self.dynamic_options() => {
                        self.push(EntryKind::Note, t!("agent-acp-stopped"))
                    }
                    ("failed", None) if self.dynamic_options() => {
                        self.push(EntryKind::Error, t!("agent-chat-failed"))
                    }
                    ("interrupted", _) => self.push(EntryKind::Note, t!("agent-chat-interrupted")),
                    (_, Some(error)) => {
                        let error = redact(&error);
                        // Codex 出错时先说一遍，这一轮结束再说一遍。
                        if !self.fault_said(&error) {
                            let message = t!("agent-chat-turn-failed", error = error);
                            self.push(EntryKind::Error, message);
                        }
                    }
                    _ => {}
                }
                // 标题和最后用过的时刻。
                if self.session.is_some() {
                    effects.push(Effect::Remember(None));
                }
            }
            Event::Retrying(error) => {
                let agent = self.backend.name();
                let message = t!("agent-chat-retrying", agent = agent, error = redact(&error));
                effects.push(Effect::Flash(message));
            }
            Event::Error(error) => {
                let message = t!(
                    "agent-chat-error",
                    agent = self.backend.name(),
                    error = redact(&error)
                );
                self.push(EntryKind::Error, self.open_error(message));
            }
            Event::Plan(plan) => self.set_plan(plan),
            Event::Background(update) => self.background_update(update),
            Event::SubAgentDetail(id, detail) => self.agent_detail(&id, detail),
            Event::SubAgent { id, title, done } => self.agent_run(id, title, done),
            // 列会话时另外去读，见 `records`。
            Event::Sessions(_) | Event::SessionDeleted | Event::SessionChanged => {}
            // 对话还在时续上的会话：消息已经在对话里了。
            Event::History(past) if self.entries.is_empty() || self.flow.restore_history => {
                self.links.positions.clear();
                self.flow.restore_history = false;
                // 从记录并入时，冲突提示可能先于历史到达。
                let notes = (self.links.worker.is_some() && self.no_talk())
                    .then(|| std::mem::take(&mut self.entries));
                self.restore(past);
                if let Some(notes) = notes {
                    self.entries.extend(notes);
                }
                if let Some(note) = self.after_history.take() {
                    self.push(EntryKind::Note, note);
                }
                effects.push(Effect::Follow);
            }
            Event::History(_) => {}
            Event::Session(id) => {
                if let Some(source) = &self.flow.fork_source {
                    if id == *source || id.is_empty() {
                        self.stop();
                        self.flow.failed = true;
                        self.push(EntryKind::Error, t!("agent-fork-no-id"));
                        return effects;
                    }
                    // 分叉已经有历史，Codex 先报编号再送来各轮。
                    if self.session.is_none() {
                        self.session = Some(id);
                        effects.push(Effect::Remember(None));
                        return effects;
                    }
                }
                // 续上的会话换了编号：记录接替原来那条。
                let old = (self.session.replace(id.clone()))
                    .or_else(|| self.flow.resume.clone())
                    .filter(|old| *old != id);
                if self.backend == Backend::Claude {
                    self.links.previous.extend(old.clone());
                }
                if old.is_some() {
                    self.context = None;
                }
                // 预先启动、还没问过问题的会话不记：Codex 要等第一个问题才把会话写进文件，
                // 记下来以后续不上。问过以后这一轮结束时再记。
                let asked = self.entries.iter().any(|e| e.kind == EntryKind::User);
                if asked || old.is_some() || self.links.worker.is_some() || self.links.leads {
                    effects.push(Effect::Remember(old));
                }
            }
            Event::ModeChanged(mode) => {
                if self.mode_changed(mode) {
                    effects.push(Effect::ChoicesChanged);
                }
            }
            Event::RateLimit(limit) => {
                let now = super::saved::now();
                self.push(EntryKind::Note, super::plan::limit_text(&limit, now));
                self.limit_reached(&limit);
            }
            Event::Exited(error) => {
                self.links.stopped = true;
                self.flow.failed = self.flow.opening;
                // 还没建立会话就退出了（例如要续上的会话已经不在）：忘掉记下的会话，免得每次打开
                // 面板都续不上。续上以后才意外退出的留着，下次接着续。
                if !self.resumed_once()
                    && self.links.worker.is_none()
                    && !self.links.note_failed
                    && self.session.is_none()
                    && let Some(id) = self.flow.resume.clone()
                {
                    if self.links.leads {
                        self.links = Default::default();
                        self.flow.resume = None;
                    }
                    // 没有「重试」可点的（Claude），下一个问题另起一段。
                    if !self.flow.failed {
                        self.flow.resume = None;
                    }
                    effects.push(Effect::Forget(self.backend, id));
                }
                let agent = self.backend.name();
                self.stop();
                let note = match error {
                    Some(error) => t!(
                        "agent-chat-exited-with",
                        agent = agent,
                        error = redact(&error)
                    ),
                    None => t!("agent-chat-exited", agent = agent),
                };
                if self.pending_fork().is_some() {
                    self.flow.failed = true;
                    self.push(EntryKind::Error, self.open_error(note));
                } else {
                    self.push(EntryKind::Note, note);
                }
            }
        }
        // 只留有内容的说明：「一条回答说完了」时加的空段是分隔。
        if let [.., a, b] = &self.entries[..]
            && a.text.is_empty()
            && b.text.is_empty()
        {
            self.entries.pop();
        }
        if let Some(fault) = fault {
            self.raise_fault(fault);
        }
        if self.side {
            // 追问不留记录，也不动用户选的各项。
            effects.retain(|effect| {
                !matches!(
                    effect,
                    Effect::Remember(_) | Effect::Forget(..) | Effect::ChoicesChanged
                )
            });
        }
        effects
    }

    /// 这一轮从什么时候开始的；不在回答时为 `None`。
    pub fn turn_started(&self) -> Option<Instant> {
        self.flow.started
    }

    /// 答复最前面的审批，返回是否交给了 Agent。
    pub fn approve(&mut self, decision: Decision) -> bool {
        if !self
            .approvals
            .front()
            .is_some_and(|a| a.decisions.contains(&decision))
        {
            return false;
        }
        let Some(approval) = self.approvals.pop_front() else {
            return false;
        };
        self.cards_changed();
        if matches!(
            approval.what,
            alula_agent::chat::ApprovalKind::Delegation { .. }
        ) {
            self.confirm_call(&approval.id, decision);
            return true;
        }
        if matches!(approval.what, alula_agent::chat::ApprovalKind::Setup { .. }) {
            self.answer_setup(decision == Decision::Allow);
            return true;
        }
        if !self
            .chat
            .as_ref()
            .is_some_and(|s| s.approve(&approval.id, decision))
        {
            return false;
        }
        if approval.what == alula_agent::chat::ApprovalKind::Plan {
            self.push(EntryKind::Note, super::plan::approved_text(decision));
            return true;
        }
        let result = match (decision, approval.remember) {
            (Decision::Deny, _) => t!("agent-chat-declined"),
            (Decision::Cancel, _) => t!("agent-chat-turn-cancelled"),
            (Decision::AllowAndRemember, Remember::Session) => t!("agent-chat-allowed-session"),
            (Decision::AllowAndRemember, _) => t!("agent-chat-allowed-always"),
            (Decision::Allow, _) => t!("agent-chat-allowed"),
        };
        let what = approval_text(&approval.what);
        // 允许改的文件改完以后另有工具块，这里只记一句。
        self.push(EntryKind::Note, format!("{what} · {result}"));
        true
    }
}

#[cfg(any(test, feature = "test-support"))]
impl Session {
    /// 测试用：排上一条只有文字的消息。
    pub fn queue_for_test(&mut self, text: &str) {
        let input = vec![alula_agent::chat::Input::Text(text.into())];
        self.flow.enqueue(text.into(), input);
    }

    /// 测试用：在对话末尾加一段。
    pub fn push_for_test(&mut self, kind: EntryKind, text: &str) {
        self.push(kind, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_change_the_session_and_only_ask_the_window_for_the_rest() {
        let mut chat = Session::default();
        // 还没问过问题（预先启动）：不记。
        assert!(chat.apply(Event::Session("s0".into())).is_empty());
        chat.session = None;
        chat.push(EntryKind::User, "问");
        assert!(chat.apply(Event::TurnStarted).is_empty());
        assert!(chat.busy());
        assert!(chat.apply(Event::Text("好".into())).is_empty());
        let id = Event::Session("s1".into());
        assert_eq!(chat.apply(id), [Effect::Remember(None)]);
        let done = Event::TurnDone {
            status: "completed".into(),
            error: None,
        };
        assert_eq!(chat.apply(done), [Effect::Remember(None)]);
        assert!(!chat.busy());
        assert_eq!(chat.entries[1].text, "好");
        assert!(chat.entries[1].took.is_some());
        let retry = chat.apply(Event::Retrying("503".into()));
        assert!(matches!(&retry[..], [Effect::Flash(text)] if text.contains("503")));
    }

    #[test]
    fn an_agent_that_exits_before_opening_a_session_is_forgotten() {
        let mut chat = Session::default();
        assert!(chat.apply(Event::Exited(None)).is_empty(), "没有要续的");
        chat.flow.resume = Some("old".into());
        let forget = Effect::Forget(Backend::Claude, "old".into());
        assert_eq!(chat.apply(Event::Exited(None)), [forget]);
        chat.session = Some("s1".into());
        assert!(chat.apply(Event::Exited(None)).is_empty());
        assert_eq!(chat.session.as_deref(), Some("s1"), "can be resumed");
    }

    #[test]
    fn a_resumed_session_that_gets_a_new_id_replaces_its_record() {
        let mut chat = Session::default();
        chat.flow.resume = Some("old".into());
        let replaced = chat.apply(Event::Session("new".into()));
        assert_eq!(replaced, [Effect::Remember(Some("old".into()))]);
        let again = chat.apply(Event::Session("new".into()));
        assert!(again.is_empty(), "没问过问题、也没接替谁：不用再记");
    }

    #[test]
    fn missing_windows_sandbox_keeps_the_follow_up_for_retry() {
        let mut chat = Session {
            backend: Backend::Codex,
            side: true,
            ..Session::default()
        };
        chat.flow.opening = true;
        chat.flow.begin_turn();
        chat.queue_for_test("why");
        assert!(chat.busy());
        assert!(chat.apply(Event::WindowsSandboxNotConfigured).is_empty());
        assert!(!chat.busy() && !chat.flow.opening && chat.flow.failed);
        assert_eq!(chat.unseen, Some(true));
        assert_eq!(chat.flow.waiting_for_test(), ["why"]);
        let error = chat.entries.last().unwrap();
        assert_eq!(error.kind, EntryKind::Error);
        assert_eq!(error.text, t!("agent-side-windows-sandbox"));
        assert!(error.text.contains("Codex") && error.text.contains("Claude"));
    }

    #[test]
    fn an_automatic_resume_that_fails_is_forgotten_and_a_new_session_starts() {
        let mut chat = Session::default();
        chat.flow.resume = Some("gone".into());
        chat.flow.auto_resume = true;
        chat.queue_for_test("问");
        let effects = chat.apply(Event::OpenFailed("no rollout found".into()));
        assert_eq!(
            effects,
            [
                Effect::Forget(Backend::Claude, "gone".into()),
                Effect::StartFresh
            ]
        );
        assert!(!chat.flow.failed && chat.flow.resume.is_none());
        assert_eq!(chat.entries.last().map(|e| e.kind), Some(EntryKind::Note));

        // 用户自己选的：照旧停下，记着要续的会话。
        let mut chat = Session::default();
        chat.flow.resume = Some("picked".into());
        assert!(chat.apply(Event::OpenFailed("x".into())).is_empty());
        assert!(chat.flow.failed);
        assert_eq!(chat.flow.resume.as_deref(), Some("picked"));
    }

    #[test]
    fn the_title_is_the_first_question_or_the_saved_one() {
        let mut chat = Session::default();
        assert_eq!(chat.title(), None);
        chat.saved_title = Some("记下的".into());
        assert_eq!(chat.title().as_deref(), Some("记下的"));
        chat.push(EntryKind::User, "第一行\n第二行");
        assert_eq!(chat.title().as_deref(), Some("第一行"));
    }

    #[test]
    fn changed_files_are_resolved_against_the_directory_of_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut chat = Session {
            dir: dir.path().to_path_buf(),
            ..Session::default()
        };
        let change = alula_agent::chat::FileChange {
            path: "a.txt".into(),
            kind: "update".into(),
            original: Some("one".into()),
            written: None,
            diff: "@@ -1 +1 @@\n-one\n+two".into(),
        };
        let effects = chat.apply(Event::Files(vec![change]));
        assert_eq!(effects, [Effect::ChangesRecorded]);
        assert_eq!(chat.changes[0].path, dir.path().join("a.txt"));
        let tool = chat.entries[0].tool.as_ref().unwrap();
        assert!(tool.title.ends_with(" a.txt"), "{}", tool.title);
    }
}

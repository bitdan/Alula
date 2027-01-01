//! 「会话」总览：各窗口和停放着的 Agent 会话、终端里报告状态的 Agent。侧栏的「会话」视图把它们和
//! 聊过的会话按项目列在一起（各行见 [`list`]，绘制在 `winc_app::view::agent_tasks`）。
//!
//! 一个窗口看不到别的窗口，所以由 `winc_app::winc` 在每个事件处理完后把各处的会话汇总成
//! [`Overview`] 放进 [`AgentHub`]；窗口里点了什么（打开某段会话、答复审批、跳到终端）也先记在
//! Hub 上，由它交给会话现在的主人去做（见 `winc_app::winc::agents`）。
//!
//! 会话在获得焦点的窗口里显示过，就算看过：「出错」「已完成」回到「空闲」。

use std::path::PathBuf;

use std::time::Instant;

use alula_agent::chat::{ApprovalKind, Backend, Decision};
use winc_i18n::t;

use super::chat::remote::Card;
use super::chat::{EntryKind, Record, Session, approval_card};
use super::hub::AgentHub;
use super::hub::NoticeKind;

/// 跨窗口转发的消息，只加入草稿。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForwardContent {
    /// 原文。
    Text(String),
    /// 本机附件。
    File(PathBuf),
}

/// 窗口在本进程里的编号，由界面给；这里只用来分清是不是同一个窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub u32);

/// 会话的状态，要紧的排在前面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TaskState {
    /// 有审批或问题没答。
    Asking,
    /// 上一轮失败、启动失败或意外退出，还没看过。
    Failed,
    /// 正在建工作树。
    Preparing,
    /// 正在回答。
    Running,
    /// 一轮答完，还没看过。
    Done,
    /// 其他。
    Idle,
}

impl TaskRow {
    /// 列表里显示的状态。
    pub fn state_label(&self) -> &'static str {
        if self.integrating {
            t!("agent-task-integrating")
        } else {
            self.state.label()
        }
    }
}

impl TaskState {
    /// 列表里显示的字。
    pub fn label(self) -> &'static str {
        match self {
            TaskState::Asking => t!("agent-tasks-asking"),
            TaskState::Failed => t!("agent-tasks-failed"),
            TaskState::Preparing => t!("agent-tasks-preparing"),
            TaskState::Running => t!("agent-tasks-running"),
            TaskState::Done => t!("agent-tasks-done"),
            TaskState::Idle => t!("agent-tasks-idle"),
        }
    }
}

impl Session {
    /// 在总览里的状态。
    pub fn task_state(&self) -> TaskState {
        if self.integrating() {
            TaskState::Running
        } else if self.asking() {
            TaskState::Asking
        } else if self.unseen == Some(true) || self.setup_state() == Some(SetupState::Stuck) {
            TaskState::Failed
        } else if self.prep.is_some() {
            TaskState::Preparing
        } else if self.busy() || self.worker_running() {
            TaskState::Running
        } else if self.unseen == Some(false) {
            TaskState::Done
        } else {
            TaskState::Idle
        }
    }

    /// 还没有对话：是空的，或者只有启动时的提示和报错。停放时输入框里留着字的算有。
    pub(crate) fn no_talk(&self) -> bool {
        let only_notes =
            (self.entries.iter()).all(|e| matches!(e.kind, EntryKind::Note | EntryKind::Error));
        only_notes && (self.entries.is_empty() || self.draft.is_none())
    }

    /// 列在总览里、也给手机看；还没有对话、也没在做什么的不列，追问也不列。
    pub fn listed(&self) -> bool {
        let blank = self.no_talk()
            && !self.active()
            && self.prep.is_none()
            && self.record_id().is_none()
            && self.links.worker.is_none()
            && self.pending_fork().is_none();
        !self.side && !blank
    }

    /// 总览里的一行。
    pub fn task_row(&self, window: Option<WindowId>) -> Option<TaskRow> {
        self.listed().then(|| self.row(window))
    }

    /// 列成一行；追问只在它自己的窗口里这样列。
    pub fn row(&self, window: Option<WindowId>) -> TaskRow {
        TaskRow {
            id: self.id,
            integration_idle: self.integration_idle(),
            integrating: self.integrating(),
            worker: self.links.worker.clone(),
            window,
            dir: self.dir.clone(),
            access: self.access(),
            carrying: self.carrying.is_some(),
            title: self
                .title()
                .unwrap_or_else(|| t!("agent-chat-title-new").to_owned()),
            branch: self.task.as_ref().map(|t| t.branch.clone()),
            base: self.task.as_ref().map(|t| t.base.clone()),
            repo: self.task.as_ref().map(|t| t.repo.clone()),
            backend: self.backend,
            settings: Box::new(self.fork_settings()),
            session: self.record_id().map(str::to_owned),
            state: self.task_state(),
            since: self.worker_started().or_else(|| self.turn_started()),
            touched: self.touched,
            brief: self.brief(),
            card: self.task_card(),
        }
    }

    /// 「总览」里的卡片：最前面的审批或问题。
    fn task_card(&self) -> Option<TaskCard> {
        let Some(approval) = self.approvals.front() else {
            let asking = self.questions.front()?;
            let item = asking.question.items.get(asking.step)?;
            return Some(TaskCard {
                caption: t!("agent-overview-ask-question"),
                text: item.question.clone(),
                request: None,
            });
        };
        let whole = match &approval.what {
            ApprovalKind::Command { .. }
            | ApprovalKind::Files { .. }
            | ApprovalKind::Permissions { .. } => true,
            // 说明不完整的要到会话里看。
            ApprovalKind::Tool { detail, .. } => !detail.ends_with('…'),
            _ => false,
        };
        let plain = [Decision::Allow, Decision::Deny];
        let whole = whole && plain.iter().all(|d| approval.decisions.contains(d));
        let (caption, text) = approval_card(&approval.what);
        Some(TaskCard {
            caption,
            text,
            request: self.approval_card().filter(|_| whole),
        })
    }
}

/// 总览里一段会话。
#[derive(Debug, Clone, PartialEq)]
pub struct TaskRow {
    /// 指挥会话和侧栏共用的执行进度。
    pub integration_idle: bool,
    /// 正在并入或清理。
    pub integrating: bool,
    /// 是执行者时，它的任务。
    pub worker: Option<Box<super::chat::lead::Worker>>,
    /// 会话的编号。
    pub id: u64,
    /// 正在看它的窗口；停放着时为 `None`。
    pub window: Option<WindowId>,
    /// 会话的目录。
    pub dir: PathBuf,
    /// 显示的标题。
    pub title: String,
    /// 工作树任务的分支。
    pub branch: Option<String>,
    /// 工作树任务从哪个分支建的；从分离的提交建的是 `HEAD`。
    pub base: Option<String>,
    /// 工作树任务的仓库。
    pub repo: Option<PathBuf>,
    /// 哪个 Agent。
    pub backend: Backend,
    /// 分叉时沿用的设置。
    pub settings: Box<alula_agent::chat::Settings>,
    /// 现在实际生效的权限有多宽；不知道时为 `None`。
    pub access: Option<alula_agent::chat::Access>,
    /// 正在读它的对话，准备换 Agent。
    pub carrying: bool,
    /// Agent 的会话编号，正要续上的也算。
    pub session: Option<String>,
    /// 现在的状态。
    pub state: TaskState,
    /// 这一轮从什么时候开始的（运行中时）。
    pub since: Option<Instant>,
    /// 最近一次对话活动的 Unix 秒。
    pub touched: Option<u64>,
    /// 列表里的一行进展，见 `chat::brief`。
    pub brief: Option<alula_remote::Brief>,
    /// 等着答复的，最前面的一个。
    pub card: Option<TaskCard>,
}

/// 总览卡片上的审批。
#[derive(Debug, Clone, PartialEq)]
pub struct TaskCard {
    /// 想做什么，一句话。
    pub caption: &'static str,
    /// 命令、文件或问题的全文。
    pub text: String,
    /// 能在卡片上直接允许、拒绝时，是哪个审批；别的要打开会话再答。
    pub request: Option<Card>,
}

/// 终端里报告状态（OSC 7501）的 Agent。
#[derive(Debug, Clone, PartialEq)]
pub struct TermRow {
    /// 终端在哪个窗口。
    pub window: WindowId,
    /// 终端标签的编号。
    pub tab: u16,
    /// 终端的目录。
    pub dir: PathBuf,
    /// 终端标签的标题。
    pub title: String,
    /// 它报告的状态。
    pub state: TaskState,
}

/// 各处的会话，汇总好的。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overview {
    /// 开着的和停放着的会话。
    pub sessions: Vec<TaskRow>,
    /// 终端里的 Agent。
    pub terminals: Vec<TermRow>,
}

/// 只有画出了运行中的用时才安排下一次整秒刷新。
pub fn elapsed_deadline(now: Instant, start: Option<Instant>) -> Option<Instant> {
    let start = start?;
    Some(start + std::time::Duration::from_secs(now.saturating_duration_since(start).as_secs() + 1))
}

impl Overview {
    /// 等用户处理的个数（图标上的数字）。
    pub fn asking(&self) -> usize {
        let sessions = self
            .sessions
            .iter()
            .filter(|r| r.state == TaskState::Asking);
        let terminals = self
            .terminals
            .iter()
            .filter(|r| r.state == TaskState::Asking);
        sessions.count() + terminals.count()
    }

    /// 按状态排，状态相同时最近的在前。
    fn sort(&mut self) {
        self.sessions
            .sort_by(|a, b| a.state.cmp(&b.state).then(b.touched.cmp(&a.touched)));
        self.terminals.sort_by_key(|r| r.state);
    }
}

/// 窗口里点了会话列表上的东西，交给会话的主人去做。
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs, reason = "各字段是什么写在每一项的说明里")]
pub enum TaskAction {
    /// 用户看过一个 Issue 以后，在新工作树里开始处理它，见 `issues`。
    StartIssue(Box<crate::issues::Order>),
    /// 用户看过以后，把 PR 的检查或评审意见交给一段会话，见 `pulls::handoff`。
    HandOver {
        to: crate::pulls::handoff::Addressee,
        handoff: Box<crate::pulls::handoff::Handoff>,
    },
    /// 将消息加入目标会话的草稿。
    Forward {
        id: u64,
        dir: PathBuf,
        content: ForwardContent,
        since: Instant,
    },
    /// 在开着目录的窗口里显示会话 `id`（没有这样的窗口时新开一个）。
    Show { id: u64, dir: PathBuf },
    /// 答复会话 `id` 卡片上的审批。
    Answer {
        id: u64,
        card: Card,
        decision: Decision,
    },
    /// 切到窗口 `window` 的终端标签 `tab`。
    Terminal { window: WindowId, tab: u16 },
    /// 停下会话 `id` 正在回答的这一轮。
    Stop { id: u64 },
    /// 结束会话 `id` 的进程，对话留着（移除工作树之前）。
    Release { id: u64 },
    /// 里面的会话都结束了，由窗口 `window` 接着移除工作树 `dir`，`branch`、`snapshot` 是要一起删的分支。
    RemoveTree {
        window: WindowId,
        dir: PathBuf,
        branch: Option<String>,
        snapshot: Option<winc_editor::git::SnapshotBranch>,
    },
    /// 在开着工作树 `dir` 的窗口里和分支 `base` 比较，`snapshot` 时 `base` 是基准快照的提交号；
    /// `since` 是什么时候点的。
    Compare {
        dir: PathBuf,
        base: String,
        snapshot: bool,
        since: Instant,
    },
    /// 会话 `id` 改名；空的是改回第一个问题。
    Rename { id: u64, name: String },
    /// 在开着它的目录的窗口里续上只有记录的会话 `record`；`since` 是什么时候点的。
    Resume { record: Box<Record>, since: Instant },
    /// 交给工作目录所在的窗口分叉。
    Fork {
        source: Box<super::chat::fork::Source>,
        since: Instant,
    },
}

impl AgentHub {
    /// 换上新的汇总，返回是否变了。
    pub fn set_overview(&mut self, mut overview: Overview) -> bool {
        overview.sessions.extend(self.parked_rows());
        overview.sort();
        if overview == self.overview {
            return false;
        }
        self.overview = overview;
        true
    }

    fn parked_rows(&self) -> Vec<TaskRow> {
        self.parked().filter_map(|s| s.task_row(None)).collect()
    }

    /// 现在的汇总。
    pub fn overview(&self) -> &Overview {
        &self.overview
    }

    /// 记下窗口要做的事。
    pub fn push_action(&mut self, action: TaskAction) {
        // 只记最后一次要显示的：前面没来得及显示的不用再显示。
        if matches!(action, TaskAction::Show { .. }) {
            self.actions
                .retain(|a| !matches!(a, TaskAction::Show { .. }));
        }
        self.actions.push(action);
    }

    /// 取走窗口要做的事。
    pub fn take_actions(&mut self) -> Vec<TaskAction> {
        std::mem::take(&mut self.actions)
    }

    /// 对停放着的会话 `id` 做 `f`。
    pub fn with_parked(&mut self, id: u64, f: impl FnOnce(&mut Session)) {
        if let Some(session) = self.parked_mut().find(|s| s.id == id) {
            f(session);
        }
    }
}

/// 通知里的标题最多显示多少个字。
const NEWS_NAME_LIMIT: usize = 40;

impl Session {
    /// 通知里怎么称呼这段会话：和列表里一样的标题，压成一行、太长时截短；没有标题时是目录名。
    fn news_name(&self) -> String {
        let title = self.title().unwrap_or_default();
        let line = title.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            return winc_editor::display_name(&self.dir).into_owned();
        }
        if line.chars().count() <= NEWS_NAME_LIMIT {
            return line;
        }
        let short: String = line.chars().take(NEWS_NAME_LIMIT - 1).collect();
        format!("{}…", short.trim_end())
    }

    /// 状态从 `before` 变成了要用户知道的（等你处理、出错、答完了）时，要说的话。
    /// 追问不打扰用户。
    pub fn news_since(&self, before: TaskState) -> Option<(NoticeKind, String)> {
        let now = self.task_state();
        if now == before || self.side {
            return None;
        }
        let agent = self.backend.name();
        let name = self.news_name();
        match now {
            TaskState::Asking => Some((
                NoticeKind::Warning,
                t!("agent-chat-parked-asks", agent = agent, name = name),
            )),
            TaskState::Failed => Some((
                NoticeKind::Error,
                t!("agent-chat-parked-failed", agent = agent, name = name),
            )),
            TaskState::Done => Some((
                NoticeKind::Info,
                t!("agent-chat-parked-done", agent = agent, name = name),
            )),
            TaskState::Running | TaskState::Preparing | TaskState::Idle => None,
        }
    }

    /// 结束进程，对话留着。
    pub fn release(&mut self) {
        self.links.stopped = true;
        if self.chat.is_some() {
            self.stop();
        }
        // 正在运行的准备命令占着工作树；终止后停在「重试 / 跳过」。
        if let Some(prep) = &self.prep {
            prep.interrupt();
        }
    }

    /// 停下正在回答的这一轮，排着的问题先不发。返回是否有东西停下了。
    pub fn interrupt_turn(&mut self) -> bool {
        if self.stop_asking_setup() {
            return true;
        }
        self.mark_interrupted();
        if self.worker_running()
            && let Some(prep) = &mut self.prep
        {
            prep.stopping = true;
            prep.stop.0.cancel();
            self.push(EntryKind::Note, t!("agent-chat-interrupted"));
            self.flow.drop_waiting();
            self.end_worker("interrupted during preparation");
            return true;
        }
        if self.worker_running() && self.flow.opening {
            self.stop();
            self.flow.drop_waiting();
            return true;
        }
        self.cancel_calls();
        self.flow.pause();
        if let Some(chat) = &self.chat
            && chat.busy()
        {
            chat.interrupt();
            self.clear_turn_requests();
            return true;
        }
        false
    }
}

pub mod archive;
pub(crate) mod consent;
pub mod delete;
pub mod list;
mod reuse;
pub use reuse::recorded_tree;
pub mod new;
pub mod new_by_phone;
pub mod remove;
pub mod setup;

pub use delete::DeleteTarget;
pub use delete::change_error;
pub use list::{DeviceLine, Line, LineKey, LiveLine, Page, SavedLine};
pub use new::TreeJob;
pub use new::{Prep, Prepared, TaskInfo, branch_name};
pub use new_by_phone::{NoTree, PhoneTree};
pub use remove::Removing;
pub use remove::delete_tree_branch;
pub use setup::SetupState;
#[cfg(any(test, feature = "test-support"))]
pub use setup::Step;
pub use setup::{Setup, SetupApprovals};

#[cfg(test)]
mod tests;

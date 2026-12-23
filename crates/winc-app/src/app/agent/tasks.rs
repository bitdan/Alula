//! 「会话」总览：各窗口和停放着的 Agent 会话、终端里报告状态的 Agent。侧栏的「会话」视图把它们和
//! 聊过的会话按项目列在一起（各行见 [`list`]，绘制在 `crate::view::agent_tasks`）。
//!
//! 一个窗口看不到别的窗口，所以由 `crate::winc` 在每个事件处理完后把各处的会话汇总成
//! [`Overview`] 放进 [`AgentHub`]；窗口里点了什么（打开某段会话、答复审批、跳到终端）也先记在
//! Hub 上，由它交给会话现在的主人去做（见 `crate::winc::agents`）。
//!
//! 会话在获得焦点的窗口里显示过，就算看过：「出错」「已完成」回到「空闲」。

use std::path::{Path, PathBuf};
use std::time::Instant;

use winc_agent::chat::{ApprovalKind, Backend, Decision};
use winc_i18n::t;

use super::chat::{EntryKind, Record, Session, approval_text};
use super::hub::AgentHub;
use crate::app::agent::{AgentFocus, AgentHover, AgentNotice};
use crate::app::lifecycle::notice::NoticeKind;
use crate::app::{App, Focus, Hover, NoticeAction};
use crate::winc::WindowKey;

/// 会话的状态，要紧的排在前面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum TaskState {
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
    pub(crate) fn state_label(&self) -> &'static str {
        if self.integrating {
            t!("agent-task-integrating")
        } else {
            self.state.label()
        }
    }
}

impl TaskState {
    /// 列表里显示的字。
    pub(crate) fn label(self) -> &'static str {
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
    pub(crate) fn task_state(&self) -> TaskState {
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
    pub(in crate::app::agent) fn no_talk(&self) -> bool {
        let only_notes =
            (self.entries.iter()).all(|e| matches!(e.kind, EntryKind::Note | EntryKind::Error));
        only_notes && (self.entries.is_empty() || self.draft.is_none())
    }

    /// 总览里的一行；还没有对话、也没在做什么的不列，追问也不列。
    fn task_row(&self, window: Option<WindowKey>) -> Option<TaskRow> {
        if self.side
            || self.no_talk()
                && !self.active()
                && self.prep.is_none()
                && self.record_id().is_none()
                && self.links.worker.is_none()
                && self.pending_fork().is_none()
        {
            return None;
        }
        Some(self.row(window))
    }

    /// 列成一行；追问只在它自己的窗口里这样列。
    pub(super) fn row(&self, window: Option<WindowKey>) -> TaskRow {
        let card = (self.approvals.front())
            .filter(|a| {
                matches!(
                    a.what,
                    ApprovalKind::Command { .. } | ApprovalKind::Files { .. }
                ) && a.decisions.contains(&Decision::Allow)
                    && a.decisions.contains(&Decision::Deny)
            })
            .map(|a| TaskCard {
                text: approval_text(&a.what),
                cards: self.cards,
            });
        TaskRow {
            id: self.id,
            integration_idle: self.integration_idle(),
            integrating: self.integrating(),
            worker: self.links.worker.clone(),
            window,
            dir: self.dir.clone(),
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
            card,
        }
    }
}

/// 总览里一段会话。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TaskRow {
    /// 指挥会话和侧栏共用的执行进度。
    pub(in crate::app::agent) integration_idle: bool,
    pub integrating: bool,
    pub(in crate::app::agent) worker: Option<Box<super::chat::lead::Worker>>,
    /// 会话的编号。
    pub id: u64,
    /// 正在看它的窗口；停放着时为 `None`。
    pub window: Option<WindowKey>,
    pub dir: PathBuf,
    pub title: String,
    /// 工作树任务的分支。
    pub branch: Option<String>,
    /// 工作树任务从哪个分支建的；从分离的提交建的是 `HEAD`。
    pub base: Option<String>,
    /// 工作树任务的仓库。
    pub repo: Option<PathBuf>,
    pub backend: Backend,
    pub settings: Box<winc_agent::chat::Settings>,
    /// Agent 的会话编号，正要续上的也算。
    pub session: Option<String>,
    pub state: TaskState,
    /// 这一轮从什么时候开始的（运行中时）。
    pub since: Option<Instant>,
    pub touched: Option<Instant>,
    /// 能在卡片上直接答复的审批（运行命令、改文件）。
    pub card: Option<TaskCard>,
}

/// 总览卡片上的审批。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskCard {
    /// 要做的事，一句话。
    pub text: String,
    /// 会话的 `cards`：答复时还是它，才是卡片上画的那个审批。
    pub cards: u64,
}

/// 终端里报告状态（OSC 7501）的 Agent。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TermRow {
    pub window: WindowKey,
    /// 终端标签的编号。
    pub tab: u16,
    pub dir: PathBuf,
    pub title: String,
    pub state: TaskState,
}

/// 各处的会话，汇总好的。
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Overview {
    pub sessions: Vec<TaskRow>,
    pub terminals: Vec<TermRow>,
}

/// 只有画出了运行中的用时才安排下一次整秒刷新。
fn elapsed_deadline(now: Instant, start: Option<Instant>) -> Option<Instant> {
    let start = start?;
    Some(start + std::time::Duration::from_secs(now.saturating_duration_since(start).as_secs() + 1))
}

impl App {
    /// 侧栏和对话共用窗口的唤醒时间，取最早的一个。
    pub(crate) fn watch_elapsed(&mut self, start: Option<Instant>) {
        if let Some(at) = elapsed_deadline(Instant::now(), start) {
            self.agent.elapsed_at = Some(self.agent.elapsed_at.map_or(at, |old| old.min(at)));
        }
    }

    /// 画出了「正在回答」的动画：不久后重画。节拍比屏幕刷新慢得多，长时间回答也不费电。
    pub(crate) fn watch_working(&mut self) {
        let at = Instant::now() + std::time::Duration::from_millis(120);
        self.agent.elapsed_at = Some(self.agent.elapsed_at.map_or(at, |old| old.min(at)));
    }
}

impl Overview {
    /// 等用户处理的个数（图标上的数字）。
    pub(crate) fn asking(&self) -> usize {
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
pub(crate) enum TaskAction {
    /// 在开着目录的窗口里显示会话 `id`（没有这样的窗口时新开一个）。
    Show { id: u64, dir: PathBuf },
    /// 答复会话 `id` 卡片上的审批，`cards` 见 [`TaskCard::cards`]。
    Answer {
        id: u64,
        cards: u64,
        decision: Decision,
    },
    /// 切到窗口 `window` 的终端标签 `tab`。
    Terminal { window: WindowKey, tab: u16 },
    /// 停下会话 `id` 正在回答的这一轮。
    Stop { id: u64 },
    /// 结束会话 `id` 的进程，对话留着（移除工作树之前）。
    Release { id: u64 },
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
    pub(crate) fn set_overview(&mut self, mut overview: Overview) -> bool {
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
    pub(crate) fn overview(&self) -> &Overview {
        &self.overview
    }

    /// 记下窗口要做的事。
    pub(crate) fn push_action(&mut self, action: TaskAction) {
        // 只记最后一次要显示的：前面没来得及显示的不用再显示。
        if matches!(action, TaskAction::Show { .. }) {
            self.actions
                .retain(|a| !matches!(a, TaskAction::Show { .. }));
        }
        self.actions.push(action);
    }

    /// 取走窗口要做的事。
    pub(crate) fn take_actions(&mut self) -> Vec<TaskAction> {
        std::mem::take(&mut self.actions)
    }

    /// 对停放着的会话 `id` 做 `f`。
    pub(crate) fn with_parked(&mut self, id: u64, f: impl FnOnce(&mut Session)) {
        if let Some(session) = self.parked_mut().find(|s| s.id == id) {
            f(session);
        }
    }

    /// 停放着的会话 `id` 卡片上的审批：还是 `cards` 那个时答复。返回是否答复了。
    pub(crate) fn answer(&mut self, id: u64, cards: u64, decision: Decision) -> bool {
        self.parked_mut()
            .find(|s| s.id == id)
            .is_some_and(|s| s.answer_card(cards, decision))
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
    pub(crate) fn news_since(&self, before: TaskState) -> Option<(NoticeKind, String)> {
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
    pub(crate) fn release(&mut self) {
        self.links.stopped = true;
        if self.chat.is_some() {
            self.stop();
        }
        // 正在运行的准备命令占着工作树；终止后停在「重试 / 跳过」。
        if let Some(prep) = &self.prep {
            prep.interrupt();
        }
    }

    /// 停下正在回答的这一轮，排着的问题先不发。
    pub(crate) fn interrupt_turn(&mut self) {
        self.mark_interrupted();
        if self.worker_running()
            && let Some(prep) = &mut self.prep
        {
            prep.stopping = true;
            prep.stop.0.cancel();
            self.push(EntryKind::Note, t!("agent-chat-interrupted"));
            self.flow.drop_waiting();
            self.end_worker("interrupted during preparation");
            return;
        }
        if self.worker_running() && self.flow.opening {
            self.stop();
            self.flow.drop_waiting();
            return;
        }
        self.cancel_calls();
        self.flow.pause();
        if let Some(chat) = &self.chat
            && chat.busy()
        {
            chat.interrupt();
            self.clear_turn_requests();
        }
    }

    /// 答复卡片上的审批，还是 `cards` 那个时。返回是否答复了。
    pub(crate) fn answer_card(&mut self, cards: u64, decision: Decision) -> bool {
        if self
            .approvals
            .front()
            .is_some_and(|a| matches!(a.what, ApprovalKind::Delegation { .. }))
            || self.cards != cards
            || self.approvals.is_empty()
        {
            return false;
        }
        self.approve(decision);
        self.send_waiting();
        true
    }
}

/// 侧栏「会话」视图上能点的地方。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TaskHit {
    /// 「新会话」。
    New,
    Cli,
    /// 列表里的一行。
    Line(Line),
    /// 卡片上的「允许」「拒绝」。
    Answer(TaskRow, Decision),
}

/// 侧栏「会话」视图在一个窗口里的显示状态。
#[derive(Debug, Default)]
pub(crate) struct TasksView {
    /// 上一帧画出的可点的地方。
    pub hits: Vec<(cpui_render::Rect, TaskHit)>,
    /// 列表的滚动量（逻辑像素）。
    pub scroll: f32,
    /// 上一帧列表的区域（滚轮用）。
    pub area: Option<cpui_render::Rect>,
    /// 搜索框。
    pub search: crate::field::TextField,
    /// 键盘移到的那一行。
    pub cursor: Option<LineKey>,
    /// 下一次画的时候把 `cursor` 那一行滚进来。
    pub reveal: bool,
    /// 用户展开或收起过的项目。
    folds: Vec<(String, bool)>,
    archive_folds: Vec<(String, bool)>,
    pub(super) page: Page,
    /// 只有记录的会话。
    pub(super) records: super::chat::records::Records,
    /// 正在移除的任务工作树。
    removal: remove::Removal,
}

impl App {
    /// 侧栏有「会话」视图：`agent.enabled` 开着时。
    pub(crate) fn agent_tasks_view(&self) -> Option<winc_layout::SidebarView> {
        self.agent_wanted()
            .then_some(winc_layout::SidebarView::Tasks)
    }

    /// 「会话」视图正在显示。
    pub(crate) fn agent_tasks_shown(&self) -> bool {
        self.panels.sidebar.view == winc_layout::SidebarView::Tasks
            && self.layout.sidebar.right() > 0.0
    }

    /// 侧栏开着，是「会话」视图（可能正在展开，还没画出来）。
    pub(in crate::app) fn agent_sessions_open(&self) -> bool {
        self.panels.sidebar.visible && self.panels.sidebar.view == winc_layout::SidebarView::Tasks
    }

    /// 等用户处理的个数（「会话」图标上的点）。
    pub(crate) fn agent_tasks_asking(&self) -> usize {
        self.link.shared.agents.borrow().overview().asking()
    }

    /// 打开侧栏的「会话」视图。
    pub(crate) fn show_agent_tasks(&mut self) {
        self.agent.tasks.records.forget_read();
        if !self.panels.sidebar.visible {
            self.set_sidebar(true);
        }
        self.set_sidebar_view(winc_layout::SidebarView::Tasks);
        self.request_redraw();
    }

    /// 打开「会话」视图，焦点放进搜索框。
    pub(in crate::app::agent) fn find_agent_sessions(&mut self) {
        self.show_agent_tasks();
        self.set_focus(Focus::Agent(AgentFocus::Sessions));
        self.agent.tasks.search.select_all();
        self.request_redraw();
    }

    /// 在「会话」视图里按下：返回是否处理了。
    pub(crate) fn click_agent_tasks(&mut self, x: f32, y: f32) -> bool {
        if !self.agent_tasks_shown() || !self.agent.tasks.area.is_some_and(|a| a.contains(x, y)) {
            return false;
        }
        if self.field_at(x, y) == Some(Focus::Agent(AgentFocus::Sessions)) {
            self.set_focus(Focus::Agent(AgentFocus::Sessions));
            self.click_field(x, y);
            self.request_redraw();
            return true;
        }
        let hit = (self.agent.tasks.hits.iter())
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone());
        match hit {
            Some(TaskHit::New) => {
                self.reset_session_page();
                self.new_agent_task()
            }
            Some(TaskHit::Cli) => self.open_cli_sessions(),
            Some(TaskHit::Answer(row, decision)) => self.answer_agent_task(&row, decision),
            Some(TaskHit::Line(line)) => {
                self.agent.tasks.cursor = None;
                self.open_agent_line(&line);
            }
            None => {}
        }
        self.request_redraw();
        true
    }

    /// 打开列表里的一行：会话在右边打开，标题之类的展开或收起。
    pub(crate) fn open_agent_line(&mut self, line: &Line) {
        match line {
            Line::Live(live) => self.open_agent_task(&live.row),
            Line::Terminal { row, .. } => self.open_agent_terminal(row),
            Line::Saved(saved) => self.open_saved_session(&saved.record),
            Line::Archived(..) => {
                self.agent.tasks.page = Page::Archived;
                self.set_focus(Focus::Agent(AgentFocus::Sessions));
                self.session_search_changed();
            }
            Line::Back(_) => {
                self.agent.tasks.page = Page::Sessions;
                self.session_search_changed();
            }
            Line::Pinned(_) | Line::Agent { .. } => {}
            // 搜索时总是展开的。
            Line::Project { key, open, .. } if self.agent.tasks.search.text().trim().is_empty() => {
                let tasks = &mut self.agent.tasks;
                let folds = if tasks.page == Page::Archived {
                    &mut tasks.archive_folds
                } else {
                    &mut tasks.folds
                };
                folds.retain(|(k, _)| k != key);
                folds.push((key.clone(), !*open));
            }
            Line::Project { .. } | Line::Asking(_) | Line::Hint(_) | Line::Empty(_) => {}
        }
        self.request_redraw();
    }

    /// 鼠标在「会话」视图的列表上：会在别的窗口打开的行有提示。
    pub(in crate::app) fn agent_tasks_hover(&self, x: f32, y: f32) -> Option<Hover> {
        if !self.agent_tasks_shown() || !self.agent.tasks.area.is_some_and(|a| a.contains(x, y)) {
            return None;
        }
        let hit = (self.agent.tasks.hits.iter()).position(|(rect, _)| rect.contains(x, y));
        let tip = hit.filter(|&at| match &self.agent.tasks.hits[at].1 {
            TaskHit::Cli => true,
            TaskHit::Line(line) => line.elsewhere().is_some(),
            _ => false,
        });
        Some(tip.map_or(Hover::None, |at| Hover::Agent(AgentHover::Elsewhere(at))))
    }

    /// 命令行入口和跨窗口会话的提示。
    pub(crate) fn agent_elsewhere_tip(&self, index: usize) -> Option<(cpui_render::Rect, String)> {
        let (rect, hit) = self.agent.tasks.hits.get(index)?;
        if matches!(hit, TaskHit::Cli) {
            return Some((*rect, t!("agent-sessions-cli").into()));
        }
        let TaskHit::Line(line) = hit else {
            return None;
        };
        let dir = line.elsewhere()?;
        let name = winc_editor::display_name(&dir).into_owned();
        Some((*rect, t!("agent-sessions-elsewhere", name = name)))
    }

    pub(super) fn reset_session_page(&mut self) {
        let tasks = &mut self.agent.tasks;
        tasks.page = Page::Sessions;
        tasks.scroll = 0.0;
        tasks.cursor = None;
        tasks.search.set_text("");
    }

    /// 搜索框里的字变了：从头列起，键盘停在找到的第一段上。
    pub(in crate::app) fn session_search_changed(&mut self) {
        self.refresh_agent_records();
        let searching = !self.agent.tasks.search.text().trim().is_empty();
        let first = (self.agent_session_lines().iter())
            .find(|line| searching && (line.is_session() || matches!(line, Line::Archived(..))))
            .and_then(Line::key);
        self.agent.tasks.cursor = first;
        self.agent.tasks.scroll = 0.0;
    }

    /// 搜索框里 ↑ ↓ 移动，Enter 打开，Esc 依次清空搜索词、返回会话、回到编辑区。
    /// 其余按键交给输入框处理。
    pub(in crate::app) fn on_key_session_search(
        &mut self,
        event: &winit::event::KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        if !self.session_search_key(&event.logical_key) {
            self.on_key_field(event, base, cmd);
        }
    }

    /// 会话搜索框自己处理的键，返回是否处理了。
    pub(super) fn session_search_key(&mut self, key: &winit::keyboard::Key) -> bool {
        use winit::keyboard::{Key, NamedKey};
        match key {
            Key::Named(NamedKey::ArrowDown) => self.move_session_cursor(true),
            Key::Named(NamedKey::ArrowUp) => self.move_session_cursor(false),
            Key::Named(NamedKey::Enter) => {
                self.refresh_agent_records();
                let lines = self.agent_session_lines();
                let cursor = self.agent.tasks.cursor.clone();
                let line = lines.iter().find(|l| cursor.is_some() && l.key() == cursor);
                if let Some(line) = line {
                    self.open_agent_line(line);
                }
            }
            Key::Named(NamedKey::Escape) if !self.agent.tasks.search.text().is_empty() => {
                self.edit_field(|f| {
                    f.set_text("");
                    true
                });
            }
            Key::Named(NamedKey::Escape) if self.agent.tasks.page != Page::Sessions => {
                self.reset_session_page()
            }
            Key::Named(NamedKey::Escape) => {
                self.agent.tasks.cursor = None;
                self.set_focus(Focus::Editor);
            }
            _ => return false,
        }
        self.request_redraw();
        true
    }

    /// 键盘在列表里移动一行，到头时绕回去。
    fn move_session_cursor(&mut self, down: bool) {
        self.refresh_agent_records();
        let keys: Vec<LineKey> = (self.agent_session_lines().iter())
            .filter_map(Line::key)
            .collect();
        let tasks = &mut self.agent.tasks;
        let at = keys.iter().position(|k| Some(k) == tasks.cursor.as_ref());
        let n = keys.len();
        let next = match at {
            Some(at) if down => (at + 1) % n,
            Some(at) => (at + n - 1) % n,
            None if down => 0,
            None => n.saturating_sub(1),
        };
        tasks.cursor = keys.into_iter().nth(next);
        tasks.reveal = true;
    }

    /// 滚轮在「会话」视图上：滚动列表，返回是否处理了。
    pub(crate) fn agent_tasks_wheel(
        &mut self,
        (x, y): (f32, f32),
        delta: winit::event::MouseScrollDelta,
    ) -> bool {
        if !self.agent_tasks_shown() || !self.agent.tasks.area.is_some_and(|a| a.contains(x, y)) {
            return false;
        }
        let dy = match delta {
            winit::event::MouseScrollDelta::LineDelta(_, lines) => -lines * 3.0 * 20.0,
            winit::event::MouseScrollDelta::PixelDelta(p) => {
                let scale = (self.frame.renderer.as_ref()).map_or(1.0, |r| r.scale());
                -(p.y as f32) / scale
            }
        };
        self.agent.tasks.scroll = (self.agent.tasks.scroll + dy).max(0.0);
        self.request_redraw();
        true
    }

    /// 「新会话」：新开一段，打开聊天等用户写问题。在当前目录还是新工作树做，在输入框下面选。
    pub(crate) fn new_agent_task(&mut self) {
        self.sync_agent_folder();
        self.load_agent_saved();
        self.new_agent_session();
        self.open_agent_chat();
        self.request_redraw();
    }

    /// 本窗口的会话在总览里的一行。
    pub(crate) fn agent_task_row(&self) -> Option<TaskRow> {
        self.agent.chat.task_row(self.link.key)
    }

    /// 本窗口终端里报告状态的 Agent。
    pub(crate) fn agent_terminal_rows(&self) -> Vec<TermRow> {
        let Some(window) = self.link.key else {
            return Vec::new();
        };
        let dir = self.agent_cwd();
        (self.terminal.tabs.iter())
            .filter_map(|tab| {
                use winc_pty::protocol::StatusState;
                let state = match tab.status.as_ref()?.state {
                    StatusState::Blocked => TaskState::Asking,
                    StatusState::Error if !tab.status_seen => TaskState::Failed,
                    StatusState::Working => TaskState::Running,
                    StatusState::Done if !tab.status_seen => TaskState::Done,
                    _ => TaskState::Idle,
                };
                Some(TermRow {
                    window,
                    tab: tab.id,
                    dir: dir.clone(),
                    title: tab.status_text().unwrap_or_else(|| tab.label().to_owned()),
                    state,
                })
            })
            .collect()
    }

    /// 本窗口的会话正被看着：窗口在前台、聊天标签显示着。看过以后「出错」「已完成」回到「空闲」。
    pub(crate) fn mark_agent_seen(&mut self) {
        if self.window.focused && self.agent_chat_shown() {
            self.agent.chat.unseen = None;
        }
    }

    /// 点了列表里的会话 `row`：在本窗口里能显示就显示，否则交给开着那个目录的窗口。
    pub(crate) fn open_agent_task(&mut self, row: &TaskRow) {
        let here = match row.window {
            Some(window) => Some(window) == self.link.key,
            None => winc_editor::same_folder(&row.dir, &self.agent_cwd()),
        };
        if here {
            self.show_agent_task(row.id);
            return;
        }
        let action = TaskAction::Show {
            id: row.id,
            dir: row.dir.clone(),
        };
        self.link.shared.agents.borrow_mut().push_action(action);
        let request = crate::winc::Request::NewWindow(Some(row.dir.clone()));
        self.link.shared.request(request);
    }

    /// 在本窗口显示会话 `id`：正在看的就打开聊天，停放着的就接回来。返回是否找到了它。
    pub(crate) fn show_agent_task(&mut self, id: u64) -> bool {
        if self.agent.chat.id != id {
            let parked = self.link.shared.agents.borrow_mut().take_id(id);
            let Some(session) = parked else {
                return false;
            };
            self.show_agent_session(session);
        } else if !self.agent.chat.side
            && let Some(id) = self.agent.chat.record_id()
        {
            super::chat::saved::opened(self.agent.chat.backend, id);
        }
        self.open_agent_chat();
        true
    }

    /// 在列表的卡片上答复会话 `row` 的审批。
    pub(crate) fn answer_agent_task(&mut self, row: &TaskRow, decision: Decision) {
        let Some(card) = &row.card else {
            return;
        };
        if self.agent.chat.id == row.id {
            self.agent.chat.answer_card(card.cards, decision);
            self.request_redraw();
            return;
        }
        let action = TaskAction::Answer {
            id: row.id,
            cards: card.cards,
            decision,
        };
        self.link.shared.agents.borrow_mut().push_action(action);
    }

    /// 点了列表里的终端 `row`：切到那个窗口的那个标签。
    pub(crate) fn open_agent_terminal(&mut self, row: &TermRow) {
        if Some(row.window) == self.link.key {
            self.show_terminal_by_id(row.tab);
            return;
        }
        let action = TaskAction::Terminal {
            window: row.window,
            tab: row.tab,
        };
        self.link.shared.agents.borrow_mut().push_action(action);
        self.link
            .shared
            .request(crate::winc::Request::Focus(row.window, None));
    }

    /// 切到编号为 `id` 的终端标签。
    pub(crate) fn show_terminal_by_id(&mut self, id: u16) {
        if let Some(index) = self.terminal.tabs.iter().position(|t| t.id == id) {
            self.focus_terminal_number(index);
            self.request_redraw();
        }
    }

    /// 会话 `id` 有要用户知道的事（`news`）：没在看着它时提示，带「查看」；窗口不在前台时
    /// 让任务栏图标闪一下。
    pub(crate) fn tell_agent_news(&mut self, id: u64, (kind, text): (NoticeKind, String)) {
        let watching = self.agent.chat.id == id && self.agent_chat_shown();
        if watching && self.window.focused {
            return;
        }
        self.notify_with(kind, text, NoticeAction::Agent(AgentNotice::Show(id)));
        if !self.window.focused
            && let Some(window) = &self.window.handle
        {
            window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }
    }

    /// 提示条上的「查看」：显示会话 `id`。
    pub(crate) fn show_agent_news(&mut self, id: u64) {
        if self.agent.chat.id == id {
            self.open_agent_chat();
            return;
        }
        let row = (self.link.shared.agents.borrow().overview().sessions.iter())
            .find(|r| r.id == id)
            .cloned();
        if let Some(row) = row {
            self.open_agent_task(&row);
        }
    }

    /// 窗口在看着 `dir` 吗（总览把「显示某段会话」交给这样的窗口）。
    pub(crate) fn shows_agent_dir(&self, dir: &Path) -> bool {
        winc_editor::same_folder(&self.agent_cwd(), dir) && self.editor.root().is_some()
    }
}

mod archive;
mod delete;
pub(super) mod list;
mod menu;
mod new;
mod remove;
mod setup;

pub use delete::DeleteTarget;
pub(in crate::app::agent) use delete::change_error;
pub(crate) use list::{Line, LineKey, LiveLine, Page, SavedLine};
pub use menu::TaskCommand;
pub(crate) use menu::{COMPARE_WAIT, Removing};
pub(crate) use new::{Prep, Prepared, TaskInfo, branch_name, wake_session};
pub(in crate::app) use remove::delete_tree_branch;
#[cfg(test)]
pub(in crate::app::agent) use setup::Step;
pub(crate) use setup::{SetupAnswer, SetupState};

#[cfg(test)]
mod tests;

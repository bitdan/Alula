//! 「会话」视图在一个窗口里的显示状态和操作。

use crate::app::agent::chat::Record;
use crate::app::agent::chat::remote::Op;
use crate::app::agent::hub::NoticeKind;
use std::path::Path;
use std::time::Instant;

use alula_agent::chat::Decision;
use winc_i18n::t;

use super::{
    Line, LineKey, Page, TaskAction, TaskRow, TaskState, TermRow, elapsed_deadline, remove,
};
use crate::app::agent::{AgentFocus, AgentHover, AgentNotice, chat};
use crate::app::{App, Focus, Hover, NoticeAction};

impl App {
    /// 侧栏和对话共用窗口的唤醒时间，取最早的一个。
    pub(crate) fn watch_elapsed(&mut self, start: Option<Instant>) {
        if let Some(at) = elapsed_deadline(Instant::now(), start) {
            self.agent.elapsed_at = Some(self.agent.elapsed_at.map_or(at, |old| old.min(at)));
        }
    }

    /// 画出了「几分钟前」，`secs` 是已经过去的秒数：到下一次变化时重画。一天以上的不用等。
    pub(crate) fn watch_ago(&mut self, secs: u64) {
        let step = match secs {
            0..3600 => 60,
            3600..86_400 => 3600,
            _ => return,
        };
        let at = Instant::now() + std::time::Duration::from_secs(step - secs % step);
        self.agent.elapsed_at = Some(self.agent.elapsed_at.map_or(at, |old| old.min(at)));
    }

    /// 画出了「正在回答」的动画：不久后重画。节拍比屏幕刷新慢得多，长时间回答也不费电。
    pub(crate) fn watch_working(&mut self) {
        let at = Instant::now() + std::time::Duration::from_millis(120);
        self.agent.elapsed_at = Some(self.agent.elapsed_at.map_or(at, |old| old.min(at)));
    }
}

/// 侧栏「会话」视图上能点的地方。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TaskHit {
    /// 「新会话」。
    New,
    /// 「从 Issue 新建」，见 `agent::issues`。
    Issue,
    Cli,
    /// 「互传」，见 `agent::transfer`。
    Transfer,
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
    pub(super) folds: Vec<(String, bool)>,
    pub(super) archive_folds: Vec<(String, bool)>,
    pub(in crate::app::agent) page: Page,
    /// 只有记录的会话。
    pub(in crate::app::agent) records: chat::records::Records,
    /// 悬停出来的 PR 卡片，见 [`super::pulls`]。
    pub pull_card: Option<super::PullCard>,
    /// 测试里不打开浏览器，只记下网址。
    #[cfg(test)]
    pub(in crate::app::agent) opened_pull: Option<String>,
    /// 正在移除的任务工作树。
    pub(super) removal: remove::Removal,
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
            Some(TaskHit::Issue) => self.open_issue_panel(),
            Some(TaskHit::Cli) => self.open_cli_sessions(),
            Some(TaskHit::Transfer) => self.open_transfer_panel(),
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
        if let Some(at) = hit
            && let TaskHit::Line(line) = &self.agent.tasks.hits[at].1
            && !line.pulls().is_empty()
        {
            return Some(Hover::Agent(AgentHover::Pulls(at)));
        }
        let tip = hit.filter(|&at| match &self.agent.tasks.hits[at].1 {
            TaskHit::Issue | TaskHit::Cli => true,
            TaskHit::Line(line) => line.elsewhere().is_some(),
            _ => false,
        });
        Some(tip.map_or(Hover::None, |at| Hover::Agent(AgentHover::Elsewhere(at))))
    }

    /// Issue 和命令行入口、跨窗口会话的提示。
    pub(crate) fn agent_elsewhere_tip(&self, index: usize) -> Option<(cpui_render::Rect, String)> {
        let (rect, hit) = self.agent.tasks.hits.get(index)?;
        if matches!(hit, TaskHit::Issue) {
            return Some((*rect, t!("agent-issue-new").into()));
        }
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

    pub(in crate::app::agent) fn reset_session_page(&mut self) {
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
    pub(in crate::app::agent) fn session_search_key(&mut self, key: &winit::keyboard::Key) -> bool {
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
        self.agent.tasks.pull_card = None;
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
        self.agent.chat.get().task_row(self.agent_window())
    }

    /// 本窗口终端里报告状态的 Agent。
    pub(crate) fn agent_terminal_rows(&self) -> Vec<TermRow> {
        let Some(window) = self.agent_window() else {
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
            self.agent.chat.get_mut().unseen = None;
        }
    }

    /// 点了列表里的会话 `row`：在本窗口里能显示就显示，否则交给正在看它的、或开着那个目录的窗口。
    pub(crate) fn open_agent_task(&mut self, row: &TaskRow) {
        let here = match row.window {
            Some(window) => Some(window) == self.agent_window(),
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
        let request = match row.window {
            Some(window) => crate::winc::Request::Focus(window.into(), None),
            None => crate::winc::Request::NewWindow(Some(row.dir.clone())),
        };
        self.link.shared.request(request);
    }

    /// 别的窗口正在看的 `record`。
    pub(in crate::app::agent) fn shown_elsewhere(&self, record: &Record) -> Option<TaskRow> {
        let hub = self.link.shared.agents.borrow();
        let mut rows = hub.overview().sessions.iter();
        rows.find(|r| r.window.is_some() && r.window != self.agent_window() && r.matches(record))
            .cloned()
    }

    /// 在本窗口显示会话 `id`：正在看的就打开聊天，停放着的就接回来。返回是否找到了它。
    pub(crate) fn show_agent_task(&mut self, id: u64) -> bool {
        if self.agent.chat.get().id != id {
            let parked = self.link.shared.agents.borrow_mut().take_id(id);
            let Some(session) = parked else {
                return false;
            };
            self.show_agent_session(session);
        } else if !self.agent.chat.get().side
            && let Some(id) = self.agent.chat.get().record_id()
        {
            chat::saved::opened(self.agent.chat.get().backend, id);
        }
        self.open_agent_chat();
        true
    }

    /// 在列表的卡片上答复会话 `row` 的审批。
    pub(crate) fn answer_agent_task(&mut self, row: &TaskRow, decision: Decision) {
        let Some(card) = &row.card else {
            return;
        };
        let card = card.request.clone();
        if self.agent.chat.get().id == row.id {
            // 已经答过、换成了别的请求时不答，列表会跟着刷新。
            let _ = self.run_agent_op_by_id(Op::Approve { card, decision }, None);
            return;
        }
        let action = TaskAction::Answer {
            id: row.id,
            card,
            decision,
        };
        self.link.shared.agents.borrow_mut().push_action(action);
    }

    /// 点了列表里的终端 `row`：切到那个窗口的那个标签。
    pub(crate) fn open_agent_terminal(&mut self, row: &TermRow) {
        if Some(row.window) == self.agent_window() {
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
            .request(crate::winc::Request::Focus(row.window.into(), None));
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
        let watching = self.agent.chat.get().id == id && self.agent_chat_shown();
        if watching && self.window.focused {
            return;
        }
        self.notify_with(
            kind.into(),
            text,
            NoticeAction::Agent(AgentNotice::Show(id)),
        );
        if !self.window.focused
            && let Some(window) = &self.window.handle
        {
            window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }
    }

    /// 提示条上的「查看」：显示会话 `id`。
    pub(crate) fn show_agent_news(&mut self, id: u64) {
        if self.agent.chat.get().id == id {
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

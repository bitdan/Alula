//! 会话菜单自己的状态和动作：搜索词以外的（只看本项目还是全部项目、滚动、「更多」里各 Agent 自己
//! 的记录），以及每一行的右键菜单。各行怎么来见 `switch`，画在 `view::agent_chat::sessions`。
//!
//! 菜单默认只列在这里聊过的会话。「更多」里一行一个 Agent，点了才去读它自己存的会话（包括在命令行
//! 里聊的），在后台读，见 [`winc_agent::sessions`]。

use std::cell::Cell;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Instant;

use winc_agent::chat::{Backend, SessionInfo};
use winc_i18n::t;

use super::saved::{self, Record};
use super::switch::SwitchTo;
use super::{ChatHit, MenuKind};
use crate::app::agent::tasks::TaskAction;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::{App, NoticeKind, UserEvent};

/// 会话菜单的状态，菜单关了也留着。
#[derive(Debug, Default)]
pub(crate) struct Picker {
    /// 列全部项目的会话，而不只是本项目的。
    pub all: bool,
    /// 滚动量（逻辑像素），画的时候按内容收紧。
    pub scroll: Cell<f32>,
    /// 下一次画的时候把键盘所在的那一行滚进来。
    pub reveal: Cell<bool>,
    /// 「更多」里展开了的 Agent。
    pub own: Vec<(Backend, Own)>,
}

/// 一个 Agent 自己的会话记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Own {
    /// 正在读。
    Loading,
    /// 读到了。
    Listed(Vec<SessionInfo>),
    /// 没读出来。
    Failed(ErrorKind),
}

impl Picker {
    /// 打开菜单时从头开始；看哪些项目不变。
    pub(super) fn reset(&mut self) {
        self.scroll.set(0.0);
        self.reveal.set(false);
        self.own.clear();
    }

    /// `backend` 自己的记录；没展开时为 `None`。
    pub(super) fn own(&self, backend: Backend) -> Option<&Own> {
        self.own.iter().find(|(b, _)| *b == backend).map(|(_, o)| o)
    }
}

/// 右键菜单作用的会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionTarget {
    /// 开着的（编号）。
    Open(u64),
    /// 只有记录的：Agent 和它的会话编号。
    Saved(Backend, String),
}

/// 会话的右键菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionCommand {
    Rename,
    Remove,
}

impl SessionCommand {
    pub(crate) fn label(self) -> &'static str {
        match self {
            SessionCommand::Rename => t!("agent-task-menu-rename"),
            SessionCommand::Remove => t!("agent-session-menu-remove"),
        }
    }
}

impl App {
    /// 打开聊天和会话菜单（「任务」视图底下的「历史会话」）。
    pub(in crate::app::agent) fn open_agent_history(&mut self) {
        self.open_agent_chat();
        let open = (self.agent.view.menu.as_ref()).is_some_and(|m| m.kind == MenuKind::Sessions);
        if !self.agent_chat_shown() || open {
            return;
        }
        // 面板可能还没画过：菜单画的时候自己找标题按钮的位置。
        let anchor = self
            .agent_hit_rect(ChatHit::Menu(MenuKind::Sessions))
            .unwrap_or(cpui_render::Rect::new(0.0, 0.0, 0.0, 0.0));
        self.toggle_agent_menu(MenuKind::Sessions, anchor);
    }

    /// 点了「本项目 / 全部项目」。
    pub(super) fn toggle_agent_session_scope(&mut self) {
        let picker = &mut self.agent.view.picker;
        picker.all = !picker.all;
        picker.scroll.set(0.0);
        if let Some(menu) = self.agent.view.menu.as_mut() {
            menu.cursor = None;
        }
        self.refresh_agent_menu();
        self.request_redraw();
    }

    /// 会话或上下文菜单上滚动了 `dy`；鼠标不在菜单上时返回假。
    pub(super) fn scroll_agent_menu(&mut self, (x, y): (f32, f32), dy: f32) -> bool {
        let over = (self.agent.view.hits.iter())
            .any(|(rect, hit)| *hit == ChatHit::MenuBody && rect.contains(x, y));
        if over {
            let view = &self.agent.view;
            let scroll = match view.menu.as_ref().map(|m| m.kind) {
                Some(MenuKind::Context) => &view.context.scroll,
                Some(MenuKind::Sessions) => &view.picker.scroll,
                _ => return false,
            };
            scroll.set((scroll.get() + dy).max(0.0));
            self.request_redraw();
        }
        over
    }

    /// 点了「更多」里的 `backend`：展开着时收起，否则去读它自己的记录。
    pub(super) fn toggle_agent_own(&mut self, backend: Backend) {
        let picker = &mut self.agent.view.picker;
        if picker.own(backend).is_some() {
            picker.own.retain(|(b, _)| *b != backend);
            self.refresh_agent_menu();
            self.request_redraw();
            return;
        }
        picker.own.push((backend, Own::Loading));
        let dir = self.agent_cwd();
        let program = self.agent_program(backend);
        if let Some(proxy) = self.link.proxy.clone() {
            winc_editor::background::spawn_blocking(move || {
                let list = winc_agent::sessions::list(backend, &dir, program.as_deref())
                    .map_err(|e| e.kind());
                let _ = proxy.send_event(UserEvent::AgentSessionsListed(backend, dir, list));
            });
        }
        self.refresh_agent_menu();
        self.request_redraw();
    }

    /// 目录 `dir` 下 `backend` 自己的会话读到了；已经收起或换了目录的不要。
    pub(crate) fn agent_sessions_listed(
        &mut self,
        backend: Backend,
        dir: &Path,
        list: Result<Vec<SessionInfo>, ErrorKind>,
    ) {
        if dir != self.agent_cwd() {
            return;
        }
        let own = &mut self.agent.view.picker.own;
        let Some((_, waiting)) =
            (own.iter_mut()).find(|(b, own)| *b == backend && *own == Own::Loading)
        else {
            return;
        };
        *waiting = list.map_or_else(Own::Failed, Own::Listed);
        self.refresh_agent_sessions_menu();
    }

    /// 续上别的项目的会话 `record`：交给开着那个目录的窗口，没有时新开一个。
    pub(super) fn open_record_elsewhere(&mut self, record: Record) {
        let dir = PathBuf::from(&record.dir);
        if !winc_backend::fs::is_dir(&dir) {
            let name = winc_editor::display_name(&dir).into_owned();
            self.notify(
                NoticeKind::Warning,
                t!("agent-sessions-dir-gone", name = name),
            );
            return;
        }
        let action = TaskAction::Resume {
            record,
            since: Instant::now(),
        };
        self.link.shared.agents.borrow_mut().push_action(action);
        let request = crate::winc::Request::NewWindow(Some(dir));
        self.link.shared.request(request);
    }

    /// 在本窗口续上 `record`，打开聊天。
    pub(crate) fn resume_agent_record(&mut self, record: &Record) {
        self.sync_agent_folder();
        self.load_agent_saved();
        self.open_agent_record(record.backend, &record.session, &record.title);
        self.open_agent_chat();
    }

    /// 鼠标在开着的会话菜单上。
    pub(in crate::app) fn on_agent_sessions_menu(&self, x: f32, y: f32) -> bool {
        self.agent_chat_shown()
            && (self.agent.view.hits.iter())
                .any(|(rect, hit)| *hit == ChatHit::MenuBody && rect.contains(x, y))
    }

    /// 右键点在会话菜单的一行上。
    pub(in crate::app) fn agent_session_context_target(
        &self,
        x: f32,
        y: f32,
    ) -> Option<MenuTarget> {
        let Some(ChatHit::Pick(index)) = self.agent_chat_hit(x, y) else {
            return None;
        };
        let target = match self.agent.view.switches.get(index)? {
            SwitchTo::Here => SessionTarget::Open(self.agent.chat.id),
            SwitchTo::Parked(id) => SessionTarget::Open(*id),
            SwitchTo::Elsewhere(row) => SessionTarget::Open(row.id),
            SwitchTo::Saved(r) => SessionTarget::Saved(r.backend, r.session.clone()),
            SwitchTo::Listed(_) | SwitchTo::Own(_) => return None,
        };
        Some(MenuTarget::AgentSession(target))
    }

    /// 会话菜单里一行的右键菜单。
    pub(in crate::app) fn agent_session_context_menu(
        &self,
        target: &SessionTarget,
    ) -> Vec<MenuEntry> {
        // 工作树任务走「移除任务」，连工作树一起；没做完的、正在看的先留着。
        let removable = match target {
            SessionTarget::Open(id) => {
                let hub = self.link.shared.agents.borrow();
                (hub.parked()).any(|s| s.id == *id && !s.active() && s.task.is_none())
            }
            SessionTarget::Saved(..) => true,
        };
        let item = |command, on| MenuEntry::Item(MenuCommand::AgentSession(command), on);
        vec![
            item(SessionCommand::Rename, true),
            item(SessionCommand::Remove, removable),
        ]
    }

    /// 执行会话菜单里一行的右键菜单。
    pub(in crate::app) fn run_agent_session_menu(
        &mut self,
        command: MenuCommand,
        target: SessionTarget,
    ) {
        let MenuCommand::AgentSession(command) = command else {
            return;
        };
        match (command, target) {
            (SessionCommand::Rename, SessionTarget::Open(id)) => {
                self.close_agent_menu();
                self.ask_rename_task(id);
            }
            (SessionCommand::Rename, SessionTarget::Saved(backend, id)) => {
                let shown = (self.agent.view.records.iter())
                    .find(|r| r.backend == backend && r.session == id)
                    .map(|r| r.name.clone().unwrap_or_else(|| r.title.clone()));
                self.close_agent_menu();
                let mut field = crate::app::TextField::default();
                field.set_text(shown.as_deref().unwrap_or_default());
                self.show_form_dialog(
                    crate::app::git::form::FormKind::RenameSession(backend, id),
                    field,
                    crate::layout::DialogPart::Branch,
                );
            }
            (SessionCommand::Remove, SessionTarget::Open(id)) => {
                let parked = self.link.shared.agents.borrow_mut().take_id(id);
                if let Some(session) = parked {
                    crate::app::agent::tasks::archive(session);
                }
                self.reload_agent_records();
            }
            // 只删这里的记录，Agent 自己的会话文件不动：在「更多」里还找得到。
            (SessionCommand::Remove, SessionTarget::Saved(backend, id)) => {
                saved::forget(backend, &id);
                self.reload_agent_records();
            }
        }
        self.request_redraw();
    }

    /// 只有记录的会话改名为 `name`；空的是改回第一个问题。
    pub(in crate::app) fn rename_agent_record(&mut self, backend: Backend, id: &str, name: &str) {
        let name = super::session::clean_name(name);
        saved::rename(backend, id, name);
        self.request_redraw();
    }

    fn reload_agent_records(&mut self) {
        self.load_agent_records();
        self.refresh_agent_sessions_menu();
    }
}

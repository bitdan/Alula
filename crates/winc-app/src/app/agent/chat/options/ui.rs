//! 下拉菜单的弹出、更新和选中，见 [`super`]。

use alula_agent::chat::{Backend, Capability};
use cpui_render::Rect;
use winc_i18n::t;

use super::super::acp::SessionMenus;
use super::super::{ChatHit, wording};
use super::{MenuItem, OptionKind, effort_label, mode_text};
use crate::app::App;
use crate::app::agent::AgentFocus;

/// 哪一个下拉菜单。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MenuKind {
    /// 换 Agent。
    Agent,
    /// 权限模式。
    Mode,
    /// 模型。
    Model,
    /// 思考强度：模型菜单的二级菜单。
    Effort,
    /// 顶栏的「更多」：导出对话……
    More,
    /// 换到哪个 Agent 继续、怎么带历史：「更多」的二级菜单。
    Carry,
    /// 输入框左下角的「＋」，见 `add`。
    Add,
    /// 输入框下面的「当前目录 / 新工作树」，见 `tasks::new`。
    Place,
    /// 上下文用量和压缩。
    Context,
}

/// 开着的下拉菜单。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ChatMenu {
    /// 哪一个。
    pub kind: MenuKind,
    /// 弹出它的按钮。
    pub anchor: Rect,
    /// 各项。
    pub items: Vec<MenuItem>,
    /// 没有项时显示的话（例如「正在加载模型…」）。
    pub empty: String,
    /// 列表底下的一行说明（例如「正在更新」）；没有时为空。
    pub note: String,
    /// 开着的二级菜单（思考强度、换 Agent 继续），锚在弹出它的那一行上。
    pub sub: Option<Box<ChatMenu>>,
    /// 键盘移到的那一项，见 `menu_keys`。
    pub cursor: Option<usize>,
}

impl App {
    /// 点了工具条或顶栏上弹出菜单的按钮 `kind`（位置 `anchor`）：开着的是它时关掉，否则打开。
    pub(in crate::app::agent::chat) fn toggle_agent_menu(&mut self, kind: MenuKind, anchor: Rect) {
        if self
            .agent
            .view
            .menu
            .as_ref()
            .is_some_and(|m| m.kind == kind)
        {
            self.agent.view.menu = None;
        } else {
            // 模型列表要有会话才有：先启动（只握手）。
            if kind == MenuKind::Model
                && self.agent.chat.chat.is_none()
                && !self.agent.chat.flow.failed
            {
                self.start_agent_chat(None);
            }
            if kind == MenuKind::Context {
                self.open_context_panel();
            }
            let (items, empty) = self.agent_menu_items(kind);
            let note = self.agent_menu_note(kind);
            self.agent.view.menu = Some(ChatMenu {
                kind,
                anchor,
                items,
                empty,
                note,
                sub: None,
                cursor: None,
            });
        }
        self.request_redraw();
    }

    /// 模型列表到了：开着的模型菜单跟着更新。
    pub(in crate::app::agent::chat) fn refresh_agent_menu(&mut self) {
        let Some(kind) = self.agent.view.menu.as_ref().map(|m| m.kind) else {
            return;
        };
        if !self.agent.chat.offers(kind) {
            self.agent.view.menu = None;
            return;
        }
        let (items, empty) = self.agent_menu_items(kind);
        let sub = (self.agent.view.menu.as_ref())
            .and_then(|m| m.sub.as_ref())
            .map(|s| s.kind)
            .map(|kind| self.agent_menu_items(kind));
        let note = self.agent_menu_note(kind);
        if let Some(menu) = self.agent.view.menu.as_mut() {
            menu.cursor = menu.cursor.filter(|&at| at < items.len());
            menu.items = items;
            menu.empty = empty;
            menu.note = note;
            if kind == MenuKind::Model && !self.agent.chat.offers(MenuKind::Effort) {
                menu.sub = None;
            }
            if let (Some(open), Some((items, empty))) = (menu.sub.as_mut(), sub) {
                open.items = items;
                open.empty = empty;
            }
        }
    }

    /// 菜单 `kind` 底下的说明：模型列表还是上次记下的时，注明正在向 Agent 要最新的。
    fn agent_menu_note(&self, kind: MenuKind) -> String {
        let chat = &self.agent.chat;
        if kind == MenuKind::Model
            && !chat.flow.failed
            && !chat.models_fresh
            && !chat.models.is_empty()
        {
            t!("agent-chat-models-updating", agent = chat.backend.name())
        } else {
            String::new()
        }
    }

    /// 点了菜单里弹出二级菜单的那一行（第 `index` 项）：开着时关掉，否则在旁边弹出。
    fn toggle_agent_submenu(&mut self, index: usize) {
        let anchor = self.agent_hit_rect(ChatHit::Pick(index));
        let kind = match self.agent.view.menu.as_ref().map(|m| m.kind) {
            Some(MenuKind::More) => MenuKind::Carry,
            _ => MenuKind::Effort,
        };
        let (items, empty) = self.agent_menu_items(kind);
        let Some(menu) = self.agent.view.menu.as_mut() else {
            return;
        };
        menu.sub = match (menu.sub.take(), anchor) {
            (None, Some(anchor)) => Some(Box::new(ChatMenu {
                kind,
                anchor,
                items,
                empty,
                note: String::new(),
                sub: None,
                cursor: None,
            })),
            _ => None,
        };
        self.request_redraw();
    }

    /// 菜单 `kind` 的各项，和没有项时的话。
    fn agent_menu_items(&self, kind: MenuKind) -> (Vec<MenuItem>, String) {
        let chat = &self.agent.chat;
        let item = MenuItem::new;
        if let Some(items) = chat.session_menu(kind) {
            return (items, String::new());
        }
        match kind {
            MenuKind::Agent => {
                let items = (Backend::ALL.iter())
                    .map(|&b| MenuItem {
                        icon: Some(b),
                        ..item(b.name().to_owned(), String::new(), b == chat.backend)
                    })
                    .collect();
                (items, String::new())
            }
            MenuKind::Mode => {
                let current = chat.mode();
                let mut items: Vec<MenuItem> = (chat.modes().into_iter())
                    .map(|m| {
                        let (name, detail) = mode_text(m);
                        item(name, detail, current.as_deref() == Some(m))
                    })
                    .collect();
                // Codex 不说现在的模式：不选时按它自己的配置。
                if chat.backend.supports(Capability::ConfiguredMode) {
                    let detail = t!("agent-mode-config-detail").to_owned();
                    let label = t!("agent-mode-config").to_owned();
                    items.insert(0, item(label, detail, current.is_none()));
                }
                (items, String::new())
            }
            MenuKind::Model => {
                let current = chat.model_info().map(|m| m.id.clone());
                let mut items: Vec<MenuItem> = (chat.models.iter())
                    .map(|m| {
                        let checked = current.as_deref() == Some(m.id.as_str());
                        item(
                            wording::model_name(&m.name),
                            wording::describe(&m.description),
                            checked,
                        )
                    })
                    .collect();
                // 分隔线下面：思考强度，点开二级菜单。
                if chat.has_efforts() {
                    let mut effort = item(t!("agent-chat-effort").to_owned(), String::new(), false);
                    effort.value = chat.effort().map(|e| effort_label(&e)).unwrap_or_default();
                    effort.submenu = true;
                    effort.separator = true;
                    items.push(effort);
                }
                (items, t!("agent-chat-models-loading").to_owned())
            }
            MenuKind::Effort => {
                let current = chat.effort();
                let efforts = chat
                    .model_info()
                    .map(|m| m.efforts.clone())
                    .unwrap_or_default();
                let items = (efforts.iter())
                    .map(|e| {
                        item(
                            effort_label(e),
                            String::new(),
                            current.as_deref() == Some(e),
                        )
                    })
                    .collect();
                (items, t!("agent-chat-no-efforts").to_owned())
            }
            MenuKind::More => {
                let mut items = chat.more_items();
                if chat.can_lead()
                    && !chat.links.leads
                    && let Some(item) = items.first_mut()
                    && !item.disabled
                {
                    let codex = Backend::Codex;
                    if alula_agent::launch::resolve(
                        codex.program(),
                        self.agent_program(codex).as_deref(),
                    )
                    .is_err()
                    {
                        item.disabled = true;
                        item.detail = t!("agent-sessions-missing", program = codex.program());
                    } else if matches!(
                        self.agent.tasks.records.own(codex),
                        Some(super::super::records::Own::Failed(
                            std::io::ErrorKind::PermissionDenied
                        ))
                    ) {
                        item.disabled = true;
                        item.detail = t!("agent-sessions-login").into();
                    }
                }
                (items, String::new())
            }
            MenuKind::Carry => (chat.carry_items(), String::new()),
            MenuKind::Add => (super::super::add::add_items(), String::new()),
            MenuKind::Place => (self.agent_place_items(), String::new()),
            MenuKind::Context => (Vec::new(), String::new()),
        }
    }

    /// 「当前目录 / 新工作树」菜单。
    fn agent_place_items(&self) -> Vec<MenuItem> {
        let worktree = self.agent.view.new_worktree;
        let mut detail = t!("agent-task-place-worktree-detail").to_owned();
        if self.agent_task_dirty() {
            detail = format!("{detail} {}", t!("agent-task-place-dirty"));
        }
        vec![
            MenuItem::new(
                t!("agent-task-place-here").to_owned(),
                t!("agent-task-place-here-detail").to_owned(),
                !worktree,
            ),
            MenuItem::new(t!("agent-task-place-worktree").to_owned(), detail, worktree),
        ]
    }

    /// 选了开着的菜单里的第 `index` 项。
    pub(in crate::app::agent::chat) fn pick_agent_menu(&mut self, index: usize) {
        if self
            .agent
            .view
            .menu
            .as_ref()
            .and_then(|m| m.items.get(index))
            .is_some_and(|i| i.disabled)
        {
            return;
        }
        let opens_sub = (self.agent.view.menu.as_ref())
            .and_then(|m| m.items.get(index))
            .is_some_and(|i| i.submenu);
        if opens_sub {
            self.toggle_agent_submenu(index);
            return;
        }
        let Some(menu) = self.agent.view.menu.take() else {
            return;
        };
        self.apply_agent_menu(menu.kind, index);
    }

    /// 选了二级菜单里的第 `index` 项：选好就把两级菜单一起关掉。
    pub(in crate::app::agent::chat) fn pick_agent_submenu(&mut self, index: usize) {
        let Some(sub) = self.agent.view.menu.take().and_then(|m| m.sub) else {
            return;
        };
        self.apply_agent_menu(sub.kind, index);
    }

    /// 按菜单 `kind` 的第 `index` 项改设置。
    pub(in crate::app::agent::chat) fn apply_agent_menu(&mut self, kind: MenuKind, index: usize) {
        let chat = &mut self.agent.chat;
        if chat.pick_session_option(kind, index) {
            self.request_redraw();
            return;
        }
        match kind {
            MenuKind::Agent => {
                if let Some(&backend) = Backend::ALL.get(index) {
                    self.switch_agent(backend);
                }
                return;
            }
            MenuKind::Mode => {
                let configured = chat.backend.supports(Capability::ConfiguredMode);
                let modes = chat.modes();
                // Codex 的第一项是「按配置」。
                let mode = match (configured, index) {
                    (true, 0) => None,
                    (true, i) => modes.get(i - 1).map(|m| (*m).to_owned()),
                    (false, i) => modes.get(i).map(|m| (*m).to_owned()),
                };
                // 执行者的权限是固定的，菜单上点了也没有反应。
                let _ = self.run_agent_op(super::super::remote::Op::Mode(mode));
                return;
            }
            MenuKind::Model => {
                let Some(model) = chat.models.get(index).cloned() else {
                    return;
                };
                let settings = chat.settings_mut();
                settings.model = Some(model.id.clone());
                // 新模型不支持原来的思考强度时改回它的默认。
                if settings
                    .effort
                    .as_ref()
                    .is_some_and(|e| !model.efforts.contains(e))
                {
                    settings.effort = None;
                }
            }
            MenuKind::Effort => {
                let efforts = chat
                    .model_info()
                    .map(|m| m.efforts.clone())
                    .unwrap_or_default();
                let Some(effort) = efforts.get(index).cloned() else {
                    return;
                };
                chat.settings_mut().effort = Some(effort);
            }
            MenuKind::More => {
                self.pick_more(index);
                return;
            }
            MenuKind::Carry => {
                if let Some(action) = chat.carry_actions().get(index).copied() {
                    self.run_more(action);
                }
                return;
            }
            MenuKind::Add => {
                self.pick_add_item(index);
                return;
            }
            MenuKind::Context => return,
            MenuKind::Place => {
                self.agent.view.new_worktree = index == 1;
                self.set_focus(crate::app::Focus::Agent(AgentFocus::Input));
                self.request_redraw();
                return;
            }
        }
        let settings = chat.settings();
        if let Some(session) = &chat.chat {
            session.configure(&settings);
        }
        self.save_agent_choices();
        self.request_redraw();
    }

    /// 点在聊天面板里但不在菜单上：关掉菜单。返回是否关了。
    pub(in crate::app::agent::chat) fn close_agent_menu(&mut self) -> bool {
        let closed = self.agent.view.menu.take().is_some();
        if closed {
            self.request_redraw();
        }
        closed
    }

    /// 弹出菜单的按钮 `hit` 上一帧画在哪。
    pub(in crate::app::agent::chat) fn agent_hit_rect(&self, hit: ChatHit) -> Option<Rect> {
        (self.agent.view.hits.iter())
            .find(|(_, h)| *h == hit)
            .map(|(rect, _)| *rect)
    }
}

impl MenuKind {
    /// 菜单里列的是会话的哪种选项；别的菜单为 `None`。
    pub(in crate::app::agent::chat) fn option(self) -> Option<OptionKind> {
        match self {
            MenuKind::Mode => Some(OptionKind::Mode),
            MenuKind::Model => Some(OptionKind::Model),
            MenuKind::Effort => Some(OptionKind::Effort),
            _ => None,
        }
    }
}

//! Agent 在上游界面里的挂载点：焦点、悬停、提示按钮和鼠标判断。
//!
//! 上游的枚举里各只有一项 `Agent`，细分在这里；上游的函数里各留一行调用，判断写在这里。
//! 增加输入框、悬停目标时改本文件，不改上游的文件。

use std::time::Instant;

use winc_editor::DocumentId;
use winc_i18n::t;
use winit::event::{KeyEvent, MouseButton};

use super::AgentState;
use super::chat::ChatHit;
use super::issues::IssueField;
use super::pulls::PullField;
use crate::app::input::Overlays;
use crate::app::{App, AuxTab, Drag, Focus, Hover, NoticeKind};
use crate::field::TextField;

/// Agent 的哪个输入框持有焦点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFocus {
    /// Local preview URL.
    PreviewAddress,
    /// Preview annotation text.
    PreviewNote,
    /// 旁路提问的输入框。
    Aside,
    /// 「从 Issue 新建」卡片的输入框，见 `agent::issues`。
    Issue(IssueField),
    /// 「PR」卡片的表单，见 `agent::pulls`。
    Pull(PullField),
    /// 设备聊天的输入框，见 `agent::transfer`。
    Transfer,
    /// 总览，没有输入框，见 `agent::overview`。
    Overview,
    /// 聊天的输入框。
    Input,
    /// 对话的搜索条。
    Find,
    /// 侧栏「会话」视图的搜索框。
    Sessions,
    /// 差异里紧挨着选区的输入框，见 `agent::review`。
    Review,
}

impl AgentFocus {
    /// 是否在 Agent 面板里。
    pub(crate) fn in_chat(self) -> bool {
        matches!(
            self,
            AgentFocus::Input | AgentFocus::Find | AgentFocus::Transfer | AgentFocus::Overview
        )
    }
}

/// 鼠标悬停在 Agent 的哪个部件上；都是悬停片刻后显示提示的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentHover {
    /// 图标栏的 Agent 按钮。
    Button,
    /// 聊天面板上有提示的按钮（见 `agent::chat::tips`）。
    Chat(ChatHit),
    /// 「会话」视图里开过 PR 的一行，序号同下；出的是卡片，见 `agent::tasks::pulls`。
    Pulls(usize),
    /// 「会话」视图里会在别的窗口打开的一行，参数是它在上一帧可点的地方里的序号。
    Elsewhere(usize),
}

/// Agent 的提示条上的按钮。
#[derive(Debug, Clone, PartialEq)]
pub enum AgentNotice {
    /// 「接受」：接受 Agent 在这个差异标签里提议的修改（见 [`super`]）。
    Accept(DocumentId),
    /// 「查看」：显示这段会话（见 `agent::tasks`）。
    Show(u64),
}

/// 用系统的对话框选什么。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPick {
    /// 为指定的网页预览面板选择项目中的 HTML。
    PreviewHtml(u64),
    /// 聊天输入框的「＋」：选文件（`folder` 为假）或文件夹作为附件。
    Attach {
        /// 选文件夹。
        folder: bool,
    },
    /// 「互传」：选要发给这台设备的文件。
    Transfer(String, bool),
    /// 「互传」：选接收文件夹。
    TransferFolder,
    /// 「新聊天」：选一个文件夹，和这个 Agent 在里面开始。
    Project(alula_agent::chat::Backend),
    /// 看图时另存这个文件。
    SaveChatFile(std::path::PathBuf),
    /// 保存同一条消息的原图，缺失的图片保留位置。
    SaveAlbum(Vec<Option<String>>),
    SavePicture(std::path::PathBuf),
}

impl AgentPick {
    /// 选的是文件夹。
    pub(in crate::app) fn folder(&self) -> bool {
        matches!(
            self,
            Self::Attach { folder: true }
                | Self::SaveAlbum(_)
                | Self::TransferFolder
                | Self::Project(_)
        )
    }

    /// 选的是存到哪里：默认的文件名。
    pub(in crate::app) fn save_name(&self) -> Option<String> {
        match self {
            Self::SaveChatFile(path) => Some(winc_editor::display_name(path).into_owned()),
            Self::SavePicture(path) => Some(super::chat::viewer::save_name(path)),
            _ => None,
        }
    }

    /// 可以一次选几个；只有 Windows 的对话框会。
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(in crate::app) fn many(&self) -> bool {
        matches!(self, Self::Transfer(..))
    }

    /// 对话框的标题。
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(in crate::app) fn title(&self) -> &'static str {
        match self {
            Self::PreviewHtml(_) => t!("agent-preview-html"),
            Self::Attach { folder } => super::chat::attach_title(*folder),
            Self::Transfer(..) => t!("agent-transfer-choose"),
            Self::TransferFolder => t!("agent-transfer-choose-folder"),
            Self::Project(_) => t!("agent-chats-new-folder-title"),
            Self::SaveAlbum(_) => t!("agent-picture-album"),
            Self::SaveChatFile(_) => t!("cmd-save-as"),
            Self::SavePicture(_) => t!("agent-picture-save-as"),
        }
    }
}

impl App {
    /// 只收起卡片，不吞掉这次点击。状态条按钮自己负责切换，避免先关再开。
    pub(in crate::app) fn dismiss_agent_strip_outside(&mut self, button: MouseButton) {
        if button != MouseButton::Left
            || self.agent.view.strip.is_none()
            || !self.agent_chat_shown()
        {
            return;
        }
        let (x, y) = self.pointer.mouse;
        if self.agent.view.strip_card.is_some_and(|r| r.contains(x, y))
            || matches!(self.agent_chat_hit(x, y), Some(ChatHit::Strip(_)))
        {
            return;
        }
        let view = &mut self.agent.view;
        view.strip = None;
        view.strip_card = None;
        view.subagents = Default::default();
        view.background.card = None;
        view.confirm_discard = false;
        self.request_redraw();
    }

    /// 对话框从哪个目录开始。
    pub(in crate::app) fn agent_pick_dir(&self, pick: &AgentPick) -> Option<std::path::PathBuf> {
        match pick {
            AgentPick::Attach { .. } | AgentPick::PreviewHtml(_) => {
                self.editor.root().map(std::path::Path::to_path_buf)
            }
            AgentPick::Transfer(..)
            | AgentPick::Project(_)
            | AgentPick::SaveAlbum(_)
            | AgentPick::SaveChatFile(_)
            | AgentPick::SavePicture(_) => None,
            AgentPick::TransferFolder => self.transfer_folder_shown(),
        }
    }

    /// 对话框里选好了。
    pub(in crate::app) fn agent_picked(&mut self, pick: AgentPick, path: std::path::PathBuf) {
        match pick {
            AgentPick::PreviewHtml(id) => self.preview_html(id, &path),
            AgentPick::Attach { .. } => self.attach_path_to_agent(&path),
            AgentPick::Transfer(device, as_file) => {
                self.send_selected_files(device, vec![path], as_file)
            }
            AgentPick::TransferFolder => self.set_transfer_folder(path),
            AgentPick::Project(backend) => self.show_new_chat_at(path, backend),
            AgentPick::SaveAlbum(ids) => self.save_album(ids, path),
            AgentPick::SaveChatFile(from) | AgentPick::SavePicture(from) => {
                self.save_picture(from, path)
            }
        }
    }
}

impl From<super::hub::NoticeKind> for NoticeKind {
    fn from(kind: super::hub::NoticeKind) -> Self {
        use super::hub::NoticeKind as Kind;
        match kind {
            Kind::Info => Self::Info,
            Kind::Done => Self::Done,
            Kind::Warning => Self::Warning,
            Kind::Error => Self::Error,
        }
    }
}

impl AgentNotice {
    /// 按钮上的文字。
    pub(in crate::app) fn label(&self) -> &'static str {
        match self {
            AgentNotice::Accept(_) => t!("agent-diff-accept"),
            AgentNotice::Show(_) => t!("agent-tasks-show"),
        }
    }
}

impl AgentState {
    /// `focus` 对应的输入框；没有打开时为 `None`。
    pub(in crate::app) fn field_mut(&mut self, focus: AgentFocus) -> Option<&mut TextField> {
        match focus {
            AgentFocus::PreviewAddress => Some(&mut self.preview.as_mut()?.address),
            AgentFocus::PreviewNote => Some(&mut self.preview.as_mut()?.text),
            // 在 `Overlays` 里，见 [`App::agent_field_mut`]。
            AgentFocus::Aside
            | AgentFocus::Pull(_)
            | AgentFocus::Issue(_)
            | AgentFocus::Overview => None,
            AgentFocus::Transfer => self.transfer.as_mut().map(|p| {
                if p.media {
                    &mut p.media_search
                } else {
                    &mut p.input
                }
            }),
            AgentFocus::Input => Some(&mut self.view.input),
            AgentFocus::Find => self.view.find.as_mut().map(|f| &mut f.field),
            AgentFocus::Sessions => Some(&mut self.tasks.search),
            AgentFocus::Review => self.review.input.as_mut().map(|i| &mut i.field),
        }
    }
}

impl Overlays {
    /// Agent 的模态卡片开着。
    pub(in crate::app) fn agent_panel(&self) -> bool {
        self.phone.is_some()
            || self.aside.is_some()
            || self.picture.is_some()
            || self.new_chat.is_some()
            || self.pulls.is_some()
            || self.issues.is_some()
    }
}

/// 盖在窗口上的模态卡片：「手机远程」「新聊天」「PR」和「从 Issue 新建」，还有看图，同时只开一张。
impl App {
    /// 在卡片打开时按下鼠标，返回是否处理了。
    pub(in crate::app) fn click_agent_panel(&mut self, left: bool, x: f32, y: f32) -> bool {
        self.click_phone_panel(left, x, y)
            || self.click_aside(left, x, y)
            || self.click_viewer(left, x, y)
            || self.click_new_chat(left, x, y)
            || self.click_pull_panel(left, x, y)
            || self.click_issue_panel(left, x, y)
    }

    /// 卡片打开时的按键，返回是否处理了。
    pub(in crate::app) fn agent_panel_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) -> bool {
        self.phone_panel_key(&event.logical_key)
            || self.aside_key(event, base, cmd)
            || self.picture_key(event, base, cmd)
            || self.new_chat_key(&event.logical_key)
            || self.pull_panel_key(event, base, cmd)
            || self.issue_panel_key(event, base, cmd)
    }

    /// 在卡片上滚动，返回是否处理了。
    pub(in crate::app) fn wheel_agent_panel(&mut self, dy: f32) -> bool {
        self.wheel_preview(dy)
            || self.wheel_phone_panel(dy)
            || self.wheel_aside(dy)
            || self.wheel_picture(dy)
            || self.wheel_new_chat(dy)
            || self.wheel_pull_panel(dy)
            || self.wheel_issue_panel(dy)
    }
}

impl App {
    /// `focus` 对应的输入框；没有打开时为 `None`。
    pub(in crate::app) fn agent_field_mut(&mut self, focus: AgentFocus) -> Option<&mut TextField> {
        match focus {
            AgentFocus::Aside => Some(&mut self.overlays.aside.as_mut()?.input),
            AgentFocus::Issue(field) => self.overlays.issues.as_mut()?.field_mut(field),
            AgentFocus::Pull(field) => self.overlays.pulls.as_mut()?.field_mut(field),
            focus => self.agent.field_mut(focus),
        }
    }

    /// 焦点在 Agent 的输入框里时的按键。
    pub(in crate::app) fn on_key_agent(
        &mut self,
        focus: AgentFocus,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        match focus {
            AgentFocus::PreviewAddress | AgentFocus::PreviewNote => {
                self.preview_key(event, base, cmd)
            }
            // 卡片是模态的，按键在 `agent_panel_key` 里就处理了。
            AgentFocus::Aside | AgentFocus::Pull(_) | AgentFocus::Issue(_) => {}
            AgentFocus::Transfer => self.on_key_transfer(event, base, cmd),
            AgentFocus::Overview => self.on_key_overview(event),
            AgentFocus::Input => self.on_key_agent_input(event, base, cmd),
            AgentFocus::Find => self.on_key_agent_find(event, base, cmd),
            AgentFocus::Sessions => self.on_key_session_search(event, base, cmd),
            AgentFocus::Review => self.on_key_review_input(event, base, cmd),
        }
    }

    /// 核对焦点与 Agent 的输入框（见 [`App::settle_focus`]）：换了会话或收起了面板，搜索条跟着
    /// 没有了。
    pub(in crate::app) fn settle_agent_focus(&mut self) {
        self.settle_review_input();
        let Focus::Agent(focus) = self.focus else {
            return;
        };
        match focus {
            AgentFocus::PreviewAddress | AgentFocus::PreviewNote if !self.preview_shown() => {
                self.focus = Focus::Editor
            }
            AgentFocus::PreviewNote
                if self
                    .agent
                    .preview
                    .as_ref()
                    .is_some_and(|p| !p.expanded || p.large) =>
            {
                self.focus = Focus::Agent(AgentFocus::PreviewAddress)
            }
            AgentFocus::Aside if self.overlays.aside.is_none() => self.focus = Focus::Editor,
            AgentFocus::Issue(_) if self.agent_field_mut(focus).is_none() => {
                let before = self.overlays.issues.as_ref().map(|panel| panel.before());
                self.focus = before.unwrap_or(Focus::Editor);
            }
            AgentFocus::Pull(_) if self.agent_field_mut(focus).is_none() => {
                let before = self.overlays.pulls.as_ref().map(|panel| panel.before());
                self.focus = before.unwrap_or(Focus::Editor);
            }
            AgentFocus::Transfer | AgentFocus::Overview | AgentFocus::Find
                if !self.agent_panel_shown() =>
            {
                self.focus = Focus::Editor;
            }
            AgentFocus::Find if self.agent.view.find.is_none() => self.focus_agent_input(),
            AgentFocus::Input | AgentFocus::Find if !self.agent_talking() => {
                self.focus_agent_input();
            }
            AgentFocus::Transfer if self.agent.transfer.is_none() => self.focus_agent_input(),
            AgentFocus::Overview if self.agent.overview.is_none() => self.focus_agent_input(),
            AgentFocus::Sessions if !self.agent_sessions_open() => self.focus = Focus::Editor,
            _ => {}
        }
    }

    /// Agent 的各个输入框：焦点、是否正在显示、内容（见 [`App::field_at`]）。
    pub(in crate::app) fn agent_fields(&self) -> impl Iterator<Item = (Focus, bool, &TextField)> {
        let (view, tasks, review) = (&self.agent.view, &self.agent.tasks, &self.agent.review);
        let chat = self.agent_chat_shown();
        let find = view.find.as_ref();
        let input = review.input.as_ref();
        let device = self.agent.transfer.as_ref();
        let texting = self.agent.overview.is_none() && self.agent_panel_shown();
        [
            self.agent
                .preview
                .as_ref()
                .map(|p| (AgentFocus::PreviewAddress, self.preview_shown(), &p.address)),
            self.agent.preview.as_ref().map(|p| {
                (
                    AgentFocus::PreviewNote,
                    self.preview_shown() && p.expanded && !p.large,
                    &p.text,
                )
            }),
            device.map(|p| {
                (
                    AgentFocus::Transfer,
                    texting,
                    if p.media { &p.media_search } else { &p.input },
                )
            }),
            Some((AgentFocus::Input, chat, &view.input)),
            Some((
                AgentFocus::Sessions,
                self.agent_tasks_shown(),
                &tasks.search,
            )),
            find.map(|f| (AgentFocus::Find, chat, &f.field)),
            input.map(|i| (AgentFocus::Review, self.review_input_shown(), &i.field)),
        ]
        .into_iter()
        .flatten()
        .map(|(focus, shown, field)| (Focus::Agent(focus), shown, field))
    }

    /// (`x`, `y`) 在聊天面板（标签栏以下）或「会话」视图上时的悬停目标；点击由 `click_panel` 处理。
    pub(in crate::app) fn agent_hover_at(&self, x: f32, y: f32) -> Option<Hover> {
        if self.agent_panel_shown() && self.agent.view.area.contains(x, y) {
            let hit = self
                .agent_chat_hit(x, y)
                .filter(|&h| super::chat::has_tip(h));
            return Some(hit.map_or(Hover::None, |h| Hover::Agent(AgentHover::Chat(h))));
        }
        self.agent_tasks_hover(x, y)
    }

    /// 悬停目标 `hover` 的位置和提示；它已不在界面上时为 `None`。
    pub(crate) fn agent_tip(&self, hover: AgentHover) -> Option<(cpui_render::Rect, String)> {
        match hover {
            AgentHover::Button => self.agent_button_tip(),
            AgentHover::Chat(hit) => self.agent_chat_tip(hit),
            AgentHover::Pulls(_) => None,
            AgentHover::Elsewhere(index) => self.agent_elsewhere_tip(index),
        }
    }

    /// 鼠标从 `from` 移到了浮在界面上的面板、卡片上：下面的部件不响应，返回 `true`。
    pub(in crate::app) fn hover_agent_overlay(&mut self, from: (f32, f32)) -> bool {
        self.hover_agent_pane(from);
        self.hover_phone_panel()
            || self.hover_aside()
            || self.hover_picture()
            || self.hover_new_chat()
            || self.hover_pull_panel()
            || self.hover_issue_panel()
            || self.hover_preview(from)
            || self.hover_pull_card(from)
    }

    /// 在浮在差异上的输入框（见 `agent::review`）、会话的 PR 卡片上按下：它们挡住下面的部件。返回
    /// 是否处理了。
    pub(in crate::app) fn click_review_card(
        &mut self,
        button: MouseButton,
        x: f32,
        y: f32,
    ) -> bool {
        if self.click_preview(button, x, y) || self.click_pull_card(button, x, y) {
            return true;
        }
        if self.settings.open || self.overlays.has_dialog() || !self.over_review_card(x, y) {
            return false;
        }
        if button == MouseButton::Left {
            self.press_review_card(x, y);
        }
        true
    }

    /// 鼠标在对话的字上，或者正在拖选：显示文本光标。
    pub(in crate::app) fn over_agent_text(&self, x: f32, y: f32) -> bool {
        self.pointer.drag == Drag::AgentText
            || self.agent_talking()
                && self.agent.view.transcript.contains(x, y)
                && self.agent_chat_hit(x, y).is_none()
                && self.agent_text_at(x, y, false).is_some()
    }

    /// 鼠标在点得动的引用上，且没有在拖动：显示手形光标。
    pub(in crate::app) fn over_agent_ref(&self, x: f32, y: f32) -> bool {
        self.pointer.drag == Drag::None && self.agent_ref_at(x, y).is_some()
    }

    /// 面板 `dock` 正在显示聊天时返回它的标签（见 [`App::shown_aux_tab_in`]）。
    pub(in crate::app) fn shown_agent_tab_in(
        &self,
        dock: crate::app::terminal::Dock,
    ) -> Option<AuxTab> {
        (self.agent_panel_shown() && self.aux_tab_dock(AuxTab::Agent) == dock)
            .then_some(AuxTab::Agent)
    }

    /// 退出前是否要先等用户回答：有没发的差异意见，或者还有 Agent 没做完。
    pub(in crate::app) fn agent_holds_quit(&mut self) -> bool {
        self.confirm_unsent_comments(crate::app::CloseRequest::Quit) || self.confirm_agent_quit()
    }

    /// 对话里的用时到了下一次变化的时刻时重画；没到时返回那个时刻。
    pub(in crate::app) fn agent_elapsed_tick(&mut self, now: Instant) -> Option<Instant> {
        let at = self.agent.elapsed_at?;
        if now < at {
            return Some(at);
        }
        self.agent.elapsed_at = None;
        self.request_redraw();
        None
    }

    /// 点击了 Agent 提示条上的按钮。
    pub(in crate::app) fn run_agent_notice(&mut self, action: AgentNotice) {
        match action {
            AgentNotice::Accept(id) => self.agent_accept(id),
            AgentNotice::Show(id) => self.show_agent_news(id),
        }
    }

    /// 测试用：选中提示框里写着 `title` 的按钮。
    #[cfg(test)]
    pub(in crate::app) fn press_alert_for_test(&mut self, title: &str) {
        let alert = self.overlays.alert.as_ref().unwrap();
        let index = alert.buttons.iter().position(|b| b.title == title);
        self.press_alert(index.unwrap());
    }
}

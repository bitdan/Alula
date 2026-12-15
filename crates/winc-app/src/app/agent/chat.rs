//! 右侧辅助栏的「Agent」聊天：Claude Code 和 Codex 用同一个界面（协议见 `winc_agent::chat`）。
//!
//! 这里是界面的状态和动作，绘制在 `crate::view::agent_chat`：
//!
//! - 顶上一行切换 Agent（换了就开新的对话）、新对话、在编辑器中打开整段对话、停止回答；
//! - 中间是对话，回答边到边追加；滚到最底下时跟着新内容走；
//! - 审批卡片（运行命令、改文件、用别的工具）在输入框上面，点「允许」或「拒绝」；
//! - 底下是多行输入框：`Enter` 发送，`Shift+Enter` 换行。编辑区的当前标签有选中的代码时随问题一起
//!   发出（输入框上方写着带了哪一段），当前标签是图片时附上图片。
//!
//! 第一次提问时才启动 Agent 的进程，跟着设置 `agent.enabled`：关掉时停下。

mod activity;
mod add;
mod attach;
mod flow;
mod footer;
mod handoff;
mod history_search;
mod mention;
mod menu_keys;
mod models;
mod options;
mod panel;
mod paste;
mod question;
mod saved;
mod select;
mod session;
mod status;
mod switch;
mod tips;
mod tools;

pub(crate) use add::attach_title;
pub(crate) use attach::Attachment;
pub(crate) use footer::took_text;
pub(crate) use mention::MENTION_ROWS;
pub(crate) use options::{ChatMenu, MenuKind, mode_label};
pub(crate) use panel::ChatView;
pub(crate) use question::Asking;
pub(crate) use saved::{forget, remember};
pub(crate) use select::{ChatPoint, ChatRun, chars_in};
pub(crate) use session::{Effect, Restore, Session};
pub(crate) use status::{AgentRun, Strip};
pub(crate) use tips::has_tip;
pub(crate) use tools::Tool;

use winc_agent::chat::{ApprovalKind, Backend, Chat, Decision, Event, Input};
use winc_i18n::t;

use crate::app::lifecycle::notice::NoticeKind;
use crate::app::{App, Focus, UserEvent};
use crate::field::TextField;

/// 随提问带上的选中代码最多这么多字符。
const CONTEXT_LIMIT: usize = 20_000;

/// 命令行最多显示这么多字符。
const COMMAND_LIMIT: usize = 160;

/// 对话里的一段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// 哪一种。
    pub kind: EntryKind,
    /// 文字。Agent 的回答里可以有 ```` ``` ```` 围起来的代码。
    pub text: String,
    /// 改过几次：绘制时据此判断折好的行还能不能用。
    pub revision: u64,
    /// 工具块（`kind` 为 [`EntryKind::Tool`] 时）。
    pub tool: Option<Box<tools::Tool>>,
    /// 这一轮用的时间：记在一轮的最后一段回答上，下面画一行「用时 · 复制」。
    pub took: Option<std::time::Duration>,
}

/// 对话里一段的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryKind {
    /// 用户的提问。
    User,
    /// Agent 的回答。
    Agent,
    /// Codex 的实施计划，正文与进度条分开显示。
    Proposal,
    /// 过程：运行的命令、用的工具、审批的结果。
    Note,
    /// 工具块，见 [`tools::Tool`]。
    Tool,
    /// 出错。
    Error,
}

/// 聊天面板上能点的地方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatHit {
    /// 打开或关掉下拉菜单。
    Menu(MenuKind),
    /// 选开着的菜单里第几项。
    Pick(usize),
    /// 选二级菜单（思考强度）里第几项。
    SubPick(usize),
    /// 展开或收起状态条上的一项。
    Strip(Strip),
    /// 发送；回答中是停止。
    Send,
    Steer,
    Queue,
    RemoveNext,
    SendNext,
    RetryOpen,
    FreshSession,
    RevisePlan,
    ExecutePlan,
    /// 新对话。
    New,
    /// 点开或收起第几段的工具块。
    Toggle(usize),
    /// 在差异视图里看第几段改的文件。
    Diff(usize),
    /// 点开或收起改动列表。
    Changes,
    /// 全部保留。
    KeepAll,
    /// 全部丢弃（第一次点要求确认）。
    DiscardAll,
    /// 在差异视图里看第几个改动。
    ChangeDiff(usize),
    /// 保留第几个改动。
    Keep(usize),
    /// 丢弃第几个改动。
    Discard(usize),
    /// 选第几个 `@文件` 候选。
    Mention(usize),
    /// 拿掉第几个附件。
    Detach(usize),
    /// 复制第几段所在这一轮的回答。
    CopyAnswer(usize),
    /// 跟着编辑器的附件不再带上。
    DismissLive,
    /// 审批卡片上实际提供的答复。
    Approve(Decision),
    /// 问题卡片上第几个答案。
    Choose(usize),
    /// 多选的问题点「确定」。
    ConfirmChoice,
    /// 不回答问题。
    SkipQuestion,
}

impl App {
    /// 「Agent：聊天」：显示聊天标签，焦点放进输入框。
    pub(in crate::app) fn open_agent_chat(&mut self) {
        if !self.agent_wanted() {
            self.flash(t!("agent-chat-disabled"));
            return;
        }
        self.agent.view.open = true;
        self.show_aux_tab(crate::app::AuxTab::Agent);
    }

    /// 显示聊天标签（由 `App::show_aux_tab` 调用）。
    pub(in crate::app) fn show_agent_chat_tab(&mut self) {
        let tab = crate::app::AuxTab::Agent;
        let dock = self.aux_tab_dock(tab);
        self.hide_aux_tab(dock);
        self.agent.view.open = true;
        self.agent.view.in_panel = true;
        self.reveal_aux_panel(dock);
        self.sync_agent_folder();
        self.load_agent_saved();
        self.warm_agent_chat();
        self.set_focus(Focus::AgentInput);
        self.relayout();
        self.request_redraw();
    }

    /// 关掉聊天标签：会话不受影响，没答完的接着答；闲够久了才结束进程（见 `hub`）。
    pub(in crate::app) fn close_agent_chat_tab(&mut self) {
        let dock = self.aux_tab_dock(crate::app::AuxTab::Agent);
        self.agent.view.open = false;
        self.agent.view.in_panel = false;
        self.after_aux_tab_closed(dock);
    }

    /// 面板显示出来、换了 Agent 时：先显示上次记下的模型列表，在后台启动会话（只握手，不提问），
    /// 模型菜单和第一次提问就不用等 Agent 启动。
    pub(super) fn warm_agent_chat(&mut self) {
        if !self.agent_wanted() || self.agent.chat.chat.is_some() || self.agent.chat.flow.failed {
            return;
        }
        if !self.agent.chat.models_fresh {
            self.agent.chat.load_cached_models();
        }
        // 对话是空的：续上记下来的会话（见 `Restore`；没有时另起）。
        let restore = std::mem::replace(&mut self.agent.chat.restore, Restore::Nothing);
        let resume = match restore {
            _ if !self.agent.chat.entries.is_empty() => None,
            Restore::Latest => self.latest_agent_record(),
            Restore::Id(id) => Some(id),
            Restore::Nothing => None,
        };
        self.start_agent_chat(resume.as_deref());
    }

    /// Agent 在哪个目录工作：打开的目录，没有时为当前目录。
    pub(super) fn agent_cwd(&self) -> std::path::PathBuf {
        (self.editor.root().map(std::path::Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default()
    }

    /// 聊天标签正在显示。
    pub(crate) fn agent_chat_shown(&self) -> bool {
        let view = &self.agent.view;
        view.open
            && view.in_panel
            && self
                .terminal
                .dock_visible(self.aux_tab_dock(crate::app::AuxTab::Agent))
    }

    /// 图标栏的 Agent 按钮：没显示时打开聊天，显示着时收起它所在的面板（对话和会话都留着）。
    fn toggle_agent_chat(&mut self) {
        if self.agent_chat_shown() {
            let dock = self.aux_tab_dock(crate::app::AuxTab::Agent);
            self.set_dock_open(dock, false);
            if self.focus == Focus::AgentInput {
                self.set_focus(Focus::Editor);
            }
            self.relayout();
            self.request_redraw();
        } else {
            self.open_agent_chat();
        }
    }

    /// 图标栏里 Agent 按钮所在的位置：(`x`, `y`) 在按钮上。
    pub(in crate::app) fn on_agent_button(&self, x: f32, y: f32) -> bool {
        self.agent.view.button.is_some_and(|r| r.contains(x, y))
    }

    /// 「Agent：停止回答」。
    pub(in crate::app) fn stop_agent(&mut self) {
        self.agent.chat.flow.pause();
        match &self.agent.chat.chat {
            Some(chat) if chat.busy() => {
                chat.interrupt();
                self.agent.chat.clear_turn_requests();
            }
            _ => self.flash(t!("agent-chat-not-busy")),
        }
    }

    /// 选中的 Agent 换成 `backend`：正在进行的对话结束，另起一段。
    fn switch_agent(&mut self, backend: Backend) {
        let chat = &mut self.agent.chat;
        if chat.backend == backend {
            return;
        }
        chat.backend = backend;
        chat.reset_conversation();
        self.agent.view.forget_conversation();
        chat.load_cached_models();
        chat.agent_mode = None;
        chat.agent_effort = None;
        if chat.chat.is_some() || !chat.entries.is_empty() {
            chat.stop();
            chat.push(
                EntryKind::Note,
                t!("agent-chat-switched", agent = backend.name()),
            );
        }
        self.save_agent_choices();
        if self.agent_chat_shown() {
            self.warm_agent_chat();
        }
        self.request_redraw();
    }

    /// 在这段会话里从头开始：停下 Agent，清空对话（记录留着，会话菜单里还能续上原来的）。
    fn new_agent_chat(&mut self) {
        let chat = &mut self.agent.chat;
        chat.stop();
        chat.reset_conversation();
        chat.entries.clear();
        let view = &mut self.agent.view;
        view.forget_conversation();
        view.sel = None;
        view.scroll = 0.0;
        view.follow = true;
        self.request_redraw();
    }

    /// 在编辑器里打开整段对话（只读的 Markdown），可以选中、复制、搜索。
    fn export_agent_chat(&mut self) {
        let chat = &self.agent.chat;
        let mut text = String::new();
        for entry in &chat.entries {
            let block = match entry.kind {
                EntryKind::User => format!("## {}\n\n{}\n\n", t!("agent-chat-you"), entry.text),
                EntryKind::Agent => format!("## {}\n\n{}\n\n", chat.backend.name(), entry.text),
                EntryKind::Proposal => {
                    format!("## {}\n\n{}\n\n", t!("agent-chat-proposal"), entry.text)
                }
                EntryKind::Note | EntryKind::Error => format!("> {}\n\n", entry.text),
                EntryKind::Tool => match &entry.tool {
                    Some(tool) if !tool.detail.is_empty() => format!(
                        "> {} {}\n\n```{}\n{}\n```\n\n",
                        tool.title,
                        tool.result,
                        if tool.diff { "diff" } else { "" },
                        tool.detail
                    ),
                    _ => format!("> {}\n\n", entry.text),
                },
            };
            text.push_str(&block);
        }
        let title = t!("agent-chat-export-title");
        let index = self.editor.show_output(title, &text);
        self.editor.documents[index].set_language("chat.md");
        self.set_focus(Focus::Editor);
        self.relayout();
        self.request_redraw();
    }

    /// 点了面板上的 `hit`。
    pub(in crate::app) fn press_agent_chat(&mut self, hit: ChatHit) {
        match hit {
            ChatHit::Menu(kind) => {
                if let Some(anchor) = self.agent_hit_rect(hit) {
                    self.toggle_agent_menu(kind, anchor);
                }
            }
            ChatHit::Pick(index) => self.pick_agent_menu(index),
            ChatHit::SubPick(index) => self.pick_agent_submenu(index),
            ChatHit::Send if self.agent.chat.busy() => self.stop_agent(),
            ChatHit::Send | ChatHit::Queue => self.send_agent_input(false),
            ChatHit::Steer => self.send_agent_input(true),
            ChatHit::RevisePlan => self.act_on_proposal(false),
            ChatHit::ExecutePlan => self.act_on_proposal(true),
            ChatHit::RetryOpen => self.retry_agent_open(false),
            ChatHit::FreshSession => self.retry_agent_open(true),
            ChatHit::RemoveNext => self.agent.chat.flow.remove_next(),
            ChatHit::SendNext => {
                if self.agent.chat.flow.can_resume()
                    && !self.agent.chat.busy()
                    && (self.agent.chat.chat.is_some() || self.start_agent_chat(None))
                {
                    self.agent.chat.flow.send_one();
                    self.flush_agent_queue();
                }
            }
            ChatHit::New if self.agent.chat.flow.failed => self.retry_agent_open(true),
            ChatHit::New => self.new_agent_session(),
            ChatHit::Toggle(index) => self.toggle_agent_tool(index),
            ChatHit::Diff(index) => self.open_agent_tool_diff(index),
            ChatHit::Changes => self.toggle_agent_strip(Strip::Changes),
            ChatHit::Strip(item) => self.toggle_agent_strip(item),
            ChatHit::KeepAll => self.keep_agent_changes(),
            ChatHit::DiscardAll => self.discard_agent_changes(),
            ChatHit::ChangeDiff(index) => self.open_agent_change_at(index),
            ChatHit::Keep(index) => self.keep_agent_change(index),
            ChatHit::Discard(index) => {
                self.discard_agent_change(index);
            }
            ChatHit::Mention(index) => self.accept_agent_mention(index),
            ChatHit::Detach(index) => self.detach_agent(index),
            ChatHit::CopyAnswer(index) => self.copy_agent_answer(index),
            ChatHit::DismissLive => self.dismiss_agent_live(),
            ChatHit::Approve(decision) => self.agent.chat.approve(decision),
            ChatHit::Choose(i) => self.choose_agent_option(i),
            ChatHit::ConfirmChoice => self.confirm_agent_options(),
            ChatHit::SkipQuestion => {
                self.skip_agent_question();
                self.flush_agent_queue();
            }
        }
        self.request_redraw();
    }

    /// 输入框里的按键：`Enter` 发送，`Shift+Enter` 换行，`Esc` 回到编辑区。
    pub(in crate::app) fn on_key_agent_input(
        &mut self,
        event: &winit::event::KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        use winit::keyboard::{Key, NamedKey};
        let shift = self.pointer.modifiers.shift_key();
        if !cmd && self.agent_menu_key(&event.logical_key) {
            return;
        }
        if event.logical_key == Key::Named(NamedKey::Escape) && self.close_agent_menu() {
            return;
        }
        if !shift && !cmd && self.agent_mention_key(&event.logical_key) {
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Enter) if shift => {
                self.edit_field(|f| f.insert("\n"));
            }
            Key::Named(NamedKey::Enter) => self.send_agent_input(cmd && self.agent.chat.busy()),
            // 回答中、输入框空着时 `Esc` 停止回答（同「Agent：停止回答」）；否则回到编辑区。
            Key::Named(NamedKey::Escape)
                if self.agent.chat.busy() && self.agent.view.input.text().is_empty() =>
            {
                self.stop_agent();
            }
            Key::Named(NamedKey::Escape) => {
                self.ime.field_preedit.clear();
                if self.editor.active.is_some() {
                    self.set_focus(Focus::Editor);
                }
            }
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown) if !cmd => {
                let down = event.logical_key == Key::Named(NamedKey::ArrowDown);
                self.agent.view.input.move_vertical(down, shift);
                self.reset_blink();
            }
            _ => self.on_key_field(event, base, cmd),
        }
        self.request_redraw();
    }

    /// 把输入框里的问题发出去，连同选中的代码（或当前的图片）。
    fn send_agent_input(&mut self, steer: bool) {
        let text = self.agent.view.input.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        // Agent 在等问题的答案：写的就是答案。
        if self.answer_agent_question_text(&text) {
            self.agent.view.input.set_text("");
            return;
        }
        // 只有 Codex 能把话追加进正在进行的一轮；Claude 的 Ctrl+Enter 也是排队。
        let steer = steer && self.agent.chat.backend == Backend::Codex;
        if self.agent.chat.flow.failed {
            self.retry_agent_open(false);
            return;
        }
        let attachments = self.agent_attachments_to_send();
        let files = self.agent_mentioned_files(&text);
        let (message, images) = attach::compose(self, &text, &attachments, files);
        let labels: Vec<String> = (attachments.iter())
            .map(|a| self.attachment_label(a))
            .collect();
        let mut input = vec![Input::Text(message)];
        input.extend(images.into_iter().map(Input::Image));
        input.extend(self.agent_skill_input(&text));
        if steer
            && !self
                .agent
                .chat
                .chat
                .as_ref()
                .is_some_and(|session| session.steer(&input))
        {
            self.flash(t!("agent-chat-not-steerable"));
            return;
        }
        if self.agent.chat.chat.is_none() && !self.start_agent_chat(None) {
            return;
        }
        let chat = &mut self.agent.chat;
        let view = &mut self.agent.view;
        view.input = TextField::default();
        view.mention = None;
        view.attachments.clear();
        view.live_dismissed = None;
        view.follow = true;
        let mut shown = text;
        if !labels.is_empty() {
            shown.push_str(&format!("\n\n↳ {}", labels.join(" · ")));
        }
        if steer {
            chat.push(EntryKind::User, shown);
        } else {
            chat.flow.enqueue(shown, input);
            self.flush_agent_queue();
        }
        self.request_redraw();
    }

    /// 在打开的目录（没有时在当前目录）启动选中的 Agent，`resume` 是要续上的历史会话；失败时
    /// 提示，返回是否启动了。
    fn start_agent_chat(&mut self, resume: Option<&str>) -> bool {
        let Some(proxy) = self.link.proxy.clone() else {
            return false;
        };
        let proxy = std::sync::Mutex::new(proxy);
        let id = self.agent.chat.id;
        let wake = move || {
            if let Ok(proxy) = proxy.lock() {
                let _ = proxy.send_event(UserEvent::AgentSession(id));
            }
        };
        let cwd = self.agent_cwd();
        self.agent.chat.dir.clone_from(&cwd);
        let backend = self.agent.chat.backend;
        // 对话还在（会话停下了）：续上同一个会话，Agent 才记得前面说过什么。
        let continued = (!self.agent.chat.entries.is_empty())
            .then(|| self.agent.chat.session.clone())
            .flatten();
        let resume = resume.or(continued.as_deref());
        let flow = &mut self.agent.chat.flow;
        flow.resume = resume.map(str::to_owned);
        flow.restore_history = resume.is_some() && self.agent.chat.session.is_none();
        let settings = self.agent.chat.settings();
        let program = match backend {
            Backend::Claude => &self.config.agent_claude_path,
            Backend::Codex => &self.config.agent_codex_path,
        };
        let program = (program.as_deref().map(str::trim))
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from);
        match Chat::start(backend, &cwd, &settings, resume, program.as_deref(), wake) {
            Ok(chat) => {
                self.agent.chat.flow.opening = backend == Backend::Codex;
                self.agent.chat.flow.failed = false;
                self.agent.chat.chat = Some(chat);
                true
            }
            Err(e) => {
                self.agent.chat.flow.failed = backend == Backend::Codex;
                let message = match winc_agent::launch::not_found(&e) {
                    Some(missing) => match &missing.custom {
                        Some(path) => t!(
                            "agent-chat-path-missing",
                            agent = backend.name(),
                            path = path.display().to_string(),
                            key = format!("agent.{}Path", backend.program())
                        ),
                        None => t!(
                            "agent-chat-not-found",
                            agent = backend.name(),
                            program = missing.program.clone(),
                            key = format!("agent.{}Path", backend.program())
                        ),
                    },
                    None => {
                        let error = e.to_string();
                        t!(
                            "agent-chat-start-failed",
                            agent = backend.name(),
                            error = error
                        )
                    }
                };
                self.agent.chat.push(EntryKind::Error, message.clone());
                self.notify(NoticeKind::Error, message);
                false
            }
        }
    }

    /// 把 Agent 的一个事件交给会话，再做它要窗口做的事。
    fn agent_chat_event(&mut self, event: Event) {
        for effect in self.agent.chat.apply(event) {
            match effect {
                Effect::Flash(message) => self.flash(message),
                Effect::Follow => self.agent.view.follow = true,
                Effect::ChangesRecorded => self.agent.view.confirm_discard = false,
                Effect::ModelsChanged => self.refresh_agent_menu(),
                Effect::Sessions(list) => self.agent_sessions_listed(list),
                Effect::Remember(old) => remember(&self.agent.chat, old.as_deref()),
                Effect::Forget(backend, id) => forget(backend, &id),
            }
        }
        self.request_redraw();
    }

    /// 取走 Agent 送来的事件（[`UserEvent::AgentSession`]）。
    pub(crate) fn poll_agent_chat(&mut self) {
        let before = self.agent.chat.task_state();
        for event in self.agent.chat.received() {
            self.agent_chat_event(event);
            if self.agent.chat.chat.is_none() {
                break;
            }
        }
        if !self.agent.chat.flow.waiting.is_empty() {
            self.flush_agent_queue();
        }
        self.refresh_agent_sessions_menu();
        if let Some(news) = self.agent.chat.news_since(before) {
            self.tell_agent_news(self.agent.chat.id, news);
        }
        self.request_redraw();
    }

    /// 每帧：设置关掉时停下会话。
    pub(in crate::app) fn agent_chat_tick(&mut self) {
        if self.agent.chat.chat.is_some() && !self.agent_wanted() {
            self.agent.chat.stop();
        }
        self.update_agent_mention();
    }

    /// 滚轮在聊天面板上时滚动对话，返回是否处理了。
    pub(in crate::app) fn agent_chat_wheel(
        &mut self,
        (x, y): (f32, f32),
        delta: winit::event::MouseScrollDelta,
    ) -> bool {
        if !self.agent_chat_shown() || !self.agent.view.area.contains(x, y) {
            return false;
        }
        // 补全列表上滚动的是列表。
        let on_list = (self.agent.view.hits.iter())
            .any(|(rect, hit)| matches!(hit, ChatHit::Mention(_)) && rect.contains(x, y));
        if on_list && let Some(mention) = self.agent.view.mention.as_mut() {
            let rows = match delta {
                winit::event::MouseScrollDelta::LineDelta(_, lines) => -lines.round() as isize,
                winit::event::MouseScrollDelta::PixelDelta(p) => -(p.y / 24.0).round() as isize,
            };
            mention.scroll(rows);
            self.request_redraw();
            return true;
        }
        let dy = match delta {
            winit::event::MouseScrollDelta::LineDelta(_, lines) => -lines * 3.0 * 20.0,
            winit::event::MouseScrollDelta::PixelDelta(p) => {
                let scale = (self.frame.renderer.as_ref()).map_or(1.0, |r| r.scale());
                -(p.y as f32) / scale
            }
        };
        let view = &mut self.agent.view;
        view.scroll = (view.scroll + dy).max(0.0);
        view.follow = false;
        self.request_redraw();
        true
    }

    /// 鼠标下的聊天面板按钮。
    pub(crate) fn agent_chat_hit(&self, x: f32, y: f32) -> Option<ChatHit> {
        if !self.agent_chat_shown() {
            return None;
        }
        let view = &self.agent.view;
        // 卡片在上一帧之后换过：画着的按钮说的是前一个请求，不能落到后面那个上。
        let stale = view.cards != self.agent.chat.cards;
        (view.hits.iter())
            .find(|(rect, hit)| rect.contains(x, y) && !(stale && hit.on_card()))
            .map(|&(_, hit)| hit)
    }

    /// 在聊天面板里按下：按钮、输入框，其余的地方把焦点给输入框。返回是否处理了。
    pub(in crate::app) fn click_agent_chat(&mut self, x: f32, y: f32) -> bool {
        if self.agent.view.button.is_some_and(|r| r.contains(x, y)) {
            self.toggle_agent_chat();
            return true;
        }
        if !self.agent_chat_shown() || !self.agent.view.area.contains(x, y) {
            self.close_agent_menu();
            return false;
        }
        let hit = self.agent_chat_hit(x, y);
        // 菜单开着时，点菜单以外的地方只是关掉它（点别的弹出按钮则换成那个菜单）。
        if !matches!(
            hit,
            Some(ChatHit::Pick(_) | ChatHit::SubPick(_) | ChatHit::Menu(_))
        ) && self.close_agent_menu()
        {
            return true;
        }
        if let Some(hit) = hit {
            if hit != ChatHit::DiscardAll {
                self.agent.view.confirm_discard = false;
            }
            self.press_agent_chat(hit);
            return true;
        }
        self.agent.view.confirm_discard = false;
        // 对话上：按在字上开始选字，焦点给输入框（`Ctrl+C` 复制选中的字）。
        if self.agent.view.transcript.contains(x, y) {
            self.press_agent_text(x, y);
            self.set_focus(Focus::AgentInput);
            self.request_redraw();
            return true;
        }
        self.set_focus(Focus::AgentInput);
        if self.field_at(x, y) == Some(Focus::AgentInput) {
            self.click_field(x, y);
        }
        self.request_redraw();
        true
    }
}

impl ChatHit {
    /// 在审批或问题卡片上：答复的是画出来的那个请求。
    fn on_card(self) -> bool {
        matches!(
            self,
            ChatHit::Approve(_)
                | ChatHit::Choose(_)
                | ChatHit::ConfirmChoice
                | ChatHit::SkipQuestion
        )
    }
}

/// 审批要做的事，一句话。
pub(crate) fn approval_text(what: &ApprovalKind) -> String {
    match what {
        ApprovalKind::Permissions { permissions, .. } => {
            use winc_agent::chat::Permission;
            let details: Vec<String> = permissions
                .iter()
                .map(|permission| match permission {
                    Permission::Network => t!("agent-chat-permission-network").to_owned(),
                    Permission::Read(path) => {
                        t!("agent-chat-permission-read", path = path.as_str())
                    }
                    Permission::Write(path) => {
                        t!("agent-chat-permission-write", path = path.as_str())
                    }
                })
                .collect();
            t!(
                "agent-chat-ask-permissions",
                permissions = details.join("\n")
            )
        }
        ApprovalKind::Command { command, .. } => {
            t!("agent-chat-ask-command", command = short_command(command))
        }
        ApprovalKind::Files { changes, .. } => {
            let names: Vec<&str> = changes.iter().map(|c| c.path.as_str()).collect();
            t!(
                "agent-chat-ask-files",
                count = changes.len(),
                names = names.join("、")
            )
        }
        ApprovalKind::Tool { name, detail } => {
            let tool = format!("{name} {detail}");
            t!("agent-chat-ask-tool", tool = tool.trim_end())
        }
    }
}

/// 去掉 Agent 套在命令外面的 shell（`"…\\pwsh.exe" -Command "…"`、`bash -lc '…'`），截短，换行
/// 换成空格，只留真正要跑的命令。
pub(crate) fn short_command(command: &str) -> String {
    let inner = [" -Command ", " -lc ", " -c "]
        .iter()
        .find_map(|flag| command.split_once(flag).map(|(_, rest)| rest))
        .map_or(command, |rest| {
            let rest = rest.trim();
            let quoted = rest.len() >= 2
                && (rest.starts_with('"') && rest.ends_with('"')
                    || rest.starts_with('\'') && rest.ends_with('\''));
            if quoted {
                &rest[1..rest.len() - 1]
            } else {
                rest
            }
        });
    let flat = inner.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(COMMAND_LIMIT) {
        Some((cut, _)) => format!("{}…", &flat[..cut]),
        None => flat,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_wrapper_is_dropped() {
        let pwsh = r#""C:\\Users\\a\\pwsh.exe" -Command "rtk rg -n 'enum CommitGroup' crates""#;
        assert_eq!(short_command(pwsh), "rtk rg -n 'enum CommitGroup' crates");
        assert_eq!(short_command("bash -lc 'cargo test'"), "cargo test");
        assert_eq!(
            short_command("cargo   build\n--release"),
            "cargo build --release"
        );
        assert!(short_command(&"x".repeat(500)).ends_with('…'));
    }

    #[test]
    fn answers_stream_into_one_entry_until_a_break() {
        let mut chat = Session::default();
        chat.append_answer("Hel");
        chat.append_answer("lo");
        assert_eq!(chat.entries.len(), 1);
        assert_eq!(chat.entries[0].text, "Hello");
        chat.push(EntryKind::Note, "$ ls");
        chat.append_answer("next");
        assert_eq!(chat.entries.len(), 3);
        assert!(chat.entries[2].revision > chat.entries[0].revision);
    }
}

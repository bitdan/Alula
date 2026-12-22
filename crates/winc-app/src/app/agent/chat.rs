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
//! 打开面板时预先启动 Agent。续上沿用原编号，分叉另取编号，见 fork。

mod acp;
mod activity;
mod add;
mod attach;
mod context;
pub(crate) mod fault;
pub(crate) mod find;
mod flow;
pub(crate) mod fold;
mod footer;
pub(crate) mod fork;
pub(crate) mod handoff;
pub(crate) mod lead;
#[cfg(test)]
mod look_tests;
mod mention;
mod menu_keys;
mod models;
mod options;
mod panel;
mod paste;
mod plan;
mod question;
pub(crate) mod records;
pub(crate) mod refs;
mod resume;
pub(in crate::app::agent) mod rewind;
pub(super) mod saved;
mod select;
mod session;
mod status;
pub(crate) mod summary;
mod switch;
mod tips;
mod tools;
mod wording;

pub(crate) use add::attach_title;
pub(crate) use attach::Attachment;
pub(crate) use footer::{tokens_text, took_text};
pub(crate) use mention::MENTION_ROWS;
pub(crate) use options::{ChatMenu, MenuItem, MenuKind, mode_label};
pub(crate) use panel::{ChatView, DelegationScroll};
pub(crate) use plan::{limit_window, resets_text};
pub(crate) use question::Asking;
pub(crate) use resume::limit_row_text;
pub(crate) use saved::now as saved_now;
pub(in crate::app::agent) use saved::saved_name;
#[cfg(test)]
pub(in crate::app::agent) use saved::use_file_for_test;
pub(crate) use saved::{Record, forget, remember};
pub(crate) use select::{ChatPoint, ChatRun, chars_in};
pub(in crate::app::agent) use session::clean_name;
pub(crate) use session::{Effect, Restore, Session};
pub(crate) use status::{AgentRun, Strip, ago};
pub(crate) use tips::has_tip;
pub(crate) use tools::Tool;

use winc_agent::chat::{ApprovalKind, Backend, Capability, Decision, Event, Input};
use winc_i18n::t;

use crate::app::agent::AgentFocus;
use crate::app::lifecycle::notice::NoticeKind;
use crate::app::{App, Focus};
use crate::field::TextField;

/// 随提问带上的选中代码最多这么多字符。
pub(in crate::app::agent) const CONTEXT_LIMIT: usize = 20_000;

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
    /// 这一轮用掉的 token，和 `took` 记在同一段上。
    pub tokens: Option<winc_agent::chat::TurnUsage>,
    /// 这个提问开始的那一轮的编号，见 `rewind`；途中追加的、Agent 没给编号的没有。
    pub turn: Option<String>,
    /// 从这一段起连着的几个工具块折成的一行点开了，见 `fold`。
    pub unfolded: bool,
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
    /// 点指挥标记打开会话菜单。
    Lead,
    /// 从执行者回到指挥会话。
    BackToLead,
    /// 按任务编号打开执行者。
    OpenWorker(u32),
    /// 按会话编号停止执行者。
    StopWorker(u64),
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
    /// 顶栏的标题：给会话改名。
    Title,
    /// 顶栏的钟：在侧栏的「会话」视图里找会话。
    History,
    /// 打开或关掉对话的搜索条。
    Find,
    /// 搜索条上的上一处、下一处、关闭。
    FindPrevious,
    FindNext,
    FindClose,
    /// 点开或收起第几段的工具块。
    Toggle(usize),
    /// 点开或收起从第几段起折成一行的工具块。
    Fold(usize),
    /// 勾上或去掉「重置后自动继续」。
    AutoResume,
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
    /// 不再等交接摘要。
    CancelSummary,
    /// 把第几个附件（交接摘要）放进输入框里改。
    EditAttachment(usize),
    /// 回到对话的最下面。
    ToBottom,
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
    /// 工作树的准备命令：再运行一次、不等它、移除任务。
    RetrySetup,
    SkipSetup,
    RemoveTask,
    /// 打开终端并填好登录命令。
    Login,
    /// 追问里的「返回差异」「用到主会话」，见 `review::side`。
    SideBack,
    SideUse,
    /// 「查看本轮改动」，见 `review::turn`。
    TurnDiff,
    /// 「下一处」（真）、「上一处」（假）Agent 改动，见 `review::turn`。
    StepChange(bool),
    /// 上下文面板上别的地方：点了没有反应。
    MenuBody,
    /// 展开或收起上下文用量的一组明细。
    ContextGroup(usize),
    /// 压缩当前会话。
    Compact,
    /// 出错诊断卡片上的，见 `fault`。
    Fault(fault::FaultHit),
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
        self.set_focus(Focus::Agent(AgentFocus::Input));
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
        let resume = self.take_restore();
        self.start_agent_chat(resume.as_deref());
    }

    /// 对话是空的：取出要续上的会话（见 `Restore`），记录里的内容一起放回去；没有时另起。
    pub(super) fn take_restore(&mut self) -> Option<String> {
        let restore = std::mem::replace(&mut self.agent.chat.restore, Restore::Nothing);
        let auto = matches!(restore, Restore::Latest);
        let resume = match restore {
            _ if !self.agent.chat.entries.is_empty() => None,
            Restore::Latest => self.latest_agent_record().map(|record| {
                // 自动续上的工作树任务也能继续分叉。
                self.agent.chat.restore_links(&record);
                self.agent.chat.restore_mode(&record);
                self.agent.chat.dir = record.dir.into();
                self.agent.chat.task = record.task;
                record.session
            }),
            Restore::Id(id) => Some(id),
            Restore::Nothing => None,
        };
        if auto && let Some(id) = &resume {
            saved::opened(self.agent.chat.backend, id);
        }
        self.agent.chat.flow.auto_resume = auto && resume.is_some();
        resume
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
            if matches!(self.focus, Focus::Agent(focus) if focus.in_chat()) {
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
        if self.agent.chat.worker_running() && self.agent.chat.prep.is_some() {
            self.agent.chat.interrupt_turn();
            return;
        }
        self.agent.chat.flow.pause();
        self.agent.chat.mark_interrupted();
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
        if chat.worker_running() {
            self.flash(t!("agent-lead-busy"));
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

    /// 在这段会话里从头开始：停下 Agent，清空对话（记录留着，会话列表里还能续上原来的）。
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
            ChatHit::Lead => {
                if let Some(anchor) = self.agent_hit_rect(hit) {
                    self.toggle_agent_menu(MenuKind::More, anchor);
                }
            }
            ChatHit::OpenWorker(id) => self.open_agent_link(Some(id)),
            ChatHit::BackToLead => self.open_agent_link(None),
            ChatHit::StopWorker(id) => self.stop_link(id),
            ChatHit::Menu(kind) => {
                if let Some(anchor) = self.agent_hit_rect(hit) {
                    self.toggle_agent_menu(kind, anchor);
                }
            }
            ChatHit::Pick(index) => self.pick_agent_menu(index),
            ChatHit::MenuBody => {}
            ChatHit::ContextGroup(index) => self.toggle_context_group(index),
            ChatHit::Compact => self.compact_agent_chat(),
            ChatHit::Fault(hit) => self.press_agent_fault(hit),
            ChatHit::SubPick(index) => self.pick_agent_submenu(index),
            ChatHit::Send if self.agent.chat.busy() => self.stop_agent(),
            ChatHit::Send | ChatHit::Queue => self.send_agent_input(false),
            ChatHit::Steer => self.send_agent_input(true),
            ChatHit::RevisePlan => self.act_on_proposal(false),
            ChatHit::ExecutePlan => self.act_on_proposal(true),
            ChatHit::Login => self.prefill_agent_login(),
            ChatHit::RetryOpen => self.retry_agent_open(false),
            ChatHit::FreshSession => self.retry_agent_open(true),
            ChatHit::RemoveNext => {
                let s = &mut self.agent.chat;
                if let Some(next) = s.flow.waiting.front()
                    && let Some(body) = lead::report::body(&next.input)
                {
                    s.clear_report(body);
                }
                s.flow.remove_next();
            }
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
            ChatHit::Title => self.ask_rename_task(self.agent.chat.id),
            ChatHit::History => self.find_agent_sessions(),
            ChatHit::Find if self.agent.view.find.is_none() => self.open_agent_find(),
            ChatHit::Find | ChatHit::FindClose => self.close_agent_find(),
            ChatHit::FindPrevious => self.step_agent_find(false),
            ChatHit::FindNext => self.step_agent_find(true),
            ChatHit::Toggle(index) => self.toggle_agent_tool(index),
            ChatHit::Fold(index) => self.toggle_agent_fold(index),
            ChatHit::AutoResume => self.toggle_agent_auto_resume(),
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
            ChatHit::EditAttachment(index) => self.edit_agent_summary(index),
            ChatHit::CancelSummary => {
                self.agent
                    .chat
                    .cancel_carry(t!("agent-chat-summary-cancelled-reason"));
            }
            ChatHit::ToBottom => {
                self.agent.view.follow = true;
                self.agent.view.release_find();
            }
            ChatHit::CopyAnswer(index) => self.copy_agent_answer(index),
            ChatHit::DismissLive => self.dismiss_agent_live(),
            ChatHit::Approve(decision) => self.click_agent_approval(decision),
            ChatHit::Choose(i) => self.choose_agent_option(i),
            ChatHit::ConfirmChoice => self.confirm_agent_options(),
            ChatHit::RetrySetup => self.retry_agent_setup(),
            ChatHit::SkipSetup => self.skip_agent_setup(),
            ChatHit::RemoveTask => self.remove_stuck_agent_task(),
            ChatHit::SideBack => self.return_to_diff(),
            ChatHit::SideUse => self.use_side_answer(),
            ChatHit::TurnDiff => self.open_agent_turn(),
            ChatHit::StepChange(forward) => self.step_agent_change(forward),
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
    pub(in crate::app::agent) fn send_agent_input(&mut self, steer: bool) {
        let text = self.agent.view.input.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if text.split_whitespace().next() == Some("/resume") {
            self.agent.view.input.set_text("");
            self.agent.view.mention = None;
            self.open_cli_sessions();
            return;
        }
        // Agent 在等问题的答案：写的就是答案。
        if self.answer_agent_question_text(&text) {
            self.agent.view.input.set_text("");
            return;
        }
        // 计划在等批准：写的是修改意见。
        if self.revise_agent_plan(&text) {
            self.agent.view.input.set_text("");
            return;
        }
        let steer = steer && self.agent.chat.backend.supports(Capability::Steer);
        if self.agent.chat.flow.failed {
            self.retry_agent_open(false);
            return;
        }
        // 仓库的准备命令还没同意过：先问，问题留在输入框里，回答后再发。
        if self.agent_wants_worktree()
            && let Some(repo) = self.worktree_main_path().map(std::path::Path::to_path_buf)
            && self.ask_agent_setup(&repo, false)
        {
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
        let task = self.agent_wants_worktree();
        let preparing = self.agent.chat.prep.is_some();
        if !task
            && !preparing
            && !self.agent.chat.links.blocked
            && self.agent.chat.chat.is_none()
            && !self.start_agent_chat(None)
        {
            return;
        }
        let chat = &mut self.agent.chat;
        let view = &mut self.agent.view;
        view.input = TextField::multiline();
        view.mention = None;
        view.attachments.clear();
        view.live_dismissed = None;
        view.follow = true;
        let mut shown = text.clone();
        if !labels.is_empty() {
            shown.push_str(&format!("\n\n↳ {}", labels.join(" · ")));
        }
        if task {
            self.start_agent_task(&text, shown, input);
        } else if steer {
            chat.push(EntryKind::User, shown);
        } else {
            chat.flow.question(shown, input);
            self.flush_agent_queue();
        }
        self.request_redraw();
    }

    /// 在打开的目录（没有时在当前目录；工作树任务在它的工作树里）启动选中的 Agent，`resume` 是
    /// 要续上的历史会话；失败时提示，返回是否启动了。
    pub(in crate::app::agent) fn start_agent_chat(&mut self, resume: Option<&str>) -> bool {
        let Some(proxy) = self.link.proxy.clone() else {
            return false;
        };
        // 工作树未建成时不能在原目录启动；准备成功后自动启动（见 `tasks::new`）。
        if self.agent.chat.prep.is_some()
            || self
                .agent
                .chat
                .links
                .worker
                .as_ref()
                .is_some_and(|w| w.tree_failed)
        {
            return false;
        }
        if self.agent.chat.links.blocked {
            return false;
        }
        if self.agent.chat.task.is_none() && self.agent.chat.links.worker.is_none() {
            self.agent.chat.dir = self.agent_cwd();
        }
        let program = self.agent_program(self.agent.chat.backend);
        let wake = crate::app::agent::tasks::wake_session(proxy, self.agent.chat.id);
        self.configure_lead();
        match self.agent.chat.launch(wake, program, resume) {
            Ok(()) => true,
            Err(message) => {
                // 面板开着时卡片已经说了。
                if !self.agent_chat_shown() {
                    self.notify(NoticeKind::Error, message);
                }
                false
            }
        }
    }

    /// 设置里指定的 `backend` 的程序；没指定时为 `None`（在 PATH 里找）。
    pub(crate) fn agent_program(&self, backend: Backend) -> Option<std::path::PathBuf> {
        let program = match backend {
            Backend::Claude => &self.config.agent.claude_path,
            Backend::Codex => &self.config.agent.codex_path,
            Backend::Antigravity => &self.config.agent.antigravity_path,
        };
        (program.as_deref().map(str::trim))
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from)
    }

    /// 把 Agent 的一个事件交给会话，再做它要窗口做的事。
    fn agent_chat_event(&mut self, event: Event) {
        // 改过文件、一轮结束：回答里说的文件可能刚建出来。
        if matches!(event, Event::Files(_) | Event::TurnDone { .. }) {
            self.agent.view.refs.forget_missing();
        }
        for effect in self.agent.chat.apply(event) {
            match effect {
                Effect::Flash(message) => self.flash(message),
                Effect::Warn(message) => self.notify(NoticeKind::Warning, message),
                Effect::PutBack(question) => self.put_back_question(&question),
                Effect::Follow => self.agent.view.follow = true,
                Effect::ChangesRecorded => self.agent.view.confirm_discard = false,
                Effect::ModelsChanged => self.refresh_agent_menu(),
                Effect::Remember(old) => remember(&self.agent.chat, old.as_deref()),
                Effect::Forget(backend, id) => {
                    forget(backend, &id);
                    self.link
                        .shared
                        .agents
                        .borrow_mut()
                        .removed_links
                        .push((backend, id));
                }
                Effect::StartFresh => {
                    self.start_agent_chat(None);
                }
                Effect::ChoicesChanged => self.save_agent_choices(),
            }
        }
        self.request_redraw();
    }

    /// 取走 Agent 送来的事件（[`AgentEvent::Session`]）。
    pub(crate) fn poll_agent_chat(&mut self) {
        let before = self.agent.chat.task_state();
        self.poll_agent_prep();
        for event in self.agent.chat.received() {
            self.agent_chat_event(event);
            if self.agent.chat.chat.is_none() {
                break;
            }
        }
        if !self.agent.chat.flow.waiting.is_empty() {
            self.flush_agent_queue();
        }
        self.refresh_agent_turn();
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
        if self.agent.chat.links.last_task > 0 || self.agent.chat.links.worker.is_some() {
            self.agent.tasks.records.refresh_list();
        }
        self.update_agent_mention();
        self.poll_agent_refs();
        self.update_turn_marks();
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
        let dy = match delta {
            winit::event::MouseScrollDelta::LineDelta(_, lines) => -lines * 3.0 * 20.0,
            winit::event::MouseScrollDelta::PixelDelta(p) => {
                let scale = (self.frame.renderer.as_ref()).map_or(1.0, |r| r.scale());
                -(p.y as f32) / scale
            }
        };
        if self.scroll_context_panel((x, y), dy) {
            return true;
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
        let view = &mut self.agent.view;
        if let Some(scroll) = &mut view.delegation
            && scroll.card.contains(x, y)
        {
            scroll.offset = (scroll.offset + dy).clamp(0., scroll.max);
            self.request_redraw();
            return true;
        }
        // 输入框里的字超出了框：滚动的是它，上限在绘制时按行数收紧。
        let text = &mut view.input.view;
        let rows = text.rows.last().map_or(0, |row| row + 1);
        if text.area.contains(x, y) && rows as f32 * text.line_height > text.area.h {
            text.scroll = (text.scroll + dy).max(0.0);
            self.request_redraw();
            return true;
        }
        view.scroll = (view.scroll + dy).max(0.0);
        view.follow = false;
        view.release_find();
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
            Some(
                ChatHit::Pick(_)
                    | ChatHit::SubPick(_)
                    | ChatHit::Menu(_)
                    | ChatHit::ContextGroup(_)
                    | ChatHit::Compact
                    | ChatHit::MenuBody
            )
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
            self.set_focus(Focus::Agent(AgentFocus::Input));
            self.request_redraw();
            return true;
        }
        let field =
            (self.field_at(x, y)).filter(|f| matches!(f, Focus::Agent(focus) if focus.in_chat()));
        self.set_focus(field.unwrap_or(Focus::Agent(AgentFocus::Input)));
        if field.is_some() {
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
            ChatHit::Fault(_)
                | ChatHit::Approve(_)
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
            let tool = wording::tool_title(&tool).unwrap_or(tool);
            t!("agent-chat-ask-tool", tool = tool.trim_end())
        }
        ApprovalKind::Delegation {
            title,
            text,
            folder,
            mode,
            ..
        } => t!(
            "agent-lead-ask",
            title = title.as_str(),
            text = text.as_str(),
            folder = folder.as_str(),
            mode = mode.as_str()
        ),
        ApprovalKind::Plan => t!("agent-chat-ask-plan").to_owned(),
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

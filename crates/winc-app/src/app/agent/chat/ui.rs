//! 聊天面板的点击、按键和滚轮，以及面板的开关：把它们变成会话的操作，再做会话要窗口做的事。

mod prewarm;

use alula_agent::chat::{Backend, Decision, Event, Input};
use winc_i18n::t;

use super::question::Reply;
use super::remote::{Done, Message, Op, Refused};
use super::{
    Effect, EntryKind, MenuKind, Restore, Strip, attach, fault, forget, lead, remember, saved,
};
use crate::app::agent::AgentFocus;
use crate::app::lifecycle::notice::NoticeKind;
use crate::app::{App, Focus};
use crate::field::TextField;

/// 聊天面板上能点的地方。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatHit {
    Workspace(u64),
    CheckModel(Option<usize>),
    /// 顶栏的 PR 图标：打开这段会话的「PR」卡片，见 `agent::pulls`。
    Pulls,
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
    Subagent(Option<usize>),
    /// 「后台任务」列表上的，见 `background`。
    Background(super::background::BackgroundHit),
    /// 发送；回答中是停止。
    Send,
    Steer,
    Queue,
    SteerNext,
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
    Media,
    MediaFile(usize),
    /// 搜索条上的上一处、下一处、关闭。
    FindPrevious,
    FindNext,
    FindClose,
    /// 看第几段的第几张图片。
    Picture(usize, usize),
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
    Aside(usize),
    /// 复制第几段所在这一轮的回答。
    CopyAnswer(usize),
    /// 从第几段回答处分叉。
    ForkAnswer(usize),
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
        self.show_talk();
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
        // 看设备或总览时不启动 Agent，回到会话时再启动。
        if self.agent_talking() {
            self.warm_agent_chat();
        }
        self.focus_agent_input();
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
    pub(in crate::app::agent) fn warm_agent_chat(&mut self) {
        if !self.agent_wanted()
            || self.agent.chat.get().chat.is_some()
            || self.agent.chat.get().flow.failed
        {
            return;
        }
        // 正等着接过来的对话，读好了再启动。
        if self.agent.chat.get().incoming.is_some() {
            return;
        }
        self.take_opened_by_phone();
        if self.agent.chat.get().chat.is_some() {
            return;
        }
        if !self.agent.chat.get().models_fresh {
            self.agent.chat.get_mut().load_cached_models();
        }
        let resume = self.take_restore();
        if !self.should_warm_agent_chat(resume.as_deref()) {
            return;
        }
        self.start_agent_chat(resume.as_deref());
    }

    /// 对话是空的：取出要续上的会话（见 `Restore`），记录里的内容一起放回去；没有时另起。
    pub(in crate::app::agent) fn take_restore(&mut self) -> Option<String> {
        let restore = std::mem::replace(&mut self.agent.chat.get_mut().restore, Restore::Nothing);
        let auto = matches!(restore, Restore::Latest);
        let resume = match restore {
            _ if !self.agent.chat.get().entries.is_empty() => None,
            Restore::Latest => self.latest_agent_record().map(|record| {
                // 自动续上的工作树任务也能继续分叉。
                self.agent.chat.get_mut().restore_links(&record);
                self.agent.chat.get_mut().restore_mode(&record);
                self.agent.chat.get_mut().dir = record.dir.into();
                self.agent.chat.get_mut().task = record.task;
                record.session
            }),
            Restore::Id(id) => Some(id),
            Restore::Nothing => None,
        };
        if auto && let Some(id) = &resume {
            saved::opened(self.agent.chat.get().backend, id);
        } else if auto && self.agent.chat.get().untouched() {
            self.agent.chat.get_mut().select_automatic_mode();
        }
        self.agent.chat.get_mut().flow.auto_resume = auto && resume.is_some();
        resume
    }

    /// Agent 在哪个目录工作：打开的目录，没有时为当前目录。
    pub(in crate::app::agent) fn agent_cwd(&self) -> std::path::PathBuf {
        (self.editor.root().map(std::path::Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default()
    }

    /// 面板正在显示会话，不是设备聊天或总览。
    pub(crate) fn agent_chat_shown(&self) -> bool {
        self.agent_talking() && self.agent_panel_shown()
    }

    /// 图标栏的 Agent 按钮：没显示时打开面板，显示着时收起它（对话和会话都留着）。
    fn toggle_agent_chat(&mut self) {
        if self.agent_panel_shown() {
            let dock = self.aux_tab_dock(crate::app::AuxTab::Agent);
            self.set_dock_open(dock, false);
            if matches!(self.focus, Focus::Agent(focus) if focus.in_chat()) {
                self.set_focus(Focus::Editor);
            }
            self.relayout();
            self.request_redraw();
        } else if self.agent_talking() {
            self.open_agent_chat();
        } else {
            self.reveal_agent_pane();
        }
    }

    /// 图标栏里 Agent 按钮所在的位置：(`x`, `y`) 在按钮上。
    pub(in crate::app) fn on_agent_button(&self, x: f32, y: f32) -> bool {
        self.agent.view.button.is_some_and(|r| r.contains(x, y))
    }

    /// 「Agent：停止回答」。
    pub(in crate::app) fn stop_agent(&mut self) {
        let mut chat = self.agent.chat.get_mut();
        // 执行者的进程还没打开：这里只让排着的先不发，侧栏上的「停止」才结束它。
        if chat.worker_running() && chat.flow.opening && chat.prep.is_none() {
            chat.flow.pause();
            chat.mark_interrupted();
            drop(chat);
            self.flash(t!("agent-chat-not-busy"));
            return;
        }
        drop(chat);
        if self.run_agent_op(Op::Stop).is_err() {
            self.flash(t!("agent-chat-not-busy"));
        }
    }

    /// 选中的 Agent 换成 `backend`：正在进行的对话结束，另起一段。
    pub(super) fn switch_agent(&mut self, backend: Backend) {
        let mut chat = self.agent.chat.get_mut();
        if chat.backend == backend {
            return;
        }
        if chat.worker_running() {
            drop(chat);
            self.flash(t!("agent-lead-busy"));
            return;
        }
        chat.switch_to(backend);
        chat.select_automatic_mode();
        self.agent.view.forget_conversation();
        drop(chat);
        self.save_agent_choices();
        if self.agent_chat_shown() {
            self.warm_agent_chat();
        }
        self.request_redraw();
    }

    /// 在这段会话里从头开始：停下 Agent，清空对话（记录留着，会话列表里还能续上原来的）。
    pub(super) fn new_agent_chat(&mut self) {
        let mut chat = self.agent.chat.get_mut();
        chat.stop();
        chat.reset_conversation();
        chat.entries.clear();
        chat.select_automatic_mode();
        drop(chat);
        self.forget_agent_page();
        self.request_redraw();
    }

    /// 对话换成了新的一段：选区、滚动位置这些不留。
    pub(super) fn forget_agent_page(&mut self) {
        let view = &mut self.agent.view;
        view.forget_conversation();
        view.sel = None;
        view.scroll = 0.0;
        view.follow = true;
    }

    /// 在编辑器里打开整段对话（只读的 Markdown），可以选中、复制、搜索。
    pub(super) fn export_agent_chat(&mut self) {
        let chat = self.agent.chat.get();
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
        drop(chat);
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
            ChatHit::CheckModel(index) => self.open_check(index),
            ChatHit::MenuBody => {}
            ChatHit::ContextGroup(index) => self.toggle_context_group(index),
            ChatHit::Compact => self.compact_agent_chat(),
            ChatHit::Fault(hit) => self.press_agent_fault(hit),
            ChatHit::SubPick(index) => self.pick_agent_submenu(index),
            ChatHit::Send if self.agent.chat.get().busy() => self.stop_agent(),
            ChatHit::Send | ChatHit::Queue => self.send_agent_input(false),
            ChatHit::Steer => self.send_agent_input(true),
            ChatHit::RevisePlan => self.act_on_proposal(false),
            ChatHit::ExecutePlan => self.act_on_proposal(true),
            ChatHit::Login => self.prefill_agent_login(),
            ChatHit::RetryOpen => self.retry_agent_open(false),
            ChatHit::FreshSession => self.retry_agent_open(true),
            ChatHit::SteerNext => {
                if self.agent.chat.get_mut().steer_next() {
                    self.agent.view.follow = true;
                } else {
                    self.flash(t!("agent-chat-queued-not-steerable"));
                }
            }
            ChatHit::RemoveNext => {
                let s = &mut *self.agent.chat.get_mut();
                if let Some(next) = s.flow.waiting.front()
                    && let Some(body) = lead::report::body(&next.input)
                {
                    s.clear_report(body);
                }
                s.flow.remove_next();
            }
            ChatHit::SendNext => {
                if self.run_agent_op(Op::SendNext) == Ok(Done::Sent) {
                    self.agent.view.follow = true;
                }
            }
            ChatHit::New if self.agent.chat.get().flow.failed => self.retry_agent_open(true),
            ChatHit::New => self.open_new_chat(),
            ChatHit::Workspace(id) => {
                if self.agent.chat.get().id == id
                    && let Some(anchor) = self.agent_hit_rect(hit)
                {
                    let target = crate::app::input::context_menu::MenuTarget::AgentTask(id);
                    self.open_context_menu(target, (anchor.x, anchor.bottom()));
                }
            }
            ChatHit::Title => {
                let id = self.agent.chat.get().id;
                self.ask_rename_task(id);
            }
            ChatHit::Media => self.toggle_chat_media(),
            ChatHit::MediaFile(index) => self.open_chat_file(index),
            ChatHit::History => self.find_agent_sessions(),
            ChatHit::Find if self.agent.view.find.is_none() => self.open_agent_find(),
            ChatHit::Find | ChatHit::FindClose => self.close_agent_find(),
            ChatHit::Pulls => self.open_chat_pulls(),
            ChatHit::FindPrevious => self.step_agent_find(false),
            ChatHit::FindNext => self.step_agent_find(true),
            ChatHit::Toggle(index) => self.toggle_agent_tool(index),
            ChatHit::Fold(index) => self.toggle_agent_fold(index),
            ChatHit::AutoResume => self.toggle_agent_auto_resume(),
            ChatHit::Diff(index) => self.open_agent_tool_diff(index),
            ChatHit::Subagent(index) => self.select_subagent(index),
            ChatHit::Changes => self.toggle_agent_strip(Strip::Changes),
            ChatHit::Strip(item) => self.toggle_agent_strip(item),
            ChatHit::Background(hit) => self.press_agent_background(hit),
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
                    .get_mut()
                    .cancel_carry(t!("agent-chat-summary-cancelled-reason"));
            }
            ChatHit::Picture(..) => self.press_chat_picture(hit),
            ChatHit::ToBottom => {
                self.agent.view.follow = true;
                self.agent.view.release_find();
            }
            ChatHit::Aside(index) => self.open_aside(index),
            ChatHit::CopyAnswer(index) => self.copy_agent_answer(index),
            ChatHit::ForkAnswer(index) => self.fork_agent_answer(index),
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
                self.answer_agent_question(Reply::Skip);
                self.flush_agent_queue();
            }
        }
        self.request_redraw();
    }

    /// 回答中默认追加，按住 Ctrl（macOS 上是 Command）才排队。
    pub(super) fn submit_agent_input(&mut self, cmd: bool) {
        let steer = !cmd && self.agent.chat.get().busy();
        self.send_agent_input(steer);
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
        if !shift && !cmd && self.suggestion_key(&event.logical_key) {
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Enter) if shift => {
                self.edit_field(|f| f.insert("\n"));
            }
            Key::Named(NamedKey::Enter) => self.submit_agent_input(cmd),
            Key::Named(NamedKey::Escape) if self.agent.view.media.is_some() => {
                self.toggle_chat_media()
            }
            // 回答中、输入框空着时 `Esc` 停止回答（同「Agent：停止回答」）；否则回到编辑区。
            Key::Named(NamedKey::Escape)
                if self.agent.chat.get().busy() && self.agent.view.input.text().is_empty() =>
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
        if self.agent.chat.get().incoming.is_some() {
            self.flash(t!("agent-pass-wait"));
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
        if self.workspace_blocked() {
            return;
        }
        if self.agent.chat.get().flow.failed {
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
        if self.prepare_current_workspace(steer) {
            return;
        }
        let attachments = self.agent_attachments_to_send();
        let files = self.agent_mentioned_files(&text);
        let (message, images) = attach::compose(self, &text, &attachments, files);
        // 能显示的图片画在气泡里，不用再写名字。
        let drawn = |a: &&super::Attachment| matches!(a, super::Attachment::Image(path) if alula_host::media::is_shown(path));
        let labels: Vec<String> = (attachments.iter().filter(|a| !drawn(a)))
            .map(|a| self.attachment_label(a))
            .collect();
        let mut input = vec![Input::Text(message)];
        input.extend(images.into_iter().map(Input::Image));
        let mut shown = text.clone();
        if !labels.is_empty() {
            shown.push_str(&format!("\n\n↳ {}", labels.join(" · ")));
        }
        // 正在回答的会话不会要新工作树，追加和新建任务碰不到一起。
        if self.agent_wants_worktree() {
            input.extend(self.agent.chat.get().skill_input(&text));
            if self.start_agent_task(&text, shown, input) {
                self.clear_agent_input();
            } else {
                self.flash(t!("workspace-unavailable"));
            }
            self.request_redraw();
            return;
        }
        let message = Message {
            text,
            shown,
            input,
            steer,
            sent: None,
        };
        match self.run_agent_op(Op::Send(message)) {
            // 没写进进程的已经在对话里，进程退出时另有说明。
            Ok(_) | Err(Refused::Lost) => self.clear_agent_input(),
            Err(Refused::NotSteerable) => self.flash(t!("agent-chat-not-steerable")),
            Err(_) => {}
        }
    }

    /// 消息交出去了：清空输入框和附件，滚到最底下。
    fn clear_agent_input(&mut self) {
        self.dismiss_suggestion();
        let view = &mut self.agent.view;
        view.input = TextField::multiline();
        view.mention = None;
        view.attachments.clear();
        view.live_dismissed = None;
        view.follow = true;
        self.request_redraw();
    }

    /// 设置里指定的 `backend` 的程序；没指定时为 `None`（在 PATH 里找）。
    pub(crate) fn agent_program(&self, backend: Backend) -> Option<std::path::PathBuf> {
        crate::app::agent::settings::program(&self.config.agent, backend)
    }

    /// 把 Agent 的一个事件交给会话，再做它要窗口做的事。
    pub(super) fn agent_chat_event(&mut self, event: Event) {
        // 改过文件、一轮结束：回答里说的文件可能刚建出来。
        if matches!(event, Event::TurnDone { .. }) {
            self.finish_workspace_turn();
        }
        if matches!(event, Event::Files(_) | Event::TurnDone { .. }) {
            self.agent.view.refs.forget_missing();
        }
        let suggest = self.observe_suggestion(&event);
        if matches!(event, Event::Suggestion(_)) {
            return;
        }
        let effects = self.agent.chat.get_mut().apply(event);
        if suggest {
            self.begin_suggestion();
        }
        for effect in effects {
            match effect {
                Effect::Flash(message) => self.flash(message),
                Effect::Warn(message) => self.notify(NoticeKind::Warning, message),
                Effect::PutBack(question) => self.put_back_question(&question),
                Effect::Rewound => self.conversation_cut(),
                Effect::Follow => self.agent.view.follow = true,
                Effect::ChangesRecorded => self.agent.view.confirm_discard = false,
                Effect::ModelsChanged => self.refresh_agent_menu(),
                Effect::Remember(old) => remember(&self.agent.chat.get(), old.as_deref()),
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
        let before = self.agent.chat.get().task_state();
        self.poll_agent_prep();
        self.agent.chat.get_mut().settle_pictures();
        let received = self.agent.chat.get().received();
        for event in received {
            self.agent_chat_event(event);
            if self.agent.chat.get().chat.is_none() {
                break;
            }
        }
        if !self.agent.chat.get().flow.waiting.is_empty() {
            self.flush_agent_queue();
        }
        if self.agent.chat.get_mut().take_command_edits() {
            self.agent.view.refs.forget_missing();
            self.agent.view.confirm_discard = false;
        }
        self.refresh_agent_turn();
        let news = self.agent.chat.get().news_since(before);
        if let Some(news) = news {
            let id = self.agent.chat.get().id;
            self.tell_agent_news(id, news);
        }
        self.request_redraw();
    }

    /// 每帧：设置关掉时停下会话。
    pub(in crate::app) fn agent_chat_tick(&mut self) {
        if self.agent.chat.get().chat.is_some() && !self.agent_wanted() {
            self.agent.chat.get_mut().stop();
        }
        if self.agent.chat.get().links.last_task > 0 || self.agent.chat.get().links.worker.is_some()
        {
            self.agent.tasks.records.refresh_list();
        }
        self.update_suggestion();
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
        if self.wheel_agent_pane((x, y), delta) {
            return true;
        }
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
        if self.scroll_context_panel((x, y), dy)
            || self.scroll_subagents((x, y), dy)
            || self.scroll_agent_background((x, y), dy)
        {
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
        if let Some(media) = &mut view.media {
            media.scroll = (media.scroll + dy).max(0.0);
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
        let stale = view.cards != self.agent.chat.get().cards;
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
        if self.click_agent_pane(x, y) {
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
                    | ChatHit::CheckModel(_)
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

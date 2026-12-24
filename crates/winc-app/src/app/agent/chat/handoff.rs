//! 顶栏「⋯」菜单：指挥、改名、导出、审查、压缩、收藏、删除，以及「换 Agent 继续」——把当前会话写成另一个 Agent 自己的
//! 新会话（见 `alula_agent::carry`），切过去续上它，历史原样带过去。

use alula_agent::chat::{Access, Backend, Capability, carried_mode};
use winc_i18n::t;

use super::options::{MenuItem, mode_label};
use super::records::SessionCommand;
use super::{EntryKind, Session, saved};
use crate::app::agent::AgentEvent;
use crate::app::{App, UserEvent};

/// 「⋯」菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoreAction {
    /// 给会话改名。
    Rename,
    /// 在编辑器里打开整段对话。
    Export,
    /// 审查未提交的更改。
    Review,
    /// 压缩上下文。
    Compact,
    /// 弹出「换 Agent 继续」的二级菜单，里面是下面两种。
    CarryMenu,
    /// 换到另一个 Agent 继续。
    Carry(Backend),
    /// 先写一份交接摘要，只带着它换到另一个 Agent。
    CarrySummary(Backend),
    /// 存成交接文件，给 Alula 以外的 Agent 读，见 `handoff_file`。
    HandoffFile,
    /// 复制在终端里续上这个会话的命令。
    CopyResume,
    Fork,
    /// 收藏或取消收藏，看打开菜单时的记录。
    Pin,
    /// 删除这段会话，见 `tasks::delete`。
    Delete,
    /// 允许 Claude 把任务交给 Codex。
    Lead,
}

impl MoreAction {
    /// 在「换 Agent 继续」的二级菜单里。
    fn carries(self) -> bool {
        matches!(
            self,
            Self::Carry(_) | Self::CarrySummary(_) | Self::HandoffFile
        )
    }

    /// 菜单里的第几组，组之间画分隔线：指挥、会话本身、对内容做的事、去别处继续、删除。
    fn group(self) -> u8 {
        match self {
            Self::Lead => 0,
            Self::Rename | Self::Pin | Self::Fork | Self::Export => 1,
            Self::Review | Self::Compact => 2,
            Self::CarryMenu
            | Self::Carry(_)
            | Self::CarrySummary(_)
            | Self::HandoffFile
            | Self::CopyResume => 3,
            Self::Delete => 4,
        }
    }
}

impl Session {
    /// 当前对话所在的会话：Agent 报过的，或者正要续上的。Claude 要等这次会话里第一次提问后才报
    /// 会话号，续上历史会话、还没提问时只能靠后者。
    pub(crate) fn known_session(&self) -> Option<&str> {
        (self.session.as_deref()).or(self.flow.resume.as_deref())
    }

    /// 现在实际生效的权限有多宽；不知道时为 `None`。
    pub(in crate::app::agent) fn access(&self) -> Option<Access> {
        let access = match self.mode() {
            Some(mode) => self.backend.access(&mode),
            None => self.configured,
        };
        // Antigravity 的全自动只在一次连接里有效；断开后留着的模式名已经不算数。
        if self.dynamic_options() && self.options.current.mode.is_none() {
            return access.min(Some(Access::Edits));
        }
        access
    }

    /// 权限不宽于 `before`（换过来之前实际生效的）：上次给这个 Agent 选的更宽时收紧，只用于这段
    /// 会话。返回要告诉用户的话；和换之前一样宽时没有。
    pub(super) fn limit_mode(&mut self, before: Option<Access>) -> Option<String> {
        // 换 Agent 是在电脑上做的，不再算设备开的。
        self.raised_by = None;
        let to = self.backend;
        let last = (self.settings.get(&to)).and_then(|s| s.mode.clone());
        let mode = carried_mode(to, last.as_deref(), before);
        let label = mode_label(mode.as_deref());
        if mode != last {
            self.own_mode = mode.map(Some);
            return Some(t!(
                "agent-chat-carry-mode-kept",
                mode = label,
                agent = to.name(),
                last = mode_label(last.as_deref())
            ));
        }
        let access = mode.and_then(|mode| to.access(&mode))?;
        (before.is_none_or(|before| access < before)).then(|| {
            t!(
                "agent-chat-carry-mode-stricter",
                mode = label,
                agent = to.name()
            )
        })
    }

    /// 能改名：说过话的会话；追问不能。
    pub(crate) fn can_rename(&self) -> bool {
        !self.side && !self.no_talk()
    }

    /// 现在能对这段会话做的事，按「⋯」菜单里的顺序。
    pub(crate) fn more_actions(&self) -> Vec<MoreAction> {
        let mut out = Vec::new();
        if self.can_lead() {
            out.push(MoreAction::Lead);
        }
        if self.can_rename() {
            out.push(MoreAction::Rename);
        }
        if !self.side && self.record_id().is_some() {
            out.extend([MoreAction::Pin, MoreAction::Fork]);
        }
        if !self.no_talk() {
            out.push(MoreAction::Export);
        }
        // 追问没有会话文件，续不上也带不走。
        if self.side {
            return out;
        }
        let idle = !self.busy();
        if self.backend.supports(Capability::Review) && idle && self.session.is_some() {
            out.push(MoreAction::Review);
        }
        let compact = if self.backend == Backend::Codex {
            idle && self.session.is_some()
        } else {
            self.can_compact() && self.known_session().is_some()
        };
        if self.backend.supports(Capability::Compact) && compact {
            out.push(MoreAction::Compact);
        }
        // 正在后台读这段会话时不再提供切换。
        if self.backend.supports(Capability::CarrySource)
            && idle
            && self.carrying.is_none()
            && self.known_session().is_some()
        {
            out.extend(
                (Backend::ALL.iter())
                    .filter(|&&b| b != self.backend && b.supports(Capability::CarryTarget))
                    .flat_map(|&b| [MoreAction::Carry(b), MoreAction::CarrySummary(b)]),
            );
            out.push(MoreAction::HandoffFile);
            if self.backend.supports(Capability::CarryTarget) {
                out.push(MoreAction::CopyResume);
            }
        }
        // 执行者的工作树还在时，要从会话列表里连同工作树一起移除。
        if (self.record_id().is_some() || !self.no_talk())
            && !(self.links.worker.as_ref()).is_some_and(|w| w.tree_root().is_some())
        {
            out.push(MoreAction::Delete);
        }
        out
    }

    /// 其中换 Agent 的几种：在二级菜单里。
    pub(super) fn carry_actions(&self) -> Vec<MoreAction> {
        (self.more_actions().into_iter())
            .filter(|action| action.carries())
            .collect()
    }

    /// 「⋯」菜单的各行：换 Agent 的几种并成一行。
    pub(super) fn more_rows(&self) -> Vec<MoreAction> {
        let mut rows = self.more_actions();
        if let Some(first) = rows.iter().position(|action| action.carries()) {
            rows.insert(first, MoreAction::CarryMenu);
            rows.retain(|action| !action.carries());
        }
        rows
    }

    /// 「换 Agent 继续」二级菜单的各项。
    pub(super) fn carry_items(&self) -> Vec<MenuItem> {
        (self.carry_actions().into_iter())
            .filter_map(|action| {
                let (to, label, detail) = match action {
                    MoreAction::Carry(to) => {
                        (to, to.name().to_owned(), t!("agent-chat-carry-full"))
                    }
                    MoreAction::CarrySummary(to) => (
                        to,
                        t!("agent-chat-carry-brief", agent = to.name()),
                        t!("agent-chat-carry-summary-detail"),
                    ),
                    MoreAction::HandoffFile => {
                        let detail = t!("agent-handoff-file-detail").to_owned();
                        let mut item =
                            MenuItem::new(t!("agent-handoff-file").into(), detail, false);
                        item.separator = true;
                        return Some(item);
                    }
                    _ => return None,
                };
                let mut item = MenuItem::new(label, detail.to_owned(), false);
                item.icon = Some(to);
                Some(item)
            })
            .collect()
    }

    /// 「⋯」菜单的各项。
    pub(crate) fn more_items(&self) -> Vec<MenuItem> {
        let mut group = None;
        let pinned = (self.record_id()).and_then(|id| saved::pinned(self.backend, id));
        (self.more_rows().into_iter())
            .map(|action| {
                let own_group = action.group();
                let separator = group.replace(own_group).is_some_and(|g| g != own_group);
                let label = match action {
                    MoreAction::Lead => {
                        let busy = self.active() || self.links.unfinished;
                        let mut item = MenuItem::new(
                            t!("agent-lead-switch").into(),
                            if busy {
                                t!("agent-lead-busy")
                            } else {
                                t!("agent-lead-detail")
                            }
                            .into(),
                            self.links.leads,
                        );
                        item.disabled = busy;
                        return item;
                    }
                    MoreAction::Rename => t!("agent-task-menu-rename"),
                    MoreAction::Export => t!("agent-chat-export"),
                    MoreAction::Review => t!("agent-chat-review"),
                    MoreAction::Compact => t!("agent-chat-compact"),
                    // 单独的两种只在二级菜单里，见 `carry_items`。
                    MoreAction::CarryMenu
                    | MoreAction::Carry(_)
                    | MoreAction::CarrySummary(_)
                    | MoreAction::HandoffFile => t!("agent-chat-carry-menu"),
                    MoreAction::Fork => t!("agent-session-fork"),
                    MoreAction::Pin => SessionCommand::Pin(pinned != Some(true)).label(),
                    MoreAction::Delete => SessionCommand::Delete.label(),
                    MoreAction::CopyResume => t!("agent-chat-copy-resume"),
                };
                let mut item = MenuItem::new(label.to_owned(), String::new(), false);
                item.submenu = action == MoreAction::CarryMenu;
                item.separator = separator;
                item.disabled = match action {
                    MoreAction::Fork => self.active() || self.prep.is_some(),
                    // 第一次提问后才有记录。
                    MoreAction::Pin => pinned.is_none(),
                    MoreAction::Delete => !self.can_delete(),
                    _ => false,
                };
                item
            })
            .collect()
    }
}

/// 在终端里续上会话 `id` 的命令。
fn resume_command(backend: Backend, id: &str) -> String {
    match backend {
        Backend::Claude => format!("claude --resume {id}"),
        Backend::Codex => format!("codex resume {id}"),
        Backend::Antigravity => String::new(),
    }
}

impl App {
    /// 选了「⋯」菜单的第 `index` 项。
    pub(in crate::app::agent) fn pick_more(&mut self, index: usize) {
        if let Some(action) = self.agent.chat.more_rows().get(index).copied() {
            self.run_more(action);
        }
    }

    /// 做「⋯」菜单或它的二级菜单里的 `action`。
    pub(in crate::app::agent) fn run_more(&mut self, action: MoreAction) {
        let chat = &self.agent.chat;
        match action {
            MoreAction::Fork if !chat.side && !chat.active() && chat.prep.is_none() => {
                self.fork_task(&chat.row(self.link.key))
            }
            MoreAction::Lead => self.toggle_agent_leads(),
            MoreAction::Rename => self.ask_rename_task(chat.id),
            MoreAction::Export => self.export_agent_chat(),
            MoreAction::Compact => self.compact_agent_chat(),
            MoreAction::Review if !chat.busy() => self.review_agent_changes(),
            MoreAction::Carry(to) => self.carry_agent_chat(to),
            MoreAction::CarrySummary(to) => self.summarize_agent_chat(to),
            MoreAction::HandoffFile => {
                if let Some(id) = chat.known_session().map(str::to_owned) {
                    let title = chat.title().unwrap_or_default();
                    self.save_handoff(chat.backend, id, chat.dir.clone(), title);
                }
            }
            MoreAction::Delete => {
                let row = chat.row(self.link.key);
                self.ask_delete_session((&row).into(), &row.title, row.branch.is_some());
            }
            MoreAction::Pin => {
                if let Some(id) = chat.record_id() {
                    saved::edit(chat.backend, id, |r| r.set_pinned(!r.pinned));
                    self.request_redraw();
                }
            }
            MoreAction::CopyResume => {
                if let Some(id) = chat.known_session().map(str::to_owned) {
                    let command = resume_command(chat.backend, &id);
                    self.set_clipboard(command, false);
                    self.flash(t!("agent-chat-resume-copied"));
                }
            }
            _ => {}
        }
    }

    /// 审查未提交的更改：Codex 有内置的，其余两家没有，发一条写好的提问。
    fn review_agent_changes(&mut self) {
        let chat = &self.agent.chat;
        if chat.backend == Backend::Codex {
            if let Some(session) = &chat.chat {
                session.review();
            }
            return;
        }
        if chat.chat.is_none() && !self.start_agent_chat(None) {
            return;
        }
        // 输入框里的草稿和附件留着。
        let text = t!("agent-chat-review-prompt").to_owned();
        let input = vec![alula_agent::chat::Input::Text(text.clone())];
        self.agent.chat.flow.question(text, input);
        self.agent.view.follow = true;
        self.flush_agent_queue();
        self.request_redraw();
    }

    /// 把当前会话换到 `to` 继续：写成 `to` 的新会话，切过去续上它。Antigravity 的来源要启动
    /// 它的程序读回放，放在后台；读好后再核实这段会话还闲着没人动过，才写文件、才切。
    fn carry_agent_chat(&mut self, to: Backend) {
        let cwd = self.agent_cwd();
        let from = self.agent.chat.backend;
        let program = self.agent_program(from);
        let chat = &mut self.agent.chat;
        if chat.busy() || chat.carrying.is_some() {
            return;
        }
        let Some(id) = chat.known_session().map(str::to_owned) else {
            return;
        };
        let pending = PendingCarry::new(chat, &cwd, &id, to);
        if from.supports(Capability::CarryTarget) {
            // Claude、Codex 直接读本地文件，照旧在界面线程上做。
            match alula_agent::carry::carry(from, &id, &cwd, to) {
                Ok(carried) => self.finish_carry(pending, from, Ok(carried)),
                Err(error) => self.flash(t!("agent-chat-carry-failed", error = error)),
            }
            return;
        }
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let window = self.link.key;
        chat.carrying = Some(pending.clone());
        chat.push(
            EntryKind::Note,
            t!("agent-chat-carry-reading", agent = to.name()),
        );
        self.request_redraw();
        winc_editor::background::spawn_blocking(move || {
            let read = alula_agent::sessions::conversation(&id, &cwd, program.as_deref())
                .map_err(|e| carry_read_error(&e));
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::CarryRead(
                window,
                Box::new((pending, read)),
            )));
        });
    }

    /// 后台读完了 Antigravity 的对话：只有发起的窗口还看着同一段会话、同一目录、闲着、没再
    /// 问过，才写新文件并切换；否则什么都不写，只说原因，可以再试。
    pub(crate) fn agent_carry_read(
        &mut self,
        from: Option<crate::winc::WindowKey>,
        pending: PendingCarry,
        read: Result<Vec<alula_agent::carry::Item>, String>,
    ) {
        let result = match self.take_carry(from, &pending) {
            Some(reason) => Err(reason.to_owned()),
            None => read.and_then(|items| {
                alula_agent::carry::write_items(&items, &pending.cwd, pending.to)
                    .map_err(|e| carry_write_error(&e))
            }),
        };
        // 异步的来源只有 Antigravity。
        self.finish_carry(pending, Backend::Antigravity, result);
    }

    /// 后台的结果到了：取下会话上的标记，返回不能再用它的原因；能用时为 `None`。
    pub(super) fn take_carry(
        &mut self,
        from: Option<crate::winc::WindowKey>,
        pending: &PendingCarry,
    ) -> Option<&'static str> {
        let cwd = self.agent_cwd();
        let chat = &mut self.agent.chat;
        // 标记只属于发起的窗口和它当时看着的会话；配对不上就什么都不做，但要告诉用户。
        let owned = from.is_some()
            && from == self.link.key
            && chat.id == pending.chat
            && chat.carrying.as_ref() == Some(pending);
        if !owned {
            return Some(t!("agent-chat-carry-stale-session"));
        }
        chat.carrying = None;
        chat.summing = None;
        if !winc_editor::same_folder(&chat.dir, &pending.dir)
            || !winc_editor::same_folder(&cwd, &pending.cwd)
        {
            Some(t!("agent-chat-carry-stale-folder"))
        } else if chat.busy() || chat.flow.turn() != pending.turns {
            Some(t!("agent-chat-carry-stale-asked"))
        } else {
            None
        }
    }

    /// 写好了新会话：切过去续上它；失败时只提示，原会话照常用。
    fn finish_carry(
        &mut self,
        pending: PendingCarry,
        from: Backend,
        carried: Result<alula_agent::carry::Carried, String>,
    ) {
        let carried = match carried {
            Ok(carried) => carried,
            Err(error) => {
                self.flash(t!("agent-chat-carry-failed", error = error));
                self.request_redraw();
                return;
            }
        };
        let to = pending.to;
        let before = self.agent.chat.access();
        let title = self.agent.chat.title();
        self.switch_agent(to);
        self.enter_carried(from, to, before, title, carried);
    }

    /// 正看着的会话（已经是 `to` 的）从头续上写好的 `carried`；`before` 是换之前实际生效的权限。
    pub(super) fn enter_carried(
        &mut self,
        from: Backend,
        to: Backend,
        before: Option<Access>,
        title: Option<String>,
        carried: alula_agent::carry::Carried,
    ) {
        self.new_agent_chat();
        let mode_note = self.agent.chat.limit_mode(before);
        let started = self.start_agent_chat(Some(&carried.id));
        self.agent.chat.session = Some(carried.id.clone());
        // 会话文件已经写好，不等第一个问题就记下：没问就重启，也还用收紧后的权限。
        self.agent.chat.saved_title = title;
        saved::remember(&self.agent.chat, None);
        let said = t!(
            "agent-chat-carried",
            from = from.name(),
            to = to.name(),
            command = carried.command
        );
        if started {
            // 历史随后才读回来：等它显示完再说，免得被顶到最上面。
            let chat = &mut self.agent.chat;
            chat.after_history = Some(match mode_note {
                Some(note) => format!("{note}\n\n{said}"),
                None => said,
            });
        } else {
            for note in mode_note.into_iter().chain([said]) {
                self.agent.chat.push(EntryKind::Note, note);
            }
        }
        self.request_redraw();
    }
}

/// 正在后台读的换 Agent 请求：读完后核对这几项，变了就不切。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingCarry {
    /// 发起时的会话（进程内编号）。
    pub chat: u64,
    /// 会话工作的目录。
    pub dir: std::path::PathBuf,
    /// 窗口打开的目录。
    pub cwd: std::path::PathBuf,
    /// 来源会话的编号。
    pub source: String,
    /// 要换到的 Agent。
    pub to: Backend,
    /// 发起时已经问过几轮。
    pub turns: u64,
}

impl PendingCarry {
    /// 现在把 `chat`（来源会话 `source`）换到 `to`。
    pub(super) fn new(chat: &Session, cwd: &std::path::Path, source: &str, to: Backend) -> Self {
        Self {
            chat: chat.id,
            dir: chat.dir.clone(),
            cwd: cwd.to_path_buf(),
            source: source.to_owned(),
            to,
            turns: chat.flow.turn(),
        }
    }
}

/// 读 Antigravity 对话失败时要提示的话：能认出原因的用界面文案，其余原样。
pub(super) fn carry_read_error(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => {
            super::super::oneshot::start_error(Backend::Antigravity, error)
        }
        std::io::ErrorKind::PermissionDenied => t!("agent-acp-auth").to_owned(),
        std::io::ErrorKind::TimedOut => {
            t!("agent-oneshot-timeout", agent = Backend::Antigravity.name())
        }
        std::io::ErrorKind::Unsupported => t!("agent-acp-incompatible").to_owned(),
        _ if error.to_string() == alula_agent::sessions::EMPTY => {
            t!("agent-chat-carry-empty").to_owned()
        }
        _ => error.to_string(),
    }
}

/// 写新会话文件失败时要提示的话。
pub(super) fn carry_write_error(error: &str) -> String {
    if error == alula_agent::sessions::EMPTY {
        t!("agent-chat-carry-empty").to_owned()
    } else {
        error.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antigravity_offers_carry_out_but_not_copy_resume_and_hides_it_while_reading() {
        let mut chat = Session {
            backend: Backend::Antigravity,
            session: Some("s".into()),
            ..Session::default()
        };
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Pin,
                MoreAction::Fork,
                MoreAction::Review,
                MoreAction::Carry(Backend::Claude),
                MoreAction::CarrySummary(Backend::Claude),
                MoreAction::Carry(Backend::Codex),
                MoreAction::CarrySummary(Backend::Codex),
                MoreAction::HandoffFile,
                MoreAction::Delete
            ]
        );
        // 正在后台读：不再提供切换，读完失败后又能再试。
        chat.carrying = Some(PendingCarry {
            chat: chat.id,
            dir: std::path::PathBuf::new(),
            cwd: std::path::PathBuf::new(),
            source: "s".into(),
            to: Backend::Claude,
            turns: 0,
        });
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Pin,
                MoreAction::Fork,
                MoreAction::Review,
                MoreAction::Delete
            ]
        );
        chat.carrying = None;
        assert!(
            chat.more_actions()
                .contains(&MoreAction::Carry(Backend::Claude))
        );
    }

    #[test]
    fn carrying_is_offered_only_for_an_idle_session_and_to_the_other_agent() {
        let mut chat = Session {
            backend: Backend::Claude,
            ..Session::default()
        };
        assert_eq!(chat.more_actions(), [MoreAction::Lead]);
        chat.push(EntryKind::User, "问");
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Lead,
                MoreAction::Rename,
                MoreAction::Export,
                MoreAction::Delete
            ]
        );
        chat.session = Some("abc".into());
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Lead,
                MoreAction::Rename,
                MoreAction::Pin,
                MoreAction::Fork,
                MoreAction::Export,
                MoreAction::Review,
                MoreAction::Compact,
                MoreAction::Carry(Backend::Codex),
                MoreAction::CarrySummary(Backend::Codex),
                MoreAction::HandoffFile,
                MoreAction::CopyResume,
                MoreAction::Delete
            ]
        );
        // 指挥｜会话本身四项｜审查、压缩｜换 Agent、复制命令｜删除。
        let lines: Vec<_> = (chat.more_items().iter().enumerate())
            .filter(|(_, item)| item.separator)
            .map(|(at, _)| at)
            .collect();
        assert_eq!(lines, [1, 5, 7, 9]);
        chat.backend = Backend::Codex;
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Rename,
                MoreAction::Pin,
                MoreAction::Fork,
                MoreAction::Export,
                MoreAction::Review,
                MoreAction::Compact,
                MoreAction::Carry(Backend::Claude),
                MoreAction::CarrySummary(Backend::Claude),
                MoreAction::HandoffFile,
                MoreAction::CopyResume,
                MoreAction::Delete
            ]
        );
        let items = chat.more_items();
        assert_eq!(items.len(), 9);
        assert!(items[6].submenu, "换 Agent 的两种并成一行");
        assert_eq!(items[7].label, t!("agent-chat-copy-resume"));
        assert_eq!(resume_command(Backend::Codex, "abc"), "codex resume abc");
    }

    #[test]
    fn a_resumed_session_can_be_carried_before_the_first_question() {
        let mut chat = Session {
            backend: Backend::Claude,
            ..Session::default()
        };
        chat.flow.resume = Some("old".into());
        assert_eq!(chat.known_session(), Some("old"));
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Lead,
                MoreAction::Pin,
                MoreAction::Fork,
                MoreAction::Compact,
                MoreAction::Carry(Backend::Codex),
                MoreAction::CarrySummary(Backend::Codex),
                MoreAction::HandoffFile,
                MoreAction::CopyResume,
                MoreAction::Delete
            ]
        );
        assert_eq!(
            resume_command(chat.backend, chat.known_session().unwrap()),
            "claude --resume old"
        );
        assert!(chat.more_items()[3].separator, "没有审查时线画在压缩上面");
        chat.session = Some("new".into());
        assert_eq!(chat.known_session(), Some("new"));
    }
}

#[cfg(test)]
#[path = "handoff/tests.rs"]
pub(super) mod carry_tests;

//! 「⋯」菜单各项的动作，和换 Agent 时的切换。

use crate::app::agent::chat::{EntryKind, saved};
use alula_agent::chat::{Access, Backend, Capability};
use winc_i18n::t;

use super::{MoreAction, PendingCarry, carry_read_error, carry_write_error, resume_command};
use crate::app::agent::AgentEvent;
use crate::app::{App, UserEvent};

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
                self.fork_task(&chat.row(self.agent_window()))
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
                let row = chat.row(self.agent_window());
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
    pub(in crate::app::agent::chat) fn take_carry(
        &mut self,
        from: Option<crate::winc::WindowKey>,
        pending: &PendingCarry,
    ) -> Option<&'static str> {
        let cwd = self.agent_cwd();
        let here = from.is_some() && from == self.link.key;
        self.agent.chat.take_carry(here, &cwd, pending)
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
    pub(in crate::app::agent::chat) fn enter_carried(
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

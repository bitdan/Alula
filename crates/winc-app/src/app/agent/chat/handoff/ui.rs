//! 「⋯」菜单各项的动作，和换 Agent 时的切换。

use crate::app::agent::chat::saved;
use alula_agent::chat::{Access, Backend, Capability};
use winc_i18n::t;

use super::{MoreAction, PendingCarry, resume_command, write_carried};
use crate::app::agent::AgentEvent;
use crate::app::{App, UserEvent};

impl App {
    /// 选了「⋯」菜单的第 `index` 项。
    pub(in crate::app::agent) fn pick_more(&mut self, index: usize) {
        let action = self.agent.chat.get().more_rows().get(index).copied();
        if let Some(action) = action {
            self.run_more(action);
        }
    }

    /// 做「⋯」菜单或它的二级菜单里的 `action`。
    pub(in crate::app::agent) fn run_more(&mut self, action: MoreAction) {
        let chat = self.agent.chat.get();
        match action {
            MoreAction::Fork if !chat.side && !chat.active() && chat.prep.is_none() => {
                let row = chat.row(self.agent_window());
                drop(chat);
                self.fork_task(&row);
            }
            MoreAction::Lead => {
                drop(chat);
                self.toggle_agent_leads();
            }
            MoreAction::Rename => {
                let id = chat.id;
                drop(chat);
                self.ask_rename_task(id);
            }
            MoreAction::Export => {
                drop(chat);
                self.export_agent_chat();
            }
            MoreAction::Compact => {
                drop(chat);
                self.compact_agent_chat();
            }
            MoreAction::Review if !chat.busy() => {
                drop(chat);
                self.review_agent_changes();
            }
            MoreAction::Carry(to) => {
                drop(chat);
                self.carry_agent_chat(to);
            }
            MoreAction::CarrySummary(to) => {
                drop(chat);
                self.summarize_agent_chat(to);
            }
            MoreAction::HandoffFile => {
                if let Some(id) = chat.known_session().map(str::to_owned) {
                    let title = chat.title().unwrap_or_default();
                    let (backend, dir) = (chat.backend, chat.dir.clone());
                    drop(chat);
                    self.save_handoff(backend, id, dir, title);
                }
            }
            MoreAction::Delete => {
                let row = chat.row(self.agent_window());
                drop(chat);
                self.ask_delete_session((&row).into(), &row.title, row.branch.is_some());
            }
            MoreAction::Pin => {
                if let Some(id) = chat.record_id() {
                    saved::edit(chat.backend, id, |r| r.set_pinned(!r.pinned));
                    drop(chat);
                    self.request_redraw();
                }
            }
            MoreAction::CopyResume => {
                if let Some(id) = chat.known_session().map(str::to_owned) {
                    let command = resume_command(chat.backend, &id);
                    drop(chat);
                    self.set_clipboard(command, false);
                    self.flash(t!("agent-chat-resume-copied"));
                }
            }
            _ => {}
        }
    }

    /// 审查未提交的更改：Codex 有内置的，其余两家没有，发一条写好的提问。
    fn review_agent_changes(&mut self) {
        let chat = self.agent.chat.get();
        if chat.backend == Backend::Codex {
            if let Some(session) = &chat.chat {
                session.review();
            }
            return;
        }
        let started = chat.chat.is_some();
        drop(chat);
        if !started && !self.start_agent_chat(None) {
            return;
        }
        // 输入框里的草稿和附件留着。
        let text = t!("agent-chat-review-prompt").to_owned();
        let input = vec![alula_agent::chat::Input::Text(text.clone())];
        self.agent.chat.get_mut().flow.question(text, input);
        self.agent.view.follow = true;
        self.flush_agent_queue();
        self.request_redraw();
    }

    /// 把当前会话换到 `to` 继续：写成 `to` 的新会话，切过去续上它。Antigravity 的来源要启动
    /// 它的程序读回放，放在后台；读好后再核实这段会话还闲着没人动过，才写文件、才切。
    fn carry_agent_chat(&mut self, to: Backend) {
        let from = self.agent.chat.get().backend;
        let proxy = self.link.proxy.clone();
        // 没有后台可用时读不了，也不留下「正在读」。
        if !from.supports(Capability::CarryTarget) && proxy.is_none() {
            return;
        }
        let (cwd, settings) = (self.agent_cwd(), self.agent_settings());
        let Some(job) = self.agent.chat.get_mut().begin_carry(to, &cwd, &settings) else {
            return;
        };
        if job.quick() {
            // Claude、Codex 直接读本地文件，照旧在界面线程上做。
            let carried = (job.run()).and_then(|items| write_carried(&items, &cwd, to));
            self.finish_carry(to, from, carried);
            return;
        }
        let Some(proxy) = proxy else {
            return;
        };
        let window = self.link.key;
        self.request_redraw();
        winc_editor::background::spawn_blocking(move || {
            let read = job.run();
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::CarryRead(
                window,
                Box::new((job.pending, read)),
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
        let cwd = self.agent_cwd();
        let here = self.sent_from_here(from);
        let result = self
            .agent
            .chat
            .get_mut()
            .carry_read(here, &cwd, &pending, read);
        // 异步的来源只有 Antigravity。
        self.finish_carry(pending.to, Backend::Antigravity, result);
    }

    /// 后台的结果是由这个窗口发起的。
    pub(in crate::app::agent::chat) fn sent_from_here(
        &self,
        from: Option<crate::winc::WindowKey>,
    ) -> bool {
        from.is_some() && from == self.link.key
    }

    /// 写好了新会话：切过去续上它；失败时只提示，原会话照常用。
    fn finish_carry(
        &mut self,
        to: Backend,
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
        let before = self.agent.chat.get().access();
        let title = self.agent.chat.get().title();
        self.switch_agent(to);
        self.enter_carried(from, before, title, &carried);
    }

    /// 正看着的会话（已经是目标 Agent 的）从头续上写好的 `carried`；`before` 是换之前实际生效的权限。
    pub(in crate::app::agent::chat) fn enter_carried(
        &mut self,
        from: Backend,
        before: Option<Access>,
        title: Option<String>,
        carried: &alula_agent::carry::Carried,
    ) {
        let launcher = self.agent_launcher();
        let mut chat = self.agent.chat.get_mut();
        let started = chat.enter_carried(from, before, title, carried, &launcher);
        drop(chat);
        self.forget_agent_page();
        self.tell_agent_not_started(&started);
        self.request_redraw();
    }
}

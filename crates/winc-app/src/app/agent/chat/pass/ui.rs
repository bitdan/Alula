//! 右键菜单里的「换 Agent 继续」，以及读好、写好以后窗口要做的事，见 [`super`]。

use std::cell::RefMut;
use std::path::PathBuf;

use alula_agent::carry::Item;
use alula_agent::chat::Backend;
use winc_i18n::t;

use super::super::fork::Source;
use super::super::summary::Written;
use super::super::{Record, Session};
use super::{NotReceived, Order, Pass, Passed, record_access, save_file, targets, usual_writer};
use crate::app::agent::AgentEvent;
use crate::app::agent::tasks::TaskRow;
use crate::app::input::context_menu::MenuEntry;
use crate::app::{App, NoticeAction, NoticeKind, UserEvent};

/// 右键菜单里的「换 Agent 继续」，`item` 把一项变成菜单的命令。
fn submenu(backend: Backend, item: impl Fn(Pass) -> MenuEntry) -> MenuEntry {
    let mut items: Vec<_> = targets(backend)
        .flat_map(|to| [item(Pass::Full(to)), item(Pass::Summary(to))])
        .collect();
    items.extend([MenuEntry::Separator, item(Pass::File)]);
    MenuEntry::Submenu(t!("agent-chat-carry-menu").to_owned(), items)
}

impl App {
    /// 开着的会话 `row` 的「换 Agent 继续」；正在回答、等答复、准备或正在读取时没有。
    pub(in crate::app::agent) fn task_pass_menu(
        &self,
        row: &TaskRow,
        item: impl Fn(Pass) -> MenuEntry,
    ) -> Option<MenuEntry> {
        self.can_pass_task(row).then(|| submenu(row.backend, item))
    }

    fn can_pass_task(&self, row: &TaskRow) -> bool {
        row.can_pass(Some(&self.agent.chat.get()))
    }

    /// 只有记录的会话 `r` 的「换 Agent 继续」。
    pub(in crate::app::agent::chat) fn record_pass_menu(
        &self,
        r: &Record,
        item: impl Fn(Pass) -> MenuEntry,
    ) -> Option<MenuEntry> {
        self.can_pass_record(r).then(|| submenu(r.backend, item))
    }

    fn can_pass_record(&self, r: &Record) -> bool {
        (self.link.shared.agents.borrow()).can_pass_record(r, Some(&self.agent.chat.get()))
    }

    /// 对开着的会话 `row` 做 `pass`。
    pub(in crate::app::agent) fn pass_task(&mut self, row: &TaskRow, pass: Pass) {
        // 菜单开着的时候可能又开始回答了。
        if !self.can_pass_task(row) {
            self.flash(t!("agent-pass-busy"));
            return;
        }
        let Some(source) = self.fork_source(row, None) else {
            return;
        };
        let writer = |to| {
            let hub = self.link.shared.agents.borrow();
            let here = self.agent.chat.get();
            let found = (hub.parked().chain([&*here])).find(|s| s.id == row.id);
            found.map_or_else(|| usual_writer(row.backend, to), |s| s.summary_writer(to))
        };
        let order = pass.order(row.access, writer);
        self.pass_on(source, order);
    }

    /// 对只有记录的会话 `r` 做 `pass`。
    pub(in crate::app::agent::chat) fn pass_record(&mut self, r: &Record, pass: Pass) {
        if !self.can_pass_record(r) {
            self.flash(t!("agent-pass-busy"));
            return;
        }
        let order = pass.order(record_access(r), |to| usual_writer(r.backend, to));
        self.pass_on(super::super::fork::record_source(r), order);
    }

    fn pass_on(&mut self, mut source: Source, order: Option<Order>) {
        match order {
            Some(order) => {
                source.pass = Some(order);
                self.route_fork(source);
            }
            None => self.save_handoff(source.backend, source.id, source.dir, source.title),
        }
    }

    /// 在开着原会话目录的窗口里：开一段目标 Agent 的空会话，在后台读原来的对话。
    pub(in crate::app::agent::chat) fn begin_pass(&mut self, source: Source, order: Order) {
        let settings = self.agent_settings();
        let (next, job) = self.agent.chat.get().receiving(source, order, &settings);
        self.reset_session_page();
        self.show_agent_session(next);
        self.open_agent_chat();
        self.request_redraw();
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        winc_editor::background::spawn_blocking(move || {
            let passed = job.run();
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Passed(Box::new(passed))));
        });
    }

    /// 后台做完了一件。
    pub(in crate::app::agent) fn agent_passed(&mut self, passed: Passed) {
        match passed {
            Passed::Read(chat, items) => self.pass_read(chat, items),
            Passed::Summary(chat, written) => self.pass_summarized(chat, written),
            Passed::File(file) => self.handoff_saved(file),
        }
        self.request_redraw();
    }

    /// 窗口还看着会话 `chat` 时返回它；已经离开的，那时已经说过了。
    fn receiving_chat(&mut self, chat: u64) -> Option<RefMut<'_, Session>> {
        Some(self.agent.chat.get_mut()).filter(|s| s.id == chat)
    }

    fn pass_read(&mut self, chat: u64, items: Result<Vec<Item>, String>) {
        let cwd = self.agent_cwd();
        let Some(mut session) = self.receiving_chat(chat) else {
            return;
        };
        let received = session.receive_read(items, &cwd);
        drop(session);
        match received {
            Ok((incoming, carried)) => {
                let title = Some(incoming.title).filter(|t| !t.trim().is_empty());
                self.enter_carried(incoming.from, incoming.order.before, title, &carried);
                self.save_agent_choices();
            }
            Err(why) => self.pass_failed(why),
        }
    }

    fn pass_summarized(&mut self, chat: u64, written: Result<Written, Option<String>>) {
        let Some(mut session) = self.receiving_chat(chat) else {
            return;
        };
        let received = session.receive_written(written);
        drop(session);
        match received {
            Ok((from, written)) => self.attach_summary(from, &written),
            Err(why) => self.pass_failed(why),
        }
    }

    fn pass_failed(&mut self, why: NotReceived) {
        if why == NotReceived::Failed {
            self.agent.view.follow = true;
        }
    }

    /// 把 `backend` 的会话 `id` 存成交接文件。
    pub(in crate::app::agent::chat) fn save_handoff(
        &mut self,
        backend: Backend,
        id: String,
        dir: PathBuf,
        title: String,
    ) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let program = self.agent_program(backend);
        self.flash(t!("agent-handoff-saving"));
        winc_editor::background::spawn_blocking(move || {
            let file = save_file(backend, &id, &dir, &title, program.as_deref());
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Passed(Box::new(
                Passed::File(file),
            ))));
        });
    }

    fn handoff_saved(&mut self, file: Result<PathBuf, String>) {
        match file {
            Ok(path) => {
                let prompt = t!("agent-handoff-prompt", path = path.display().to_string());
                self.set_clipboard(prompt, false);
                let text = t!("agent-handoff-saved").to_owned();
                self.notify_with(NoticeKind::Done, text, NoticeAction::Reveal(path));
            }
            Err(error) => {
                self.notify(NoticeKind::Error, t!("agent-handoff-failed", error = error));
            }
        }
    }
}

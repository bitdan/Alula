//! 右键菜单里的「换 Agent 继续」，以及读好、写好以后窗口要做的事，见 [`super`]。

use std::path::PathBuf;
use std::sync::Arc;

use alula_agent::carry::Item;
use alula_agent::chat::{Access, Backend};
use winc_i18n::t;

use super::super::fork::Source;
use super::super::handoff::carry_write_error;
use super::super::summary::Written;
use super::super::{EntryKind, Record, Restore};
use super::{Incoming, Order, Pass, Passed, read, record_access, summary, targets, usual_writer};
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
    /// 正在把 `backend` 的会话 `id` 换到别处。
    fn passing(&self, backend: Backend, id: &str) -> bool {
        (self.agent.chat.incoming.as_ref()).is_some_and(|i| i.from == backend && i.source == id)
    }

    /// 开着的会话 `row` 的「换 Agent 继续」；正在回答、等答复、准备或正在读取时没有。
    pub(in crate::app::agent) fn task_pass_menu(
        &self,
        row: &TaskRow,
        item: impl Fn(Pass) -> MenuEntry,
    ) -> Option<MenuEntry> {
        self.can_pass_task(row).then(|| submenu(row.backend, item))
    }

    fn can_pass_task(&self, row: &TaskRow) -> bool {
        row.can_fork()
            && !row.carrying
            && !row.integrating
            && !(row.worker.as_ref()).is_some_and(|w| w.running || w.cleanup.is_some())
            && !(row.session.as_ref()).is_some_and(|id| self.passing(row.backend, id))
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
        let hub = self.link.shared.agents.borrow();
        // 列表画出来以后可能已经在别处打开了。
        let live = (hub.overview().sessions.iter()).find(|row| row.matches(r));
        !r.pending_cleanup()
            && !r.worker.as_ref().is_some_and(|w| w.running)
            && live.is_none_or(|row| self.can_pass_task(row))
            && !self.passing(r.backend, &r.session)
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
            let found = (hub.parked().chain([&self.agent.chat])).find(|s| s.id == row.id);
            found.map_or_else(|| usual_writer(row.backend, to), |s| s.summary_writer(to))
        };
        let order = self.pass_order(pass, row.access, writer);
        self.pass_on(source, order);
    }

    /// 对只有记录的会话 `r` 做 `pass`。
    pub(in crate::app::agent::chat) fn pass_record(&mut self, r: &Record, pass: Pass) {
        if !self.can_pass_record(r) {
            self.flash(t!("agent-pass-busy"));
            return;
        }
        let order = self.pass_order(pass, record_access(r), |to| usual_writer(r.backend, to));
        self.pass_on(super::super::fork::record_source(r), order);
    }

    /// 换成要交给目标窗口的；存成文件时为 `None`。
    fn pass_order(
        &self,
        pass: Pass,
        before: Option<Access>,
        writer: impl Fn(Backend) -> Backend,
    ) -> Option<Order> {
        let (to, writer) = match pass {
            Pass::Full(to) => (to, None),
            Pass::Summary(to) => (to, Some(writer(to))),
            Pass::File => return None,
        };
        Some(Order { to, writer, before })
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
        let mut next = self.agent.chat.fresh();
        next.backend = order.to;
        next.models.clear();
        next.load_cached_models();
        next.restore = Restore::Nothing;
        next.dir.clone_from(&source.dir);
        next.task = source.task;
        next.saved_title = Some(source.title.clone()).filter(|t| !t.trim().is_empty());
        let note = next.limit_mode(order.before);
        let alive = Arc::new(());
        // 会话放掉它就是不要了。
        let watch = Arc::downgrade(&alive);
        next.summing = Some(alive);
        let chat = next.id;
        let writers = order
            .writer
            .map(|by| next.summary_writers_with(|by| self.agent_program(by), by, order.to));
        next.incoming = Some(Box::new(Incoming {
            from: source.backend,
            source: source.id.clone(),
            title: source.title,
            order,
            note,
        }));
        self.reset_session_page();
        self.show_agent_session(next);
        self.open_agent_chat();
        self.request_redraw();
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let (from, id, dir) = (source.backend, source.id, source.dir);
        let program = self.agent_program(from);
        winc_editor::background::spawn_blocking(move || {
            let items = read(from, &id, &dir, program.as_deref());
            let cancelled = || watch.strong_count() == 0;
            let passed = match &writers {
                None => Passed::Read(chat, items),
                Some(writers) => Passed::Summary(chat, summary(items, from, writers, cancelled)),
            };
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

    /// 会话 `chat` 还在等时取下它等着的；已经离开或取消时为 `None`，那时已经说过了。
    fn take_incoming(&mut self, chat: u64) -> Option<Box<Incoming>> {
        let session = Some(&mut self.agent.chat).filter(|s| s.id == chat)?;
        let incoming = session.incoming.take()?;
        session.summing = None;
        Some(incoming)
    }

    fn pass_read(&mut self, chat: u64, items: Result<Vec<Item>, String>) {
        let Some(incoming) = self.take_incoming(chat) else {
            return;
        };
        let to = incoming.order.to;
        let cwd = self.agent_cwd();
        let written = items.and_then(|items| {
            alula_agent::carry::write_items(&items, &cwd, to).map_err(|e| carry_write_error(&e))
        });
        match written {
            Ok(carried) => {
                let title = Some(incoming.title).filter(|t| !t.trim().is_empty());
                self.enter_carried(incoming.from, to, incoming.order.before, title, carried);
                self.save_agent_choices();
            }
            Err(error) => self.pass_failed(t!("agent-chat-carry-failed", error = error)),
        }
    }

    fn pass_summarized(&mut self, chat: u64, written: Result<Written, Option<String>>) {
        let Some(incoming) = self.take_incoming(chat) else {
            return;
        };
        match written {
            Ok(written) => {
                let chat = &mut self.agent.chat;
                chat.name = chat.saved_title.clone();
                chat.receive_summary(incoming.from, &written, incoming.note);
                self.attach_summary(incoming.from, &written);
            }
            Err(error) => {
                let error = error.unwrap_or_default();
                self.pass_failed(t!("agent-pass-summary-failed", error = error));
            }
        }
    }

    fn pass_failed(&mut self, text: String) {
        self.agent.chat.push(EntryKind::Error, text);
        self.agent.view.follow = true;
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
            let file = read(backend, &id, &dir, program.as_deref()).and_then(|items| {
                super::super::handoff_file::save(backend, &id, &dir, &title, items)
            });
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

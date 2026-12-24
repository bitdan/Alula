//! 会话列表的右键菜单里「换 Agent 继续」：不用先打开那段会话，直接换到另一个 Agent，或者存成交接
//! 文件给 Alula 以外的 Agent 读。
//!
//! 原会话只读：记录、归档和未读标记都不动，开着的也不停。换过去时先开一段目标 Agent 的空会话，
//! 权限当场收紧（规则同 `handoff`），再在后台读原来的对话；读好了写成新会话续上，或者把摘要放进
//! 输入框。等的时候不能发消息；离开或取消就什么都不写。
//!
//! 换到别的目录的会话走分叉的那条路（[`TaskAction::Fork`](crate::app::agent::tasks::TaskAction)），
//! 由开着那个目录的窗口来做。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alula_agent::carry::Item;
use alula_agent::chat::{Access, Backend, Capability};
use winc_i18n::t;

use super::fork::Source;
use super::handoff::{carry_read_error, carry_write_error};
use super::saved::{self, Saved};
use super::summary::{Written, request_summary};
use super::{EntryKind, Record, Restore, Session};
use crate::app::agent::AgentEvent;
use crate::app::agent::oneshot::OneShot;
use crate::app::agent::tasks::TaskRow;
use crate::app::input::context_menu::MenuEntry;
use crate::app::{App, NoticeAction, NoticeKind, UserEvent};

/// 「换 Agent 继续」里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// 带上完整历史。
    Full(Backend),
    /// 只带摘要。
    Summary(Backend),
    /// 存成交接文件，见 `handoff_file`。
    File,
}

impl Pass {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Pass::Full(Backend::Claude) => t!("agent-pass-full-claude"),
            Pass::Full(Backend::Codex) => t!("agent-pass-full-codex"),
            Pass::Summary(Backend::Claude) => t!("agent-pass-summary-claude"),
            Pass::Summary(Backend::Codex) => t!("agent-pass-summary-codex"),
            // 不能换进 Antigravity。
            Pass::Full(Backend::Antigravity) | Pass::Summary(Backend::Antigravity) => "",
            Pass::File => t!("agent-handoff-file"),
        }
    }
}

/// `backend` 的会话能换到哪几家。
fn targets(backend: Backend) -> impl Iterator<Item = Backend> {
    (Backend::ALL.into_iter())
        .filter(move |to| *to != backend && to.supports(Capability::CarryTarget))
}

/// 右键菜单里的「换 Agent 继续」，`item` 把一项变成菜单的命令。
fn submenu(backend: Backend, item: impl Fn(Pass) -> MenuEntry) -> MenuEntry {
    let mut items: Vec<_> = targets(backend)
        .flat_map(|to| [item(Pass::Full(to)), item(Pass::Summary(to))])
        .collect();
    items.extend([MenuEntry::Separator, item(Pass::File)]);
    MenuEntry::Submenu(t!("agent-chat-carry-menu").to_owned(), items)
}

/// 跟着 [`Source`] 交给目标窗口的：怎么换。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Order {
    to: Backend,
    /// 摘要由谁写；带完整历史时为 `None`。
    writer: Option<Backend>,
    /// 原会话实际生效的权限；不知道时为 `None`。
    before: Option<Access>,
}

/// 正等着接过来的对话：记在新开的那段会话上。会话的 `summing` 放掉后台就停下。
#[derive(Debug)]
pub(in crate::app::agent) struct Incoming {
    from: Backend,
    /// 原会话在 Agent 那边的编号。
    source: String,
    title: String,
    order: Order,
    /// 权限和平时选的不一样时要说的话。
    note: Option<String>,
}

/// 后台做完了。编号是新开的那段会话的。
#[derive(Debug)]
pub enum Passed {
    /// 原来的对话读出来了。
    Read(u64, Result<Vec<Item>, String>),
    /// 摘要写好了；取消时错误为 `None`。
    Summary(u64, Result<Written, Option<String>>),
    /// 交接文件写好了。
    File(Result<PathBuf, String>),
}

/// 读出 `from` 的会话 `id`，要放在后台线程上。
fn read(from: Backend, id: &str, dir: &Path, program: Option<&Path>) -> Result<Vec<Item>, String> {
    if from == Backend::Antigravity {
        alula_agent::sessions::conversation(id, dir, program).map_err(|e| carry_read_error(&e))
    } else {
        alula_agent::carry::read(from, id, dir)
    }
}

impl Session {
    /// 输入框上方那一行：正在等哪段对话。
    pub(super) fn incoming_progress(&self) -> Option<String> {
        let order = &self.incoming.as_ref()?.order;
        Some(match order.writer {
            Some(by) => t!("agent-chat-summary-running", agent = by.name()),
            None => t!("agent-chat-carry-reading", agent = order.to.name()),
        })
    }

    /// 不等了：后台停下，返回要说的话。
    pub(super) fn cancel_incoming(&mut self, reason: &str) -> Option<String> {
        let incoming = self.incoming.take()?;
        self.summing = None;
        let note = match incoming.order.writer {
            Some(_) => t!("agent-chat-summary-cancelled", reason = reason),
            None => t!("agent-chat-carry-failed", error = reason),
        };
        self.push(EntryKind::Note, note.clone());
        Some(note)
    }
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
    pub(super) fn record_pass_menu(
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
    pub(super) fn pass_record(&mut self, r: &Record, pass: Pass) {
        if !self.can_pass_record(r) {
            self.flash(t!("agent-pass-busy"));
            return;
        }
        let order = self.pass_order(pass, record_access(r), |to| usual_writer(r.backend, to));
        self.pass_on(super::fork::record_source(r), order);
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
    pub(super) fn begin_pass(&mut self, source: Source, order: Order) {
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
            .map(|by| next.summary_writers(self, by, order.to));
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
    pub(super) fn save_handoff(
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
            let file = read(backend, &id, &dir, program.as_deref())
                .and_then(|items| super::handoff_file::save(backend, &id, &dir, &title, items));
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

/// 没有额度信息时由谁写摘要。
fn usual_writer(from: Backend, to: Backend) -> Backend {
    let source = Session {
        backend: from,
        ..Session::default()
    };
    source.summary_writer(to)
}

/// 续上记录 `r` 时会生效的权限，和它最近一轮用的里更严的那个；都不知道时为 `None`。
fn record_access(r: &Record) -> Option<Access> {
    // 列表画出来以后可能撤销过设备，以文件里现在的为准。
    let now = saved::current(r);
    let last = now.settings.as_ref().and_then(|s| s.mode.clone());
    let mut resumed = Session::default();
    resumed.apply_saved(&Saved::load());
    resumed.backend = now.backend;
    resumed.restore_mode(&now);
    resumed.agent_mode.clone_from(&last);
    let resumed = resumed.access();
    match last.and_then(|mode| now.backend.access(&mode)) {
        Some(last) => Some(resumed.map_or(last, |access| access.min(last))),
        None => resumed,
    }
}

/// 请 `writers` 总结读出来的对话。
fn summary(
    items: Result<Vec<Item>, String>,
    from: Backend,
    writers: &[(Backend, OneShot)],
    cancelled: impl Fn() -> bool,
) -> Result<Written, Option<String>> {
    request_summary(items.map_err(Some)?, from, writers, cancelled)
}

#[cfg(test)]
mod tests;

//! 在窗口里分叉：交给开着那个目录的窗口，或在本窗口另起一段。

use crate::app::agent::chat::Record;
use crate::app::agent::chat::rewind::Start;
use std::time::Instant;

use super::{Source, record_source};
use crate::app::App;
use crate::app::agent::tasks::{TaskAction, TaskRow};

impl App {
    pub(in crate::app::agent) fn fork_task(&mut self, row: &TaskRow) {
        self.fork_row(row, None);
    }

    /// 分叉 `row`；`start` 是从中间开始。
    pub(in crate::app::agent::chat) fn fork_row(&mut self, row: &TaskRow, start: Option<Start>) {
        if let Some(source) = self.fork_source(row, start) {
            self.route_fork(source);
        }
    }

    /// 要分叉的 `row`；正忙着的不能分叉。
    pub(in crate::app::agent::chat) fn fork_source(
        &self,
        row: &TaskRow,
        start: Option<Start>,
    ) -> Option<Source> {
        row.fork_source(start, self.has_own_mode(row.id), self.agent_raiser(row.id))
    }

    /// 开着的会话 `id` 用着自己的权限模式。
    fn has_own_mode(&self, id: u64) -> bool {
        let hub = self.link.shared.agents.borrow();
        (hub.parked().chain([&*self.agent.chat.get()])).any(|s| s.id == id && s.own_mode.is_some())
    }

    fn agent_raiser(&self, id: u64) -> Option<String> {
        let hub = self.link.shared.agents.borrow();
        let here = self.agent.chat.get();
        let session = (hub.parked().chain([&*here])).find(|s| s.id == id)?;
        session.raiser().map(str::to_owned)
    }

    pub(in crate::app::agent::chat) fn fork_record(&mut self, r: &Record) {
        self.route_fork(record_source(r));
    }

    pub(in crate::app::agent::chat) fn route_fork(&mut self, source: Source) {
        if !self.session_dir_exists(&source.dir) {
            return;
        }
        if winc_editor::same_folder(&source.dir, &self.agent_cwd()) {
            self.begin_fork(source);
            return;
        }
        let dir = source.dir.clone();
        self.link
            .shared
            .agents
            .borrow_mut()
            .push_action(TaskAction::Fork {
                source: Box::new(source),
                since: Instant::now(),
            });
        self.link
            .shared
            .request(crate::winc::Request::NewWindow(Some(dir)));
    }

    /// 在目标窗口新建会话，原会话仍停放在共享列表里。
    pub(crate) fn begin_fork(&mut self, source: Source) {
        self.sync_fork_folder();
        self.load_agent_saved();
        let mut source = source;
        if let Some(order) = source.pass.take() {
            self.begin_pass(source, order);
            return;
        }
        let next = self.agent.chat.get().forked(source);
        self.reset_session_page();
        self.show_agent_session(next);
        self.open_agent_chat();
        self.request_redraw();
    }
}

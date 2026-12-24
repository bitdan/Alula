//! 分叉只把原编号交给 Agent。新编号到达前，重试仍是分叉，不能续上或改写原会话。

use std::path::PathBuf;
use std::time::Instant;

use alula_agent::chat::{Backend, FULL_AUTO, Settings};
use winc_i18n::t;

use super::rewind::Before;
use super::{Record, Restore, Session};
use crate::app::App;
use crate::app::agent::tasks::{TaskAction, TaskInfo, TaskRow, TaskState};

/// 跨窗口只传分叉所需的内容，不带原会话的标记。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Source {
    pub dir: PathBuf,
    pub(super) backend: Backend,
    pub(super) id: String,
    pub(super) title: String,
    settings: Option<Settings>,
    /// 权限模式只属于原会话（换 Agent 时收紧的），分叉沿用，但不当成用户给这个 Agent 选的。
    own_mode: bool,
    /// 原会话的全自动是哪台设备开的，分叉跟着算它开的。
    raised_by: Option<String>,
    pub(super) task: Option<TaskInfo>,
    /// 不是分叉，是换到另一个 Agent，见 `pass`。
    pub(super) pass: Option<super::pass::Order>,
    /// 从这条提问处分叉，只带走它之前的历史。
    before: Option<Before>,
}

impl Session {
    /// 未取得独立编号前的分叉来源。
    pub(in crate::app::agent) fn pending_fork(&self) -> Option<&str> {
        self.flow
            .fork_source
            .as_deref()
            .filter(|_| self.session.is_none())
    }

    /// 重启时，即使还没读到历史，也只续上分叉自己的编号。
    pub(in crate::app::agent) fn restart_id(&self) -> Option<&str> {
        if !self.side
            && (self.links.leads
                || self.links.announced
                || self.links.note_failed
                || self.links.worker.is_some()
                || self.links.last_task > 0)
        {
            return self.record_id();
        }
        if self.side {
            return None;
        }
        // 续上的历史会话：Claude 要到第一个问题才报编号，没问就停了也得续回它。
        if self.flow.resume.is_some() {
            return self.known_session();
        }
        if self.entries.is_empty() && self.flow.fork_source.is_none() {
            return None;
        }
        self.session.as_deref()
    }

    pub(in crate::app::agent) fn open_error(&self, error: String) -> String {
        if self.pending_fork().is_some() {
            t!("agent-fork-failed", error = error)
        } else {
            error
        }
    }

    /// 没有显式选择时，沿用 Agent 报来的实际值。
    pub(in crate::app::agent) fn fork_settings(&self) -> Settings {
        let mut settings = self.settings();
        settings.model = settings
            .model
            .or_else(|| self.model.clone())
            .or_else(|| self.model_info().map(|m| m.id.clone()));
        settings.mode = settings.mode.or_else(|| self.agent_mode.clone());
        // 会话里临时选的全自动只在这次连接里有效，不记下来，也不带给分叉。
        if self.dynamic_options() {
            settings.mode = settings.mode.filter(|mode| mode != FULL_AUTO);
        }
        settings.effort = settings
            .effort
            .or_else(|| self.agent_effort.clone())
            .or_else(|| self.model_info().and_then(|m| m.default_effort.clone()));
        settings
    }
}

impl TaskRow {
    pub(in crate::app::agent) fn can_fork(&self) -> bool {
        self.session.is_some()
            && !matches!(
                self.state,
                TaskState::Running | TaskState::Preparing | TaskState::Asking
            )
    }
}

fn fork_title(title: &str) -> String {
    let suffix = t!("agent-fork-suffix");
    let title = title.trim_end_matches(suffix).trim_end();
    t!("agent-fork-title", title = title)
}

/// 要分叉的记录 `r`。
pub(super) fn record_source(r: &Record) -> Source {
    Source {
        pass: None,
        dir: r.dir.clone().into(),
        backend: r.backend,
        id: r.session.clone(),
        title: r.name.as_ref().unwrap_or(&r.title).clone(),
        settings: r.settings.as_deref().cloned(),
        own_mode: r.own_mode,
        raised_by: r.raised_by.clone(),
        task: r.task.clone(),
        before: None,
    }
}

impl App {
    pub(in crate::app::agent) fn fork_task(&mut self, row: &TaskRow) {
        self.fork_row(row, None);
    }

    /// 分叉 `row`；`before` 是只到这条提问之前。
    pub(super) fn fork_row(&mut self, row: &TaskRow, before: Option<Before>) {
        if let Some(source) = self.fork_source(row, before) {
            self.route_fork(source);
        }
    }

    /// 要分叉的 `row`；正忙着的不能分叉。
    pub(super) fn fork_source(&self, row: &TaskRow, before: Option<Before>) -> Option<Source> {
        if !row.can_fork() {
            return None;
        }
        let id = row.session.as_ref()?;
        let task = row
            .repo
            .as_ref()
            .zip(row.branch.as_ref())
            .map(|(repo, branch)| TaskInfo {
                repo: repo.clone(),
                branch: branch.clone(),
                base: row.base.clone().unwrap_or_default(),
            });
        Some(Source {
            pass: None,
            dir: row.dir.clone(),
            backend: row.backend,
            id: id.clone(),
            title: row.title.clone(),
            settings: Some(*row.settings.clone()),
            own_mode: self.has_own_mode(row.id),
            raised_by: self.agent_raiser(row.id),
            task,
            before,
        })
    }

    /// 开着的会话 `id` 用着自己的权限模式。
    fn has_own_mode(&self, id: u64) -> bool {
        let hub = self.link.shared.agents.borrow();
        (hub.parked().chain([&self.agent.chat])).any(|s| s.id == id && s.own_mode.is_some())
    }

    fn agent_raiser(&self, id: u64) -> Option<String> {
        let hub = self.link.shared.agents.borrow();
        let session = (hub.parked().chain([&self.agent.chat])).find(|s| s.id == id)?;
        session.raiser().map(str::to_owned)
    }

    pub(super) fn fork_record(&mut self, r: &Record) {
        self.route_fork(record_source(r));
    }

    pub(super) fn route_fork(&mut self, source: Source) {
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
        let mut next = self.agent.chat.fresh();
        next.dir = source.dir;
        next.task = source.task;
        next.restore = Restore::Nothing;
        // 分叉不指挥，历史里却可能有「交给 Codex」的说明，留着标记好补发关闭说明。
        next.links.announced = (super::saved::Saved::load().sessions.iter())
            .any(|r| r.backend == source.backend && r.session == source.id && r.announced);
        next.flow.fork_source = Some(source.id);
        if let Some(before) = source.before {
            next.flow.fork_before = Some(before.turn);
            next.put_back(&before.question);
        }
        if next.backend != source.backend {
            next.backend = source.backend;
            next.models.clear();
            next.load_cached_models();
        }
        if let Some(mut settings) = source.settings {
            if source.own_mode {
                next.raised_by = source.raised_by;
                let usual = (next.settings.get(&next.backend)).and_then(|s| s.mode.clone());
                next.own_mode = Some(std::mem::replace(&mut settings.mode, usual));
            }
            next.settings.insert(next.backend, settings);
        }
        let title = if source.title.trim().is_empty() {
            t!("agent-chat-title-new")
        } else {
            &source.title
        };
        next.name = Some(fork_title(title));
        // 不然 Codex 那边和原会话同名。
        next.name_unsent = true;
        self.reset_session_page();
        self.show_agent_session(next);
        self.open_agent_chat();
        self.request_redraw();
    }
}

#[cfg(test)]
mod restart;
#[cfg(test)]
mod tests;

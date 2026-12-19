//! 分叉只把原编号交给 Agent。新编号到达前，重试仍是分叉，不能续上或改写原会话。

use std::path::PathBuf;
use std::time::Instant;

use winc_agent::chat::{Backend, Settings};
use winc_i18n::t;

use super::{Record, Restore, Session};
use crate::app::App;
use crate::app::agent::tasks::{TaskAction, TaskInfo, TaskRow, TaskState};

/// 跨窗口只传分叉所需的内容，不带原会话的标记。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Source {
    pub dir: PathBuf,
    backend: Backend,
    id: String,
    title: String,
    settings: Option<Settings>,
    task: Option<TaskInfo>,
}

pub(in crate::app::agent) fn supported(backend: Backend) -> bool {
    matches!(backend, Backend::Claude | Backend::Codex)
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
        if self.side || (self.entries.is_empty() && self.flow.fork_source.is_none()) {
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
        settings.effort = settings
            .effort
            .or_else(|| self.agent_effort.clone())
            .or_else(|| self.model_info().and_then(|m| m.default_effort.clone()));
        settings
    }
}

impl TaskRow {
    pub(in crate::app::agent) fn can_fork(&self) -> bool {
        supported(self.backend)
            && self.session.is_some()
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

impl App {
    pub(in crate::app::agent) fn fork_task(&mut self, row: &TaskRow) {
        if !row.can_fork() {
            return;
        }
        let Some(id) = &row.session else { return };
        let task = row
            .repo
            .as_ref()
            .zip(row.branch.as_ref())
            .map(|(repo, branch)| TaskInfo {
                repo: repo.clone(),
                branch: branch.clone(),
                base: row.base.clone().unwrap_or_default(),
            });
        self.route_fork(Source {
            dir: row.dir.clone(),
            backend: row.backend,
            id: id.clone(),
            title: row.title.clone(),
            settings: Some(*row.settings.clone()),
            task,
        });
    }

    pub(super) fn fork_record(&mut self, r: &Record) {
        let title = r.name.as_ref().unwrap_or(&r.title);
        self.route_fork(Source {
            dir: r.dir.clone().into(),
            backend: r.backend,
            id: r.session.clone(),
            title: title.clone(),
            settings: r.settings.as_deref().cloned(),
            task: r.task.clone(),
        });
    }

    fn route_fork(&mut self, source: Source) {
        if !supported(source.backend) || !self.session_dir_exists(&source.dir) {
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
        let mut next = self.agent.chat.fresh();
        next.dir = source.dir;
        next.task = source.task;
        next.restore = Restore::Nothing;
        // 分叉不指挥，历史里却可能有「交给 Codex」的说明，留着标记好补发关闭说明。
        next.links.announced = (super::saved::Saved::load().sessions.iter())
            .any(|r| r.backend == source.backend && r.session == source.id && r.announced);
        next.flow.fork_source = Some(source.id);
        if next.backend != source.backend {
            next.backend = source.backend;
            next.models.clear();
            next.load_cached_models();
        }
        if let Some(settings) = source.settings {
            next.settings.insert(next.backend, settings);
        }
        let title = if source.title.trim().is_empty() {
            t!("agent-chat-title-new")
        } else {
            &source.title
        };
        next.name = Some(fork_title(title));
        self.reset_session_page();
        self.show_agent_session(next);
        self.open_agent_chat();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests;

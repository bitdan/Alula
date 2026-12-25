//! 分叉只把原编号交给 Agent。新编号到达前，重试仍是分叉，不能续上或改写原会话。

use std::path::PathBuf;

use alula_agent::chat::{Backend, FULL_AUTO, Settings};
use winc_i18n::t;

use super::rewind::Start;
use super::{Record, Restore, Session};
use crate::tasks::{TaskInfo, TaskRow, TaskState};

/// 跨窗口只传分叉所需的内容，不带原会话的标记。
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// 会话的目录。
    pub dir: PathBuf,
    /// 原来的 Agent。
    pub backend: Backend,
    /// 原会话在 Agent 那边的编号。
    pub id: String,
    /// 原会话的标题。
    pub title: String,
    settings: Option<Settings>,
    /// 权限模式只属于原会话（换 Agent 时收紧的），分叉沿用，但不当成用户给这个 Agent 选的。
    own_mode: bool,
    /// 原会话的全自动是哪台设备开的，分叉跟着算它开的。
    raised_by: Option<String>,
    /// 原会话是工作树任务时的仓库和分支。
    pub task: Option<TaskInfo>,
    /// 不是分叉，是换到另一个 Agent，见 `pass`。
    pub pass: Option<super::pass::Order>,
    /// 从中间分叉，见 `rewind`。
    start: Option<Start>,
}

impl Session {
    /// 未取得独立编号前的分叉来源。
    pub fn pending_fork(&self) -> Option<&str> {
        self.flow
            .fork_source
            .as_deref()
            .filter(|_| self.session.is_none())
    }

    /// 重启时，即使还没读到历史，也只续上分叉自己的编号。
    pub fn restart_id(&self) -> Option<&str> {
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

    pub(crate) fn open_error(&self, error: String) -> String {
        if self.pending_fork().is_some() {
            t!("agent-fork-failed", error = error)
        } else {
            error
        }
    }

    /// 没有显式选择时，沿用 Agent 报来的实际值。
    pub fn fork_settings(&self) -> Settings {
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

    /// 另起一段从 `source` 分叉的会话，还没有进程。
    pub fn forked(&self, source: Source) -> Self {
        let mut next = self.fresh();
        next.dir = source.dir;
        next.task = source.task;
        next.restore = Restore::Nothing;
        // 分叉不指挥，历史里却可能有「交给 Codex」的说明，留着标记好补发关闭说明。
        next.links.announced = (super::saved::Saved::load().sessions.iter())
            .any(|r| r.backend == source.backend && r.session == source.id && r.announced);
        next.flow.fork_source = Some(source.id);
        if let Some(start) = source.start {
            next.flow.fork_cut = start.cut;
            if let Some(question) = &start.question {
                next.put_back(question);
            }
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
        next
    }
}

impl TaskRow {
    /// 有会话编号，也没在做事，可以分叉。
    pub fn can_fork(&self) -> bool {
        self.session.is_some()
            && !matches!(
                self.state,
                TaskState::Running | TaskState::Preparing | TaskState::Asking
            )
    }

    /// 从它分叉；正忙着的不能分叉。`own_mode`、`raised_by` 见 [`Source`]。
    pub fn fork_source(
        &self,
        start: Option<Start>,
        own_mode: bool,
        raised_by: Option<String>,
    ) -> Option<Source> {
        if !self.can_fork() {
            return None;
        }
        let id = self.session.as_ref()?;
        let task = self
            .repo
            .as_ref()
            .zip(self.branch.as_ref())
            .map(|(repo, branch)| TaskInfo {
                repo: repo.clone(),
                branch: branch.clone(),
                base: self.base.clone().unwrap_or_default(),
            });
        Some(Source {
            pass: None,
            dir: self.dir.clone(),
            backend: self.backend,
            id: id.clone(),
            title: self.title.clone(),
            settings: Some(*self.settings.clone()),
            own_mode,
            raised_by,
            task,
            start,
        })
    }
}

/// 从标题是 `title` 的会话分叉出来的叫什么。
pub fn fork_title(title: &str) -> String {
    let suffix = t!("agent-fork-suffix");
    let title = title.trim_end_matches(suffix).trim_end();
    t!("agent-fork-title", title = title)
}

/// 要分叉的记录 `r`。
pub fn record_source(r: &Record) -> Source {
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
        start: None,
    }
}

#[cfg(test)]
mod restart;

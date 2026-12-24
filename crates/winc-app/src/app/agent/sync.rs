//! 会话的名字和归档同步给 Agent 自己的记录（现在只有 Codex 有正式的办法）。
//!
//! 只同步用户自己做的：改名、归档、取消归档。闲置太久的自动归档只在本地，不替用户去动 Codex 的
//! 列表。反过来，Codex 那边的名字只当默认标题，用户在这里起的名字优先（见 `Session::title`）。
//!
//! 正开着的会话经它自己的连接改名；没开着的在后台临时启动一个 Codex 去改，一次只跑一个，按点的
//! 顺序来。没成时本地的改动留着，说清楚哪边没改。

use std::collections::VecDeque;
use std::path::PathBuf;

use alula_agent::chat::{Backend, Capability};
use alula_agent::sessions::Change;
use winc_i18n::t;

use super::AgentEvent;
use super::chat::{Session, clean_name, saved};
use super::hub::AgentHub;
use crate::app::{App, UserEvent};
use crate::winc::WindowProxy;

/// 要同步的一项改动。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    backend: Backend,
    session: String,
    change: Change,
}

/// 等着同步的改动。
#[derive(Debug, Default)]
pub(super) struct Queue {
    waiting: VecDeque<Job>,
    /// 后台正在做一项。
    running: bool,
}

impl AgentHub {
    /// 排上一项；同一段会话还没开始做的同类改动由它代替。
    pub(crate) fn sync(&mut self, backend: Backend, session: &str, change: Change) {
        if !backend.supports(Capability::SyncSession) {
            return;
        }
        let kind = std::mem::discriminant(&change);
        self.syncs.waiting.retain(|job| {
            job.backend != backend
                || job.session != session
                || std::mem::discriminant(&job.change) != kind
        });
        self.syncs.waiting.push_back(Job {
            backend,
            session: session.to_owned(),
            change,
        });
    }

    /// 取出下一项去做；已经在做一项时没有。正在永久删除的会话不用改了。
    pub(crate) fn next_sync(&mut self) -> Option<Job> {
        if self.syncs.running {
            return None;
        }
        while let Some(job) = self.syncs.waiting.pop_front() {
            if !self.deleting(job.backend, &job.session) {
                self.syncs.running = true;
                return Some(job);
            }
        }
        None
    }
}

impl Session {
    /// 改过名还没告诉 Agent 时告诉它。没开着的返回要排上的编号和名字；正在启动、还没有编号的
    /// 等下一次。
    pub(crate) fn sync_name(&mut self) -> Option<(String, String)> {
        if !self.backend.supports(Capability::SyncSession) {
            self.name_unsent = false;
        }
        if !self.name_unsent {
            return None;
        }
        // 名字去掉了：Agent 不收空的名字，给它现在显示的标题。
        let title = self.title().and_then(|t| clean_name(&t));
        let Some(title) = title.filter(|_| !self.side) else {
            self.name_unsent = false;
            return None;
        };
        if let Some(chat) = &self.chat {
            self.name_unsent = self.flow.opening || !chat.rename(&title);
            return None;
        }
        if self.pending_fork().is_some() {
            return None;
        }
        let id = self.record_id()?.to_owned();
        self.name_unsent = false;
        Some((id, title))
    }
}

impl App {
    /// 用户归档（`on`）或取消归档了 `backend` 的会话 `id`。
    pub(super) fn sync_archive(&mut self, backend: Backend, id: &str, on: bool) {
        let mut hub = self.link.shared.agents.borrow_mut();
        hub.sync(backend, id, Change::Archive(on));
    }
}

impl AgentHub {
    /// 一项改动在后台做完了。没成时返回要告诉用户的话：这里改了，Agent 自己的记录没改。
    pub(crate) fn synced(&mut self, job: &Job, result: Result<(), String>) -> Option<String> {
        self.syncs.running = false;
        // 归档还没做完，用户又把它打开了：Agent 那边也取消归档。
        if result.is_ok()
            && job.change == Change::Archive(true)
            && saved::archived(job.backend, &job.session) == Some(false)
        {
            self.sync(job.backend, &job.session, Change::Archive(false));
        }
        let error = result.err()?;
        let agent = job.backend.name();
        Some(match &job.change {
            Change::Rename(_) => t!("agent-session-rename-local", agent = agent, error = error),
            Change::Archive(true) => {
                t!("agent-session-archive-local", agent = agent, error = error)
            }
            Change::Archive(false) => {
                t!(
                    "agent-session-unarchive-local",
                    agent = agent,
                    error = error
                )
            }
        })
    }
}

impl Job {
    pub(crate) fn backend(&self) -> Backend {
        self.backend
    }

    /// 在后台做这一项，做完把结果发给 `proxy`。
    pub(crate) fn run(self, program: Option<PathBuf>, proxy: WindowProxy) {
        winc_editor::background::spawn_blocking(move || {
            let (backend, change) = (self.backend, &self.change);
            let result =
                alula_agent::sessions::change(backend, &self.session, change, program.as_deref())
                    .map_err(|e| super::tasks::change_error(backend, &e));
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::SessionSynced(
                Box::new(self),
                result,
            )));
        });
    }
}

#[cfg(test)]
#[path = "sync/tests.rs"]
mod tests;

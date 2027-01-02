//! 手机上管理会话时要看的：现在能做哪些，记录里的收藏和未读，已经归档的有哪些。
//!
//! 规则和桌面「会话」视图的右键菜单一样，做的地方见 `service::manage`。执行者的会话不在手机上归档：手机不列它们的记录，
//! 归档以后就找不回来了。

use std::collections::HashMap;

use alula_agent::chat::Capability;
use alula_remote as remote;
use remote::Can;
use winc_i18n::t;

use super::shelf::RecordKey;
use crate::chat::phone::{record_out, start};
use crate::chat::{Record, Session, saved};
use crate::hub::AgentHub;
use crate::tasks::{DeleteTarget, TaskState};

/// 最多列出几段已归档的。
const MOST: usize = 200;

/// 记录现在的样子，没变时不重新读文件：每次送状态都要看。
#[derive(Debug, Default)]
pub(crate) struct Records {
    read: Option<u64>,
    list: HashMap<RecordKey, Record>,
}

impl Records {
    pub(crate) fn refresh(&mut self) {
        let version = saved::version();
        if self.read != Some(version) {
            let all = saved::Saved::load().sessions.into_iter();
            self.list = all.map(|r| ((r.backend, r.session.clone()), r)).collect();
            self.read = Some(version);
        }
    }

    pub(crate) fn get(&self, key: &RecordKey) -> Option<&Record> {
        self.list.get(key)
    }
}

impl From<&Session> for DeleteTarget {
    fn from(session: &Session) -> Self {
        Self {
            id: Some(session.id),
            backend: session.backend,
            session: session.record_id().map(str::to_owned),
        }
    }
}

impl From<&Record> for DeleteTarget {
    fn from(record: &Record) -> Self {
        Self {
            id: None,
            backend: record.backend,
            session: Some(record.session.clone()),
        }
    }
}

impl Session {
    /// 已停下，能从现在的末尾分叉。
    pub(crate) fn can_fork_all(&self) -> bool {
        let busy = matches!(
            self.task_state(),
            TaskState::Running | TaskState::Preparing | TaskState::Asking
        );
        !busy && self.record_id().is_some()
    }

    /// 是能开 PR 的那种会话；分支行不行要去查。
    fn can_open_pull(&self) -> bool {
        !self.side && self.links.worker.is_none() && self.prep.is_none()
    }

    /// 有自己的工作树。能不能移除要去查，不能时说明原因。
    fn has_tree(&self) -> bool {
        !self.side && self.task.is_some()
    }

    /// 没在做事，能标为未读；窗口正在看的由窗口管。
    fn can_mark_unread(&self) -> bool {
        !self.active() && self.task_state() != TaskState::Preparing
    }

    /// 标为未读，或取消；返回做没做。刚答完没看的，两种都算看过了，以记录里的标记为准。
    pub(crate) fn mark_unread(&mut self, on: bool) -> bool {
        let Some(id) = self.record_id().filter(|_| self.can_mark_unread()) else {
            return false;
        };
        let done = saved::edit(self.backend, id, |r| r.set_unread(on));
        if done {
            self.unseen = None;
        }
        done
    }
}

impl AgentHub {
    /// 开着的会话 `session` 能做的事；`shown` 是有窗口正在看它。
    pub(crate) fn can_manage(
        &self,
        session: &Session,
        shown: bool,
        record: Option<&Record>,
    ) -> Vec<Can> {
        let mut can = vec![Can::Rename];
        if session.can_fork_all() {
            can.push(Can::ForkAll);
        }
        if record.is_some() {
            can.push(Can::Pin);
            if !shown && session.can_mark_unread() {
                can.push(Can::Unread);
            }
            if session.links.worker.is_none() && session.can_archive() {
                can.push(Can::Archive);
            }
        }
        can.extend(self.can_delete(&session.into(), shown.then_some(session), record));
        if record.is_some() && session.can_open_pull() {
            can.push(Can::OpenPull);
        }
        if session.can_revert_here() {
            can.push(Can::Revert);
        }
        if session.has_tree() && !self.is_removing(session.id) {
            can.push(Can::RemoveTree);
        }
        can
    }

    /// 只有记录的会话 `record` 能做的事。
    pub(crate) fn can_manage_record(&self, record: &Record) -> Vec<Can> {
        let mut can = vec![
            Can::Rename,
            Can::ForkAll,
            Can::Pin,
            Can::Unread,
            Can::Archive,
        ];
        can.extend(self.can_delete(&record.into(), None, Some(record)));
        can.push(Can::OpenPull);
        if record.task.is_some() {
            can.push(Can::RemoveTree);
        }
        can
    }

    /// 能怎么删除 `target`。
    pub(crate) fn can_delete(
        &self,
        target: &DeleteTarget,
        here: Option<&Session>,
        record: Option<&Record>,
    ) -> Vec<Can> {
        let live = target.id.and_then(|id| {
            (here.into_iter().chain(self.parked())).find(|session| session.id == id)
        });
        // 执行者的工作树还在时，要在电脑上连同工作树一起移除。
        let worker =
            (live.and_then(|s| s.links.worker.as_ref())).or(record.and_then(|r| r.worker.as_ref()));
        let has_tree = worker.is_some_and(|w| w.tree_root().is_some());
        let records = record.map_or(&[][..], std::slice::from_ref);
        if has_tree || self.delete_place(target, here, records).is_none() {
            return Vec::new();
        }
        let forever =
            target.session.is_some() && target.backend.supports(Capability::DeleteSession);
        let forever = forever.then_some(Can::DeleteForever);
        [Can::Delete].into_iter().chain(forever).collect()
    }

    /// 已经归档的会话，最近用过的在前。
    pub(crate) fn phone_archive(&self) -> remote::Archive {
        let saved = saved::Saved::load();
        let mut listed = (saved.sessions.iter()).filter(|r| self.phone_archive_visible(r));
        let sessions = (listed.by_ref().take(MOST))
            .map(|r| {
                let place = (r.task.as_ref()).map_or(std::path::Path::new(&r.dir), |t| &t.repo);
                remote::Archived {
                    summary: r.brief.clone(),
                    preview: super::archive::supported(r),
                    record: record_out(r.backend, &r.session),
                    title: (r.name.iter().chain([&r.title]))
                        .find(|title| !title.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| t!("agent-chat-title-new").to_owned()),
                    agent: r.backend.key().to_owned(),
                    folder: winc_editor::display_name(place).into_owned(),
                    project: start::project(place),
                    branch: r.task.as_ref().map(|task| task.branch.clone()),
                    touched: alula_remote::utc::from_seconds(r.updated),
                    can: self.can_delete(&r.into(), None, Some(r)),
                }
            })
            .collect();
        remote::Archive {
            sessions,
            more: listed.next().is_some(),
        }
    }
}

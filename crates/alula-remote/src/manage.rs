//! 管理会话：收藏、未读、改名、归档、删除，和已经归档的那些。
//!
//! 能做哪些由调用方写在 [`crate::Session::can`] 里，服务照着核对。已归档的不在会话列表里，没有会话编号，用记录的编号
//! （[`crate::Session::record`]）指名。

use crate::limits::LINE;
use crate::options::Project;
use crate::write::{Object, clip_line};

/// 现在能对一段会话做的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Can {
    /// 从现在的末尾分叉，见 [`crate::Call::Fork`]。
    ForkAll,
    /// 收藏和取消。
    Pin,
    /// 标为未读和取消。
    Unread,
    /// 改名。
    Rename,
    /// 归档。
    Archive,
    /// 从电脑的列表里移除，Agent 自己存的留着。
    Delete,
    /// 连 Agent 自己存的一起永久删除。
    DeleteForever,
    /// 开 PR，见 [`crate::Finish::ReadyPull`]。
    OpenPull,
    /// 退到一条提问之前，见 [`crate::Finish::Revert`]。
    Revert,
    /// 移除工作树，见 [`crate::Finish::CheckTree`]。
    RemoveTree,
}

impl Can {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Can::ForkAll => "fork_all",
            Can::Pin => "pin",
            Can::Unread => "unread",
            Can::Rename => "rename",
            Can::Archive => "archive",
            Can::Delete => "delete",
            Can::DeleteForever => "delete_forever",
            Can::OpenPull => "open_pull",
            Can::Revert => "revert",
            Can::RemoveTree => "remove_tree",
        }
    }
}

/// 对一段会话做的管理。
#[derive(Clone, PartialEq, Eq)]
pub enum Manage {
    /// 收藏，或取消。
    Pin(bool),
    /// 标为未读，或取消。
    Unread(bool),
    /// 改名，没整理过；空的是改回原来的标题。
    Rename(String),
    /// 归档。
    Archive {
        /// 见 [`Manage::unwarned`]。
        warned: bool,
    },
    /// 删除。
    Delete {
        /// 连 Agent 自己存的一起永久删除。
        forever: bool,
        /// 见 [`Manage::unwarned`]。
        warned: bool,
    },
}

impl Manage {
    /// 要能做哪一样才行。
    pub fn needs(&self) -> Can {
        match self {
            Manage::Pin(_) => Can::Pin,
            Manage::Unread(_) => Can::Unread,
            Manage::Rename(_) => Can::Rename,
            Manage::Archive { .. } => Can::Archive,
            Manage::Delete { forever: false, .. } => Can::Delete,
            Manage::Delete { forever: true, .. } => Can::DeleteForever,
        }
    }

    /// 会结束后台任务，而用户没有被提醒过：还有后台任务在跑时答复 [`crate::Code::BackgroundRunning`]，什么都不做。
    pub fn unwarned(&self) -> bool {
        matches!(
            self,
            Manage::Archive { warned: false } | Manage::Delete { warned: false, .. }
        )
    }
}

/// 名字是用户写的，`Debug` 不显示。
impl std::fmt::Debug for Manage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Manage({})", self.needs().name())
    }
}

/// 一段已经归档的会话。
#[derive(Clone, PartialEq, Eq)]
pub struct Archived {
    /// 记录的编号。
    pub record: String,
    /// 最后回答的开头。
    pub summary: Option<String>,
    /// 能否只读预览。
    pub preview: bool,
    /// 标题。
    pub title: String,
    /// `claude`、`codex` 或 `antigravity`。
    pub agent: String,
    /// 文件夹的名字。
    pub folder: String,
    /// 属于哪个项目。
    pub project: Project,
    /// 工作树任务的分支。
    pub branch: Option<String>,
    /// 最近一次有动静的时间，Unix 毫秒。
    pub touched: u64,
    /// 能做的事，只会有 [`Can::Delete`] 和 [`Can::DeleteForever`]。
    pub can: Vec<Can>,
}

/// 标题是对话内容，`Debug` 不显示。
impl std::fmt::Debug for Archived {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Archived")
            .field("record", &self.record)
            .finish_non_exhaustive()
    }
}

impl Archived {
    fn json(&self) -> String {
        let summary = self.summary.as_deref().map(|s| clip_line(s, 512));
        crate::write::if_so(Object::new(), "preview", self.preview)
            .maybe_text("summary", summary.as_deref())
            .text("record", &self.record)
            .text("title", &clip_line(&self.title, LINE))
            .text("agent", &self.agent)
            .text("folder", &self.folder)
            .raw("project", &self.project.json())
            .maybe_text("branch", self.branch.as_deref())
            .number("touched", self.touched)
            .texts("can", self.can.iter().map(|can| can.name()))
            .done()
    }
}

/// 已经归档的会话，最近用过的在前。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archive {
    /// 各段会话。
    pub sessions: Vec<Archived>,
    /// 还有更早的，没有列出。
    pub more: bool,
}

impl Archive {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .list("sessions", self.sessions.iter().map(Archived::json))
            .flag("more", self.more)
            .done()
    }
}

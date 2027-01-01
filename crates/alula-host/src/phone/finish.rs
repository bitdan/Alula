//! 手机上的收尾要留着的东西，和核心的结果在约定里怎么写。做的地方见 `service::finish`。
//!
//! 手机先看、确认以后再做：看到的那一份连同编号留在这里，确认时只说编号，电脑照留着的那一份做，手机送不来别的内容。只在
//! 内存里，每样留最近的几份，关掉手机远程就没有了。

use std::collections::VecDeque;
use std::hash::{BuildHasher, RandomState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use alula_remote as remote;
use alula_remote::{Finished, Halt, RequestKey, Why};

use crate::chat::phone::progress::pull_out;
use crate::issues::Issue;
use crate::pulls::check::Report;
use crate::pulls::handoff::{Handoff, clean, line, place};
use crate::pulls::open::{Ready, Stop};
use crate::pulls::status::{CheckState, Detail, Verdict};
use crate::pulls::{GhError, Pull};
use crate::tasks::remove::{NoRemove, RemoveError, RemoveJob, RemovePlan, TreeBranch};

/// 每样最多留几份：几台设备各看几段会话也够用。
const KEPT: usize = 16;

/// 后台线程也往里放。
pub(crate) type Shared = Arc<Mutex<Desk>>;

/// 等手机确认的。
#[derive(Debug, Default)]
pub(crate) struct Desk {
    /// 能开的 PR。
    pub(crate) ready: Kept<ToOpen>,
    /// 查到的检查结果和意见。
    pub(crate) details: Kept<Detail>,
    /// 准备好交给 Agent 的。
    pub(crate) hands: Kept<Handoff>,
    /// 能移除的工作树。
    pub(crate) trees: Kept<RemovePlan>,
    /// 看过的 Issue，按项目留着。
    pub(crate) issues: Kept<Issue>,
    /// 新开的或查到的 PR，等主线程写进记录。
    pub(crate) found: Vec<Report>,
    /// 等 Agent 回退的：请求和会话在约定里的编号。
    pub(crate) reverting: Vec<(RequestKey, String)>,
    /// 正在移除的：第几次和请求。
    pub(crate) removing: Vec<(u64, RequestKey)>,
}

/// 看过、还没开的 PR。
#[derive(Debug)]
pub(crate) struct ToOpen {
    pub(crate) ready: Ready,
    /// 已经开成了：再来一次直接给它。
    pub(crate) made: Option<Pull>,
    /// Agent 正在写标题和说明；设为真时停下。
    pub(crate) writing: Option<Arc<AtomicBool>>,
}

impl Drop for ToOpen {
    fn drop(&mut self) {
        self.stop_writing();
    }
}

impl ToOpen {
    pub(crate) fn new(ready: Ready) -> Self {
        Self {
            ready,
            made: None,
            writing: None,
        }
    }

    /// 不用再写了。
    pub(crate) fn stop_writing(&mut self) {
        if let Some(stop) = self.writing.take() {
            stop.store(true, Ordering::Release);
        }
    }
}

/// 占着锁时没有别的事，出过错的内容也还能用。
pub(crate) fn lock(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 最近的几份，按编号找；一份只归一段会话。
#[derive(Debug)]
pub(crate) struct Kept<T>(VecDeque<(String, String, T)>);

impl<T> Default for Kept<T> {
    fn default() -> Self {
        Self(VecDeque::new())
    }
}

impl<T> Kept<T> {
    /// 留下会话 `session` 的一份，返回它的编号。
    pub(crate) fn keep(&mut self, session: &str, what: T) -> String {
        // 猜不到，重启以后也不会和以前的一样。
        let mark = format!("{:016x}", RandomState::new().hash_one(0_u8));
        self.put(mark.clone(), session, what);
        mark
    }

    /// 编号 `mark` 的放回来，或者放进去。
    pub(crate) fn put(&mut self, mark: String, session: &str, what: T) {
        while self.0.len() >= KEPT {
            self.0.pop_front();
        }
        self.0.push_back((mark, session.to_owned(), what));
    }

    fn at(&self, session: &str, mark: &str) -> Option<usize> {
        (self.0.iter()).position(|(m, s, _)| m == mark && s == session)
    }

    pub(crate) fn get(&mut self, session: &str, mark: &str) -> Option<&mut T> {
        let at = self.at(session, mark)?;
        self.0.get_mut(at).map(|(_, _, what)| what)
    }

    /// 拿走，以后不能再用。
    pub(crate) fn take(&mut self, session: &str, mark: &str) -> Option<T> {
        let at = self.at(session, mark)?;
        self.0.remove(at).map(|(_, _, what)| what)
    }
}

/// 移除工作树做完的一步，回到主线程接着做。
#[derive(Debug)]
pub struct TreeStep {
    /// 是哪一次，见 [`Desk::removing`]。
    pub(crate) turn: u64,
    pub(crate) what: Step,
}

#[derive(Debug)]
pub(crate) enum Step {
    /// 动手以前又看了一遍。
    Checked {
        plan: RemovePlan,
        delete_branch: bool,
        result: Result<(), RemoveError>,
    },
    /// 移除完了。
    Removed {
        job: RemoveJob,
        result: Result<String, RemoveError>,
    },
}

// ---- 在约定里怎么写 ----

pub(crate) fn gh_out(error: &GhError) -> Halt {
    match error {
        GhError::Missing => Why::GhMissing.into(),
        GhError::SignIn => Why::GhSignIn.into(),
        GhError::Timeout => Why::GhTimeout.into(),
        GhError::NotFound => Why::GhNotFound.into(),
        GhError::Failed(why) => Halt::because(Why::Gh, clean(why)),
    }
}

pub(crate) fn stop_out(stop: &Stop) -> Halt {
    match stop {
        Stop::NoRepo => Why::NoRepo.into(),
        Stop::Detached => Why::Detached.into(),
        Stop::OnDefault(branch) => Halt::named(Why::OnDefault, branch),
        Stop::Nothing { base, dirty } => Halt {
            count: *dirty,
            ..Halt::named(Why::Nothing, base)
        },
        Stop::Exists(pull) => Halt {
            pull: Some(pull_out(pull)),
            ..Why::Exists.into()
        },
        Stop::NoRemote => Why::NoRemote.into(),
        Stop::NotGitHub(remote) => Halt::named(Why::NotGitHub, remote),
        Stop::BadBase(base) => Halt::named(Why::BadBase, base),
        Stop::NoTitle => Why::NoTitle.into(),
        Stop::Changed => Why::Changed.into(),
        Stop::Push(why) => Halt::because(Why::Push, clean(why)),
        Stop::Create(why) => Halt::because(Why::Create, clean(&why.text())),
        Stop::Git(why) => Halt::because(Why::Git, clean(why)),
        Stop::Gh(why) => gh_out(why),
    }
}

pub(crate) fn no_remove_out(why: NoRemove) -> Halt {
    match why {
        NoRemove::Elsewhere => Why::Elsewhere,
        NoRemove::Locked => Why::Locked,
        NoRemove::Main => Why::Main,
        NoRemove::Open => Why::Open,
        NoRemove::Busy => Why::Busy,
    }
    .into()
}

pub(crate) fn remove_out(error: &RemoveError) -> Halt {
    match error {
        RemoveError::No(why) => no_remove_out(*why),
        // 废纸篓忽然没有了也是和用户看过的不一样。
        RemoveError::Unconfirmed(_) | RemoveError::Forever => Why::Changed.into(),
        RemoveError::Failed(why) => Halt::because(Why::Git, clean(why)),
        RemoveError::Trash(why) => Halt::because(Why::Trash, clean(why)),
        RemoveError::LeftRecord(why) => Halt::because(Why::LeftRecord, clean(why)),
        RemoveError::LeftBranch(why) => Halt::because(Why::LeftBranch, clean(why)),
    }
}

pub(crate) fn ready_out(ready: &Ready, mark: String) -> Finished {
    Finished::Ready(remote::PullReady {
        mark,
        repo: ready.repo.clone(),
        remote: ready.remote.clone(),
        branch: ready.branch.clone(),
        base: ready.base.clone(),
        commits: ready.commits.iter().map(|one| line(one)).collect(),
        total: ready.total,
        dirty: ready.dirty,
        title: line(&ready.title),
        body: clean(&ready.body),
    })
}

pub(crate) fn detail_out(detail: &Detail, mark: String) -> Finished {
    let checks = (detail.checks.iter())
        .map(|check| remote::PullCheck {
            name: line(&check.label()),
            state: match check.state {
                CheckState::Failed => remote::CheckState::Failed,
                CheckState::Running => remote::CheckState::Running,
                CheckState::Cancelled => remote::CheckState::Cancelled,
                CheckState::Passed => remote::CheckState::Passed,
                CheckState::Skipped => remote::CheckState::Skipped,
            },
            url: check.url.clone(),
        })
        .collect();
    let opinions = (detail.opinions.iter())
        .map(|opinion| remote::Opinion {
            author: line(&opinion.author),
            role: line(&opinion.role),
            verdict: opinion.verdict.map(|verdict| match verdict {
                Verdict::Approved => remote::Verdict::Approved,
                Verdict::Changes => remote::Verdict::Changes,
                Verdict::Comment => remote::Verdict::Comment,
            }),
            place: place(opinion),
            outdated: opinion.outdated,
            text: clean(&opinion.body).trim().to_owned(),
            asks: opinion.asks(),
            url: opinion.url.clone(),
        })
        .collect();
    Finished::Detail(remote::PullDetail {
        mark,
        pull: pull_out(&detail.pull),
        checks,
        opinions,
        more: detail.more,
        again: detail.again(),
    })
}

pub(crate) fn tree_out(plan: &RemovePlan, trash: bool, mark: String) -> Finished {
    let check = plan.check;
    Finished::Tree(remote::TreeCheck {
        mark,
        branch: plan.name.clone(),
        changed: check.changed,
        untracked: check.untracked,
        unreachable: check.unreachable,
        ignored: check.ignored,
        hidden: check.hidden,
        local_only: check.local_only,
        merged: check.merged,
        background: plan.around.background,
        sessions: plan.around.sessions.max(1),
        delete: match &plan.branch {
            TreeBranch::Snapshot(_) | TreeBranch::Merged(_) => Ok(()),
            TreeBranch::Kept(why) => Err(why.clone()),
        },
        trash,
    })
}

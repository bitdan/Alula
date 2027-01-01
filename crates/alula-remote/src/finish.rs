//! 一段会话的收尾：开 PR、看检查结果和评审意见并交给 Agent、回退对话、移除工作树（约定第 5 节）。
//!
//! 截多长、列多少由这里决定；看不见的字符由调用方去掉。

use std::time::Duration;

use crate::device::Access;
use crate::limits::{CHECKS, DETAIL, LINE, MESSAGE_BUDGET, OPINION_TEXT, OPINIONS, PROGRESS_TEXT};
use crate::manage::Can;
use crate::progress::Pull;
use crate::write::{Object, clip, clip_line, if_so};

/// 收尾时做的一件事。
#[derive(Clone, PartialEq, Eq)]
pub enum Finish {
    /// 看能不能开 PR，准备要填的。答复 [`Finished::Ready`] 或 [`Finished::Halt`]。
    ReadyPull,
    /// 让 Agent 写标题和说明。答复 [`Finished::Written`] 或 [`Finished::Halt`]。
    WritePull {
        /// [`PullReady::mark`]，没核对过。
        mark: String,
    },
    /// 推送并开 PR。答复 [`Finished::Pull`] 或 [`Finished::Halt`]。同一个 `mark` 已经开成了的，答复那个 PR。
    CreatePull {
        /// [`PullReady::mark`]，没核对过。
        mark: String,
        /// 用户确认的内容。
        order: PullOrder,
    },
    /// 一个 PR 的检查结果和评审意见。答复 [`Finished::Detail`] 或 [`Finished::Halt`]。
    PullDetail {
        /// [`Pull::url`]，**没核对过**：只能是这段会话开过的。
        url: String,
    },
    /// 准备交给 Agent 的消息。答复 [`Finished::Hand`]。
    PrepareHand {
        /// [`PullDetail::mark`]，没核对过。
        mark: String,
        /// 交什么。
        what: HandOver,
    },
    /// 把准备好的发给 Agent。答复 [`crate::Reply::Sent`]。
    SendHand {
        /// 准备好的那一份的编号，没核对过。
        hand: String,
    },
    /// 退到一条提问之前。Agent 退好了才答复 [`Finished::Question`]。
    Revert {
        /// 第几个条目，核对过还在。
        at: usize,
    },
    /// 查工作树能不能移除、里面有什么会丢。答复 [`Finished::Tree`] 或 [`Finished::Halt`]。
    CheckTree,
    /// 移除工作树。答复 [`crate::Reply::Done`] 或 [`Finished::Halt`]。
    RemoveTree {
        /// [`TreeCheck::mark`]，没核对过。
        mark: String,
        /// 连分支一起删。
        delete_branch: bool,
    },
}

impl Finish {
    /// 会改变状态，重发时不能再做一遍。
    pub(crate) fn changes(&self) -> bool {
        match self {
            Finish::ReadyPull
            | Finish::PullDetail { .. }
            | Finish::PrepareHand { .. }
            | Finish::CheckTree => false,
            Finish::WritePull { .. }
            | Finish::CreatePull { .. }
            | Finish::SendHand { .. }
            | Finish::Revert { .. }
            | Finish::RemoveTree { .. } => true,
        }
    }

    /// 至少要有的权限。
    pub(crate) fn access(&self) -> Access {
        match self {
            Finish::PullDetail { .. } => Access::Read,
            _ => Access::Operate,
        }
    }

    /// 要会话能做哪一样才行。
    pub(crate) fn needs(&self) -> Option<Can> {
        match self {
            Finish::ReadyPull | Finish::WritePull { .. } | Finish::CreatePull { .. } => {
                Some(Can::OpenPull)
            }
            Finish::Revert { .. } => Some(Can::Revert),
            Finish::CheckTree | Finish::RemoveTree { .. } => Some(Can::RemoveTree),
            Finish::PullDetail { .. } | Finish::PrepareHand { .. } | Finish::SendHand { .. } => {
                None
            }
        }
    }
}

/// 用户确认的 PR，长度核对过。
#[derive(Clone, PartialEq, Eq)]
pub struct PullOrder {
    /// 标题。
    pub title: String,
    /// 说明。
    pub body: String,
    /// 目标分支。
    pub base: String,
    /// 开成草稿。
    pub draft: bool,
}

/// 把什么交给 Agent。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandOver {
    /// 失败的检查。
    Checks,
    /// 评审意见。
    Opinions,
}

/// 收尾的答复。
#[derive(Clone, PartialEq, Eq)]
pub enum Finished {
    /// 没做成，或做不了，要用户知道为什么。
    Halt(Halt),
    /// 能开 PR。
    Ready(PullReady),
    /// Agent 写好的标题和说明。
    Written {
        /// 标题。
        title: String,
        /// 说明。
        body: String,
    },
    /// 开好的 PR。
    Pull(Pull),
    /// 检查结果和评审意见。
    Detail(PullDetail),
    /// 准备好交给 Agent 的。
    Hand {
        /// 编号，发的时候用。
        hand: String,
        /// 要发的全文，不截断。
        text: String,
    },
    /// 退回以后要放回输入框的提问。
    Question(String),
    /// 工作树里有什么会丢。
    Tree(TreeCheck),
}

/// 为什么没做成，约定里的 `why`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// 不在 Git 仓库里。
    NoRepo,
    /// 没有在分支上。
    Detached,
    /// 就在默认分支上。
    OnDefault,
    /// 没有新的提交。
    Nothing,
    /// 已经有开着的 PR。
    Exists,
    /// 不知道推到哪个远程。
    NoRemote,
    /// 远程不在 GitHub 上。
    NotGitHub,
    /// 目标分支不能用。
    BadBase,
    /// 没写标题。
    NoTitle,
    /// 看过以后变了，什么都没做。
    Changed,
    /// 没推上去。
    Push,
    /// 推上去了，PR 没开成。
    Create,
    /// Agent 没写出来。
    Write,
    /// Git 出错。
    Git,
    /// 没有 `gh`。
    GhMissing,
    /// `gh` 没登录。
    GhSignIn,
    /// 等 GitHub 等了太久。
    GhTimeout,
    /// GitHub 上没有。
    GhNotFound,
    /// `gh` 的其他错误。
    Gh,
    /// 不在能移除的工作树里。
    Elsewhere,
    /// 工作树锁着。
    Locked,
    /// 是主工作树。
    Main,
    /// 电脑上正开着。
    Open,
    /// 里面还有会话没停下。
    Busy,
    /// 没能移到废纸篓。
    Trash,
    /// 移走了，Git 的记录没去掉。
    LeftRecord,
    /// 移除了，分支没删掉。
    LeftBranch,
    /// 项目没有 GitHub 上的远程仓库。
    NoGithub,
    /// 仓库没有开启 Issue。
    IssuesOff,
    /// 看不懂写的是哪个 Issue。
    BadIssue,
    /// 那个仓库不是项目的。
    OtherRepo,
    /// 是 PR，不是 Issue。
    IsPull,
    /// 分支名不能用。
    BadBranch,
    /// 连不上 GitHub。
    Offline,
}

impl Why {
    /// 全部原因。
    pub const ALL: [Why; 34] = [
        Why::NoRepo,
        Why::Detached,
        Why::OnDefault,
        Why::Nothing,
        Why::Exists,
        Why::NoRemote,
        Why::NotGitHub,
        Why::BadBase,
        Why::NoTitle,
        Why::Changed,
        Why::Push,
        Why::Create,
        Why::Write,
        Why::Git,
        Why::GhMissing,
        Why::GhSignIn,
        Why::GhTimeout,
        Why::GhNotFound,
        Why::Gh,
        Why::Elsewhere,
        Why::Locked,
        Why::Main,
        Why::Open,
        Why::Busy,
        Why::Trash,
        Why::LeftRecord,
        Why::LeftBranch,
        Why::NoGithub,
        Why::IssuesOff,
        Why::BadIssue,
        Why::OtherRepo,
        Why::IsPull,
        Why::BadBranch,
        Why::Offline,
    ];

    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Why::NoRepo => "no_repo",
            Why::Detached => "detached",
            Why::OnDefault => "on_default",
            Why::Nothing => "nothing",
            Why::Exists => "exists",
            Why::NoRemote => "no_remote",
            Why::NotGitHub => "not_github",
            Why::BadBase => "bad_base",
            Why::NoTitle => "no_title",
            Why::Changed => "changed",
            Why::Push => "push",
            Why::Create => "create",
            Why::Write => "write",
            Why::Git => "git",
            Why::GhMissing => "gh_missing",
            Why::GhSignIn => "gh_sign_in",
            Why::GhTimeout => "gh_timeout",
            Why::GhNotFound => "gh_not_found",
            Why::Gh => "gh",
            Why::Elsewhere => "elsewhere",
            Why::Locked => "locked",
            Why::Main => "main",
            Why::Open => "open",
            Why::Busy => "busy",
            Why::Trash => "trash",
            Why::LeftRecord => "left_record",
            Why::LeftBranch => "left_branch",
            Why::NoGithub => "no_github",
            Why::IssuesOff => "issues_off",
            Why::BadIssue => "bad_issue",
            Why::OtherRepo => "other_repo",
            Why::IsPull => "is_pull",
            Why::BadBranch => "bad_branch",
            Why::Offline => "offline",
        }
    }
}

/// 没做成：原因和约定里那张表的其他字段。
#[derive(Clone, PartialEq, Eq)]
pub struct Halt {
    /// 原因。
    pub why: Why,
    /// 分支或远程的名字。
    pub name: Option<String>,
    /// 几个文件没提交；没有时不写。
    pub count: usize,
    /// 已经有的那个 PR。
    pub pull: Option<Pull>,
    /// 别处说的话，会截断。
    pub detail: Option<String>,
}

impl From<Why> for Halt {
    fn from(why: Why) -> Self {
        Self {
            why,
            name: None,
            count: 0,
            pull: None,
            detail: None,
        }
    }
}

impl Halt {
    /// 附上名字。
    pub fn named(why: Why, name: impl Into<String>) -> Self {
        Self {
            name: Some(name.into()),
            ..why.into()
        }
    }

    /// 附上别处说的话。
    pub fn because(why: Why, detail: impl Into<String>) -> Self {
        Self {
            detail: Some(detail.into()),
            ..why.into()
        }
    }
}

/// 能开 PR 时要给用户看的，和要填的初值。
#[derive(Clone, PartialEq, Eq)]
pub struct PullReady {
    /// 这一次看到的，后面的请求带着它。
    pub mark: String,
    /// PR 开在哪个仓库。
    pub repo: String,
    /// 推到哪个远程。
    pub remote: String,
    /// 分支。
    pub branch: String,
    /// 目标分支的初值。
    pub base: String,
    /// 各个提交的首行，最早的在前。
    pub commits: Vec<String>,
    /// 一共几个提交，数不出来时为 `None`。
    pub total: Option<usize>,
    /// 有几个没提交的文件。
    pub dirty: usize,
    /// 标题的初值。
    pub title: String,
    /// 说明的初值。
    pub body: String,
}

/// 一项检查到哪一步了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    /// 失败。
    Failed,
    /// 排队或正在跑。
    Running,
    /// 取消了。
    Cancelled,
    /// 通过。
    Passed,
    /// 跳过。
    Skipped,
}

impl CheckState {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            CheckState::Failed => "failed",
            CheckState::Running => "running",
            CheckState::Cancelled => "cancelled",
            CheckState::Passed => "passed",
            CheckState::Skipped => "skipped",
        }
    }
}

/// 一项检查。
#[derive(Clone, PartialEq, Eq)]
pub struct PullCheck {
    /// 名字。
    pub name: String,
    /// 到哪一步了。
    pub state: CheckState,
    /// 网页，只会是 `https`。
    pub url: Option<String>,
}

/// 评审的结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// 同意。
    Approved,
    /// 要求修改。
    Changes,
    /// 只是评论。
    Comment,
}

impl Verdict {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Approved => "approved",
            Verdict::Changes => "changes",
            Verdict::Comment => "comment",
        }
    }
}

/// 一条评审意见。
#[derive(Clone, PartialEq, Eq)]
pub struct Opinion {
    /// 谁写的。
    pub author: String,
    /// 写的人是仓库的什么人。
    pub role: String,
    /// 总评的结论。
    pub verdict: Option<Verdict>,
    /// 说的文件和行。
    pub place: Option<String>,
    /// 说的代码后来改过了。
    pub outdated: bool,
    /// 说的话。
    pub text: String,
    /// 会交给 Agent。
    pub asks: bool,
    /// 网页，只会是 `https`。
    pub url: Option<String>,
}

/// 一个 PR 的检查结果和评审意见。
#[derive(Clone, PartialEq, Eq)]
pub struct PullDetail {
    /// 这一次查到的，后面的请求带着它。
    pub mark: String,
    /// PR 和它现在的状态。
    pub pull: Pull,
    /// 各项检查，要留意的在前。
    pub checks: Vec<PullCheck>,
    /// 评审意见。
    pub opinions: Vec<Opinion>,
    /// 还有几条意见没取。
    pub more: usize,
    /// 隔多久再问一次；不用再问时为 `None`。
    pub again: Option<Duration>,
}

/// 移除工作树以前要给用户看的。
#[derive(Clone, PartialEq, Eq)]
pub struct TreeCheck {
    /// 这一次看到的，移除时带着它。
    pub mark: String,
    /// 签出的分支。
    pub branch: Option<String>,
    /// 改过没提交的文件数。
    pub changed: usize,
    /// 没跟踪的文件数。
    pub untracked: usize,
    /// 没有分支指着的提交数。
    pub unreachable: usize,
    /// Ignored files or directories.
    pub ignored: usize,
    /// Assume-unchanged or skip-worktree index entries.
    pub hidden: usize,
    /// Commits unreachable from local remote-tracking refs.
    pub local_only: usize,
    /// 分支合并了。
    pub merged: bool,
    /// 里面有后台任务在跑。
    pub background: bool,
    /// 会跟着去掉的会话有几段。
    pub sessions: usize,
    /// 能不能连分支一起删；不能时是原因，已经是界面语言。
    pub delete: Result<(), String>,
    /// 有废纸篓；没有时直接删掉。
    pub trash: bool,
}

/// 内容是对话、改动和别人写的话，`Debug` 不显示。
macro_rules! hide {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    )*};
}
hide!(PullOrder, PullReady, PullCheck, Opinion, PullDetail);

impl std::fmt::Debug for Finish {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Finish::ReadyPull => "ReadyPull",
            Finish::WritePull { .. } => "WritePull(..)",
            Finish::CreatePull { .. } => "CreatePull(..)",
            Finish::PullDetail { .. } => "PullDetail(..)",
            Finish::PrepareHand { .. } => "PrepareHand(..)",
            Finish::SendHand { .. } => "SendHand(..)",
            Finish::Revert { .. } => "Revert(..)",
            Finish::CheckTree => "CheckTree",
            Finish::RemoveTree { .. } => "RemoveTree(..)",
        })
    }
}

impl std::fmt::Debug for Finished {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Finished::Halt(halt) => halt.fmt(f),
            _ => f.write_str("Finished(..)"),
        }
    }
}

impl std::fmt::Debug for Halt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Halt({})", self.why.name())
    }
}

impl std::fmt::Debug for TreeCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TreeCheck(..)")
    }
}

impl Finished {
    pub(crate) fn json(&self) -> String {
        match self {
            Finished::Halt(halt) => Object::new().raw("stop", &halt.json()).done(),
            Finished::Ready(ready) => ready.json(),
            Finished::Written { title, body } => {
                (Object::new().text("title", title).text("body", body)).done()
            }
            Finished::Pull(pull) => Object::new().raw("pull", &pull.json()).done(),
            Finished::Detail(detail) => detail.json(),
            Finished::Hand { hand, text } => {
                (Object::new().text("hand", hand).text("text", text)).done()
            }
            Finished::Question(question) => Object::new().text("question", question).done(),
            Finished::Tree(tree) => tree.json(),
        }
    }
}

impl Halt {
    pub(crate) fn json(&self) -> String {
        let detail = self.detail.as_deref().map(|text| clip_line(text, DETAIL));
        Object::new()
            .text("why", self.why.name())
            .maybe_text("name", self.name.as_deref())
            .maybe_number("count", (self.count > 0).then_some(self.count as u64))
            .maybe_raw("pull", self.pull.as_ref().map(Pull::json))
            .maybe_text("detail", detail.as_deref())
            .done()
    }
}

impl PullReady {
    fn json(&self) -> String {
        let commits: Vec<_> = (self.commits.iter())
            .map(|subject| clip_line(subject, PROGRESS_TEXT))
            .collect();
        Object::new()
            .text("mark", &self.mark)
            .text("repo", &self.repo)
            .text("remote", &self.remote)
            .text("branch", &self.branch)
            .text("base", &self.base)
            .texts("commits", commits.iter().map(|subject| &**subject))
            .maybe_number("total", self.total.map(|total| total as u64))
            .number("dirty", self.dirty as u64)
            .text("title", &self.title)
            .text("body", &self.body)
            .done()
    }
}

impl PullDetail {
    fn json(&self) -> String {
        let checks = (self.checks.iter().take(CHECKS)).map(|check| {
            Object::new()
                .text("name", &clip_line(&check.name, PROGRESS_TEXT))
                .text("state", check.state.name())
                .maybe_text("url", short(check.url.as_deref()))
                .done()
        });
        let mut size = 0;
        let opinions: Vec<String> = (self.opinions.iter().take(OPINIONS))
            .map(Opinion::json)
            .take_while(|json| {
                size += json.len();
                size <= MESSAGE_BUDGET
            })
            .collect();
        let more = self.more + self.opinions.len() - opinions.len();
        let more_checks = self.checks.len().saturating_sub(CHECKS);
        let again = self.again.map(|again| again.as_millis() as u64);
        Object::new()
            .text("mark", &self.mark)
            .raw("pull", &self.pull.json())
            .list("checks", checks)
            .list("opinions", opinions)
            .number("more", more as u64)
            .maybe_number(
                "more_checks",
                (more_checks > 0).then_some(more_checks as u64),
            )
            .maybe_number("again", again)
            .done()
    }
}

/// 太长的网址不送：截断了打不开。
fn short(url: Option<&str>) -> Option<&str> {
    url.filter(|url| url.len() <= LINE)
}

impl Opinion {
    fn json(&self) -> String {
        let text = clip(&self.text, OPINION_TEXT);
        let line = |text: &str| clip_line(text, PROGRESS_TEXT).into_owned();
        let out = Object::new()
            .text("author", &line(&self.author))
            .text("role", &line(&self.role))
            .maybe_text("verdict", self.verdict.map(Verdict::name))
            .maybe_text("place", self.place.as_deref().map(line).as_deref());
        let out = if_so(out, "outdated", self.outdated).text("text", text);
        if_so(out, "cut", text.len() < self.text.len())
            .flag("asks", self.asks)
            .maybe_text("url", short(self.url.as_deref()))
            .done()
    }
}

impl TreeCheck {
    fn json(&self) -> String {
        let out = Object::new()
            .text("mark", &self.mark)
            .maybe_text("branch", self.branch.as_deref())
            .number("changed", self.changed as u64)
            .number("untracked", self.untracked as u64)
            .number("unreachable", self.unreachable as u64)
            .flag("merged", self.merged)
            .flag("background", self.background)
            .number("sessions", self.sessions as u64)
            .flag("delete", self.delete.is_ok());
        let mut out = out;
        for (key, count) in [
            ("ignored", self.ignored),
            ("hidden", self.hidden),
            ("local_only", self.local_only),
        ] {
            if count > 0 {
                out = out.number(key, count as u64);
            }
        }
        let kept = self.delete.as_ref().err().filter(|why| !why.is_empty());
        let out = out.maybe_text("kept", kept.map(String::as_str));
        if_so(
            out,
            "unmerged_delete",
            self.delete.is_ok() && self.branch.is_some() && !self.merged,
        )
        .flag("trash", self.trash)
        .done()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::{PullInfo, PullState};

    #[test]
    fn long_reviews_are_cut_and_counted() {
        let opinion = |text: String| Opinion {
            author: "li".to_owned(),
            role: "NONE".to_owned(),
            verdict: None,
            place: None,
            outdated: false,
            text,
            asks: true,
            url: Some(format!("https://a/{}", "x".repeat(LINE))),
        };
        let detail = PullDetail {
            mark: "m".to_owned(),
            pull: Pull {
                number: 1,
                repo: "me/app".to_owned(),
                url: "https://github.com/me/app/pull/1".to_owned(),
                info: Some(PullInfo {
                    title: String::new(),
                    state: PullState::Open,
                    added: 0,
                    deleted: 0,
                }),
            },
            checks: Vec::new(),
            // 每个字节写成 JSON 都变长：放得下几条，其余的算进 `more`。
            opinions: vec![opinion("\n".repeat(OPINION_TEXT + 1)); OPINIONS + 5],
            more: 2,
            again: None,
        };
        let json = detail.json();
        assert!(json.len() < MESSAGE_BUDGET + 1024 && json.contains("\"cut\":true"));
        let shown = json.matches("\"author\"").count();
        assert!(shown > 10 && json.contains(&format!("\"more\":{}", OPINIONS + 7 - shown)));
        assert!(!json.contains("https://a/"), "太长的网址不送");
        let halt = Halt::because(Why::Push, "拒".repeat(DETAIL));
        assert!(halt.json().len() < DETAIL + 64 && halt.json().contains('…'));
    }
}

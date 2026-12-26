//! 从 GitHub 的 Issue 新建对话（约定第 5 节「从 Issue 新建」）：列出来的、给用户看的和开始时带上的。
//!
//! 标题和正文是别人写的，看不见的字符由调用方去掉。

use crate::finish::Halt;
use crate::limits::{ISSUES, PROGRESS_TEXT};
use crate::write::{Object, clip_line};

/// 列表里的一个 Issue。
#[derive(Clone, PartialEq, Eq)]
pub struct IssueRow {
    /// 编号。
    pub number: u64,
    /// 标题。
    pub title: String,
    /// 标签。
    pub labels: Vec<String>,
    /// 最近更新的时刻，Unix 毫秒；不知道时为 0。
    pub at: u64,
}

/// 一个项目里开着的 Issue。
#[derive(Clone, PartialEq, Eq)]
pub struct IssueList {
    /// 项目在 GitHub 上的各个仓库，自己的在前。
    pub repos: Vec<String>,
    /// 列的是哪个仓库。
    pub repo: String,
    /// Issue，和还有没有没列出的；没列出来时是原因。
    pub rows: Result<(Vec<IssueRow>, bool), Halt>,
}

/// 给用户看的一个 Issue，和开始时要填的初值。
#[derive(Clone, PartialEq, Eq)]
pub struct IssueView {
    /// 这一次看到的，开始时带着它。
    pub mark: String,
    /// 仓库。
    pub repo: String,
    /// 编号。
    pub number: u64,
    /// 网页。
    pub url: String,
    /// 标题。
    pub title: String,
    /// 谁写的。
    pub author: String,
    /// 还开着。
    pub open: bool,
    /// 正文，会原样交给 Agent。太长的由调用方先截断并写明，这里不再截：App 看到的要和发出去的一样。
    pub text: String,
    /// 有几条评论没有带上。
    pub comments: u64,
    /// 要求的初值，已经是界面语言。
    pub ask: String,
    /// 分支名的初值。
    pub branch: String,
}

/// 新建对话时带上的 Issue。
#[derive(Clone, PartialEq, Eq)]
pub struct StartIssue {
    /// [`IssueView::mark`]，没核对过。
    pub mark: String,
    /// 用户定的分支名，没核对过。
    pub branch: String,
}

/// 内容是别人写的，`Debug` 不显示。
macro_rules! hide {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    )*};
}
hide!(IssueRow, IssueList, IssueView, StartIssue);

impl IssueRow {
    fn json(&self) -> String {
        let labels: Vec<_> = (self.labels.iter())
            .map(|label| clip_line(label, PROGRESS_TEXT))
            .collect();
        Object::new()
            .number("number", self.number)
            .text("title", &clip_line(&self.title, PROGRESS_TEXT))
            .texts("labels", labels.iter().map(|label| &**label))
            .maybe_number("at", (self.at > 0).then_some(self.at))
            .done()
    }
}

impl IssueList {
    pub(crate) fn json(&self) -> String {
        let out = Object::new()
            .texts("repos", self.repos.iter().map(String::as_str))
            .text("repo", &self.repo);
        match &self.rows {
            Ok((rows, more)) => out
                .list("issues", rows.iter().take(ISSUES).map(IssueRow::json))
                .flag("more", *more || rows.len() > ISSUES)
                .done(),
            Err(halt) => out.raw("stop", &halt.json()).done(),
        }
    }
}

impl IssueView {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .text("mark", &self.mark)
            .text("repo", &self.repo)
            .number("number", self.number)
            .text("url", &self.url)
            .text("title", &clip_line(&self.title, PROGRESS_TEXT))
            .text("author", &clip_line(&self.author, PROGRESS_TEXT))
            .text("state", if self.open { "open" } else { "closed" })
            .text("text", &self.text)
            .number("comments", self.comments)
            .text("ask", &self.ask)
            .text("branch", &self.branch)
            .done()
    }
}

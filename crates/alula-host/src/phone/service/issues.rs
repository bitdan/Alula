//! 手机上从 Issue 新建：列出和读取，开始时照手机上看过的那一份拼消息（见 [`crate::issues`]）。
//!
//! 看过的留在 [`crate::phone::finish::Desk`] 里，手机只说编号和分支，送不来别的内容。

use alula_agent::chat::Input;
use alula_remote::{self as remote, Call, Failure, Halt, Reply, RequestKey, StartIssue, Why};

use super::finish::halt;
use crate::chat::remote::Message;
use crate::host::{Host, Shell};
use crate::issues::{self, Issue, Listing, Stop, start::checked_branch};
use crate::phone::finish::{gh_out, lock};

/// 任务的名字和分支。
type Named = (String, String);

impl<S: Shell> Host<'_, S> {
    /// 做查 Issue 的 `call`；不是这一类的原样还回来。
    pub(super) fn phone_issues(
        &mut self,
        key: RequestKey,
        call: Call,
    ) -> Option<(RequestKey, Call)> {
        let project = match &call {
            Call::Issues { project, .. } | Call::Issue { project, .. } => project.clone(),
            _ => return Some((key, call)),
        };
        let dir = match self.phone_project(&project) {
            Ok(dir) => dir,
            Err(why) => {
                self.phone_later(key, || Err(why));
                return None;
            }
        };
        let (tools, desk) = (self.tools(), self.desk());
        self.phone_later(key, move || {
            let reply = match call {
                Call::Issues { repo, search, .. } => {
                    issues::list(&tools, &dir, repo.as_deref(), &search).map(list_out)
                }
                Call::Issue { repo, issue, .. } => {
                    issues::look(&tools, &dir, repo.as_deref(), &issue).map(|issue| {
                        let mark = lock(&desk).issues.keep(&project, issue.clone());
                        view_out(&issue, mark)
                    })
                }
                _ => return Err(Failure::new(remote::Code::Failed, "not an operation")),
            };
            Ok(reply.unwrap_or_else(|stop| halt(stop_out(&stop))))
        });
        None
    }

    /// 用户在手机上看过的 Issue，和他写的 `first` 拼成第一条消息。
    pub(super) fn phone_chosen_issue(
        &mut self,
        project: &str,
        wanted: &StartIssue,
        first: Message,
    ) -> Result<(Option<Named>, Message), Box<Halt>> {
        let branch = checked_branch(&wanted.branch).map_err(|stop| Box::new(stop_out(&stop)))?;
        let desk = self.desk();
        let issue = (lock(&desk).issues.get(project, &wanted.mark)).cloned();
        let issue = issue.ok_or_else(|| Box::new(Why::Changed.into()))?;
        let handoff = issue.handoff(&first.text);
        // 后面写着带了几张图片。
        let rest = first.shown.strip_prefix(&first.text).unwrap_or_default();
        let images = (first.input.into_iter()).filter(|input| !matches!(input, Input::Text(_)));
        let input = std::iter::once(Input::Text(handoff.text.clone())).chain(images);
        let message = Message {
            input: input.collect(),
            text: handoff.text,
            shown: format!("{}{rest}", handoff.shown),
            ..first
        };
        Ok((Some((issue.task_name(), branch)), message))
    }
}

fn list_out(listing: Listing) -> Reply {
    let row = |row: issues::Row| remote::IssueRow {
        number: row.number,
        title: row.title,
        labels: row.labels,
        at: alula_remote::utc::from_seconds(row.updated),
    };
    Reply::Issues(Box::new(remote::IssueList {
        repos: listing.repos,
        repo: listing.repo,
        rows: (listing.rows)
            .map(|rows| (rows.into_iter().map(row).collect(), listing.more))
            .map_err(|stop| stop_out(&stop)),
    }))
}

fn view_out(issue: &Issue, mark: String) -> Reply {
    Reply::Issue(Box::new(remote::IssueView {
        mark,
        repo: issue.repo.clone(),
        number: issue.number,
        url: issue.url(),
        title: issue.title.clone(),
        author: issue.author.clone(),
        open: issue.open,
        text: issue.body.clone(),
        comments: issue.comments,
        ask: issues::usual_ask().to_owned(),
        branch: issue.branch(),
    }))
}

fn stop_out(stop: &Stop) -> Halt {
    match stop {
        Stop::NoRepo => Why::NoRepo.into(),
        Stop::NotGitHub => Why::NoGithub.into(),
        Stop::Off => Why::IssuesOff.into(),
        Stop::Unreadable => Why::BadIssue.into(),
        Stop::Elsewhere(repo) => Halt::named(Why::OtherRepo, repo),
        Stop::Pull(number) => Halt::named(Why::IsPull, number.to_string()),
        Stop::BadBranch(name) => Halt::named(Why::BadBranch, name),
        Stop::Offline => Why::Offline.into(),
        Stop::Gh(why) => gh_out(why),
    }
}

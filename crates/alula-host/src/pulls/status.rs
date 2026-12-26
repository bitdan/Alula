//! 一个 PR 的检查结果和评审意见，用本机的 `gh` 查。只读。
//!
//! 名字、网址和意见都是别人写的：网址只认 `https`，文字只拿来显示。

use std::time::Duration;

use winc_config::Json;
use winc_i18n::t;

use super::check::{FIELDS, parse};
use super::gh::{API, Ask, Call, Gh, GhError};
use super::{Pull, PullLink, PullState, SITE};
use crate::Tools;

/// 还有检查在跑时，隔多久再查。
const SOON: Duration = Duration::from_secs(30);
/// 都跑完了，隔多久再查：可能又推了提交，或者有了新的意见。
const LATER: Duration = Duration::from_secs(3 * 60);

/// 最多取多少串意见。
const THREADS: usize = 100;

/// 没解决的讨论：文件、行、说的话。`gh pr view` 不给出这些。
const QUERY: &str = "query($owner:String!,$name:String!,$number:Int!){\
repository(owner:$owner,name:$name){pullRequest(number:$number){\
reviewThreads(last:100){totalCount nodes{isResolved isOutdated path line originalLine \
comments(first:30){nodes{author{login} authorAssociation body url}}}}}}}";

/// 一项检查到哪一步了，要留意的排在前面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CheckState {
    /// 失败，包括超时和没能启动。
    Failed,
    /// 排队或正在跑。
    Running,
    /// 取消了。
    Cancelled,
    /// 通过。
    Passed,
    /// 跳过，不影响结果。
    Skipped,
}

/// 一项检查。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// 名字。
    pub name: String,
    /// 属于哪个工作流；不是 GitHub Actions 的为空。
    pub workflow: String,
    /// 到哪一步了。
    pub state: CheckState,
    /// 网页。
    pub url: Option<String>,
    /// GitHub Actions 里的编号：（运行，任务）。有它才取得到日志。
    pub(super) job: Option<(u64, u64)>,
}

impl Check {
    /// 显示的名字，带上工作流。
    pub fn label(&self) -> String {
        match self.workflow.as_str() {
            "" => self.name.clone(),
            workflow => format!("{workflow} / {}", self.name),
        }
    }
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

/// 一条评审意见：一次评审的总评，或者代码旁边还没解决的一串讨论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opinion {
    /// 谁写的，GitHub 的用户名。
    pub author: String,
    /// 写的人是仓库的什么人（`OWNER`、`NONE` 等），GitHub 的写法。
    pub role: String,
    /// 总评的结论；代码旁边的讨论没有。
    pub verdict: Option<Verdict>,
    /// 代码旁边的讨论说的是哪个文件、哪一行。
    pub place: Option<(String, Option<u64>)>,
    /// 说的代码后来改过了。
    pub outdated: bool,
    /// 说的话；一串讨论里后面的回复接在下面，写明是谁说的。
    pub body: String,
    /// 网页。
    pub url: Option<String>,
}

impl Opinion {
    /// 要不要交给 Agent 处理：同意的和没写话的不用。
    pub fn asks(&self) -> bool {
        self.verdict != Some(Verdict::Approved) && !self.body.trim().is_empty()
    }
}

/// 查到的一个 PR。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    /// PR 和它现在的状态。
    pub pull: Pull,
    /// 各项检查，要留意的在前。
    pub checks: Vec<Check>,
    /// 评审意见，讨论在后。
    pub opinions: Vec<Opinion>,
    /// 讨论太多，还有这么多串没取。
    pub more: usize,
}

impl Detail {
    /// 处在 `state` 的检查。
    pub fn checks_in(&self, state: CheckState) -> impl Iterator<Item = &Check> {
        self.checks.iter().filter(move |c| c.state == state)
    }

    /// 隔多久再查一次；合并或关掉了的不用再查。
    pub fn again(&self) -> Option<Duration> {
        if matches!(
            self.pull.state(),
            Some(PullState::Merged | PullState::Closed)
        ) {
            return None;
        }
        // 刚推上去时检查还没有出现。
        let waiting =
            self.checks.is_empty() || self.checks_in(CheckState::Running).next().is_some();
        Some(if waiting { SOON } else { LATER })
    }
}

/// 查 `link` 的检查结果和评审意见。会等待，只在后台线程上调用。
///
/// # Errors
///
/// 查不到时返回原因。
pub fn look(tools: &Tools, link: &PullLink) -> Result<Detail, GhError> {
    read(&Gh::find(tools)?, link)
}

pub(super) fn read(gh: &impl Ask, link: &PullLink) -> Result<Detail, GhError> {
    let (at, number) = (
        format!("github.com/{}", link.repo()),
        link.number().to_string(),
    );
    let fields = format!("{FIELDS},statusCheckRollup,reviews");
    let view = gh.json(Call::new(&[
        "pr", "view", &number, "-R", &at, "--json", &fields,
    ]))?;
    let unreadable = || GhError::Failed(t!("agent-pull-gh-unreadable").to_owned());
    let info = parse(&view).and_then(|p| p.info).ok_or_else(unreadable)?;

    let (owner, name) = (
        format!("owner={}", link.owner),
        format!("name={}", link.repo),
    );
    let (number, query) = (format!("number={number}"), format!("query={QUERY}"));
    // `-f` 原样当成文字；只有编号用 `-F` 变成数字。
    let rest = [
        "graphql", "-f", &owner, "-f", &name, "-F", &number, "-f", &query,
    ];
    let threads = gh.json(Call::new(&[&API[..], &rest].concat()))?;
    let threads = (threads.get("data"))
        .and_then(|j| j.get("repository"))
        .and_then(|j| j.get("pullRequest"))
        .and_then(|j| j.get("reviewThreads"))
        .ok_or_else(unreadable)?;
    let total = threads.get("totalCount").and_then(Json::as_number);

    let mut opinions = reviews(&items(&view, "reviews"));
    opinions.extend(items(threads, "nodes").iter().filter_map(thread));
    Ok(Detail {
        // 仓库改了名时仍记在原来的名下，同 `check`。
        pull: Pull {
            link: link.clone(),
            info: Some(info),
        },
        checks: checks(&items(&view, "statusCheckRollup"), link),
        opinions,
        more: (total.unwrap_or_default() as usize).saturating_sub(THREADS),
    })
}

fn items(json: &Json, key: &str) -> Vec<Json> {
    let list = json.get(key).and_then(Json::as_array);
    list.unwrap_or_default().to_vec()
}

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn login(json: &Json) -> String {
    // 账号删掉以后没有作者，GitHub 自己显示成 ghost。
    let login = json.get("author").map(|a| text(a, "login"));
    (login.filter(|l| !l.is_empty()).unwrap_or("ghost")).to_owned()
}

/// 能打开的网页：检查的网址可以指向别的网站，只认 `https`。
fn web(url: &str) -> Option<String> {
    let fine = |c: char| c.is_ascii_graphic();
    (url.starts_with("https://") && url.chars().all(fine)).then(|| url.to_owned())
}

/// `statusCheckRollup` 里的各项：GitHub Actions 等应用的 `CheckRun`，和旧接口的 `StatusContext`。
pub(super) fn checks(list: &[Json], link: &PullLink) -> Vec<Check> {
    let mut checks: Vec<(Check, &str)> = Vec::new();
    for json in list {
        let old = json.get("context").is_some();
        let (name, state, url) = match old {
            true => (
                text(json, "context"),
                context_state(text(json, "state")),
                text(json, "targetUrl"),
            ),
            false => (
                text(json, "name"),
                run_state(text(json, "status"), text(json, "conclusion")),
                text(json, "detailsUrl"),
            ),
        };
        let check = Check {
            name: name.to_owned(),
            workflow: text(json, "workflowName").to_owned(),
            state,
            url: web(url),
            job: job(url, link),
        };
        let started = text(json, "startedAt");
        // 同一次运行里重跑过的，只留最后一次；不同的运行都留着，不会把失败的盖掉。
        let same = |other: &Check| {
            let run = |c: &Check| c.job.map(|(run, _)| run);
            run(&check).is_some()
                && run(other) == run(&check)
                && (&other.workflow, &other.name) == (&check.workflow, &check.name)
        };
        match checks.iter().position(|(c, _)| same(c)) {
            Some(at) if checks[at].1 <= started => checks[at] = (check, started),
            Some(_) => {}
            None => checks.push((check, started)),
        }
    }
    let mut checks: Vec<Check> = checks.into_iter().map(|(check, _)| check).collect();
    checks.sort_by_key(|check| (check.state, check.label()));
    checks
}

fn run_state(status: &str, conclusion: &str) -> CheckState {
    if status != "COMPLETED" {
        return CheckState::Running;
    }
    match conclusion {
        "SUCCESS" | "NEUTRAL" => CheckState::Passed,
        "SKIPPED" => CheckState::Skipped,
        "CANCELLED" | "STALE" => CheckState::Cancelled,
        // `FAILURE`、`TIMED_OUT`、`STARTUP_FAILURE`、`ACTION_REQUIRED`；不认得的也要人看。
        _ => CheckState::Failed,
    }
}

fn context_state(state: &str) -> CheckState {
    match state {
        "SUCCESS" => CheckState::Passed,
        "PENDING" | "EXPECTED" => CheckState::Running,
        _ => CheckState::Failed,
    }
}

/// 从网址里取出 GitHub Actions 的运行和任务；要在同一个仓库里。
fn job(url: &str, link: &PullLink) -> Option<(u64, u64)> {
    let mut parts = url.strip_prefix(SITE)?.split('/');
    let repo = format!("{}/{}", parts.next()?, parts.next()?);
    if !repo.eq_ignore_ascii_case(&link.repo()) || parts.next()? != "actions" {
        return None;
    }
    let mut number = |key: &str| {
        let found = parts.next()? == key;
        parts.next().filter(|_| found)?.parse().ok()
    };
    Some((number("runs")?, number("job")?))
}

/// 各次评审的总评，早的在前。要求修改的人后来同意了，原来的要求就不算了。
fn reviews(list: &[Json]) -> Vec<Opinion> {
    let all: Vec<Opinion> = list.iter().filter_map(review).collect();
    let settled = |at: usize| {
        all[at].verdict == Some(Verdict::Changes)
            && (all[at + 1..].iter())
                .any(|o| o.author == all[at].author && o.verdict == Some(Verdict::Approved))
    };
    let kept: Vec<usize> = (0..all.len()).filter(|&at| !settled(at)).collect();
    kept.into_iter().map(|at| all[at].clone()).collect()
}

/// 一次评审的总评；没有结论也没写话的（只是装着代码旁边的意见）不要。
fn review(json: &Json) -> Option<Opinion> {
    let verdict = match text(json, "state") {
        "APPROVED" => Verdict::Approved,
        "CHANGES_REQUESTED" => Verdict::Changes,
        "COMMENTED" => Verdict::Comment,
        // 撤回的和还没提交的。
        _ => return None,
    };
    let body = text(json, "body").trim();
    if verdict == Verdict::Comment && body.is_empty() {
        return None;
    }
    Some(Opinion {
        author: login(json),
        role: text(json, "authorAssociation").to_owned(),
        verdict: Some(verdict),
        place: None,
        outdated: false,
        body: body.to_owned(),
        url: None,
    })
}

/// 代码旁边的一串讨论；解决了的不要。
fn thread(json: &Json) -> Option<Opinion> {
    if json.get("isResolved").and_then(Json::as_bool) == Some(true) {
        return None;
    }
    let comments = items(json.get("comments")?, "nodes");
    let first = comments.first()?;
    let mut body = text(first, "body").trim().to_owned();
    for reply in &comments[1..] {
        let said = text(reply, "body").trim();
        body.push_str(&format!("\n\n@{}: {said}", login(reply)));
    }
    let line = json.get("line").and_then(Json::as_number);
    let line = line.or_else(|| json.get("originalLine").and_then(Json::as_number));
    Some(Opinion {
        author: login(first),
        role: text(first, "authorAssociation").to_owned(),
        verdict: None,
        place: Some((text(json, "path").to_owned(), line.map(|line| line as u64))),
        outdated: json.get("isOutdated").and_then(Json::as_bool) == Some(true),
        body,
        url: web(text(first, "url")),
    })
}

//! 从会话的分支开 PR：先看能不能开、准备好要填的（[`look`]，只读），用户看过、改过、确认以后才推送和
//! 创建（[`create`]）。
//!
//! 推到哪里、开在哪个仓库都由分支自己的远端决定：推送地址是哪个仓库，PR 就开在哪个仓库，不问 `gh` 的
//! 默认仓库，也不会开到上游去。只推到同名的分支，不强制推送，也不推到目标分支和默认分支。
//!
//! 都会等待，只在后台线程上调用。

use std::path::{Path, PathBuf};
use std::time::Duration;

use winc_config::Json;
use winc_editor::git::{self, Git, Head};
use winc_editor::shell::Cancel;
use winc_i18n::t;

use super::check::{FIELDS, github_repo, parse};
use super::gh::{API, Ask, Call, Gh, GhError, path};
use super::{Pull, PullInfo, PullLink, PullState};
use crate::Tools;
use crate::oneshot::OneShot;

/// 最多列出多少个提交。
const COMMITS: usize = 50;

/// 让 Agent 写说明时，最多给它多少字节的改动。
const PATCH: usize = 60_000;

/// 等 Agent 写说明的最长时间，同提交信息。
const WRITING: Duration = Duration::from_secs(180);

/// 准备好了，等用户确认。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ready {
    /// 会话的目录所在的工作树。
    root: PathBuf,
    /// 用户看过的是哪个提交：确认以后变了就不推。
    oid: String,
    /// 推送地址里写的仓库；仓库改过名时和 `repo` 不同。
    pushes_to: String,
    /// 仓库的默认分支。
    default: String,
    /// 分支。
    pub branch: String,
    /// 推到哪个远程。
    pub remote: String,
    /// PR 开在哪个仓库：`<owner>/<repo>`。
    pub repo: String,
    /// 提交是和哪个分支比出来的，也是目标分支的初值。
    pub base: String,
    /// 各个提交的首行，最早的在前，最多 [`COMMITS`] 个。
    pub commits: Vec<String>,
    /// 一共几个提交；本地没有目标分支、数不出来时为 `None`。
    pub total: Option<usize>,
    /// 没提交的改动有几个文件：它们不会在 PR 里。
    pub dirty: usize,
    /// 标题的初值。
    pub title: String,
    /// 说明的初值。
    pub body: String,
}

impl Ready {
    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn for_test(branch: &str, commits: &[&str]) -> Self {
        Self {
            root: PathBuf::new(),
            oid: "0".repeat(40),
            pushes_to: "me/app".to_owned(),
            default: "main".to_owned(),
            branch: branch.to_owned(),
            remote: "origin".to_owned(),
            repo: "me/app".to_owned(),
            base: "main".to_owned(),
            commits: commits.iter().map(|c| (*c).to_owned()).collect(),
            total: Some(commits.len()),
            dirty: 1,
            title: commits[0].to_owned(),
            body: format!("- {}", commits.join("\n- ")),
        }
    }
}

/// 用户确认的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// 标题。
    pub title: String,
    /// 说明。
    pub body: String,
    /// 目标分支。
    pub base: String,
    /// 开成草稿。
    pub draft: bool,
}

/// 为什么没开成。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// 会话的目录不在 Git 仓库里。
    NoRepo,
    /// 没有在分支上。
    Detached,
    /// 就在默认分支上。
    OnDefault(String),
    /// 和目标分支比没有新的提交；另有几个文件没提交。
    Nothing {
        /// 和哪个分支比的。
        base: String,
        /// 没提交的文件数。
        dirty: usize,
    },
    /// 这个分支已经有开着的 PR。
    Exists(Box<Pull>),
    /// 不知道该推到哪个远程。
    NoRemote,
    /// 远程（名字）不在 GitHub 上。
    NotGitHub(String),
    /// 目标分支不对，或者远端没有。
    BadBase(String),
    /// 没写标题。
    NoTitle,
    /// 看过以后分支、提交或远程变了。
    Changed,
    /// 没推上去，附上 Git 说的话；PR 也没有开。
    Push(String),
    /// 分支推上去了，PR 没有开成。
    Create(GhError),
    /// 其他 Git 的错误。
    Git(String),
    /// `gh` 用不了，或者查不到。什么都没有推。
    Gh(GhError),
}

impl From<GhError> for Stop {
    fn from(error: GhError) -> Self {
        Self::Gh(error)
    }
}

impl Stop {
    /// 写给用户看的：为什么，该怎么办。
    pub fn text(&self) -> String {
        match self {
            Self::NoRepo => t!("agent-pull-stop-no-repo").to_owned(),
            Self::Detached => t!("agent-pull-stop-detached").to_owned(),
            Self::OnDefault(name) => t!("agent-pull-stop-default", branch = name.as_str()),
            Self::Nothing { base, dirty: 0 } => t!("agent-pull-stop-nothing", base = base.as_str()),
            Self::Nothing { dirty, .. } => t!("agent-pull-stop-uncommitted", count = *dirty),
            Self::Exists(pull) => t!(
                "agent-pull-stop-exists",
                number = pull.link.number().to_string()
            ),
            Self::NoRemote => t!("agent-pull-stop-no-remote").to_owned(),
            Self::NotGitHub(remote) => t!("agent-pull-stop-not-github", remote = remote.as_str()),
            Self::BadBase(base) => t!("agent-pull-stop-bad-base", base = base.as_str()),
            Self::NoTitle => t!("agent-pull-stop-no-title").to_owned(),
            Self::Changed => t!("agent-pull-stop-changed").to_owned(),
            Self::Push(why) => t!("agent-pull-stop-push", error = why.as_str()),
            Self::Create(why) => t!("agent-pull-stop-create", error = why.text()),
            Self::Git(why) => why.clone(),
            Self::Gh(why) => why.text(),
        }
    }
}

/// 看目录 `dir` 现在的分支能不能开 PR，`base` 是工作树任务从哪个分支建的。只读，什么都不推。
///
/// # Errors
///
/// 不能开时返回原因；分支已经有开着的 PR 时是 [`Stop::Exists`]。
pub fn look(tools: &Tools, dir: &Path, base: Option<&str>) -> Result<Ready, Stop> {
    let git = tools.git().map_err(Stop::Git)?;
    // 先看 Git 这边，说得清的不用等 `gh`。
    let place = Place::find(&git, dir)?;
    prepare(&git, &Gh::find(tools)?, place, base)
}

/// 推送并创建。只在用户看过 `ready`、确认了 `order` 以后调用。
///
/// # Errors
///
/// 没开成时返回原因。[`Stop::Create`] 以外的都没有推送，或者没推上去。
pub fn create(tools: &Tools, ready: &Ready, order: &Order) -> Result<Pull, Stop> {
    let git = tools.git().map_err(Stop::Git)?;
    confirm(&git, &Gh::find(tools)?, ready, order)
}

/// 标题和说明用什么语言写：界面的语言。
pub fn language() -> String {
    winc_i18n::external_native_name().unwrap_or_else(|| {
        match winc_i18n::locale() {
            winc_i18n::Locale::ZhCn => "Simplified Chinese",
            winc_i18n::Locale::EnUs => "English",
        }
        .to_owned()
    })
}

/// 分支现在在哪里、要推到哪里。
#[derive(Debug)]
struct Place {
    root: PathBuf,
    branch: String,
    oid: String,
    remote: String,
    /// 推送地址里的仓库。
    repo: String,
    dirty: usize,
}

impl Place {
    fn find(git: &Git, dir: &Path) -> Result<Self, Stop> {
        let cancel = Cancel::default();
        let root = git::find_root(dir).ok_or(Stop::NoRepo)?;
        let status = git.status(&root, &cancel).map_err(Stop::Git)?;
        let (Some(Head::Branch(branch)), Some(oid)) = (status.head, status.oid) else {
            return Err(Stop::Detached);
        };
        let remote = (git.own_remote(&root, &branch, &cancel)).ok_or(Stop::NoRemote)?;
        let urls = (git.push_urls(&root, &remote, &cancel)).map_err(Stop::Git)?;
        // 一个远程可以推到几个地址：都是同一个仓库才说得清 PR 开在哪里。
        let mut repos = urls.iter().map(|url| github_repo(url));
        let repo = (repos.next().flatten()).ok_or_else(|| Stop::NotGitHub(remote.clone()))?;
        if !repos.all(|other| other.is_some_and(|other| other.eq_ignore_ascii_case(&repo))) {
            return Err(Stop::NotGitHub(remote));
        }
        Ok(Self {
            root,
            branch,
            oid,
            remote,
            repo,
            dirty: status.entries.len(),
        })
    }
}

#[cfg(test)]
pub(super) fn find_and_prepare(
    git: &Git,
    gh: &impl Ask,
    dir: &Path,
    base: Option<&str>,
) -> Result<Ready, Stop> {
    prepare(git, gh, Place::find(git, dir)?, base)
}

fn prepare(git: &Git, gh: &impl Ask, place: Place, hint: Option<&str>) -> Result<Ready, Stop> {
    let cancel = Cancel::default();
    let at = format!("repos/{}", place.repo);
    let about = gh.json(Call::new(&[&API[..], &[&at]].concat()))?;
    let text = |key: &str| about.get(key).and_then(Json::as_str);
    let unreadable = || GhError::Failed(t!("agent-pull-gh-unreadable").to_owned());
    let default = text("default_branch").ok_or_else(unreadable)?.to_owned();
    // 改过名的仓库会转到新的名字，后面都用新的。
    let repo = (text("full_name").filter(|name| named(name))).ok_or_else(unreadable)?;
    if place.branch == default {
        return Err(Stop::OnDefault(default));
    }
    if let Some(pull) = opened(gh, repo, &place.branch)? {
        return Err(Stop::Exists(Box::new(pull)));
    }
    let resolve = |rev: &str| git.resolve_revision(&place.root, rev, &cancel).ok();
    let remote_ref = |base: &str| resolve(&format!("refs/remotes/{}/{base}", place.remote));
    // 任务从哪个分支建的就合回哪里，前提是远端也有它。
    let hint = hint.filter(|base| *base != place.branch && remote_ref(base).is_some());
    let base = hint.unwrap_or(&default).to_owned();
    let from = remote_ref(&base).or_else(|| resolve(&format!("refs/heads/{base}")));
    let range = match &from {
        Some(from) => {
            let range = (from.as_str(), place.oid.as_str());
            Some((git.range_commits(&place.root, range, COMMITS, &cancel)).map_err(Stop::Git)?)
        }
        None => None,
    };
    if let Some((_, 0)) = range {
        return Err(Stop::Nothing {
            base,
            dirty: place.dirty,
        });
    }
    let (commits, total) = match range {
        Some((commits, total)) => (commits, Some(total)),
        None => (Vec::new(), None),
    };
    let subjects: Vec<String> = commits.iter().map(|c| c.subject.clone()).collect();
    let (title, body) = match &commits[..] {
        [] => (place.branch.clone(), String::new()),
        [one] => (one.subject.clone(), one.body.clone()),
        [first, ..] => {
            let list: Vec<String> = subjects.iter().map(|s| format!("- {s}")).collect();
            (first.subject.clone(), list.join("\n"))
        }
    };
    Ok(Ready {
        root: place.root,
        oid: place.oid,
        pushes_to: place.repo,
        default,
        branch: place.branch,
        remote: place.remote,
        repo: repo.to_owned(),
        base,
        commits: subjects,
        total,
        dirty: place.dirty,
        title,
        body,
    })
}

fn named(repo: &str) -> bool {
    (repo.split_once('/')).is_some_and(|(owner, name)| super::valid_repo(owner, name))
}

/// 仓库 `repo` 里从它自己的分支 `branch` 开的、还开着的 PR。
fn opened(gh: &impl Ask, repo: &str, branch: &str) -> Result<Option<Pull>, GhError> {
    let at = format!("github.com/{repo}");
    let list = gh.json(Call::new(&[
        "pr", "list", "-R", &at, "--head", branch, "--state", "open", "--json", FIELDS,
    ]))?;
    let owner = repo.split('/').next().unwrap_or_default();
    // 别人的分支也可能叫这个名字。
    let ours = |json: &&Json| {
        let login = (json.get("headRepositoryOwner"))
            .and_then(|o| o.get("login"))
            .and_then(Json::as_str);
        login.is_some_and(|login| login.eq_ignore_ascii_case(owner))
    };
    let list = list.as_array().unwrap_or_default();
    Ok(list.iter().filter(ours).find_map(parse))
}

/// 能当分支名的：按 `git check-ref-format` 的主要规则，免得拼出别的东西。
pub(crate) fn valid_branch(name: &str) -> bool {
    let bad = |c: char| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c);
    !name.is_empty()
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && !name.contains(bad)
}

pub(super) fn confirm(
    git: &Git,
    gh: &impl Ask,
    ready: &Ready,
    order: &Order,
) -> Result<Pull, Stop> {
    let (title, base) = (order.title.trim(), order.base.trim());
    if title.is_empty() {
        return Err(Stop::NoTitle);
    }
    if !valid_branch(base) || base == ready.branch || ready.branch == ready.default {
        return Err(Stop::BadBase(base.to_owned()));
    }
    // 用户看过以后，分支、提交和要推去的仓库都不能变。
    let place = Place::find(git, &ready.root)?;
    let same = place.branch == ready.branch
        && place.oid == ready.oid
        && place.remote == ready.remote
        && place.repo == ready.pushes_to;
    if !same {
        return Err(Stop::Changed);
    }
    let at = format!("repos/{}/branches/{}", ready.repo, path(base));
    match gh.ask(Call::new(&[&API[..], &[&at]].concat())) {
        Err(GhError::NotFound) => return Err(Stop::BadBase(base.to_owned())),
        other => _ = other?,
    }
    if let Some(pull) = opened(gh, &ready.repo, &ready.branch)? {
        return Err(Stop::Exists(Box::new(pull)));
    }
    let cancel = Cancel::default();
    let source = format!("refs/heads/{}", ready.branch);
    let track = !git.has_upstream(&ready.root, &ready.branch, &cancel);
    // 两边都写全：推的只是这个分支，不受 `push.default` 和远程的推送规则影响；不给 `expected` 就不会
    // 强制推送。
    git.push_to(
        &ready.root,
        (&source, &ready.remote, &source),
        false,
        track,
        None,
    )
    .map_err(|e| Stop::Push(alula_agent::failure::redact(&e)))?;

    let owner = ready.repo.split('/').next().unwrap_or_default();
    let head = format!("{owner}:{}", ready.branch);
    let text = |text: &str| Json::String(text.to_owned());
    let input = Json::object([
        ("title", text(title)),
        ("head", text(&head)),
        ("base", text(base)),
        ("body", text(order.body.trim())),
        ("draft", Json::Bool(order.draft)),
    ])
    .compact();
    let at = format!("repos/{}/pulls", ready.repo);
    let args = [&API[..], &["--method", "POST", &at, "--input", "-"]].concat();
    let made = gh.json(Call {
        input: &input,
        timeout: Duration::from_secs(60),
        ..Call::new(&args)
    });
    made.and_then(|json| {
        created(&json).ok_or_else(|| GhError::Failed(t!("agent-pull-gh-unreadable").to_owned()))
    })
    .map_err(Stop::Create)
}

/// GitHub 答复的新 PR。
fn created(json: &Json) -> Option<Pull> {
    let text = |k: &str| json.get(k).and_then(Json::as_str);
    let number = |k: &str| json.get(k).and_then(Json::as_number).unwrap_or_default() as u64;
    let draft = json.get("draft").and_then(Json::as_bool) == Some(true);
    Some(Pull {
        link: PullLink::parse(text("html_url")?)?,
        info: Some(PullInfo {
            title: text("title").unwrap_or_default().to_owned(),
            state: if draft {
                PullState::Draft
            } else {
                PullState::Open
            },
            added: number("additions"),
            removed: number("deletions"),
        }),
    })
}

/// 让 Agent 按改动写标题和说明，用 `language` 写。只在用户点了以后调用，会用掉一次额度。
///
/// # Errors
///
/// 没写成时返回要提示的原因。
pub fn write(
    tools: &Tools,
    agent: &OneShot,
    ready: &Ready,
    language: &str,
    cancelled: impl Fn() -> bool,
) -> Result<(String, String), String> {
    let git = tools.git()?;
    let cancel = Cancel::default();
    let remote = format!("refs/remotes/{}/{}", ready.remote, ready.base);
    let base = (git.resolve_revision(&ready.root, &remote, &cancel))
        .or_else(|_| {
            let local = format!("refs/heads/{}", ready.base);
            git.resolve_revision(&ready.root, &local, &cancel)
        })
        .map_err(|_| t!("agent-pull-write-no-base", base = ready.base.as_str()))?;
    let patch = git.range_patch(&ready.root, (&base, &ready.oid), &cancel)?;
    let answer = agent.ask(prompt(ready, &patch, language), WRITING, cancelled)?;
    split(&answer).ok_or_else(|| t!("agent-pull-write-empty").to_owned())
}

fn prompt(ready: &Ready, patch: &str, language: &str) -> String {
    let mut end = patch.len().min(PATCH);
    while !patch.is_char_boundary(end) {
        end -= 1;
    }
    let cut = if end < patch.len() {
        "\n[diff truncated]"
    } else {
        ""
    };
    let commits: String = ready.commits.iter().map(|c| format!("- {c}\n")).collect();
    format!(
        "Answer directly from the text below. Do not use tools, run commands, read files or ask \
         questions.\n\n\
         Write the title and description of a pull request in {language}. The first line is the \
         title: one line, no quotes, in the style of the commit subjects below. Leave one line \
         empty, then describe in Markdown what changes for users and reviewers and why, briefly. \
         Do not claim tests that are not in the diff. Output nothing else.\n\n\
         Branch: {}\nTarget: {}\n\nCommits:\n{commits}\nChanges:\n{}{cut}",
        ready.branch,
        ready.base,
        &patch[..end]
    )
}

/// 把 Agent 的回答分成标题和说明。
fn split(answer: &str) -> Option<(String, String)> {
    let mut text = answer.trim();
    if let Some(rest) = text.strip_prefix("```") {
        let body = rest.split_once('\n').map_or("", |(_, body)| body);
        text = body.trim_end().strip_suffix("```").unwrap_or(body).trim();
    }
    let (title, body) = text.split_once('\n').unwrap_or((text, ""));
    let title = title.trim().trim_start_matches('#').trim();
    (!title.is_empty()).then(|| (title.to_owned(), body.trim().to_owned()))
}

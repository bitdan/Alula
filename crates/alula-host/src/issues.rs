//! 从 GitHub 的 Issue 建工作树任务：列出和读取 Issue（[`list`]、[`look`]），用户看过、写好要求以后开始
//! （[`start`]）。
//!
//! 只读：不评论、不关闭、不指派。仓库只能是项目的某个远程仓库，每次都写明，不靠 `gh` 的默认仓库。标题和
//! 正文是别人写的，交给 Agent 时和用户的要求隔开，见 [`Issue::handoff`]。

use std::path::Path;

use winc_config::Json;
use winc_editor::git::{self, Head};
use winc_editor::shell::Cancel;
use winc_i18n::t;

use crate::Tools;
use crate::pulls::check::github_repos;
use crate::pulls::gh::{API, Ask, Call, Gh, GhError};
use crate::pulls::handoff::{Handoff, clean, cut, fenced, line};
use crate::pulls::{SITE, valid_repo};
use crate::tasks::branch_name;

pub mod start;
#[cfg(test)]
pub(crate) mod tests;

pub use start::Order;

/// 一次最多列出几个。
const MOST: usize = 50;

/// 正文最多交给 Agent 多少个字符。
const BODY_CHARS: usize = 12_000;

/// 最多记几个标签。
const LABELS: usize = 5;

/// 列表里的一个 Issue。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// 编号。
    pub number: u64,
    /// 标题，压成一行。
    pub title: String,
    /// 标签。
    pub labels: Vec<String>,
    /// 最近更新的时刻，Unix 秒；不知道时为 0。
    pub updated: u64,
}

/// 列出来的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    /// 项目在 GitHub 上的各个仓库，自己的在前，至少一个。
    pub repos: Vec<String>,
    /// 列的是哪个仓库。
    pub repo: String,
    /// 开着的 Issue，或者没列出来的原因：这时仍能换一个仓库。
    pub rows: Result<Vec<Row>, Stop>,
    /// 太多，没有列全。
    pub more: bool,
}

/// 用户看过的一个 Issue。文字里看不见的字符已经去掉，看到的就是交给 Agent 的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// 仓库：`<owner>/<repo>`。
    pub repo: String,
    /// 编号。
    pub number: u64,
    /// 标题。
    pub title: String,
    /// 谁写的。
    pub author: String,
    /// 还开着。
    pub open: bool,
    /// 正文，太长时截断并写明。
    pub body: String,
    /// 有几条评论；它们不带上。
    pub comments: u64,
}

/// 没列出来、没读到或不能开始的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// 不在本机的 Git 仓库里。
    NoRepo,
    /// 没有 GitHub 上的远程仓库。
    NotGitHub,
    /// 这个仓库没有开启 Issue。
    Off,
    /// 看不懂写的是哪个 Issue。
    Unreadable,
    /// 这个仓库不是项目的。
    Elsewhere(String),
    /// 是 PR，不是 Issue。
    Pull(u64),
    /// 分支名不能用。
    BadBranch(String),
    /// 连不上 GitHub。
    Offline,
    /// `gh` 用不了，或者查不到。
    Gh(GhError),
}

impl From<GhError> for Stop {
    fn from(error: GhError) -> Self {
        let GhError::Failed(why) = &error else {
            return Self::Gh(error);
        };
        let small = why.to_ascii_lowercase();
        // `gh` 没有单独的退出码，只能看它说的话。
        let offline = [
            "error connecting to",
            "dial tcp",
            "no such host",
            "proxyconnect",
            "tls handshake timeout",
            "network is unreachable",
        ];
        if offline.iter().any(|words| small.contains(words)) {
            Self::Offline
        } else if small.contains("disabled") && small.contains("issues") {
            Self::Off
        } else {
            Self::Gh(error)
        }
    }
}

impl Stop {
    /// 写给用户看的：为什么，该怎么办。
    pub fn text(&self) -> String {
        match self {
            Self::NoRepo => t!("agent-issue-stop-no-repo").to_owned(),
            Self::NotGitHub => t!("agent-issue-stop-not-github").to_owned(),
            Self::Off => t!("agent-issue-stop-off").to_owned(),
            Self::Unreadable => t!("agent-issue-stop-unreadable").to_owned(),
            Self::Elsewhere(repo) => t!("agent-issue-stop-elsewhere", repo = repo.as_str()),
            Self::Pull(number) => t!("agent-issue-stop-pull", number = number.to_string()),
            Self::BadBranch(name) => t!("agent-issue-stop-branch", branch = name.as_str()),
            Self::Offline => t!("agent-issue-stop-offline").to_owned(),
            Self::Gh(why) => why.text(),
        }
    }
}

/// 列出项目 `project` 的仓库 `repo`（没说时是自己的）里开着的 Issue，`search` 不空时按它搜。会等待，
/// 只在后台线程上调用。
///
/// # Errors
///
/// 项目没有 GitHub 仓库，或者 `repo` 不是它的时返回原因。
pub fn list(
    tools: &Tools,
    project: &Path,
    repo: Option<&str>,
    search: &str,
) -> Result<Listing, Stop> {
    let repos = repos(tools, project)?;
    let repo = pick(&repos, repo)?;
    let rows = Gh::find(tools)
        .map_err(Stop::from)
        .and_then(|gh| rows(&gh, &repo, search));
    Ok(listing(repos, repo, rows))
}

fn listing(repos: Vec<String>, repo: String, rows: Result<Vec<Row>, Stop>) -> Listing {
    let more = rows.as_ref().is_ok_and(|rows| rows.len() > MOST);
    let rows = rows.map(|mut rows| {
        rows.truncate(MOST);
        rows
    });
    Listing {
        repos,
        repo,
        rows,
        more,
    }
}

/// 读取用户写的 `typed`：编号、`#编号` 或链接。编号算 `repo`（没说时是自己的）的。会等待，只在后台线程上
/// 调用。
///
/// # Errors
///
/// 看不懂、不是这个项目的、是 PR 或者读不到时返回原因。
pub fn look(tools: &Tools, project: &Path, repo: Option<&str>, typed: &str) -> Result<Issue, Stop> {
    let (named, number) = parse(typed)?;
    let repos = repos(tools, project)?;
    let repo = pick(&repos, named.as_deref().or(repo))?;
    read(&Gh::find(tools)?, &repo, number)
}

/// 像是在说某一个 Issue，不是要搜的字。
pub fn names_one(typed: &str) -> bool {
    let typed = typed.trim();
    typed.starts_with(SITE) || parse(typed).is_ok()
}

/// 项目在 GitHub 上的各个仓库，推送去的那个在前。
fn repos(tools: &Tools, project: &Path) -> Result<Vec<String>, Stop> {
    let local =
        !winc_backend::is_remote(project) && winc_editor::wsl::locate_here(project).is_none();
    let root = local.then(|| git::find_root(project)).flatten();
    let root = root.ok_or(Stop::NoRepo)?;
    let git = tools.git().map_err(|_| Stop::NoRepo)?;
    let cancel = Cancel::default();
    let branch = match git.status(&root, &cancel).ok().and_then(|s| s.head) {
        Some(Head::Branch(name)) => name,
        _ => String::new(),
    };
    let own = git.own_remote(&root, &branch, &cancel);
    let own = own.and_then(|name| git.push_urls(&root, &name, &cancel).ok());
    let remotes = git.sync_settings(&root, None, &cancel).remote_list;
    let urls = own
        .into_iter()
        .flatten()
        .chain(remotes.into_iter().map(|r| r.url));
    let repos = github_repos(&urls.collect::<Vec<_>>());
    match repos.is_empty() {
        true => Err(Stop::NotGitHub),
        false => Ok(repos),
    }
}

/// 只能是项目自己的仓库：不然能借电脑上的登录去看别的。
fn pick(repos: &[String], wanted: Option<&str>) -> Result<String, Stop> {
    let Some(wanted) = wanted else {
        return repos.first().cloned().ok_or(Stop::NotGitHub);
    };
    let found = repos.iter().find(|r| r.eq_ignore_ascii_case(wanted));
    found.cloned().ok_or_else(|| Stop::Elsewhere(line(wanted)))
}

/// 用户写的是哪个 Issue：写了仓库的带上仓库。
fn parse(typed: &str) -> Result<(Option<String>, u64), Stop> {
    let typed = typed.trim();
    let whole = |text: &str| {
        let digits = !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| text.parse::<u64>().ok()).flatten()
    };
    let Some(rest) = typed.strip_prefix(SITE) else {
        let (repo, number) = typed.rsplit_once('#').unwrap_or(("", typed));
        let number = whole(number).ok_or(Stop::Unreadable)?;
        if repo.is_empty() {
            return Ok((None, number));
        }
        let (owner, name) = repo.split_once('/').ok_or(Stop::Unreadable)?;
        let valid = valid_repo(owner, name);
        return valid
            .then(|| (Some(repo.to_owned()), number))
            .ok_or(Stop::Unreadable);
    };
    // 复制来的链接后面可能带着评论的位置。
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let [owner, name, kind, number] = parts[..] else {
        return Err(Stop::Unreadable);
    };
    let number = whole(number).ok_or(Stop::Unreadable)?;
    match kind {
        "issues" if valid_repo(owner, name) => Ok((Some(format!("{owner}/{name}")), number)),
        "pull" => Err(Stop::Pull(number)),
        _ => Err(Stop::Unreadable),
    }
}

fn rows(gh: &impl Ask, repo: &str, search: &str) -> Result<Vec<Row>, Stop> {
    let at = format!("github.com/{repo}");
    let most = (MOST + 1).to_string();
    let mut args = vec![
        "issue",
        "list",
        "-R",
        &at,
        "--state",
        "open",
        "--limit",
        &most,
        "--json",
        "number,title,labels,updatedAt",
    ];
    // 写在一个参数里：`-` 开头的字不会当成选项。
    let search = format!("--search={}", line(search));
    if search != "--search=" {
        args.push(&search);
    }
    let list = gh.json(Call::new(&args))?;
    Ok((list.as_array().unwrap_or_default().iter())
        .filter_map(row)
        .collect())
}

fn row(json: &Json) -> Option<Row> {
    let text = |key: &str| json.get(key).and_then(Json::as_str);
    let labels = json.get("labels").and_then(Json::as_array);
    Some(Row {
        number: whole(json.get("number"))?,
        title: line(text("title")?),
        labels: (labels.unwrap_or_default().iter())
            .filter_map(|label| label.get("name")?.as_str())
            .take(LABELS)
            .map(line)
            .collect(),
        updated: text("updatedAt").and_then(unix).unwrap_or_default(),
    })
}

fn whole(json: Option<&Json>) -> Option<u64> {
    let number = json?.as_number()?;
    (number >= 0.0 && number.fract() == 0.0).then_some(number as u64)
}

/// GitHub 写的时刻 `2026-01-02T03:04:05Z`，换成 Unix 秒。
fn unix(text: &str) -> Option<u64> {
    let at = |from: usize, to: usize| text.get(from..to)?.parse::<i64>().ok();
    let (year, month, day) = (at(0, 4)?, at(5, 7)?, at(8, 10)?);
    let (hour, minute, second) = (at(11, 13)?, at(14, 16)?, at(17, 19)?);
    // 从三月算起，闰日在一年的末尾。
    let year = if month <= 2 { year - 1 } else { year };
    let days = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = year * 365 + year / 4 - year / 100 + year / 400 + days - 719_468;
    let seconds = ((days * 24 + hour) * 60 + minute) * 60 + second;
    u64::try_from(seconds).ok()
}

fn read(gh: &impl Ask, repo: &str, number: u64) -> Result<Issue, Stop> {
    let at = format!("repos/{repo}/issues/{number}");
    let json = gh.json(Call::new(&[&API[..], &[&at]].concat()))?;
    // GitHub 把 PR 也当成 Issue 给。
    if json.get("pull_request").is_some() {
        return Err(Stop::Pull(number));
    }
    let text = |key: &str| json.get(key).and_then(Json::as_str);
    let unreadable = || GhError::Failed(t!("agent-pull-gh-unreadable").to_owned());
    // 仓库改过名、Issue 转走了时，给的是新的地方。
    let link = text("html_url").and_then(|url| parse(url).ok());
    let (repo, number) = match link {
        Some((Some(repo), number)) => (repo, number),
        _ => return Err(unreadable().into()),
    };
    let user = json.get("user").and_then(|user| user.get("login"));
    Ok(Issue {
        repo,
        number,
        title: line(text("title").ok_or_else(unreadable)?),
        author: line(user.and_then(Json::as_str).unwrap_or("ghost")),
        open: text("state") == Some("open"),
        body: cut(clean(text("body").unwrap_or_default()).trim(), BODY_CHARS),
        comments: whole(json.get("comments")).unwrap_or_default(),
    })
}

impl Issue {
    /// 网页的地址。
    pub fn url(&self) -> String {
        format!("{SITE}{}/issues/{}", self.repo, self.number)
    }

    /// 写在一行里的样子：`owner/repo#12`。
    pub fn name(&self) -> String {
        format!("{}#{}", self.repo, self.number)
    }

    /// 分支名的初值：带上编号，标题里有英文时再带几个词。
    pub fn branch(&self) -> String {
        // 模板常在标题前面加「[Feature]:」。
        let title = match self.title.strip_prefix('[').and_then(|t| t.split_once(']')) {
            Some((_, rest)) => rest,
            None => &self.title,
        };
        branch_name(&format!("issue {} {title}", self.number), |_| false)
    }

    /// 任务的名字。
    pub fn task_name(&self) -> String {
        format!("#{} {}", self.number, self.title)
    }

    /// 按用户的要求 `ask` 拼成第一条消息。正文前后有这条消息自己的记号，写正文的人伪造不了结尾。
    pub fn handoff(&self, ask: &str) -> Handoff {
        let ask = ask.trim();
        let about = |mark: &str| {
            t!(
                "agent-issue-data",
                mark = mark,
                name = self.name(),
                url = self.url(),
                author = self.author.as_str()
            )
        };
        let data = format!("{}\n\n{}", self.title, self.body);
        Handoff {
            text: fenced(ask, about, data.trim_end()),
            shown: format!("{ask}\n\n↳ {} {}", self.name(), self.title),
        }
    }
}

/// 要求的初值。
pub fn usual_ask() -> &'static str {
    t!("agent-issue-ask")
}

//! 在后台用本机的 `gh` 查 PR 的情况，以及工作树任务的分支上有没有 PR。
//!
//! 只查有人看得见的会话：窗口里露出来的（每次画完用 [`Checks::look`] 交过来），和有设备连着时手机上列着的。
//! 核心的主循环（[`Host::tick`](crate::host::Host::tick)）把到了时间的排成一份 [`Job`] 放到后台线程上做，做完由
//! [`Report::save`] 写进记录。桌面和后台服务都走这里，同一个 PR 不会各查一遍。仓库每次都写明，不靠 `gh` 的默认仓库。
//!
//! 没装、没登录 `gh` 或断网时什么也查不到，列表上只有编号，不打扰用户。

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use alula_agent::chat::Backend;
use winc_config::Json;
use winc_editor::git::WebRepo;
use winc_editor::shell::Cancel;

use super::gh::{Ask, Call, Gh};
use super::{Pull, PullInfo, PullLink, PullState, SITE, joined, valid_repo};
use crate::Tools;
use crate::chat::{Record, saved::Saved};
use crate::host::{Event, Host, Shell};
use crate::hub::AgentHub;

/// 还开着的 PR、开着的会话的分支隔多久再查。
const SOON: Duration = Duration::from_secs(3 * 60);

/// 关掉的 PR、没开着的会话的分支隔多久再查：很少会变。
const LATER: Duration = Duration::from_secs(60 * 60);

/// 一条 `gh` 命令最多等多久，超时连同它的子进程一起结束。
const TIMEOUT: Duration = Duration::from_secs(15);

/// 查了这么久还没有结果就当作丢了：收结果的窗口可能已经关掉。
const LOST: Duration = Duration::from_secs(5 * 60);

/// 连着这么多条命令没有答复就不再试：多半没登录或断网。
const GIVE_UP: usize = 2;

/// 要 `gh` 给出的各项。
pub(super) const FIELDS: &str = "url,title,state,isDraft,additions,deletions,headRepositoryOwner";

/// 仓库和分支。
type Branch = (PathBuf, String);

/// 哪一段会话：Agent 和会话编号。
pub type Owner = (Backend, String);

/// 列表里看得见的一段会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    backend: Backend,
    session: String,
    /// 工作树任务的仓库和分支。
    branch: Option<Branch>,
    pulls: Vec<Pull>,
    /// 正开着：分支上随时可能有新的 PR。
    live: bool,
}

impl Watched {
    /// 记录 `record` 的会话，`live` 时正开着；没有要查的为 `None`。
    pub fn new(record: &Record, live: bool) -> Option<Self> {
        let branch = (record.task.as_ref()).map(|t| (t.repo.clone(), t.branch.clone()));
        if branch.is_none() && record.pulls.is_empty() {
            return None;
        }
        Some(Self {
            backend: record.backend,
            session: record.session.clone(),
            branch,
            pulls: record.pulls.clone(),
            live,
        })
    }
}

/// 什么时候查过什么，各窗口共用。
#[derive(Debug, Default)]
pub struct Checks {
    /// 从什么时候起正在后台查。
    running: Option<Instant>,
    links: HashMap<PullLink, Instant>,
    branches: HashMap<Branch, Instant>,
    /// 窗口里刚画出来的，还没看过到没到时间。
    seen: Vec<Watched>,
    /// 要查的可能变了，下一次就看。
    asked: bool,
    /// 没有变化时，什么时候再看。
    again: Option<Instant>,
}

/// 到了再查的时刻的。
fn is_due(
    last: Option<&Instant>,
    wait: Duration,
    now: Instant,
    next: &mut Option<Instant>,
) -> bool {
    let at = last.map_or(now, |last| *last + wait);
    if at > now {
        *next = Some(next.map_or(at, |n| n.min(at)));
    }
    at <= now
}

impl Checks {
    /// 看得见的是 `watched`：返回现在要查的，和下一次要查的时刻。有要查的时算作开始查了，做完要叫
    /// [`Checks::finish`]；正在查时不再排新的。
    pub fn due(&mut self, watched: &[Watched], now: Instant) -> (Option<Job>, Option<Instant>) {
        let mut next = None;
        if self.running.is_some_and(|since| now < since + LOST) {
            return (None, self.running.map(|since| since + LOST));
        }
        let mut job = Job::default();
        for one in watched {
            if let Some(key) = &one.branch {
                let wait = if one.live { SOON } else { LATER };
                let target = (one.backend, one.session.clone());
                let same = (job.branches.iter_mut()).find(|(b, _)| b == key);
                if let Some((_, sessions)) = same {
                    sessions.push(target);
                } else if is_due(self.branches.get(key), wait, now, &mut next) {
                    job.branches.push((key.clone(), vec![target]));
                }
            }
            for pull in &one.pulls {
                let wait = match pull.state() {
                    // 合并了就不会再变。
                    Some(PullState::Merged) => continue,
                    Some(PullState::Closed) => LATER,
                    _ => SOON,
                };
                if !job.links.contains(&pull.link)
                    && is_due(self.links.get(&pull.link), wait, now, &mut next)
                {
                    job.links.push(pull.link.clone());
                }
            }
        }
        if job.links.is_empty() && job.branches.is_empty() {
            return (None, next);
        }
        for link in &job.links {
            self.links.insert(link.clone(), now);
        }
        for (key, _) in &job.branches {
            self.branches.insert(key.clone(), now);
        }
        self.running = Some(now);
        (Some(job), next)
    }

    /// 后台查完了。
    pub fn finish(&mut self) {
        self.running = None;
        self.ask();
    }

    /// 窗口里的列表画完了，露出来的是 `watched`。看不见时不画，也就不查。
    pub fn look(&mut self, watched: Vec<Watched>) {
        if !watched.is_empty() {
            self.seen.extend(watched);
            self.ask();
        }
    }

    /// 要查的变了：下一次主循环就看一遍。
    pub fn ask(&mut self) {
        self.asked = true;
    }
}

impl AgentHub {
    /// 手机上列着的变了：记下哪些要查 PR。
    pub(crate) fn watch_phone_pulls(&mut self) {
        let phone = &self.phone;
        let watched = (phone.shelf.keys())
            .filter_map(|(live, key)| Watched::new(phone.records.get(key)?, live))
            .collect();
        self.phone.watched = watched;
        self.pull_checks.ask();
    }
}

impl<S: Shell> Host<'_, S> {
    /// 每次等待之前：到了时间的放到后台去查，返回下一次要看的时刻。
    pub(crate) fn check_pulls(&mut self, now: Instant) -> Option<Instant> {
        let post = self.0.post()?;
        let (job, again, late) = {
            let hub = &mut *self.hub();
            let late = hub.pull_checks.again.is_some_and(|at| at <= now);
            if !hub.pull_checks.asked && !late {
                return hub.pull_checks.again;
            }
            let mut watched = std::mem::take(&mut hub.pull_checks.seen);
            if hub.phone.online() > 0 {
                watched.extend_from_slice(&hub.phone.watched);
            }
            let checks = &mut hub.pull_checks;
            let (job, next) = checks.due(&watched, now);
            // 窗口里的可能不在这一次的里面：原来定的时刻还留着，早醒一次不要紧。
            let again = checks.again.filter(|at| *at > now);
            checks.again = again.into_iter().chain(next).min();
            checks.asked = false;
            (job, checks.again, late)
        };
        if late {
            // 窗口里还露着的，重画时再交过来。
            self.0.redraw();
        }
        if let Some(job) = job {
            let tools = self.0.lend().settings.tools.clone();
            winc_editor::background::spawn_blocking(move || post(Event::Pulls(job.run(&tools))));
        }
        again
    }

    /// 后台查完了：写进记录，各处的列表跟着变。
    pub(crate) fn pulls_checked(&mut self, report: Report) {
        report.save();
        self.hub().pull_checks.finish();
        self.0.redraw();
    }
}

/// 一次要查的。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Job {
    links: Vec<PullLink>,
    /// 仓库和分支，以及是哪几段会话的。
    branches: Vec<(Branch, Vec<Owner>)>,
}

impl Job {
    /// 用本机的 `gh` 查；没装时什么也没有。会等待，只在后台线程上调用。
    pub fn run(self, tools: &Tools) -> Report {
        let Ok(gh) = Gh::find(tools) else {
            return Report::default();
        };
        let git = tools.git().ok();
        let remotes = |repo: &PathBuf| {
            let git = git.as_ref()?;
            let settings = git.sync_settings(repo, None, &Cancel::default());
            Some(settings.remote_list.into_iter().map(|r| r.url).collect())
        };
        self.ask(
            |args| {
                let call = Call {
                    timeout: TIMEOUT,
                    ..Call::new(args)
                };
                gh.ask(call).ok()
            },
            |repo| remotes(repo).unwrap_or_default(),
        )
    }

    /// 同 [`Job::run`]：`gh` 运行一条命令，返回它的标准输出；`remotes` 给出仓库的各个远程地址。
    pub(super) fn ask(
        self,
        gh: impl Fn(&[&str]) -> Option<String>,
        remotes: impl Fn(&PathBuf) -> Vec<String>,
    ) -> Report {
        let mut report = Report::default();
        let mut silent = 0;
        // 没有答复时返回 `None`，连着几次以后不再试。
        let mut ask = |args: &[&str]| -> Option<Json> {
            if silent >= GIVE_UP {
                return None;
            }
            let answer = gh(args).and_then(|text| Json::parse(&text));
            silent = if answer.is_some() { 0 } else { silent + 1 };
            answer
        };
        for ((repo, branch), sessions) in self.branches {
            let repos = github_repos(&remotes(&repo));
            for repo in &repos {
                let at = format!("github.com/{repo}");
                let list = ask(&[
                    "pr", "list", "-R", &at, "--head", &branch, "--state", "all", "--json", FIELDS,
                ]);
                for json in list.as_ref().and_then(Json::as_array).unwrap_or_default() {
                    // 别人的分支也可能叫这个名字：只要从自己的仓库开的。
                    let owner = (json.get("headRepositoryOwner"))
                        .and_then(|o| o.get("login"))
                        .and_then(Json::as_str);
                    let ours = owner.is_some_and(|owner| {
                        (repos.iter()).any(|r| {
                            r.split('/')
                                .next()
                                .is_some_and(|o| o.eq_ignore_ascii_case(owner))
                        })
                    });
                    if let Some(pull) = parse(json).filter(|_| ours) {
                        report.found.push((sessions.clone(), pull));
                    }
                }
            }
        }
        for link in self.links {
            // 按分支已经查到了。
            if report.found.iter().any(|(_, p)| p.link == link) {
                continue;
            }
            let (at, number) = (
                format!("github.com/{}", link.repo()),
                link.number().to_string(),
            );
            let json = ask(&["pr", "view", &number, "-R", &at, "--json", FIELDS]);
            // 仓库改了名时给出的是新的链接，仍记在原来的名下。
            if let Some(info) = json.as_ref().and_then(parse).and_then(|p| p.info) {
                report.infos.push((link, info));
            }
        }
        report
    }
}

/// 远程地址 `urls` 里在 GitHub 上的仓库：`<owner>/<repo>`，不重复。
pub(crate) fn github_repos(urls: &[String]) -> Vec<String> {
    let mut repos: Vec<String> = Vec::new();
    for url in urls {
        let Some(repo) = github_repo(url) else {
            continue;
        };
        if !repos.iter().any(|r| r.eq_ignore_ascii_case(&repo)) {
            repos.push(repo);
        }
    }
    repos
}

/// 远程地址 `url` 是 GitHub 上的哪个仓库：`<owner>/<repo>`；不在 GitHub 上时为 `None`。
pub(crate) fn github_repo(url: &str) -> Option<String> {
    let web = WebRepo::of(url, |_| None)?;
    let repo = web.base.strip_prefix(SITE)?;
    let (owner, name) = repo.split_once('/')?;
    valid_repo(owner, name).then(|| repo.to_owned())
}

/// `gh` 给出的一个 PR；链接或状态不对时为 `None`。
pub(super) fn parse(json: &Json) -> Option<Pull> {
    let text = |k: &str| json.get(k).and_then(Json::as_str);
    let number = |k: &str| json.get(k).and_then(Json::as_number).unwrap_or_default() as u64;
    let draft = json.get("isDraft").and_then(Json::as_bool) == Some(true);
    let state = match text("state")? {
        "OPEN" if draft => PullState::Draft,
        "OPEN" => PullState::Open,
        "MERGED" => PullState::Merged,
        "CLOSED" => PullState::Closed,
        _ => return None,
    };
    Some(Pull {
        link: PullLink::parse(text("url")?)?,
        info: Some(PullInfo {
            title: text("title").unwrap_or_default().to_owned(),
            state,
            added: number("additions"),
            removed: number("deletions"),
        }),
    })
}

/// 查到的。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// 记下过的 PR 现在的情况。
    infos: Vec<(PullLink, PullInfo)>,
    /// 按分支找到的，以及属于哪几段会话。
    found: Vec<(Vec<Owner>, Pull)>,
}

impl Report {
    /// 刚给会话 `owner` 开的，或者按它的分支找到的 `pull`。
    pub fn of(owner: Owner, pull: Pull) -> Self {
        Self {
            infos: Vec::new(),
            found: vec![(vec![owner], pull)],
        }
    }

    /// 写进各段会话的记录；没有变化时不写。
    pub fn save(self) {
        let mut saved = Saved::load();
        let mut changed = false;
        for record in &mut saved.sessions {
            let before = record.pulls.clone();
            let new = (self.found.iter())
                .filter(|(sessions, _)| {
                    (sessions.iter()).any(|(b, id)| *b == record.backend && *id == record.session)
                })
                .map(|(_, pull)| pull.clone())
                .collect();
            record.pulls = joined(std::mem::take(&mut record.pulls), new);
            let infos = (self.infos.iter().map(|(link, info)| (link, info)))
                .chain((self.found.iter()).filter_map(|(_, p)| Some((&p.link, p.info.as_ref()?))));
            for (link, info) in infos {
                for pull in record.pulls.iter_mut().filter(|p| p.link == *link) {
                    pull.info = Some(info.clone());
                }
            }
            changed |= record.pulls != before;
        }
        if changed {
            saved.store();
        }
    }
}

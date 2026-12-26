//! 从分支开 PR、看检查和评审、交给 Agent。`gh` 是假的，推送到本机的一个空仓库，不访问网络。

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use winc_config::{Config, Json};
use winc_i18n::t;

use super::gh::{Ask, Call, GhError};
use super::handoff::{self, clean, key_lines};
use super::open::{Order, Ready, Stop, confirm, find_and_prepare};
use super::status::{CheckState, Verdict, read};
use super::*;
use crate::Tools;
use crate::testing::{git, repo};

/// 假的 `gh`：按命令里的几个字挑答复，记下每条命令。
#[derive(Default)]
pub(crate) struct Fake {
    pub(crate) answers: Vec<(&'static str, Result<String, GhError>)>,
    asked: RefCell<Vec<(String, String)>>,
}

impl Fake {
    pub(crate) fn new(answers: &[(&'static str, &str)]) -> Self {
        let answers = answers.iter().map(|(key, text)| (*key, Ok((*text).into())));
        Self {
            answers: answers.collect(),
            asked: RefCell::default(),
        }
    }

    pub(crate) fn asked(&self) -> Vec<String> {
        self.asked.borrow().iter().map(|(a, _)| a.clone()).collect()
    }

    fn posted(&self) -> Vec<(String, String)> {
        let asked = self.asked.borrow();
        (asked.iter().filter(|(a, _)| a.contains("POST")))
            .cloned()
            .collect()
    }
}

impl Ask for Fake {
    fn ask(&self, call: Call<'_>) -> Result<String, GhError> {
        let line = call.args.join(" ");
        self.asked
            .borrow_mut()
            .push((line.clone(), call.input.to_owned()));
        let found = self.answers.iter().find(|(key, _)| line.contains(key));
        found.map_or(Err(GhError::Failed(line)), |(_, answer)| answer.clone())
    }
}

const ABOUT: (&str, &str) = (
    "repos/me/app",
    r#"{"full_name":"me/app","default_branch":"main"}"#,
);
const NO_PULLS: (&str, &str) = ("pr list", "[]");
const HAS_BASE: (&str, &str) = ("repos/me/app/branches/", "{}");
const MADE: (&str, &str) = (
    "POST",
    r#"{"html_url":"https://github.com/me/app/pull/7","title":"one","draft":true,"additions":3,"deletions":1}"#,
);

/// 分支仓库：`origin` 是自己的 `me/app`，`upstream` 是上游。推送经过假的 ssh，写进本机的空仓库。
pub(crate) struct Fork {
    _dir: tempfile::TempDir,
    pub(crate) repo: PathBuf,
    bare: PathBuf,
    pub(crate) tools: Tools,
}

impl Fork {
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let repo = repo(dir.path());
        let bare = repo.with_file_name("bare.git");
        git(dir.path(), &["init", "-q", "--bare", "bare.git"]);
        let unix = |path: &Path| {
            path.display()
                .to_string()
                .replace('\\', "/")
                .replace("//?/", "")
        };
        let script = repo.with_file_name("ssh.sh");
        // 不管连哪台主机、哪个仓库，都写进 `bare`，并记下要的是哪个。
        let text = format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexec git-receive-pack '{}'\n",
            unix(&repo.with_file_name("pushed")),
            unix(&bare)
        );
        std::fs::write(&script, text).unwrap();
        let ssh = format!("sh '{}'", unix(&script));
        git(&repo, &["config", "core.sshCommand", &ssh]);
        git(&repo, &["config", "ssh.variant", "simple"]);
        for (name, at) in [("origin", "me/app"), ("upstream", "them/app")] {
            let url = format!("git@github.com:{at}.git");
            git(&repo, &["remote", "add", name, &url]);
            git(
                &repo,
                &["update-ref", &format!("refs/remotes/{name}/main"), "main"],
            );
        }
        let config = Config {
            git_trust_all_repositories: Some(true),
            ..Config::default()
        };
        let tools = Tools::new(&config);
        Self {
            _dir: dir,
            repo,
            bare,
            tools,
        }
    }

    pub(crate) fn git(&self, args: &[&str]) -> String {
        git(&self.repo, args)
    }

    /// 在新分支 `name` 上提交 `subjects`。
    pub(crate) fn branch(&self, name: &str, subjects: &[&str]) {
        self.git(&["switch", "-qc", name]);
        for subject in subjects {
            self.git(&["commit", "-q", "--allow-empty", "-m", subject]);
        }
    }

    fn look(&self, gh: &Fake, base: Option<&str>) -> Result<Ready, Stop> {
        find_and_prepare(&self.tools.git().unwrap(), gh, &self.repo, base)
    }

    fn create(&self, gh: &Fake, ready: &Ready, order: &Order) -> Result<Pull, Stop> {
        confirm(&self.tools.git().unwrap(), gh, ready, order)
    }

    /// 推送过的命令，每次一行。
    pub(crate) fn pushed(&self) -> String {
        std::fs::read_to_string(self.repo.with_file_name("pushed")).unwrap_or_default()
    }

    fn remote_branches(&self) -> String {
        git(
            &self.bare,
            &["for-each-ref", "--format=%(refname) %(objectname)"],
        )
    }
}

fn order(title: &str, base: &str) -> Order {
    Order {
        title: title.into(),
        body: "why \"it\" matters\n".into(),
        base: base.into(),
        draft: true,
    }
}

#[test]
fn a_fork_pushes_to_itself_and_opens_the_pull_request_there() {
    let fork = Fork::new();
    fork.branch("fix/登录", &["fix: one\n\nbecause", "fix: two"]);
    let gh = Fake::new(&[MADE, HAS_BASE, NO_PULLS, ABOUT]);
    let ready = fork.look(&gh, Some("main")).unwrap();
    assert_eq!(
        (ready.repo.as_str(), ready.remote.as_str()),
        ("me/app", "origin")
    );
    assert_eq!((ready.base.as_str(), ready.total), ("main", Some(2)));
    assert_eq!(ready.commits, ["fix: one", "fix: two"]);
    assert_eq!(ready.title, "fix: one");
    assert_eq!(ready.body, "- fix: one\n- fix: two");
    assert_eq!(fork.pushed(), "", "看的时候什么都不推");
    assert!(gh.posted().is_empty());

    let pull = fork.create(&gh, &ready, &order(" one ", "main")).unwrap();
    assert_eq!(pull.link.url(), "https://github.com/me/app/pull/7");
    assert_eq!(pull.state(), Some(PullState::Draft));
    let head = fork.git(&["rev-parse", "HEAD"]);
    assert_eq!(
        fork.remote_branches(),
        format!("refs/heads/fix/登录 {head}")
    );
    assert!(fork.pushed().contains("me/app.git") && !fork.pushed().contains("them/"));

    let posted = gh.posted();
    let [(args, input)] = &posted[..] else {
        panic!("{posted:?}")
    };
    assert_eq!(
        args,
        "api --hostname github.com --method POST repos/me/app/pulls --input -"
    );
    let input = Json::parse(input).unwrap();
    let text = |key: &str| input.get(key).and_then(Json::as_str).unwrap().to_owned();
    assert_eq!(text("title"), "one");
    assert_eq!(text("head"), "me:fix/登录");
    assert_eq!(text("base"), "main");
    assert_eq!(text("body"), "why \"it\" matters");
    assert_eq!(input.get("draft").and_then(Json::as_bool), Some(true));
    // 每条命令都写明了自己的仓库。
    for line in gh.asked() {
        assert!(
            line.contains("repos/me/app") || line.contains("-R github.com/me/app"),
            "{line}"
        );
    }
}

#[test]
fn a_branch_made_from_the_upstream_still_goes_to_the_fork() {
    let fork = Fork::new();
    fork.git(&["switch", "-qc", "topic", "--track", "upstream/main"]);
    fork.git(&["commit", "-q", "--allow-empty", "-m", "feat: x"]);
    let gh = Fake::new(&[NO_PULLS, ABOUT]);
    let ready = fork.look(&gh, None).unwrap();
    assert_eq!(
        (ready.repo.as_str(), ready.remote.as_str()),
        ("me/app", "origin")
    );

    // 用户写明了推到哪里时照做；写的远程没有了就不猜。
    fork.git(&["config", "branch.topic.pushRemote", "upstream"]);
    let gh = Fake::new(&[
        NO_PULLS,
        (
            "repos/them/app",
            r#"{"full_name":"them/app","default_branch":"main"}"#,
        ),
    ]);
    assert_eq!(fork.look(&gh, None).unwrap().repo, "them/app");
    fork.git(&["config", "branch.topic.pushRemote", "gone"]);
    assert_eq!(fork.look(&gh, None), Err(Stop::NoRemote));
    fork.git(&["config", "--unset", "branch.topic.pushRemote"]);

    // 分支本来就在上游：同名的才算。
    fork.git(&["config", "branch.topic.merge", "refs/heads/topic"]);
    assert_eq!(fork.look(&gh, None).unwrap().remote, "upstream");
    fork.git(&["config", "--unset", "branch.topic.merge"]);

    // 几个远程里没有 `origin` 时不猜；推送地址另写时按推送地址。
    fork.git(&["remote", "rename", "origin", "mine"]);
    fork.git(&["config", "--unset", "branch.topic.remote"]);
    assert_eq!(fork.look(&gh, None), Err(Stop::NoRemote));
    fork.git(&["remote", "rename", "upstream", "origin"]);
    fork.git(&[
        "remote",
        "set-url",
        "--push",
        "origin",
        "https://github.com/me/app",
    ]);
    let gh = Fake::new(&[NO_PULLS, ABOUT]);
    assert_eq!(fork.look(&gh, None).unwrap().repo, "me/app");
    fork.git(&[
        "remote",
        "set-url",
        "--add",
        "--push",
        "origin",
        "https://github.com/them/app",
    ]);
    assert_eq!(
        fork.look(&gh, None),
        Err(Stop::NotGitHub("origin".into())),
        "推到两个仓库"
    );
    fork.git(&["config", "--unset-all", "remote.origin.pushurl"]);
    fork.git(&["remote", "set-url", "origin", "https://gitlab.com/me/app"]);
    assert_eq!(fork.look(&gh, None), Err(Stop::NotGitHub("origin".into())));
}

#[test]
fn what_stops_a_pull_request_is_said_before_anything_is_pushed() {
    let fork = Fork::new();
    let gh = Fake::new(&[NO_PULLS, ABOUT]);
    assert_eq!(fork.look(&gh, None), Err(Stop::OnDefault("main".into())));

    fork.branch("empty", &[]);
    let nothing = |dirty| {
        Err(Stop::Nothing {
            base: "main".into(),
            dirty,
        })
    };
    assert_eq!(fork.look(&gh, None), nothing(0));
    std::fs::write(fork.repo.join("b"), "new").unwrap();
    assert_eq!(fork.look(&gh, None), nothing(1));
    fork.git(&["commit", "-q", "--allow-empty", "-m", "one\n\nbody"]);
    let ready = fork.look(&gh, None).unwrap();
    assert_eq!(ready.dirty, 1, "提交过的可以开，没提交的要说一声");
    assert_eq!((ready.title.as_str(), ready.body.as_str()), ("one", "body"));

    // 已经有开着的 PR；别人仓库里同名的分支不算。
    let list = |owner: &str| {
        format!(
            r#"[{{"url":"https://github.com/me/app/pull/3","title":"t","state":"OPEN","isDraft":false,"headRepositoryOwner":{{"login":"{owner}"}}}}]"#
        )
    };
    let gh = Fake::new(&[("pr list", &list("Me")), ABOUT]);
    let Err(Stop::Exists(pull)) = fork.look(&gh, None) else {
        panic!()
    };
    assert_eq!(pull.link.number(), 3);
    let gh = Fake::new(&[("pr list", &list("stranger")), ABOUT]);
    assert!(fork.look(&gh, None).is_ok());

    for error in [GhError::SignIn, GhError::Timeout, GhError::NotFound] {
        let gh = Fake {
            answers: vec![("api", Err(error.clone()))],
            ..Fake::default()
        };
        assert_eq!(fork.look(&gh, None), Err(Stop::Gh(error)));
    }
    fork.git(&["switch", "-q", "--detach"]);
    assert_eq!(fork.look(&gh, None), Err(Stop::Detached));
    let other = tempfile::tempdir().unwrap();
    let git = fork.tools.git().unwrap();
    let found = find_and_prepare(&git, &gh, other.path(), None);
    assert_eq!(found, Err(Stop::NoRepo));
    assert_eq!(fork.pushed(), "");
}

#[test]
fn a_confirmation_only_covers_what_was_shown() {
    let fork = Fork::new();
    fork.branch("topic", &["one"]);
    let gh = Fake::new(&[MADE, HAS_BASE, NO_PULLS, ABOUT]);
    let ready = fork.look(&gh, None).unwrap();
    assert_eq!(
        fork.create(&gh, &ready, &order(" ", "main")),
        Err(Stop::NoTitle)
    );
    for base in ["topic", "", "-x", "a b", "a..b", "a:b", "x\ny"] {
        let stopped = fork.create(&gh, &ready, &order("t", base));
        assert_eq!(stopped, Err(Stop::BadBase(base.trim().into())), "{base}");
    }
    let missing = Fake {
        answers: vec![("branches/v%231", Err(GhError::NotFound))],
        ..Fake::default()
    };
    let stopped = fork.create(&missing, &ready, &order("t", "v#1"));
    assert_eq!(stopped, Err(Stop::BadBase("v#1".into())));

    // 看过以后又提交了、换了分支、远程指到了别处：都不推。
    fork.git(&["commit", "-q", "--allow-empty", "-m", "two"]);
    let again = |ready: &Ready| fork.create(&gh, ready, &order("t", "main"));
    assert_eq!(again(&ready), Err(Stop::Changed));
    let ready = fork.look(&gh, None).unwrap();
    fork.git(&["switch", "-qc", "other"]);
    assert_eq!(again(&ready), Err(Stop::Changed));
    fork.git(&["switch", "-q", "topic"]);
    let url = "git@github.com:them/app.git";
    fork.git(&["remote", "set-url", "origin", url]);
    assert_eq!(again(&ready), Err(Stop::Changed));
    assert_eq!(fork.pushed(), "");
    assert!(gh.posted().is_empty());
}

#[test]
fn a_diverged_branch_is_never_forced() {
    let fork = Fork::new();
    fork.branch("topic", &["theirs"]);
    let theirs = fork.git(&["rev-parse", "HEAD"]);
    fork.git(&["push", "-q", "origin", "topic"]);
    fork.git(&["reset", "-q", "--hard", "main"]);
    fork.git(&["commit", "-q", "--allow-empty", "-m", "ours"]);
    // 就算配置里写了强制推送的规则。
    fork.git(&["config", "remote.origin.push", "+refs/heads/*:refs/heads/*"]);
    let gh = Fake::new(&[MADE, HAS_BASE, NO_PULLS, ABOUT]);
    let ready = fork.look(&gh, None).unwrap();
    let stopped = fork.create(&gh, &ready, &order("t", "main"));
    assert!(matches!(stopped, Err(Stop::Push(_))), "{stopped:?}");
    assert_eq!(fork.remote_branches(), format!("refs/heads/topic {theirs}"));
    assert!(gh.posted().is_empty());
}

#[test]
fn errors_from_gh_say_what_to_do() {
    let of = |code, out: &str, err: &str| GhError::of(Some(code), out, err);
    assert_eq!(
        of(
            4,
            "",
            "To get started with GitHub CLI, please run:  gh auth login"
        ),
        GhError::SignIn
    );
    assert_eq!(of(1, "", "gh: Bad credentials (HTTP 401)"), GhError::SignIn);
    assert_eq!(of(1, "{}", "gh: Not Found (HTTP 404)"), GhError::NotFound);
    let out = r#"{"message":"Validation Failed","errors":[{"message":"No commits between main and x"},{"code":"custom"}],"status":"422"}"#;
    let said = of(1, out, "gh: Validation Failed (HTTP 422)");
    assert_eq!(
        said,
        GhError::Failed("Validation Failed\nNo commits between main and x".into())
    );
    assert_eq!(of(1, "", " oops\n"), GhError::Failed("oops".into()));
}

/// 真实的 `gh pr view --json statusCheckRollup,reviews` 的样子，改短了，另加几项。
const VIEW: &str = r#"{"additions":1,"deletions":2,"isDraft":false,"state":"OPEN","title":"t","url":"https://github.com/me/app/pull/7",
"statusCheckRollup":[
{"__typename":"CheckRun","conclusion":"SUCCESS","detailsUrl":"https://github.com/me/app/actions/runs/1/job/10","name":"linux","startedAt":"2026-12-25T18:24:12Z","status":"COMPLETED","workflowName":"CI"},
{"__typename":"CheckRun","conclusion":"CANCELLED","detailsUrl":"https://github.com/me/app/actions/runs/1/job/11","name":"ios","startedAt":"2026-12-25T18:24:12Z","status":"COMPLETED","workflowName":"CI"},
{"__typename":"CheckRun","conclusion":"FAILURE","detailsUrl":"https://github.com/me/app/actions/runs/1/job/12","name":"win","startedAt":"2026-12-25T18:24:12Z","status":"COMPLETED","workflowName":"CI"},
{"__typename":"CheckRun","conclusion":"","detailsUrl":"https://github.com/me/app/actions/runs/1/job/13","name":"mac","startedAt":"2026-12-25T18:24:12Z","status":"IN_PROGRESS","workflowName":"CI"},
{"__typename":"CheckRun","conclusion":"FAILURE","detailsUrl":"https://github.com/me/app/actions/runs/1/job/14","name":"flaky","startedAt":"2026-12-25T18:24:12Z","status":"COMPLETED","workflowName":"CI"},
{"__typename":"CheckRun","conclusion":"SUCCESS","detailsUrl":"https://github.com/me/app/actions/runs/1/job/15","name":"flaky","startedAt":"2026-12-25T19:24:12Z","status":"COMPLETED","workflowName":"CI"},
{"__typename":"CheckRun","conclusion":"SUCCESS","detailsUrl":"https://github.com/me/app/actions/runs/2/job/16","name":"win","startedAt":"2026-12-25T19:24:12Z","status":"COMPLETED","workflowName":"CI"},
{"__typename":"StatusContext","context":"ci/other","state":"ERROR","targetUrl":"javascript:alert(1)","startedAt":"2026-12-25T18:24:12Z"}],
"reviews":[
{"author":{"login":"amy"},"authorAssociation":"MEMBER","body":"fix it","state":"CHANGES_REQUESTED"},
{"author":{"login":"bob"},"authorAssociation":"NONE","body":"rename this","state":"CHANGES_REQUESTED"},
{"author":{"login":"cat"},"authorAssociation":"NONE","body":"","state":"COMMENTED"},
{"author":{"login":"amy"},"authorAssociation":"MEMBER","body":"thanks","state":"APPROVED"}]}"#;

const THREADS: &str = r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"totalCount":103,"nodes":[
{"isResolved":true,"isOutdated":false,"path":"a.rs","line":1,"comments":{"nodes":[{"author":{"login":"bob"},"authorAssociation":"NONE","body":"done","url":"https://github.com/x"}]}},
{"isResolved":false,"isOutdated":true,"path":"src/b.rs","line":null,"originalLine":12,"comments":{"nodes":[
{"author":{"login":"bob"},"authorAssociation":"NONE","body":"why?","url":"https://github.com/me/app/pull/7#discussion_r1"},
{"author":null,"authorAssociation":"OWNER","body":"because","url":"https://github.com/me/app/pull/7#discussion_r2"}]}}]}}}}}"#;

fn seven() -> PullLink {
    PullLink::parse("https://github.com/me/app/pull/7").unwrap()
}

#[test]
fn checks_and_reviews_are_read_from_the_pull_request() {
    let gh = Fake::new(&[("pr view", VIEW), ("graphql", THREADS)]);
    let detail = read(&gh, &seven()).unwrap();
    let checks: Vec<_> = (detail.checks.iter())
        .map(|c| (c.label(), c.state))
        .collect();
    use CheckState::{Cancelled, Failed, Passed, Running};
    let expected = [
        ("CI / win", Failed),
        ("ci/other", Failed),
        ("CI / mac", Running),
        ("CI / ios", Cancelled),
        // 重跑过的只看最后一次；另一次运行里通过了，盖不掉这次的失败。
        ("CI / flaky", Passed),
        ("CI / linux", Passed),
        ("CI / win", Passed),
    ];
    assert_eq!(
        checks,
        expected.map(|(name, state)| (name.to_owned(), state))
    );
    let other = detail.checks.iter().find(|c| c.name == "ci/other").unwrap();
    assert_eq!(other.url, None, "只打开 https 的网页");

    let said: Vec<_> = (detail.opinions.iter())
        .map(|o| (o.author.as_str(), o.verdict, o.asks()))
        .collect();
    assert_eq!(
        said,
        [
            ("bob", Some(Verdict::Changes), true),
            ("amy", Some(Verdict::Approved), false),
            ("bob", None, true),
        ]
    );
    let thread = &detail.opinions[2];
    assert_eq!(thread.body, "why?\n\n@ghost: because");
    assert_eq!(handoff::place(thread).unwrap(), "src/b.rs:12");
    assert_eq!(detail.more, 3);
    assert!(detail.again().unwrap().as_secs() >= 30);
    for line in gh.asked() {
        let named = line.contains("-R github.com/me/app")
            || line.contains("--hostname github.com") && line.contains("owner=me -f name=app");
        assert!(named, "{line}");
    }

    let merged = VIEW.replace(r#""state":"OPEN""#, r#""state":"MERGED""#);
    let gh = Fake::new(&[("pr view", &merged), ("graphql", THREADS)]);
    assert_eq!(read(&gh, &seven()).unwrap().again(), None);
}

#[test]
fn failed_checks_go_out_as_marked_and_limited_data() {
    let gh = Fake::new(&[("pr view", VIEW), ("graphql", THREADS)]);
    let detail = read(&gh, &seven()).unwrap();
    let log = format!(
        "win\tTest\t2026-12-25T18:24:12.1234567Z \u{1b}[31merror\u{1b}[0m: it broke\u{202e}\n{}",
        "win\tTest\t2026-12-25T18:24:13.1Z noise\n".repeat(50_000)
    );
    let gh = Fake::new(&[("run view", &log)]);
    let handoff = handoff::failed(&gh, &detail);
    assert_eq!(
        gh.asked(),
        ["run view --job 12 -R github.com/me/app --log-failed"],
        "只取失败的、有日志的"
    );
    let text = &handoff.text;
    assert!(text.contains("me/app") && text.contains("#7"));
    assert!(text.contains("CI / win") && text.contains("ci/other"));
    assert!(text.contains("\nerror: it broke\nnoise"), "{text}");
    assert!(text.chars().count() < 3_000, "{}", text.chars().count());
    // 资料在这条消息自己的记号之间，前面说明过。
    let mark = text.split("<<<").nth(1).unwrap().lines().next().unwrap();
    assert!(text.ends_with(&format!("\n{mark}>>>")));
    assert_eq!(text.matches(mark).count(), 3);
    assert_ne!(
        handoff::failed(&gh, &detail).text,
        *text,
        "每次的记号都不同"
    );
    assert!(handoff.shown.ends_with("\n- CI / win\n- ci/other"));

    let gone = Fake::default();
    let text = handoff::failed(&gone, &detail).text;
    assert!(text.contains(t!("agent-pull-hand-log-failed")), "{text}");
}

#[test]
fn reviews_go_out_as_marked_and_limited_data() {
    let gh = Fake::new(&[("pr view", VIEW), ("graphql", THREADS)]);
    let mut detail = read(&gh, &seven()).unwrap();
    let handoff = handoff::opinions(&detail).unwrap();
    assert!(handoff.text.contains("@bob (NONE)") && handoff.text.contains("rename this"));
    assert!(handoff.text.contains("src/b.rs:12"));
    assert!(!handoff.text.contains("thanks"), "同意的不用处理");

    detail.opinions[0].body = format!("a\u{200b}b\u{e0041}{}", "长".repeat(10_000));
    let text = handoff::opinions(&detail).unwrap().text;
    assert!(text.contains("ab长") && text.contains(t!("agent-pull-hand-cut")));
    assert!(text.chars().count() < 5_000);

    detail.opinions.retain(|o| !o.asks());
    assert_eq!(handoff::opinions(&detail), None);
}

#[test]
fn a_log_is_cut_down_to_where_it_went_wrong() {
    assert_eq!(clean("a\u{1b}]0;title\u{7}b\u{1b}[1;31mc\r\n"), "abc\n");
    let noise = |n: usize| "job\tstep\t2026-01-01T00:00:00Z ok\n".repeat(n);
    let log = format!(
        "{}job\tstep\t2026-01-01T00:00:00Z thread 'x' panicked at a.rs:1\n{}job\tstep\t2026-01-01T00:00:00Z ##[error]Process completed with exit code 1.\n",
        noise(100),
        noise(100)
    );
    let short = key_lines(&log);
    assert!(short.starts_with("…\nok\nok\nok\nthread 'x' panicked at a.rs:1\nok"));
    assert_eq!(short.lines().count(), 17);
    // 看不出哪里错了时留末尾。
    let tail = key_lines(&format!("{}last\n", noise(5_000)));
    assert!(tail.starts_with("…\nok") && tail.ends_with("ok\nlast"));
    assert!(tail.chars().count() <= 4_002);
    assert_eq!(key_lines(""), "");
    // 通过的测试名字里有 error，不算。
    let log = format!("{}test a_provider_error: x ... ok\n{0}", noise(3_000));
    assert!(!key_lines(&log).contains("provider"));
}

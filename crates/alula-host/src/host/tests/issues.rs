//! 从 Issue 新建整条走一遍，没有窗口：`gh` 是假的，仓库是临时的。

use alula_agent::chat::Input;

use super::progress::with_path;
use super::*;
use crate::issues::{self, start::Order};
use crate::pulls::gh_tests::Fork;
use crate::tasks::TaskAction;

/// 假的 `gh`：列出一个 Issue，读得到 #12，#7 是 PR。
fn fake_gh(service: &mut Service, fork: &Fork) {
    let dir = service.dir.path().join("bin");
    std::fs::create_dir(&dir).unwrap();
    let at = "https://github.com/me/app";
    for (name, text) in [
        (
            "list",
            r#"[{"number":12,"title":"[Bug]: login loop","labels":[{"name":"bug"}],"updatedAt":"2026-12-26T09:55:33Z"}]"#.to_owned(),
        ),
        (
            "issue",
            format!(
                r#"{{"html_url":"{at}/issues/12","number":12,"title":"[Bug]: login loop","state":"open","user":{{"login":"li"}},"body":"wait\u202e an hour","comments":2}}"#
            ),
        ),
        (
            "pull",
            format!(r#"{{"html_url":"{at}/pull/7","number":7,"title":"x","pull_request":{{}}}}"#),
        ),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let at = dir.display();
    let (name, script) = match cfg!(windows) {
        true => (
            "gh.cmd",
            format!(
                "@echo off\r\nset say=list\r\n:next\r\nif \"%~1\"==\"\" goto done\r\n\
                 if \"%~1\"==\"repos/me/app/issues/12\" set say=issue\r\n\
                 if \"%~1\"==\"repos/me/app/issues/7\" set say=pull\r\n\
                 shift\r\ngoto next\r\n:done\r\ntype \"{at}\\%say%\"\r\n"
            ),
        ),
        false => (
            "gh",
            format!(
                "#!/bin/sh\nsay=list\nfor one in \"$@\"; do case \"$one\" in\n\
                 repos/me/app/issues/12) say=issue;; repos/me/app/issues/7) say=pull;; esac; done\n\
                 cat '{at}'/$say\n"
            ),
        ),
    };
    winc_backend::testing::write_script(&dir.join(name), &script);
    service.shell.settings.tools = fork.tools.clone();
    service.shell.settings.tools.shell = with_path(dir);
}

fn stop(data: &Json) -> &str {
    let stop = data.get("stop");
    text(stop.unwrap_or_else(|| panic!("应该停下：{data:?}")), "why")
}

fn branches(repo: &Path) -> String {
    git(repo, &["branch", "--format=%(refname:short)"])
}

/// 准备命令还没同意时，等着发给 Agent 的第一条。
fn waiting(service: &Service) -> String {
    let session = service.shell.hub.parked().next().unwrap();
    match &session.flow.waiting_input_for_test()[..] {
        [Input::Text(text)] => text.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_phone_starts_from_an_issue_it_has_seen() {
    let mut service = Service::new(&[]);
    let fork = Fork::new();
    fake_gh(&mut service, &fork);
    let (_, mut client, _) = service.pair(Access::Operate);
    let (_, mut viewer, _) = service.pair(Access::Read);
    let project = Json::String(fork.repo.to_string_lossy().into()).compact();
    let of = |rest: &str| format!(r#"{{"project":{project}{rest}}}"#);
    let (mark, ask, branch) = service.serve(|| {
        assert_eq!(viewer.err("issue.list", &of("")), "forbidden");
        let gone = client.err("issue.list", r#"{"project":"/nowhere/at/all"}"#);
        assert_eq!(gone, "not_found");
        let listed = client.ok("issue.list", &of(""));
        assert_eq!(text(&listed, "repo"), "me/app");
        assert_eq!(list(&listed, "repos").len(), 2);
        let row = &list(&listed, "issues")[0];
        assert_eq!(
            row.get("at").and_then(Json::as_number),
            Some(1_798_278_933_000.0)
        );

        let other = client.ok("issue.get", &of(r#","repo":"li/secret","issue":"1""#));
        assert_eq!(stop(&other), "other_repo");
        let pull = client.ok("issue.get", &of(r##","issue":"#7""##));
        assert_eq!(stop(&pull), "is_pull");
        let seen = client.ok("issue.get", &of(r#","issue":"12""#));
        assert_eq!(text(&seen, "text"), "wait an hour", "看不见的字符去掉了");
        let own = |key: &str| text(&seen, key).to_owned();
        (own("mark"), own("ask"), own("branch"))
    });
    assert_eq!(trees(&fork.repo), 1, "看的时候什么都不建");
    assert!(!ask.is_empty() && branch == "agent/issue-12-login-loop");

    let start = |mark: &str, branch: &str, tree: bool| {
        let issue = format!(
            r#""text":"修好它","worktree":{tree},"issue":{{"mark":"{mark}","branch":"{branch}"}}"#
        );
        service.start(&fork.repo, &issue)
    };
    let (good, unseen) = (
        start(&mark, "fix/loop", true),
        start("nope", "fix/loop", true),
    );
    let (bad, flat) = (start(&mark, "a..b", true), start(&mark, "fix/loop", false));
    service.serve(|| {
        assert_eq!(client.err("session.start", &flat), "bad_request");
        assert_eq!(stop(&client.ok("session.start", &unseen)), "changed");
        assert_eq!(stop(&client.ok("session.start", &bad)), "bad_branch");
    });
    assert_eq!(
        (trees(&fork.repo), service.shell.hub.parked().count()),
        (1, 0)
    );

    // 准备命令没同意过：先问，什么都不建。
    let (id, card) = service.serve(|| setup_card(&mut client, &good));
    assert_eq!(trees(&fork.repo), 1);
    let first = waiting(&service);
    assert!(
        first.starts_with("修好它") && first.contains("wait an hour"),
        "{first}"
    );
    service.serve(|| _ = client.ok("card.answer", &answer(&id, &card, "allow")));
    service.until(|s| s.shell.hub.parked().all(|session| session.chat.is_some()));
    assert_eq!(trees(&fork.repo), 2);
    assert!(branches(&fork.repo).lines().any(|b| b == "fix/loop"));
    let session = service.shell.hub.parked().next().unwrap();
    assert_eq!(session.title().as_deref(), Some("#12 [Bug]: login loop"));
}

#[test]
fn the_desktop_starts_the_same_way_and_leaves_nothing_when_it_cannot() {
    let mut service = Service::new(&[]);
    let fork = Fork::new();
    fake_gh(&mut service, &fork);
    let tools = service.shell.settings.tools.clone();
    let issue = issues::look(&tools, &fork.repo, None, "12").unwrap();
    let order = |project: &Path| Order {
        project: project.to_owned(),
        backend: Backend::Claude,
        ask: "修好它".to_owned(),
        branch: issue.branch(),
        issue: issue.clone(),
    };
    let nowhere = tempfile::tempdir().unwrap();
    let bad = TaskAction::StartIssue(Box::new(order(nowhere.path())));
    service.host().task_action(bad);
    assert_eq!(service.shell.told.len(), 1, "说明没开始的原因");
    assert_eq!(service.shell.hub.parked().count(), 0);

    let good = || TaskAction::StartIssue(Box::new(order(&fork.repo)));
    service.host().task_action(good());
    assert_eq!(trees(&fork.repo), 1, "准备命令没同意过，先问");
    assert!(waiting(&service).contains("wait an hour"));
    service.host().settle();
    // 送给手机的有限流：等到真的送出去。
    service.until(|s| s.shell.hub.phone.due.is_none());
    let (_, mut client, hello) = service.pair(Access::Operate);
    let session = &list(&hello, "sessions")[0];
    let allow = answer(text(session, "id"), &list(session, "cards")[0], "allow");
    service.serve(|| _ = client.ok("card.answer", &allow));
    service.until(|s| s.shell.hub.parked().all(|session| session.chat.is_some()));
    // 同一个 Issue 再来一次：分支后面加序号。
    service.host().task_action(good());
    service.until(|s| {
        let mut all = s.shell.hub.parked();
        all.all(|session| session.chat.is_some())
    });
    assert_eq!(trees(&fork.repo), 3);
    let names = branches(&fork.repo);
    let own = names.lines().filter(|b| b.starts_with("agent/issue-12"));
    assert_eq!(own.count(), 2, "{names}");
}

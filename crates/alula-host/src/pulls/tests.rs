//! 认出 PR、写进记录、按时查状态。都不访问网络，也不运行 `gh`。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use alula_agent::chat::{Backend, ToolAction, ToolOutcome};

use super::check::{Checks, Job, Report, Watched};
use super::found::opened;
use super::*;
use crate::chat::saved::{self, Saved, load_saved, use_file_for_test};
use crate::chat::{EntryKind, remember};
use crate::tasks::TaskInfo;

const URL: &str = "https://github.com/bitdan/Alula/pull/87";
/// `gh pr view 87 -R bitdan/Alula --json ...` 真实的输出，作者的编号去掉了。
const VIEW: &str = r#"{"additions":662,"deletions":107,"headRepositoryOwner":{"id":"x","name":"bit","login":"bitdan"},"isDraft":false,"number":87,"state":"MERGED","title":"feat: fork from any answer","url":"https://github.com/bitdan/Alula/pull/87"}"#;

fn link(number: u64) -> PullLink {
    PullLink::parse(&format!("https://github.com/bitdan/Alula/pull/{number}")).unwrap()
}

fn claude(command: &str, ok: bool, output: &str) -> Event {
    Event::CommandDone {
        command: command.into(),
        exit: None,
        status: if ok { "completed" } else { "failed" }.into(),
        output: output.into(),
    }
}

fn activity(action: ToolAction, exit: Option<i64>, output: &str) -> Event {
    Event::ToolActivity {
        id: "1".into(),
        action,
        outcome: Some(ToolOutcome {
            exit,
            status: "completed".into(),
            output: output.into(),
        }),
    }
}

#[test]
fn only_the_address_of_a_pull_request_is_taken() {
    let one = PullLink::parse(URL).unwrap();
    assert_eq!((one.repo().as_str(), one.number()), ("bitdan/Alula", 87));
    assert_eq!(one.url(), URL);
    for bad in [
        "http://github.com/a/b/pull/1",
        "https://github.com.evil.io/a/b/pull/1",
        "https://github.com@evil.io/a/b/pull/1",
        "https://evil.io/https://github.com/a/b/pull/1",
        "https://github.com/a/b/pull/new/main",
        "https://github.com/a/b/pull/",
        "https://github.com/a/b/pull/0",
        "https://github.com/a/b/pull/+1",
        "https://github.com/a/b/pull/1/files",
        "https://github.com/a/b/pull/1?x=1",
        "https://github.com/a/b/pull/1#c",
        "https://github.com/a/b/issues/1",
        "https://github.com/a/../pull/1",
        "https://github.com//b/pull/1",
        "https://github.com/a b/c/pull/1",
        "https://github.com/a/b/pull/99999999999999999999999",
    ] {
        assert_eq!(PullLink::parse(bad), None, "{bad}");
    }
}

#[test]
fn every_agent_running_the_command_counts() {
    let output = format!("Warning: 1 uncommitted change\n\n{URL}\n");
    for command in [
        "gh pr create --fill",
        "gh pr new --fill",
        "gh -R bitdan/Alula pr create --title x",
        "git push -u origin x && gh pr create -R bitdan/Alula --title 'x' --body \"y\"",
        "cd repo; gh pr create",
        "git push\ngh pr create --body \"$(cat <<'EOF'\nit's done\nEOF\n)\"",
        "GH_TOKEN=x NO_COLOR=1 gh pr create",
        "URL=$(gh pr create --fill)",
        "$url = gh pr create --fill",
        "rtk gh pr create",
        "/usr/local/bin/gh pr create",
        r#"& "C:\Program Files\GitHub CLI\gh.exe" pr create --fill"#,
        r"C:\tools\gh.exe pr create",
        "/bin/bash -lc 'gh pr create --fill'",
        r#""C:\Program Files\PowerShell\7\pwsh.exe" -Command "gh pr create --fill""#,
        "if git push; then gh pr create; fi",
    ] {
        assert_eq!(
            opened(&claude(command, true, &output)),
            [link(87)],
            "{command}"
        );
        let codex = activity(ToolAction::Command(command.into()), Some(0), &output);
        assert_eq!(opened(&codex), [link(87)], "{command}");
    }
    // Antigravity 可能不给退出码。
    let agy = activity(ToolAction::Command("gh pr create".into()), None, &output);
    assert_eq!(opened(&agy), [link(87)]);
}

#[test]
fn looking_at_or_talking_about_a_pull_request_does_not_count() {
    for command in [
        "gh pr view 87",
        "gh pr list --json url",
        "gh pr checkout 87",
        "echo \"gh pr create\"",
        "grep -rn 'gh pr create' docs",
        "rg gh pr create",
        "high pr create",
        "gh issue create",
        "gh repo view && echo pr create",
        "",
    ] {
        assert!(opened(&claude(command, true, URL)).is_empty(), "{command}");
    }
    // 没成功的，和已经有了的：`gh` 报错时也会写出那个 PR。
    assert!(opened(&claude("gh pr create", false, URL)).is_empty());
    let codex = activity(ToolAction::Command("gh pr create".into()), Some(1), URL);
    assert!(opened(&codex).is_empty());
    assert!(opened(&Event::Text(format!("gh pr create\n{URL}"))).is_empty());
}

#[test]
fn the_new_one_is_told_from_others_in_the_output() {
    let of = |command: &str, output: &str| opened(&claude(command, true, output));
    // 接着看了别的 PR：只要自己开的那个。
    let two = "https://github.com/bitdan/Alula/pull/88\nhttps://github.com/bitdan/Alula/pull/3\n";
    assert_eq!(of("gh pr create; gh pr list", two), [link(88)]);
    assert_eq!(of("gh pr create && gh pr create", two), [link(88), link(3)]);
    assert_eq!(of("gh pr create", &format!("PR: {URL}.")), [link(87)]);
    assert_eq!(
        of("gh pr create", &format!("{{\"url\":\"{URL}\"}}")),
        [link(87)]
    );
    // 分不清是哪个。
    assert!(of("gh pr create", &two.replace('\n', " ,")).is_empty());
    let hint = "remote: https://github.com/bitdan/Alula/pull/new/feat/x\n";
    assert!(of("gh pr create --web", hint).is_empty());
    assert_eq!(of("gh pr create", &format!("{hint}{URL}\r\n")), [link(87)]);
}

#[test]
fn the_github_tool_counts_too() {
    let output = format!("{{\"id\":\"1\",\"url\":\"{URL}\"}}");
    let step = |text: &str, ok| Event::Step {
        text: text.into(),
        ok,
        output: output.clone(),
    };
    assert_eq!(
        opened(&step("mcp__github__create_pull_request x", true)),
        [link(87)]
    );
    assert!(opened(&step("mcp__github__create_pull_request x", false)).is_empty());
    assert!(opened(&step("mcp__github__pull_request_read", true)).is_empty());
    let mcp = |tool: &str| ToolAction::Mcp {
        server: "github".into(),
        tool: tool.into(),
    };
    let codex = |tool| opened(&activity(mcp(tool), None, &output));
    assert_eq!(codex("create_pull_request"), [link(87)]);
    assert!(codex("get_pull_request").is_empty());
}

/// 一段问过一句、有编号的会话。
fn session(id: &str) -> Session {
    let mut session = Session::default();
    session.dir = PathBuf::from("F:/code/app");
    session.session = Some(id.into());
    session.push_for_test(EntryKind::User, "开个 PR");
    session
}

#[test]
fn a_pull_request_stays_with_its_session_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("agent-chat.json")));
    let mut chat = session("s1");
    let effects = chat.apply(claude("gh pr create", true, URL));
    assert_eq!(effects, [Effect::Remember(None)]);
    remember(&chat, None);
    assert_eq!(load_saved()[0].pulls, [Pull::new(link(87))]);
    assert!(
        chat.apply(claude("gh pr create", true, URL)).is_empty(),
        "记过了"
    );

    // 查到的情况也记下；接着聊、换了编号都不丢。
    let info = PullInfo {
        title: "标题 \"x\"".into(),
        state: PullState::Merged,
        added: 662,
        removed: 107,
    };
    saved::edit(Backend::Claude, "s1", |r| {
        r.pulls[0].info = Some(info.clone())
    });
    let mut next = session("s2");
    next.apply(claude("gh pr create", true, &link(90).url()));
    remember(&next, Some("s1"));
    let records = load_saved();
    assert_eq!(records.len(), 1);
    let known = Pull {
        link: link(87),
        info: Some(info),
    };
    assert_eq!(records[0].pulls, [known, Pull::new(link(90))]);
    use_file_for_test(None);
}

#[test]
fn a_side_question_and_an_unnamed_session_are_not_written() {
    let mut side = session("s");
    side.side = true;
    assert!(side.apply(claude("gh pr create", true, URL)).is_empty());
    assert!(side.pulls.is_empty());
    let mut unnamed = session("s");
    unnamed.session = None;
    assert!(unnamed.apply(claude("gh pr create", true, URL)).is_empty());
    assert_eq!(unnamed.pulls, [link(87)], "有编号以后再写");
}

#[test]
fn old_records_and_broken_ones_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("agent-chat.json");
    use_file_for_test(Some(file.clone()));
    let write = |pulls: &str| {
        let text = format!(
            r#"{{"version":2,"sessions":[{{"dir":"d","backend":"claude","session":"s"{pulls}}}]}}"#
        );
        std::fs::write(&file, text).unwrap();
        load_saved().remove(0).pulls
    };
    assert!(write("").is_empty());
    assert!(write(r#","pulls":null"#).is_empty());
    let odd = r#","pulls":[1,{"url":"https://evil.io/a/b/pull/1","state":"open"},{"url":"https://github.com/bitdan/Alula/pull/87","state":"new"}]"#;
    assert_eq!(write(odd), [Pull::new(link(87))]);
    assert!(!Saved::load().newer, "格式的版本没有变，旧版也能读");
    use_file_for_test(None);
}

/// 一条记录，工作树任务在分支 `branch`。
fn record(id: &str, branch: Option<&str>, pulls: &[Pull]) -> Record {
    remember(&session(id), None);
    saved::edit(Backend::Claude, id, |r| {
        r.pulls = pulls.to_vec();
        r.task = branch.map(|branch| TaskInfo {
            repo: PathBuf::from("F:/code/app"),
            branch: branch.into(),
            base: "main".into(),
        });
    });
    (load_saved().into_iter())
        .find(|r| r.session == id)
        .unwrap()
}

fn with_state(number: u64, state: PullState) -> Pull {
    Pull {
        link: link(number),
        info: Some(PullInfo {
            title: "t".into(),
            state,
            added: 1,
            removed: 2,
        }),
    }
}

/// 不运行 `gh`：按参数给出答复，记下问过什么。
fn answered(job: Job, asked: &mut Vec<String>, answer: impl Fn(&str) -> Option<String>) -> Report {
    let asked = std::cell::RefCell::new(asked);
    let remotes = vec![
        "git@github.com:bitdan/Alula.git".to_owned(),
        "https://github.com/DEEIX-AI/Winc".to_owned(),
        "https://gitlab.com/bitdan/Alula".to_owned(),
    ];
    job.ask(
        |args| {
            let line = args.join(" ");
            let line = line.split(" --json").next().unwrap().to_owned();
            asked.borrow_mut().push(line.clone());
            answer(&line)
        },
        |_| remotes.clone(),
    )
}

#[test]
fn states_are_asked_with_the_repository_and_written_down() {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("agent-chat.json")));
    let one = record("one", None, &[Pull::new(link(87)), Pull::new(link(5))]);
    let watched = [Watched::new(&one, true).unwrap()];
    let mut checks = Checks::default();
    let now = Instant::now();
    let (job, _) = checks.due(&watched, now);
    let mut asked = Vec::new();
    let report = answered(job.unwrap(), &mut asked, |line| {
        line.contains("view 87").then(|| VIEW.to_owned())
    });
    assert_eq!(
        asked,
        [
            "pr view 87 -R github.com/bitdan/Alula",
            "pr view 5 -R github.com/bitdan/Alula"
        ]
    );
    report.save();
    let pulls = load_saved().remove(0).pulls;
    let info = pulls[0].info.clone().unwrap();
    assert_eq!(
        (info.state, info.added, info.removed),
        (PullState::Merged, 662, 107)
    );
    assert_eq!(info.title, "feat: fork from any answer");
    assert_eq!(pulls[1], Pull::new(link(5)), "没答复的还是只有编号");
    // 只看这个测试自己的文件：`saved::version()` 是全局的，并行的测试也会改。写一次会换成紧凑的
    // 格式，末尾多出来的换行就没了。
    let file = dir.path().join("agent-chat.json");
    let kept = std::fs::read_to_string(&file).unwrap() + "\n";
    std::fs::write(&file, &kept).unwrap();
    Report::default().save();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        kept,
        "没有变化时不写"
    );
    use_file_for_test(None);
}

#[test]
fn every_state_is_understood() {
    let state = |state: &str, draft: bool| {
        let json = VIEW
            .replace("MERGED", state)
            .replace("\"isDraft\":false", &format!("\"isDraft\":{draft}"));
        check::parse(&Json::parse(&json).unwrap()).and_then(|p| p.state())
    };
    assert_eq!(state("OPEN", false), Some(PullState::Open));
    assert_eq!(state("OPEN", true), Some(PullState::Draft));
    assert_eq!(state("MERGED", false), Some(PullState::Merged));
    assert_eq!(state("CLOSED", true), Some(PullState::Closed));
    assert_eq!(state("LOCKED", false), None);
    let all = |states: &[PullState]| {
        overall(&states.iter().map(|s| with_state(1, *s)).collect::<Vec<_>>())
    };
    use PullState::*;
    assert_eq!(all(&[Closed, Merged, Open]), Some(Open));
    assert_eq!(all(&[Merged, Draft]), Some(Draft));
    assert_eq!(overall(&[Pull::new(link(1))]), None);
}

#[test]
fn the_branch_of_a_worktree_task_finds_its_own_pull_request() {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("agent-chat.json")));
    let one = record("one", Some("agent/x"), &[Pull::new(link(87))]);
    let mut checks = Checks::default();
    let (job, _) = checks.due(&[Watched::new(&one, true).unwrap()], Instant::now());
    let mut asked = Vec::new();
    let stranger = VIEW
        .replace("\"bitdan\"", "\"someone\"")
        .replace("/87", "/99");
    let report = answered(job.unwrap(), &mut asked, |_| {
        Some(format!("[{VIEW},{stranger}]"))
    });
    // 别的托管平台不问；按分支查到的不再单独问一遍。
    assert_eq!(
        asked,
        [
            "pr list -R github.com/bitdan/Alula --head agent/x --state all",
            "pr list -R github.com/DEEIX-AI/Winc --head agent/x --state all"
        ]
    );
    report.save();
    let pulls = load_saved().remove(0).pulls;
    assert_eq!(pulls.len(), 1, "别人同名分支的 PR 不算");
    assert_eq!(pulls[0].state(), Some(PullState::Merged));
    use_file_for_test(None);
}

#[test]
fn nothing_is_asked_again_and_again() {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("agent-chat.json")));
    assert_eq!(Watched::new(&record("none", None, &[]), true), None);
    let states = [PullState::Merged, PullState::Closed, PullState::Open];
    let pulls: Vec<_> = (1..).zip(states).map(|(n, s)| with_state(n, s)).collect();
    let watched = [Watched::new(&record("one", None, &pulls), true).unwrap()];
    let mut checks = Checks::default();
    let start = Instant::now();
    let at = |mins: u64| start + Duration::from_secs(mins * 60);
    let mut ask = |mins: u64| {
        let (job, next) = checks.due(&watched, at(mins));
        let mut asked = Vec::new();
        if let Some(job) = job {
            assert!(checks.due(&watched, at(mins)).0.is_none(), "正在查");
            answered(job, &mut asked, |_| None);
            checks.finish();
        }
        (asked.len(), next)
    };
    assert_eq!(ask(0).0, 2, "合并了的不查");
    assert_eq!(ask(1), (0, Some(at(3))));
    assert_eq!(ask(4).0, 1, "关掉的隔得久");
    assert_eq!(ask(61).0, 2);
    use_file_for_test(None);
}

/// 查丢了的不会一直占着：结果没有回来，过一会儿再查。
#[test]
fn a_lost_answer_does_not_stop_the_checks() {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("agent-chat.json")));
    let one = record("one", None, &[with_state(1, PullState::Open)]);
    let watched = [Watched::new(&one, true).unwrap()];
    let mut checks = Checks::default();
    let start = Instant::now();
    assert!(checks.due(&watched, start).0.is_some());
    let (job, next) = checks.due(&watched, start);
    assert_eq!(job, None);
    let next = next.expect("说好什么时候再看");
    assert!(next > start);
    assert!(checks.due(&watched, next).0.is_some());
    use_file_for_test(None);
}

#[test]
fn a_missing_or_signed_out_gh_is_quiet() {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("agent-chat.json")));
    let pulls: Vec<_> = (1..=9).map(|n| Pull::new(link(n))).collect();
    let one = record("one", Some("agent/x"), &pulls);
    let watched = [Watched::new(&one, true).unwrap()];
    let job = Checks::default().due(&watched, Instant::now()).0.unwrap();
    let mut asked = Vec::new();
    // 没登录时标准输出是空的。
    let report = answered(job, &mut asked, |_| Some(String::new()));
    assert_eq!(asked.len(), 2, "不把每个都试一遍");
    assert_eq!(report, Report::default());

    let mut tools = crate::Tools::default();
    tools.shell = winc_editor::shell::Shell::with_vars(Vec::new());
    let job = Checks::default().due(&watched, Instant::now()).0.unwrap();
    assert_eq!(job.run(&tools), Report::default(), "没装");
    use_file_for_test(None);
}

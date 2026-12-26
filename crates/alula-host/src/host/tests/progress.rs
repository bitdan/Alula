//! 手机上看计划、子代理、后台任务和 PR，整条走一遍；没有窗口时 PR 的状态也有人查。

use super::*;
use crate::pulls::check::Watched;
use crate::pulls::{Pull, PullLink};

fn json(text: &Path) -> String {
    Json::String(text.to_string_lossy().into()).compact()
}

fn say(line: impl Into<String>) -> Step<'static> {
    Step::Say(line.into())
}

/// 等到进度变成 `ready` 的样子。
fn progress(client: &mut Client, ready: impl Fn(&Json) -> bool) -> Json {
    loop {
        let data = client.event("progress");
        if ready(&data) {
            return data;
        }
    }
}

fn states<'a>(progress: &'a Json, key: &str) -> Vec<&'a str> {
    let items = list(progress, key).iter();
    items.map(|item| text(item, "state")).collect()
}

#[test]
fn a_phone_sees_how_far_a_session_is_and_stops_one_task() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("b1.output");
    std::fs::write(&file, "\u{1b}[32mready\u{1b}[0m\nGET /\n").unwrap();
    let ended = format!(
        r#"{{"type":"system","subtype":"task_notification","task_id":"b1","tool_use_id":"t1","status":"stopped","output_file":{},"summary":"stopped"}}"#,
        json(&file)
    );
    let mut service = Service::new(&[
        Step::Wait("asked"),
        say(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"p1","name":"TodoWrite","input":{"todos":[{"content":"read","status":"completed"},{"content":"write","status":"in_progress"},{"content":"test","status":"pending"}]}}]}}"#,
        ),
        say(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a1","name":"Task","input":{"description":"Look around"}}]}}"#,
        ),
        say(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"npm run dev","description":"Dev server","run_in_background":true}}]},"parent_tool_use_id":null}"#,
        ),
        say(
            r#"{"type":"system","subtype":"task_started","task_id":"b1","tool_use_id":"t1","description":"Dev server","is_backgrounded":true,"task_type":"local_bash"}"#,
        ),
        say(format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":"started","is_error":false}}]}},"tool_use_result":{{"stdout":"","backgroundTaskId":"b1","backgroundOutputPath":{}}}}}"#,
            json(&file)
        )),
        Step::Wait("stopped"),
        say(ended),
        delta("still here"),
    ]);
    let (_, mut client, hello) = service.pair(Access::Operate);
    assert_eq!(hello.get("progress").and_then(Json::as_bool), Some(true));
    let start = service.start(folder.path(), r#""text":"go""#);
    let id = service.serve(|| {
        let id = text(&client.ok("session.start", &start), "session").to_owned();
        client.ok(
            "session.open",
            &format!(r#"{{"session":"{id}","progress":true}}"#),
        );
        // 还什么都没有时也说一次。
        let first = progress(&mut client, |_| true);
        assert!(list(&first, "tasks").is_empty() && list(&first, "plan").is_empty());
        id
    });
    service.let_go("asked");
    let of = |task: &str| format!(r#"{{"session":"{id}","task":"{task}"}}"#);
    let task = service.serve(|| {
        let now = progress(&mut client, |p| !list(p, "tasks").is_empty());
        assert_eq!(states(&now, "plan"), ["done", "active", "pending"]);
        assert_eq!(states(&now, "agents"), ["running"]);
        assert_eq!(text(&list(&now, "agents")[0], "title"), "Look around");
        assert_eq!(states(&now, "tasks"), ["running"]);
        let task = &list(&now, "tasks")[0];
        assert_eq!(text(task, "title"), "Dev server");
        assert!(task.get("since").is_some() && task.get("took").is_none());
        let task = text(task, "id").to_owned();

        // 点开才读，控制字符已经去掉；没有变化时只说没变。
        let output = loop {
            let output = client.ok("task.output", &of(&task));
            if !text(&output, "output").is_empty() {
                break output;
            }
        };
        assert_eq!(text(&output, "command"), "npm run dev");
        assert_eq!(text(&output, "output").trim_end(), "ready\nGET /");
        let mark = text(&output, "mark");
        let again = client.ok(
            "task.output",
            &format!(r#"{{"session":"{id}","task":"{task}","mark":"{mark}"}}"#),
        );
        assert_eq!(again.get("same").and_then(Json::as_bool), Some(true));
        assert_eq!(client.err("task.output", &of("99")), "not_found");
        assert_eq!(client.err("task.stop", &of("99")), "not_found");

        client.ok("task.stop", &of(&task));
        let now = progress(&mut client, |p| {
            list(p, "tasks").iter().any(|t| t.get("stopping").is_some())
        });
        assert_eq!(states(&now, "tasks"), ["running"]);
        task
    });
    // 只停了这一个：这一轮还在回答。
    assert!(service.shell.hub.parked().next().unwrap().busy());
    service.let_go("stopped");
    service.serve(|| {
        progress(&mut client, |p| states(p, "tasks") == ["stopped"]);
        assert_eq!(client.err("task.stop", &of(&task)), "already_handled");
    });
    service.until(|s| {
        let session = s.shell.hub.parked().next().unwrap();
        session.busy() && (session.entries.iter()).any(|e| e.text.contains("still here"))
    });
}

/// 先在 `dir` 里找程序的环境。
pub(super) fn with_path(dir: PathBuf) -> winc_editor::shell::Shell {
    let mut vars: Vec<_> = (std::env::vars_os())
        .filter(|(name, _)| !name.eq_ignore_ascii_case("PATH"))
        .collect();
    let old = std::env::var_os("PATH").unwrap_or_default();
    let path = std::iter::once(dir).chain(std::env::split_paths(&old));
    vars.push(("PATH".into(), std::env::join_paths(path).unwrap()));
    winc_editor::shell::Shell::with_vars(vars)
}

/// 假的 `gh`：问一次记一行，答复都是合并了。
fn gh(service: &mut Service) -> PathBuf {
    let dir = service.dir.path().join("bin");
    std::fs::create_dir(&dir).unwrap();
    let (asked, answer) = (dir.join("asked.txt"), dir.join("answer.json"));
    let said = r#"{"additions":6,"deletions":1,"isDraft":false,"number":87,"state":"MERGED","title":"feat: \u202efork","url":"https://github.com/bitdan/Alula/pull/87"}"#;
    std::fs::write(&answer, said).unwrap();
    let (asked_at, answer_at) = (asked.display(), answer.display());
    let (name, script) = match cfg!(windows) {
        true => (
            "gh.cmd",
            format!("@echo off\r\necho one>> \"{asked_at}\"\r\ntype \"{answer_at}\"\r\n"),
        ),
        false => (
            "gh",
            format!("#!/bin/sh\necho one >> '{asked_at}'\ncat '{answer_at}'\n"),
        ),
    };
    winc_backend::testing::write_script(&dir.join(name), &script);
    service.shell.settings.tools.shell = with_path(dir);
    asked
}

#[test]
fn pull_requests_are_looked_up_without_a_window_and_only_once() {
    let mut service = Service::new(&[]);
    let asked = gh(&mut service);
    let times = || std::fs::read_to_string(&asked).map_or(0, |text| text.lines().count());
    let file = service.dir.path().join("agent-chat.json");
    let dir = json(service.dir.path());
    let record = format!(
        r#"{{"version":2,"sessions":[{{"dir":{dir},"backend":"claude","session":"one","title":"t","updated":5}}]}}"#
    );
    std::fs::write(&file, record).unwrap();
    saved::use_file_for_test(Some(file));
    let link = PullLink::parse("https://github.com/bitdan/Alula/pull/87").unwrap();
    saved::edit(Backend::Claude, "one", |r| {
        r.pulls = vec![Pull::new(link.clone())];
    });
    let one = (Backend::Claude, "one".to_owned());
    service.until(|s| {
        s.host().settle();
        s.shell.hub.phone.shelf.id(&one).is_some()
    });
    let idle = |service: &mut Service| {
        for _ in 0..20 {
            service.turn();
        }
    };
    idle(&mut service);
    assert_eq!(times(), 0, "没有人看");

    let (_, mut client, hello) = service.pair(Access::Read);
    let id = text(&list(&hello, "sessions")[0], "id").to_owned();
    // 桌面也把它画了出来：是同一个，不各查一遍。
    let watched = Watched::new(&saved::load_saved()[0], false).unwrap();
    service.shell.hub.pull_checks.look(vec![watched]);
    let args = format!(r#"{{"session":"{id}"}}"#);
    service.serve(|| {
        let mut shown = list(&hello, "sessions")[0].clone();
        loop {
            let pulls = shown.get("pulls").expect("有数量");
            assert_eq!(pulls.get("count").and_then(Json::as_number), Some(1.0));
            if text(pulls, "state") == "merged" {
                break;
            }
            shown = until(&mut client, &id, |_| true);
        }
        let pulls = client.ok("pull.list", &args);
        let pull = &list(&pulls, "pulls")[0];
        assert_eq!(text(pull, "url"), link.url());
        assert_eq!(text(pull, "title"), "feat: fork");
        assert_eq!(text(pull, "state"), "merged");
        assert_eq!(client.err("pull.list", r#"{"session":"no"}"#), "not_found");
    });
    idle(&mut service);
    assert_eq!(times(), 1);
    // 只是看一眼：没有打开。
    assert_eq!(service.shell.hub.parked().count(), 0);
}

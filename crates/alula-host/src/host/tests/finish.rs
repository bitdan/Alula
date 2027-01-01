//! 手机上的收尾整条走一遍，没有窗口：`gh`、Codex 和废纸篓是假的，仓库是临时的，推送写进本机的空仓库。

use alula_agent::chat::{Background, BackgroundKind, Event as Said};

use super::progress::with_path;
use super::*;
use crate::pulls::Pull;
use crate::pulls::PullLink;
use crate::pulls::gh_tests::Fork;

const LINK: &str = "https://github.com/me/app/pull/7";

/// 假的 `gh`：按参数里的字挑答复。开过一次以后，再问就说已经有了；一共开过几次记在 `made`。
struct Gh {
    dir: PathBuf,
}

impl Gh {
    fn new(service: &mut Service, fork: &Fork) -> Self {
        let dir = service.dir.path().join("bin");
        std::fs::create_dir(&dir).unwrap();
        let pull = format!(
            r#"{{"url":"{LINK}","html_url":"{LINK}","number":7,"title":"one","state":"OPEN","isDraft":false,"additions":3,"deletions":1,"headRepositoryOwner":{{"login":"me"}}"#
        );
        let view = format!(
            r#"{pull},"statusCheckRollup":[{{"__typename":"CheckRun","name":"test","workflowName":"CI","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/me/app/actions/runs/1/job/2"}}],"reviews":[{{"author":{{"login":"li"}},"authorAssociation":"MEMBER","state":"CHANGES_REQUESTED","body":"slower\u202e please"}}]}}"#
        );
        for (name, text) in [
            ("about", r#"{"full_name":"me/app","default_branch":"main"}"#),
            ("none", "[]"),
            ("list", &format!("[{pull}}}]")),
            ("view", &view),
            ("post", &format!("{pull}}}")),
            ("branch", "{}"),
            ("log", "test\tRun\t2026-01-01T00:00:00Z error: too slow"),
            (
                "graphql",
                r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"totalCount":0,"nodes":[]}}}}}"#,
            ),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let at = dir.display();
        let (name, script) = match cfg!(windows) {
            true => (
                "gh.cmd",
                format!(
                    "@echo off\r\nset say=about\r\n:next\r\nif \"%~1\"==\"\" goto done\r\n\
                     if \"%~1\"==\"repos/me/app/branches/main\" set say=branch\r\n\
                     if \"%~1\"==\"list\" set say=list\r\nif \"%~1\"==\"view\" set say=view\r\n\
                     if \"%~1\"==\"--log-failed\" set say=log\r\n\
                     if \"%~1\"==\"graphql\" set say=graphql\r\nif \"%~1\"==\"POST\" set say=post\r\n\
                     shift\r\ngoto next\r\n:done\r\n\
                     if %say%==list if not exist \"{at}\\made\" set say=none\r\n\
                     if %say%==post if exist \"{at}\\broken\" (echo HTTP 422>&2& exit /b 1)\r\n\
                     if %say%==post echo one>> \"{at}\\made\"\r\ntype \"{at}\\%say%\"\r\n"
                ),
            ),
            false => (
                "gh",
                format!(
                    "#!/bin/sh\nsay=about\nfor one in \"$@\"; do case \"$one\" in\n\
                     repos/me/app/branches/main) say=branch;; list) say=list;; view) say=view;;\n\
                     --log-failed) say=log;; graphql) say=graphql;; POST) say=post;; esac; done\n\
                     [ $say = list ] && [ ! -e '{at}/made' ] && say=none\n\
                     [ $say = post ] && [ -e '{at}/broken' ] && {{ echo 'HTTP 422' >&2; exit 1; }}\n\
                     [ $say = post ] && echo one >> '{at}/made'\ncat '{at}'/$say\n"
                ),
            ),
        };
        winc_backend::testing::write_script(&dir.join(name), &script);
        service.shell.settings.tools = fork.tools.clone();
        service.shell.settings.tools.shell = with_path(dir.clone());
        Self { dir }
    }

    /// 一共开过几个。
    fn made(&self) -> usize {
        std::fs::read_to_string(self.dir.join("made")).map_or(0, |text| text.lines().count())
    }
}

/// 记录里有一段会话 `one`，目录是 `dir`；返回它在手机上的编号。
fn listed(service: &mut Service, backend: Backend, dir: &Path, task: &str) -> String {
    let file = service.dir.path().join("agent-chat.json");
    let path = Json::String(dir.to_string_lossy().into()).compact();
    let record = format!(
        r#"{{"version":2,"sessions":[{{"dir":{path},"backend":"{}","session":"one","title":"t","updated":5{task}}}]}}"#,
        backend.key()
    );
    std::fs::write(&file, record).unwrap();
    saved::use_file_for_test(Some(file));
    let one = (backend, "one".to_owned());
    service.until(|s| {
        s.host().settle();
        s.shell.hub.phone.shelf.id(&one).is_some()
    });
    let id = service.shell.hub.phone.shelf.id(&one).unwrap();
    crate::chat::phone::phone_id(id)
}

fn stop(data: &Json) -> &str {
    text(
        data.get("stop")
            .unwrap_or_else(|| panic!("应该没做成：{data:?}")),
        "why",
    )
}

fn count(data: &Json, key: &str) -> f64 {
    data.get(key).and_then(Json::as_number).unwrap()
}

fn on(data: &Json, key: &str) -> bool {
    data.get(key).and_then(Json::as_bool).unwrap()
}

fn create(id: &str, mark: &str, title: &str) -> String {
    format!(
        r#"{{"session":"{id}","mark":"{mark}","title":"{title}","body":"why","base":"main","draft":false}}"#
    )
}

/// 太久没有消息的设备会被断开，机器忙时这一整条走得比那还久。
fn awake(one: &mut Client, other: &mut Client) {
    one.ok("ping", "{}");
    other.ok("ping", "{}");
}

#[test]
fn a_pull_request_is_opened_once_and_its_checks_go_to_the_agent() {
    let mut service = Service::new(&[]);
    let fork = Fork::new();
    fork.branch("fix/login", &["fix: one", "fix: two"]);
    std::fs::write(fork.repo.join("a"), "two\n").unwrap();
    let gh = Gh::new(&mut service, &fork);
    let id = listed(&mut service, Backend::Claude, &fork.repo, "");
    let (_, mut client, hello) = service.pair(Access::Operate);
    let (_, mut other, _) = service.pair(Access::Operate);
    let (_, mut viewer, _) = service.pair(Access::Read);
    assert!(on(&hello, "finish"));
    let of = format!(r#"{{"session":"{id}"}}"#);

    let (mark, second) = service.serve(|| {
        assert_eq!(viewer.err("pull.ready", &of), "forbidden");
        let ready = client.ok("pull.ready", &of);
        assert_eq!(text(&ready, "repo"), "me/app");
        assert_eq!(
            (text(&ready, "remote"), text(&ready, "branch")),
            ("origin", "fix/login")
        );
        assert_eq!((count(&ready, "total"), count(&ready, "dirty")), (2.0, 1.0));
        let second = other.ok("pull.ready", &of);
        (
            text(&ready, "mark").to_owned(),
            text(&second, "mark").to_owned(),
        )
    });
    assert_eq!(
        (gh.made(), fork.pushed().as_str()),
        (0, ""),
        "看的时候什么都不推"
    );

    // 没写标题、编号不对：什么都不推。
    service.serve(|| {
        awake(&mut other, &mut viewer);
        assert_eq!(
            stop(&client.ok("pull.create", &create(&id, &mark, " "))),
            "no_title"
        );
        assert_eq!(
            stop(&client.ok("pull.create", &create(&id, "nope", "x"))),
            "changed"
        );
    });
    assert_eq!(fork.pushed(), "");

    // 推上去了，PR 没开成：说清楚做到了哪一步，再来一次能接着开。
    std::fs::write(gh.dir.join("broken"), "").unwrap();
    service.serve(|| {
        awake(&mut other, &mut viewer);
        let failed = client.ok("pull.create", &create(&id, &mark, "one"));
        assert_eq!(stop(&failed), "create");
        assert!(text(failed.get("stop").unwrap(), "detail").contains("422"));
    });
    assert!(!fork.pushed().is_empty() && gh.made() == 0);
    std::fs::remove_file(gh.dir.join("broken")).unwrap();

    // 答复丢了重发同一个编号、换个编号再发、两台设备同时来：都只有一个 PR。
    let args = create(&id, &mark, "one");
    let elsewhere = create(&id, &second, "other");
    let url = |data: &Json| text(data.get("pull").unwrap(), "url").to_owned();
    service.serve(|| {
        awake(&mut other, &mut viewer);
        client.send("same", "pull.create", &args);
        client.send("same", "pull.create", &args);
        other.send("theirs", "pull.create", &elsewhere);
        let first = client.answer("same").unwrap();
        assert_eq!(client.answer("same").unwrap(), first, "同一个答复");
        let theirs = other.answer("theirs").unwrap();
        let theirs = theirs.get("data").unwrap();
        let ours = first.get("data").unwrap();
        // 谁先到都行：一个开成，另一个看到已经有了。
        for data in [ours, theirs] {
            match data.get("stop") {
                None => assert_eq!(url(data), LINK),
                Some(stop) => {
                    assert_eq!(text(stop, "why"), "exists");
                    assert_eq!(url(stop), LINK);
                }
            }
        }
        awake(&mut other, &mut viewer);
        client.ok("pull.create", &args);
    });
    assert_eq!(gh.made(), 1);

    // 记到了会话上，接着看检查。
    let hand = service.serve(|| {
        let pulls = viewer.ok("pull.list", &of);
        assert_eq!(text(&list(&pulls, "pulls")[0], "url"), LINK);
        let look = format!(r#"{{"session":"{id}","url":"{LINK}"}}"#);
        let detail = viewer.ok("pull.checks", &look);
        let check = &list(&detail, "checks")[0];
        assert_eq!(
            (text(check, "name"), text(check, "state")),
            ("CI / test", "failed")
        );
        let opinion = &list(&detail, "opinions")[0];
        assert_eq!(text(opinion, "text"), "slower please", "看不见的字符去掉了");
        assert!(count(&detail, "again") > 0.0);
        // 别的仓库的不查。
        let foreign = look.replace("me/app", "them/app");
        assert_eq!(viewer.err("pull.checks", &foreign), "not_found");

        let detail = client.ok("pull.checks", &look);
        let prepare = |what: &str| {
            let mark = text(&detail, "mark");
            format!(r#"{{"session":"{id}","mark":"{mark}","what":"{what}"}}"#)
        };
        assert_eq!(viewer.err("pull.hand", &prepare("checks")), "forbidden");
        let opinions = client.ok("pull.hand", &prepare("opinions"));
        assert!(text(&opinions, "text").contains("slower please"));
        let checks = client.ok("pull.hand", &prepare("checks"));
        assert!(text(&checks, "text").contains("too slow"));
        checks
    });
    assert_eq!(
        service.shell.hub.parked().count(),
        0,
        "还没确认，什么都没发"
    );
    let hand = |id: &str| format!(r#"{{"session":"{id}","hand":"{}"}}"#, text(&hand, "hand"));
    let args = hand(&id);
    service.serve(|| {
        let sent = client.ok("pull.send", &args);
        assert_eq!(text(&sent, "as"), "sent");
    });
    let session = service.shell.hub.parked().next().unwrap();
    assert!(session.entries.iter().any(|e| e.text.contains("CI / test")));
    let args = hand(&crate::chat::phone::phone_id(session.id));
    service.serve(|| assert_eq!(client.err("pull.send", &args), "not_found"));
}

#[test]
fn what_changed_after_looking_is_not_pushed() {
    let mut service = Service::new(&[]);
    let fork = Fork::new();
    fork.branch("fix/login", &["fix: one"]);
    let gh = Gh::new(&mut service, &fork);
    let id = listed(&mut service, Backend::Claude, &fork.repo, "");
    let (_, mut client, _) = service.pair(Access::Operate);
    let of = format!(r#"{{"session":"{id}"}}"#);
    let ready = service.serve(|| client.ok("pull.ready", &of));
    fork.git(&["commit", "-q", "--allow-empty", "-m", "later"]);
    let args = create(&id, text(&ready, "mark"), "one");
    service.serve(|| assert_eq!(stop(&client.ok("pull.create", &args)), "changed"));
    fork.git(&["switch", "-q", "main"]);
    service.serve(|| {
        let stopped = client.ok("pull.ready", &of);
        assert_eq!(stop(&stopped), "on_default");
        assert_eq!(text(stopped.get("stop").unwrap(), "name"), "main");
    });
    assert_eq!((gh.made(), fork.pushed().as_str()), (0, ""));

    // 没装 `gh`。
    fork.git(&["switch", "-q", "fix/login"]);
    let empty = service.dir.path().join("empty");
    let git = winc_editor::shell::Shell::default().find("git").unwrap();
    let vars = [
        ("PATH".into(), git.parent().unwrap().into()),
        ("HOME".into(), empty.into_os_string()),
    ];
    service.shell.settings.tools.shell = winc_editor::shell::Shell::with_vars(vars.into());
    if service.shell.settings.tools.shell.find("gh").is_none() {
        service.serve(|| assert_eq!(stop(&client.ok("pull.ready", &of)), "gh_missing"));
    }
}

/// 一段工作树任务的会话，Agent 开着。
struct Tree {
    service: Service,
    dir: PathBuf,
    repo: PathBuf,
    id: String,
}

impl Tree {
    fn new() -> Self {
        let mut service = Service::new(&[]);
        let repo = repo(service.dir.path());
        let dir = repo.with_file_name("task");
        let path = dir.display().to_string();
        git(&repo, &["worktree", "add", "-q", "-b", "fix/login", &path]);
        let config = winc_config::Config {
            git_trust_all_repositories: Some(true),
            ..Default::default()
        };
        service.shell.settings.tools = crate::Tools::new(&config);
        service.shell.bin = Some(|dir| {
            let mut to = dir.as_os_str().to_owned();
            to.push(".trashed");
            std::fs::rename(dir, to)
        });
        let of = Json::String(repo.to_string_lossy().into()).compact();
        let task = format!(r#","task":{{"repo":{of},"branch":"fix/login","base":"main"}}"#);
        let id = listed(&mut service, Backend::Claude, &dir, &task);
        Self {
            service,
            dir,
            repo,
            id,
        }
    }

    fn of(&self, rest: &str) -> String {
        format!(r#"{{"session":"{}"{rest}}}"#, self.id)
    }

    fn agent_runs(&self) -> bool {
        let session = self.service.shell.hub.parked().next();
        session.is_some_and(|s| s.chat.is_some())
    }
}

fn remove(id: &str, check: &Json, delete: bool) -> String {
    let mark = text(check, "mark");
    format!(r#"{{"session":"{id}","mark":"{mark}","delete_branch":{delete}}}"#)
}

#[test]
fn reuse_starts_a_fresh_chat_in_the_recorded_tree_only() {
    let mut t = Tree::new();
    let (_, mut client, _) = t.service.pair(Access::Operate);
    let args = format!(r#""text":"Review","reuse":"{}""#, t.id);
    let start = t.service.start(&t.repo, &args);
    let wrong = t.service.start(&t.dir, &args);
    let conflict = t
        .service
        .start(&t.repo, &format!(r#"{args},"worktree":true"#));
    let task = crate::tasks::recorded_tree(&t.dir, "fix/login").unwrap();
    assert_eq!(task.base, "main");
    t.service.serve(|| {
        assert!(on(&client.ok("start.options", "{}"), "reuse"));
        assert_eq!(client.err("session.start", &wrong), "not_possible");
        assert_eq!(client.err("session.start", &conflict), "bad_request");
    });
    git(&t.dir, &["switch", "-c", "other"]);
    assert!(crate::tasks::recorded_tree(&t.dir, "fix/login").is_none());
    assert_eq!(
        t.service.serve(|| client.err("session.start", &start)),
        "not_possible"
    );
    assert_eq!(t.service.shell.hub.parked().count(), 0);
    git(&t.dir, &["switch", "fix/login"]);
    let answer = t.service.serve(|| client.ok("session.start", &start));
    assert_ne!(text(&answer, "session"), t.id);
    let chat = t.service.shell.hub.parked().next().unwrap();
    assert_eq!(chat.dir, t.dir);
    assert_eq!(chat.task.as_ref(), Some(&task));
    assert_ne!(chat.record_id(), Some("one"));
}

#[test]
fn a_worktree_goes_only_when_it_is_still_what_was_seen() {
    let mut t = Tree::new();
    let (_, mut client, _) = t.service.pair(Access::Operate);
    let (_, mut viewer, _) = t.service.pair(Access::Read);
    let of = t.of("");
    std::fs::write(t.dir.join("a"), "two\n").unwrap();
    std::fs::write(t.dir.join("new"), "x").unwrap();

    // 只有记录时也能查，查了不算打开。
    let check = t.service.serve(|| {
        assert_eq!(viewer.err("tree.check", &of), "forbidden");
        client.ok("tree.check", &of)
    });
    assert_eq!(t.service.shell.hub.parked().count(), 0);
    assert_eq!(
        (count(&check, "changed"), count(&check, "untracked")),
        (1.0, 1.0)
    );
    assert!(on(&check, "trash") && on(&check, "merged") && !on(&check, "background"));
    assert_eq!(count(&check, "sessions"), 1.0);

    // 打开着，Agent 在跑：变了就不动手，Agent 也不结束。
    t.service.serve(|| client.ok("session.open", &of));
    t.service.until(|_| true);
    assert!(t.agent_runs());
    std::fs::write(t.dir.join("later"), "x").unwrap();
    let args = remove(&t.id, &check, false);
    t.service.serve(|| {
        assert_eq!(stop(&client.ok("tree.remove", &args)), "changed");
        assert_eq!(
            stop(&client.ok("tree.remove", &args)),
            "changed",
            "只能用一次"
        );
    });
    assert!(t.agent_runs() && t.dir.join("later").exists());

    // 看过以后才开始跑的后台任务也要重新提醒。
    let check = t.service.serve(|| client.ok("tree.check", &of));
    let session = t.service.shell.hub.parked_mut().next().unwrap();
    session.apply(Said::Background(Background::Started {
        id: "dev".into(),
        kind: BackgroundKind::Command,
        title: "Dev server".into(),
        command: "npm run dev".into(),
        ran: Duration::ZERO,
    }));
    let args = remove(&t.id, &check, false);
    t.service
        .serve(|| assert_eq!(stop(&client.ok("tree.remove", &args)), "changed"));
    assert!(t.agent_runs());
    let check = t.service.serve(|| client.ok("tree.check", &of));
    assert!(on(&check, "background"));

    // 锁上了、忙起来了。
    let path = t.dir.display().to_string();
    git(&t.repo, &["worktree", "lock", &path]);
    let args = remove(&t.id, &check, false);
    t.service.serve(|| {
        assert_eq!(stop(&client.ok("tree.remove", &args)), "locked");
        assert_eq!(stop(&client.ok("tree.check", &of)), "locked");
    });
    git(&t.repo, &["worktree", "unlock", &path]);
    let session = t.service.shell.hub.parked_mut().next().unwrap();
    session.apply(Said::TurnStarted);
    t.service
        .serve(|| assert_eq!(stop(&client.ok("tree.check", &of)), "busy"));
    let session = t.service.shell.hub.parked_mut().next().unwrap();
    session.apply(Said::TurnDone {
        status: "completed".into(),
        error: None,
    });

    // 看过、确认了：Agent 先结束，目录进废纸篓，会话去掉。
    let args = t.service.serve(|| client.ok("tree.check", &of));
    let args = remove(&t.id, &args, true);
    t.service.serve(|| {
        let done = client.ok("tree.remove", &args);
        assert!(done.get("stop").is_none(), "{done:?}");
        assert_eq!(client.err("tree.check", &of), "not_found");
    });
    assert!(!t.dir.exists() && t.repo.with_file_name("task.trashed").join("later").exists());
    assert_eq!(git(&t.repo, &["branch", "--list", "fix/login"]), "");
    assert!(t.service.shell.hub.parked().next().is_none() && saved::load_saved().is_empty());
}

#[test]
fn a_worktree_that_does_not_move_keeps_its_session() {
    let mut t = Tree::new();
    let (_, mut client, _) = t.service.pair(Access::Operate);
    let of = t.of("");
    t.service.shell.bin = Some(|_| Err(std::io::Error::other("in use")));
    let check = t.service.serve(|| client.ok("tree.check", &of));
    let args = remove(&t.id, &check, false);
    t.service.serve(|| {
        let failed = client.ok("tree.remove", &args);
        assert_eq!(stop(&failed), "trash");
        assert_eq!(text(failed.get("stop").unwrap(), "detail"), "in use");
        // 还能接着用。
        client.ok("session.open", &of);
    });
    assert!(t.dir.exists());

    // 没有废纸篓：先写明会直接删掉。
    t.service.shell.bin = None;
    let check = t.service.serve(|| client.ok("tree.check", &of));
    assert!(!on(&check, "trash"));
    let args = remove(&t.id, &check, false);
    t.service.serve(|| client.ok("tree.remove", &args));
    assert!(!t.dir.exists());
    assert_ne!(
        git(&t.repo, &["branch", "--list", "fix/login"]),
        "",
        "分支留着"
    );
}

#[test]
fn going_back_gives_the_question_to_the_phone_and_keeps_the_draft_here() {
    let user = |turn: &str| {
        format!(
            r#"{{"id":"{turn}","items":[{{"type":"userMessage","content":[{{"type":"text","text":"question {turn}"}}]}}]}}"#
        )
    };
    let thread = format!(
        r#"{{"id":2,"result":{{"model":"m","thread":{{"id":"one","historyMode":"paginated","turns":[{},{}]}}}}}}"#,
        user("a"),
        user("b")
    );
    let answers = |answer: &str| {
        // 不知道是第几个请求：每个编号都答一次，没有的不理会。从大到小，剩下的就不会答到下一个请求上。
        let lines = (4..12)
            .rev()
            .map(|id| Step::Say(format!(r#"{{"id":{id},{answer}}}"#)));
        lines.collect::<Vec<_>>()
    };
    let mut steps = vec![
        Step::Say(r#"{"id":1,"result":{}}"#.to_owned()),
        Step::Say(thread),
        Step::Wait("refuse"),
    ];
    steps.extend(answers(r#""error":{"message":"no such turn"}"#));
    steps.push(Step::Wait("agree"));
    steps.extend(answers(r#""result":{"thread":{"id":"one","turns":[]}}"#));
    let mut service = Service::new(&steps);
    let program = (service.shell.settings.program(Backend::Claude)).unwrap();
    service.shell.settings = AgentSettings::with_program(Backend::Codex, program);
    service.shell.settings.enabled = true;
    let folder = service.dir.path().to_owned();
    let id = listed(&mut service, Backend::Codex, &folder, "");
    let (_, mut client, _) = service.pair(Access::Operate);
    let (_, mut viewer, _) = service.pair(Access::Read);
    let of = format!(r#"{{"session":"{id}"}}"#);
    let entry = service.serve(|| {
        let opened = client.ok("session.open", &of);
        let mut entries = list(&opened, "entries").to_vec();
        let mut generation = text(&opened, "gen").to_owned();
        while !entries.iter().any(|e| text(e, "text") == "question b") {
            let data = client.event("entries");
            generation = text(&data, "gen").to_owned();
            entries.extend_from_slice(list(&data, "entries"));
        }
        let entry = entries
            .iter()
            .find(|e| text(e, "text") == "question b")
            .unwrap();
        assert!(on(entry, "revert"));
        let entry = text(entry, "id");
        format!(r#"{{"session":"{id}","gen":"{generation}","entry":"{entry}"}}"#)
    });
    service.until(|s| s.shell.hub.parked().next().unwrap().can_revert);
    let session = service.shell.hub.parked_mut().next().unwrap();
    session.put_back("half written");
    let before = session.entries.len();
    service.serve(|| assert_eq!(viewer.err("session.revert", &entry), "forbidden"));

    // 没退成：对话不变。
    client.send("no", "session.revert", &entry);
    service.until(|s| !crate::phone::reverting_for_test(&s.shell.hub).is_empty());
    service.let_go("refuse");
    service.serve(|| assert_eq!(code(&client.answer("no").unwrap()), "failed"));
    let entries = &service.shell.hub.parked().next().unwrap().entries;
    assert_eq!(entries.len(), before);

    client.send("yes", "session.revert", &entry);
    service.until(|s| !crate::phone::reverting_for_test(&s.shell.hub).is_empty());
    service.let_go("agree");
    service.serve(|| {
        let done = client.answer("yes").unwrap();
        assert_eq!(text(done.get("data").unwrap(), "question"), "question b");
        assert_eq!(
            client.err("session.revert", &entry),
            "not_found",
            "换了一串"
        );
    });
    let session = service.shell.hub.parked().next().unwrap();
    let left: Vec<_> = (session.entries.iter())
        .filter(|e| e.kind == EntryKind::User)
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(left, ["question a"]);
    let draft = session.draft.as_ref().unwrap();
    assert_eq!(draft.0.text(), "half written", "电脑上的草稿不变");
}

#[test]
fn records_of_a_pull_request_are_needed_before_its_checks() {
    let mut service = Service::new(&[]);
    let folder = service.dir.path().to_owned();
    let id = listed(&mut service, Backend::Claude, &folder, "");
    let (_, mut client, _) = service.pair(Access::Read);
    let look = format!(r#"{{"session":"{id}","url":"{LINK}"}}"#);
    service.serve(|| assert_eq!(client.err("pull.checks", &look), "not_found"));
    let link = PullLink::parse(LINK).unwrap();
    saved::edit(Backend::Claude, "one", |r| r.pulls = vec![Pull::new(link)]);
    // 没有 `gh` 或没登录：说明原因，不算出错。
    let empty = service.dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let vars = vec![("PATH".into(), empty.into_os_string())];
    service.shell.settings.tools.shell = winc_editor::shell::Shell::with_vars(vars);
    if service.shell.settings.tools.shell.find("gh").is_none() {
        service.serve(|| assert_eq!(stop(&client.ok("pull.checks", &look)), "gh_missing"));
    }
}

//! 手动验收：只在临时仓库里操作。真实进程由会话持有，失败时也会释放。

use super::super::Effect;
use super::*;
use crate::app::App;
use crate::app::agent::chat::{Restore, Session, saved};
use alula_agent::chat::{ApprovalKind, Backend, Decision, Input};
use alula_agent::chat::{Event, Settings};
use std::time::{Duration, Instant};

/// 一次验收的进程、计数和共同截止时间。
struct Run {
    /// 第一个是指挥，其余是执行者。
    sessions: Vec<Session>,
    /// 整次验收的起点。
    since: Instant,
    /// 各步共用的总时限。
    limit: Duration,
    /// 指挥正常完成的轮数。
    turns: usize,
    /// 实际发出的执行者启动请求数。
    starts: usize,
    /// 已经收到的工具调用。
    calls: Vec<String>,
    /// 退出事件可能先于断言取走标准错误。
    errors: Vec<String>,
}

impl Drop for Run {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for s in &self.sessions {
                eprintln!(
                    "{:?} {:?} worker={:?}",
                    s.backend, s.session, s.links.worker
                );
                for e in &s.entries {
                    eprintln!("{e:?}");
                }
                eprintln!(
                    "stderr: {:?}",
                    s.chat.as_ref().and_then(|chat| chat.stderr_tail())
                );
            }
            eprintln!("exit diagnostics: {:?}", self.errors);
        }
        for s in &mut self.sessions {
            s.stop();
        }
        saved::use_file_for_test(None);
    }
}

impl Run {
    /// 发一条用户消息。
    fn ask(&mut self, text: &str) {
        let s = &mut self.sessions[0];
        s.flow.question(text.into(), vec![Input::Text(text.into())]);
        assert!(s.send_waiting());
    }

    /// 和后台会话一样先收事件、发队列，再统一处理工具。
    fn pump(&mut self) {
        for (i, s) in self.sessions.iter_mut().enumerate() {
            s.poll_prep();
            for event in s.received() {
                match &event {
                    Event::HostToolCall { name, .. } => self.calls.push(name.clone()),
                    Event::TurnDone { status, error } if i == 0 => {
                        assert!(status == "completed" && error.is_none(), "{event:?}");
                        self.turns += 1;
                    }
                    Event::Exited(e) => self.errors.push(format!("{:?}: {e:?}", s.backend)),
                    _ => {}
                }
                for effect in s.apply(event) {
                    if let Effect::Remember(old) = effect {
                        saved::remember(s, old.as_deref());
                    }
                }
                if s.chat.is_none() {
                    break;
                }
            }
            s.send_waiting();
        }
        let mut checks = Windows::default();
        for s in &mut self.sessions {
            checks.advance(s, true, false);
        }
        let mut added = vec![];
        let starts = std::cell::Cell::new(self.starts);
        settle(
            &mut self.sessions.iter_mut().collect(),
            &mut added,
            true,
            |s| {
                assert_eq!(s.backend, Backend::Codex);
                starts.set(starts.get() + 1);
                assert_eq!(s.settings().mode.as_deref(), Some("auto"));
                let resume = s.record_id().map(str::to_owned);
                s.launch(Box::new(|| {}), None, resume.as_deref()).is_ok()
            },
        );
        self.starts = starts.get();
        for s in &mut added {
            if s.links.pending.is_some() {
                let mut app = App::for_test(Default::default(), Default::default());
                app.start_delegated_tree(s, &app.agent_settings(), None);
            }
        }
        self.sessions.extend(added);
        for s in &mut self.sessions {
            checks.start(s);
        }
        if self.sessions.iter().any(Session::integrating) {
            checks.dispatch(&mut App::for_test(Default::default(), Default::default()));
        }
        for (i, s) in self.sessions.iter_mut().enumerate() {
            s.worker_exit_deadline(Instant::now());
            assert!(
                (s.prep.is_some()
                    || s.chat.is_some()
                    || s.links.worker.as_ref().is_some_and(|w| w.integrated))
                    && !s.flow.failed,
                "session {i} exited"
            );
            assert!(
                s.questions.is_empty() && (i == 0 || !s.asking()),
                "unexpected worker approval or question"
            );
        }
    }

    /// 单步超时不能延长总时限。
    fn wait(&mut self, label: &str, seconds: u64, approval: bool, ready: impl Fn(&Self) -> bool) {
        let until = (Instant::now() + Duration::from_secs(seconds)).min(self.since + self.limit);
        loop {
            assert!(Instant::now() < until, "timeout: {label}");
            self.pump();
            assert!(
                approval || !self.sessions[0].asking(),
                "unexpected approval: {label}"
            );
            if ready(self) {
                eprintln!("[{:>3}s] {label}", self.since.elapsed().as_secs());
                return;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    /// 只数已经交给指挥的报告，排队的还不算。
    fn reports(&self) -> usize {
        self.sessions[0]
            .entries
            .iter()
            .filter(|e| {
                e.tool
                    .as_ref()
                    .is_some_and(|t| report::is_report(&t.detail))
            })
            .count()
    }

    /// 必须是应用提供的转交审批。
    fn approval(&mut self) {
        self.wait("delegation approval", 75, true, |r| r.sessions[0].asking());
        assert!(matches!(
            self.sessions[0].approvals.front().map(|a| &a.what),
            Some(ApprovalKind::Delegation { .. })
        ));
    }

    /// 等到执行者结束、报告发出、指挥审查完毕。
    fn review(&mut self, n: usize) {
        self.wait("worker finished and report delivered", 180, false, |r| {
            r.reports() >= n
        });
        assert_eq!(self.reports(), n);
        assert_eq!(self.sessions.len(), 2);
        assert_eq!(
            self.sessions[1].links.worker.as_ref().unwrap().state,
            Progress::Done
        );
        self.wait("Claude finished review", 75, false, |r| {
            r.turns >= 2 * n && !r.sessions[0].active()
        });
        assert_eq!(self.turns, 2 * n);
        assert_eq!(self.reports(), n);
        assert_eq!(self.sessions.len(), 2);
        assert!(!self.sessions[1].active());
    }
}

/// 两个场景都从空仓库开始。记录放在仓库外面。
fn start(dir: &tempfile::TempDir, file: &str, contents: &str, leads: bool, seconds: u64) -> Run {
    let since = Instant::now();

    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repo)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(repo.join(file), contents).unwrap();
    let mut lead = Session {
        dir: repo,
        backend: Backend::Claude,
        restore: Restore::Nothing,
        ..Session::default()
    };
    lead.links.leads = leads;
    let app = App::for_test(Default::default(), Default::default());
    let plan = app.tree_plan(&lead, &app.agent_settings()).unwrap();
    lead.links.parent = Some(plan.parent.clone());
    lead.links.plan = Some(Ok(plan));
    lead.settings.insert(
        Backend::Claude,
        Settings {
            model: Some("haiku".into()),
            mode: Some("bypassPermissions".into()),
            ..Default::default()
        },
    );
    let mut run = Run {
        sessions: vec![lead],
        since,
        limit: Duration::from_secs(seconds),
        turns: 0,
        starts: 0,
        calls: vec![],
        errors: vec![],
    };
    saved::use_file_for_test(Some(dir.path().join("chat.json")));
    // 真实启动路径会调用 Chat::start_with_tools。
    let settings = run.sessions[0].settings();
    assert_eq!(settings.mode.as_deref(), Some("bypassPermissions"));
    assert_eq!(settings.model.as_deref(), Some("haiku"));
    run.sessions[0].launch(Box::new(|| {}), None, None).unwrap();
    run
}

#[test]
#[ignore = "需要本机已登录的 claude 和 codex，会用少量额度"]
fn real_delegation_rework_and_denial() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = start(&dir, "note.txt", "base\n", true, 480);
    let file = dir.path().join("repo/note.txt");
    let contents = || {
        std::fs::read_to_string(&file)
            .unwrap()
            .replace("\r\n", "\n")
    };
    run.ask(
        "This is a delegation test. You must call mcp__alula__delegate exactly once, place here, title Add \
             line, task: append exactly alpha as the second line of note.txt after base, with a \
             final newline. Only Codex may edit. Never use a shell, subagent or other tool to \
             implement. End your turn immediately after the tool response. Do not poll. When the \
             automatic report arrives, read note.txt to verify and finish with a short reply, no \
             further delegation.",
    );
    run.approval();
    assert_eq!((run.starts, run.sessions.len()), (0, 1));
    assert_eq!(contents(), "base\n");
    run.sessions[0].approve(Decision::Allow);
    run.wait("Codex running", 30, false, |r| {
        r.sessions.get(1).is_some_and(Session::worker_running)
    });
    run.review(1);
    assert_eq!(contents(), "base\nalpha\n");
    assert_eq!(run.starts, 1);
    let worker = run.sessions[1].session.clone().unwrap();
    let id = run.sessions[1].id;
    run.ask(
        "Correction to task 1. Call mcp__alula__follow_up exactly once with numeric id 1 and \
             message: replace alpha on line 2 of note.txt with beta, keep base and the final \
             newline. Do not edit yourself or delegate a new task. End this turn immediately after \
             the tool response. On the automatic report verify by reading the file and reply \
             briefly without any more changes.",
    );
    run.wait("Codex reworking", 75, false, |r| {
        r.sessions[1].worker_running()
    });
    run.review(2);
    assert_eq!(run.starts, 1);
    assert_eq!(run.sessions[1].id, id);
    assert_eq!(run.sessions[1].session.as_ref(), Some(&worker));
    assert_eq!(run.sessions[1].links.worker.as_ref().unwrap().used, 1);
    assert_eq!(contents(), "base\nbeta\n");
    let starts = run.starts;
    let turns = run.sessions[1].flow.turn();
    run.ask(
        "Separate NEW task. Call mcp__alula__delegate exactly once, place here, title Add third line, \
             task: append gamma to note.txt. No follow_up and no edits yourself. If denied, accept \
             the denial, do not retry or use other tools, reply Cancelled and end normally.",
    );
    run.approval();
    assert_eq!(run.starts, starts);
    run.sessions[0].approve(Decision::Deny);
    run.wait("denied and Claude finished", 60, false, |r| {
        r.turns >= 5 && !r.sessions[0].active()
    });
    assert_eq!(run.turns, 5);
    assert_eq!(run.calls, ["delegate", "follow_up", "delegate"]);
    assert_eq!(
        (run.starts, run.sessions.len(), run.reports()),
        (starts, 2, 2)
    );
    assert_eq!(run.sessions[1].flow.turn(), turns);
    assert_eq!(contents(), "base\nbeta\n");
}

#[test]
#[ignore = "需要本机已登录的 claude 和 codex，会用少量额度"]
fn real_plain_request_after_enabling_lead() {
    let dir = tempfile::tempdir().unwrap();
    let original = "def total(items):\n    return sum(items)\n";
    let mut run = start(&dir, "cart.py", original, false, 240);
    let unchanged = || {
        assert_eq!(
            std::fs::read_to_string(dir.path().join("repo/cart.py")).unwrap(),
            original
        );
        assert!(!dir.path().join("repo/test_cart.py").try_exists().unwrap());
    };
    run.ask("What does cart.py do? One sentence.");
    run.wait("Claude answered with leading off", 75, false, |r| {
        r.turns == 1 && !r.sessions[0].active()
    });
    unchanged();
    let lead = &mut run.sessions[0];
    let id = lead.session.clone().unwrap();
    assert!(!lead.links.announced);
    lead.toggle_leads();
    assert!(lead.chat.is_none() && lead.links.leads);
    lead.launch(Box::new(|| {}), None, None).unwrap();
    assert_eq!(lead.flow.resume.as_ref(), Some(&id));
    run.ask("给 cart.py 的 total 加一个可选参数 discount（0 到 1 的折扣比例，默认 0，超出范围抛 ValueError），并补上 test_cart.py。");
    run.approval();
    if let ApprovalKind::Delegation { title, text, .. } = &run.sessions[0].approvals[0].what {
        eprintln!("{title}\n{text}");
    }
    unchanged();
    assert_eq!((run.starts, run.sessions.len()), (0, 1));
    run.sessions[0].approve(Decision::Deny);
    run.wait("denied and Claude finished", 75, false, |r| {
        r.turns >= 2 && !r.sessions[0].active()
    });
    assert_eq!(run.turns, 2);
    assert_eq!((run.starts, run.sessions.len()), (0, 1));
    unchanged();
}

#[test]
#[ignore = "需要本机已登录的 claude 和 codex，会用少量额度"]
fn real_parallel_worktrees() {
    let tmp = tempfile::tempdir().unwrap();
    let mut run = start(&tmp, "note.txt", "base\n", true, 480);
    let repo = tmp.path().join("repo");
    super::tests::git_at(&repo, &["commit", "--allow-empty", "-qm", "base"]);
    let head = super::tests::git_at(&repo, &["rev-parse", "HEAD"]);
    run.sessions[0].links.trusted = true;
    run.ask("Call mcp__alula__delegate twice in this turn with place worktree. One worker creates a.txt containing alpha. The other creates b.txt containing beta. Only Codex may edit. End the turn immediately after acceptance. Review each actual diff after its automatic report, then call mcp__alula__integrate for each task. Check both files in the original folder. Do not edit or poll.");
    run.wait("both worktree reports", 360, false, |r| {
        r.reports() == 2
            && !r.sessions[0].active()
            && r.sessions[1..].iter().all(|s| {
                s.links
                    .worker
                    .as_ref()
                    .is_some_and(|w| w.integrated && w.cleanup.is_none())
            })
    });
    assert_eq!(run.sessions.len(), 3);
    assert_eq!(head, super::tests::git_at(&repo, &["rev-parse", "HEAD"]));
    assert_eq!(
        super::tests::git_at(&repo, &["worktree", "list", "--porcelain"])
            .matches("worktree ")
            .count(),
        1
    );
    for (file, word) in [("a.txt", "alpha"), ("b.txt", "beta")] {
        assert_eq!(
            std::fs::read_to_string(repo.join(file)).unwrap().trim(),
            word
        );
    }
}

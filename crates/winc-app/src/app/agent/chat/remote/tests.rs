//! 每条都对窗口里的和停放着的会话各做一遍。进程是假的 `claude`：一启动就送出几行，然后不退出。

use super::super::{Attachment, EntryKind, saved};
use super::*;
use crate::app::App;
use crate::app::agent::chat::Session;
use crate::app::agent::chat::question::Reply;
use crate::app::agent::hub::tests::{opened, says};
use crate::app::agent::{AgentSettings, Waker};
use crate::app::snapshot::blank_app;
use crate::winc::{Winc, WindowKey};
use alula_agent::chat::{ApprovalKind, Backend, Chat, Event, Past};
use alula_agent::chat::{Decision, Settings};
use std::path::Path;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winc_config::Json;

/// 要运行命令的审批。
fn command(id: &str) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":"can_use_tool","tool_name":"Bash","input":{{"command":"ls"}}}}}}"#
    )
}

const PLAN: &str = r#"{"type":"control_request","request_id":"p1","request":{"subtype":"can_use_tool","tool_name":"ExitPlanMode","input":{"plan":"step one"}}}"#;

const QUESTIONS: &str = r#"{"type":"control_request","request_id":"q1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which","header":"A","multiSelect":false,"options":[{"label":"x","description":""},{"label":"y","description":""}]},{"question":"What","header":"B","multiSelect":true,"options":[{"label":"m","description":""},{"label":"n","description":""}]},{"question":"Why","header":"C","multiSelect":false,"options":[{"label":"k","description":""}]}]}}}"#;

fn fake(dir: &Path, lines: &[String]) -> PathBuf {
    let (name, head, wait) = if cfg!(windows) {
        (
            "claude.cmd",
            "@echo off\r\n",
            "ping -n 61 127.0.0.1 >nul\r\n",
        )
    } else {
        ("claude", "#!/bin/sh\n", "sleep 60\n")
    };
    let echo = |line: &String| match cfg!(windows) {
        true => format!("echo {line}\r\n"),
        false => format!("echo '{line}'\n"),
    };
    let body: String = lines.iter().map(echo).collect();
    let file = dir.join(name);
    winc_backend::testing::write_script(&file, &format!("{head}{body}{wait}"));
    file
}

/// 两个窗口，会话开始时在第一个里。
struct Stage {
    winc: Winc,
    first: WindowKey,
    second: WindowKey,
    id: u64,
    dir: tempfile::TempDir,
}

impl Stage {
    /// 准备好会话；`parked` 时关掉它的窗口，让它停放着。
    fn new(parked: bool, prepare: impl FnOnce(&mut App, &Path)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut winc = Winc::new(None, None);
        let first = winc.add_detached(opened(dir.path()));
        let second = winc.add_detached(blank_app(false));
        let app = winc.app(first);
        app.sync_agent_folder();
        let id = app.agent.chat.get().id;
        prepare(app, dir.path());
        winc.settle_for_test();
        if parked {
            winc.app(first).request_close_window();
            winc.settle_for_test();
            assert_eq!(winc.keys(), [second]);
        }
        Self {
            winc,
            first,
            second,
            id,
            dir,
        }
    }

    /// 会话接着假的 `claude`，它会送出 `lines`。
    fn running(parked: bool, lines: &[String]) -> Self {
        Self::new(parked, |app, dir| {
            app.agent
                .chat
                .get_mut()
                .push_for_test(EntryKind::User, "以前问的");
            app.agent.chat.get_mut().chat = Some(start(dir, lines));
        })
    }

    fn op(&mut self, op: Op) -> Result<Done, Refused> {
        self.winc.agent_op(self.id, op)
    }

    fn send(&mut self, text: &str) -> Result<Done, Refused> {
        self.op(Op::Send(Message::plain(text)))
    }

    fn look<R>(&mut self, f: impl FnOnce(&mut Session) -> R) -> R {
        let id = self.id;
        if self.winc.keys().contains(&self.first) {
            let app = self.winc.app(self.first);
            assert_eq!(app.agent.chat.get().id, id);
            return f(&mut app.agent.chat.get_mut());
        }
        let mut hub = self.winc.app(self.second).link.shared.agents.borrow_mut();
        f(hub.parked_mut().find(|s| s.id == id).unwrap())
    }

    fn wait(&mut self, ready: impl Fn(&Session) -> bool) {
        let since = Instant::now();
        while !self.look(|s| ready(s)) {
            assert!(since.elapsed() < Duration::from_secs(30), "没有等到");
            std::thread::sleep(Duration::from_millis(20));
            self.winc.agent_session_for_test(self.id);
        }
    }

    fn approval(&mut self) -> Card {
        self.look(|s| s.approval_card()).unwrap()
    }

    fn question(&mut self) -> Card {
        self.look(|s| s.question_card()).unwrap()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.look(Session::release);
        }
    }
}

fn start(dir: &Path, lines: &[String]) -> Chat {
    let program = fake(dir, lines);
    let settings = Settings::default();
    Chat::start(Backend::Claude, dir, &settings, None, Some(&program), || {}).unwrap()
}

/// 用假的 `claude` 启动的 [`Launcher`]。
fn launcher(program: PathBuf) -> Launcher {
    Launcher {
        waker: Some(Waker::new(|_| {})),
        settings: AgentSettings::with_program(Backend::Claude, program),
        follow_record: true,
        ..Launcher::default()
    }
}

#[test]
fn messages_are_sent_or_queued_without_touching_the_draft() {
    for parked in [false, true] {
        let mut stage = Stage::new(parked, |app, dir| {
            app.agent
                .chat
                .get_mut()
                .push_for_test(EntryKind::User, "以前问的");
            app.agent.chat.get_mut().chat = Some(start(dir, &[]));
            let view = &mut app.agent.view;
            view.input.set_text("写到一半");
            view.attachments.push(Attachment::File("a.txt".into()));
            (view.scroll, view.follow) = (12.0, false);
        });
        assert_eq!(stage.send("  "), Err(Refused::Invalid));
        assert_eq!(stage.op(Op::Stop), Err(Refused::NotBusy));
        assert_eq!(stage.send("问一"), Ok(Done::Sent));
        assert_eq!(stage.send("问二"), Ok(Done::Queued), "正在回答");
        let (said, waiting) = stage.look(|s| (says(s), s.flow.waiting_for_test()));
        assert_eq!(said.last(), Some(&(EntryKind::User, "问一".to_owned())));
        assert_eq!(waiting, ["问二"]);

        // 停下以后排着的先不发，后来的排在它后面，也等着放行。
        assert_eq!(stage.op(Op::Stop), Ok(Done::Applied));
        assert_eq!(stage.send("问三"), Ok(Done::Held));

        if parked {
            let (text, attached) = stage.look(|s| {
                let (input, attachments) = s.draft.as_ref().unwrap();
                (input.text().to_owned(), attachments.len())
            });
            assert_eq!((text.as_str(), attached), ("写到一半", 1));
        } else {
            let view = &stage.winc.app(stage.first).agent.view;
            assert_eq!(view.input.text(), "写到一半");
            assert_eq!(view.attachments.len(), 1);
            assert_eq!((view.scroll, view.follow), (12.0, false));
        }
    }
    let mut winc = Winc::new(None, None);
    assert_eq!(winc.agent_op(u64::MAX, Op::Stop), Err(Refused::NoSession));
}

#[test]
fn enter_steers_and_modified_enter_queues_until_promoted() {
    let mut stage = Stage::running(false, &[]);
    let app = stage.winc.app(stage.first);
    let submit = |app: &mut App, text: &str, cmd| {
        app.agent.view.input.set_text(text);
        app.submit_agent_input(cmd);
        assert!(app.agent.view.input.text().is_empty());
    };
    submit(app, "问", false);
    submit(app, "排队一", true);
    submit(app, "排队二", true);
    submit(app, "本轮补充", false);
    assert_eq!(app.agent.chat.get().flow.waiting.len(), 2);
    app.agent.view.input.set_text("草稿");
    app.press_agent_chat(super::super::ChatHit::SteerNext);
    assert_eq!(app.agent.view.input.text(), "草稿");
    let session = app.agent.chat.get();
    assert_eq!(session.flow.waiting.len(), 1);
    assert_eq!(session.flow.waiting[0].shown, "排队二");
    assert!(session.flow.automatic());
    let said = says(&session);
    let texts: Vec<_> = said.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts, ["以前问的", "问", "本轮补充", "排队一"]);
}

#[test]
fn a_message_can_join_the_turn_only_while_it_runs() {
    let steer = |text: &str| {
        Op::Send(Message {
            steer: true,
            ..Message::plain(text)
        })
    };
    for parked in [false, true] {
        let mut stage = Stage::running(parked, &[]);
        assert_eq!(stage.op(steer("早了")), Err(Refused::NotSteerable));
        assert_eq!(stage.send("问"), Ok(Done::Sent));
        assert_eq!(stage.op(steer("再加一条")), Ok(Done::Steered));
        let said = stage.look(|s| says(s));
        let said: Vec<&str> = said.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(said, ["以前问的", "问", "再加一条"]);
    }
}

#[test]
fn an_approval_counts_once_and_an_old_card_never_answers_the_next_one() {
    for parked in [false, true] {
        let mut stage = Stage::running(parked, &[command("r1"), command("r2")]);
        stage.wait(|s| s.approvals.len() == 2);
        let first = stage.approval();
        let answer = |card: &Card, decision| Op::Approve {
            card: card.clone(),
            decision,
        };
        assert_eq!(
            stage.op(answer(&first, Decision::Cancel)),
            Err(Refused::Invalid),
            "没有这个选项"
        );
        assert_eq!(stage.op(answer(&first, Decision::Allow)), Ok(Done::Applied));
        // 另一边晚到的答复，不管答的是什么。
        assert_eq!(
            stage.op(answer(&first, Decision::Deny)),
            Err(Refused::Handled)
        );
        // 编号对、但不是现在画着的那张卡片：不答，请求还等着。
        let second = stage.approval();
        let old = Card {
            cards: first.cards,
            ..second.clone()
        };
        assert_eq!(
            stage.op(answer(&old, Decision::Allow)),
            Err(Refused::Changed)
        );
        assert_eq!(stage.look(|s| s.approvals.len()), 1);
        assert_eq!(stage.op(answer(&second, Decision::Deny)), Ok(Done::Applied));
        let notes = stage.look(|s| {
            (s.entries.iter())
                .filter(|e| e.kind == EntryKind::Note && e.text.contains("ls"))
                .count()
        });
        assert_eq!(notes, 2, "每个请求只记一次");
    }
}

#[test]
fn the_window_and_a_remote_answer_share_one_result() {
    let mut stage = Stage::running(false, &[command("r1")]);
    stage.wait(|s| s.asking());
    let card = stage.approval();
    let app = stage.winc.app(stage.first);
    app.click_agent_approval(Decision::Allow);
    let late = Op::Approve {
        card,
        decision: Decision::Deny,
    };
    assert_eq!(stage.op(late), Err(Refused::Handled));
}

#[test]
fn a_plan_goes_back_with_comments() {
    for parked in [false, true] {
        let mut stage = Stage::running(parked, &[PLAN.to_owned()]);
        stage.wait(Session::plan_waiting);
        let card = stage.approval();
        let revise = |text: &str| Op::Revise {
            card: card.clone(),
            text: text.into(),
        };
        assert_eq!(stage.op(revise(" ")), Err(Refused::Invalid));
        assert_eq!(stage.op(revise("短一点")), Ok(Done::Applied));
        assert_eq!(stage.op(revise("再短一点")), Err(Refused::Handled));
        let said = stage.look(|s| says(s));
        assert_eq!(said.last(), Some(&(EntryKind::User, "短一点".to_owned())));
    }
}

#[test]
fn questions_take_options_own_words_or_a_skip() {
    for parked in [false, true] {
        let mut stage = Stage::running(parked, &[QUESTIONS.to_owned()]);
        stage.wait(|s| !s.questions.is_empty());
        let first = stage.question();
        let answer = |card: &Card, reply| Op::Answer {
            card: card.clone(),
            reply,
        };
        for wrong in [vec![], vec![0, 1], vec![9]] {
            let op = answer(&first, Reply::Pick(wrong));
            assert_eq!(stage.op(op), Err(Refused::Invalid));
        }
        let op = answer(&first, Reply::Pick(vec![1]));
        assert_eq!(stage.op(op), Ok(Done::NextQuestion));
        let op = answer(&first, Reply::Pick(vec![0]));
        assert_eq!(stage.op(op), Err(Refused::Handled), "这个问题答过了");
        let second = stage.question();
        let op = answer(&second, Reply::Pick(vec![1, 0]));
        assert_eq!(stage.op(op), Ok(Done::NextQuestion));
        let third = stage.question();
        let op = answer(&third, Reply::Write("因为".into()));
        assert_eq!(stage.op(op), Ok(Done::Applied));
        let note = stage.look(|s| s.entries.last().unwrap().text.clone());
        for part in ["A：y", "B：m、n", "C：因为"] {
            assert!(note.contains(part), "{note}");
        }

        let mut stage = Stage::running(parked, &[QUESTIONS.to_owned()]);
        stage.wait(|s| !s.questions.is_empty());
        let card = stage.question();
        let skip = || answer(&card, Reply::Skip);
        assert_eq!(stage.op(skip()), Ok(Done::Applied));
        assert_eq!(stage.op(skip()), Err(Refused::Handled));
    }
}

/// 把记录写进临时目录，用完改回不读不写。
struct Records;

impl Records {
    fn in_dir(dir: &Path) -> Self {
        saved::use_file_for_test(Some(dir.join("agent-chat.json")));
        Self
    }
}

impl Drop for Records {
    fn drop(&mut self) {
        saved::use_file_for_test(None);
    }
}

fn usual(backend: Backend) -> Option<String> {
    let saved = saved::Saved::load();
    let found = saved.settings.into_iter().find(|(b, _)| *b == backend);
    found.and_then(|(_, settings)| settings.mode)
}

#[test]
fn a_mode_chosen_by_id_stays_with_that_session() {
    for parked in [false, true] {
        let mut stage = Stage::running(parked, &[]);
        let _records = Records::in_dir(stage.dir.path());
        stage.look(|s| {
            s.saved_loaded = true;
            s.session = Some("s1".into());
            s.settings.entry(Backend::Claude).or_default().mode = Some("default".into());
            saved::remember(s, None);
            s.save_choices(true);
        });
        assert_eq!(stage.send("问一"), Ok(Done::Sent));
        assert_eq!(stage.send("问二"), Ok(Done::Queued));
        for wrong in [Some("no-such-mode".to_owned()), None] {
            assert_eq!(stage.op(Op::Mode(wrong)), Err(Refused::Invalid));
        }
        let full = || Op::Mode(Some("bypassPermissions".into()));
        assert_eq!(stage.op(full()), Ok(Done::Applied));
        let mode = |s: &Session| s.mode();
        assert_eq!(
            stage.look(|s| mode(s)).as_deref(),
            Some("bypassPermissions")
        );
        // 换了授权范围，排着的要重新确认。
        assert!(stage.look(|s| s.queue_held()));

        // 新开的会话和平时用的都没变；窗口后来存别的选择也不会带上它。
        let fresh = stage.look(|s| s.fresh());
        assert_eq!(fresh.mode().as_deref(), Some("default"));
        assert_eq!(usual(Backend::Claude).as_deref(), Some("default"));
        stage.look(|s| s.save_choices(true));
        assert_eq!(usual(Backend::Claude).as_deref(), Some("default"));

        // 重启：读出平时用的，再续上这一段。
        let kept = saved::Saved::load();
        let mut again = Session::default();
        again.apply_saved(&kept);
        assert_eq!(again.mode().as_deref(), Some("default"));
        again.restore_mode(&kept.sessions[0]);
        assert_eq!(again.mode().as_deref(), Some("bypassPermissions"));

        stage.look(|s| s.side = true);
        assert_eq!(stage.op(full()), Err(Refused::Fixed), "追问始终只读");
        stage.look(|s| s.side = false);
    }
}

#[test]
fn following_the_agents_own_configuration_by_id_also_stays_with_the_session() {
    for parked in [false, true] {
        let mut stage = Stage::new(parked, |app, _| {
            app.agent.chat.get_mut().backend = Backend::Codex;
            app.agent
                .chat
                .get_mut()
                .push_for_test(EntryKind::User, "以前问的");
        });
        let _records = Records::in_dir(stage.dir.path());
        stage.look(|s| {
            s.saved_loaded = true;
            s.session = Some("s1".into());
            s.settings.entry(Backend::Codex).or_default().mode = Some("read-only".into());
            saved::remember(s, None);
            s.save_choices(true);
        });
        assert_eq!(stage.op(Op::Mode(None)), Ok(Done::Applied));
        assert_eq!(stage.look(|s| s.mode()), None);
        assert_eq!(usual(Backend::Codex).as_deref(), Some("read-only"));
        let kept = saved::Saved::load();
        let mut again = Session::default();
        again.apply_saved(&kept);
        again.backend = Backend::Codex;
        assert_eq!(again.mode().as_deref(), Some("read-only"));
        again.restore_mode(&kept.sessions[0]);
        assert_eq!(again.mode(), None);
    }
}

#[test]
fn a_mode_picked_in_the_window_menu_becomes_the_usual_one() {
    let mut stage = Stage::running(false, &[]);
    let _records = Records::in_dir(stage.dir.path());
    stage.look(|s| s.saved_loaded = true);
    // 按编号换过的，也被菜单里选的取代。
    let edits = Op::Mode(Some("acceptEdits".into()));
    assert_eq!(stage.op(edits), Ok(Done::Applied));
    assert_eq!(usual(Backend::Claude), None);
    let app = stage.winc.app(stage.first);
    let plan = (Backend::Claude.modes().iter()).position(|m| *m == "plan");
    app.apply_agent_menu(super::super::MenuKind::Mode, plan.unwrap());
    assert_eq!(app.agent.chat.get().mode().as_deref(), Some("plan"));
    assert!(app.agent.chat.get().own_mode.is_none());
    assert_eq!(app.agent.chat.get().fresh().mode().as_deref(), Some("plan"));
    assert_eq!(usual(Backend::Claude).as_deref(), Some("plan"));
}

#[test]
fn a_plan_handled_by_id_leaves_the_usual_mode_alone() {
    // Claude 批准以后自己离开规划模式。
    let mut stage = Stage::running(false, &[PLAN.to_owned()]);
    stage.look(|s| s.settings.entry(Backend::Claude).or_default().mode = Some("plan".into()));
    stage.wait(Session::plan_waiting);
    let approve = Op::Approve {
        card: stage.approval(),
        decision: Decision::Allow,
    };
    assert_eq!(stage.op(approve), Ok(Done::Applied));
    stage.look(|s| s.apply(Event::ModeChanged("acceptEdits".into())));
    assert_eq!(stage.look(|s| s.mode()).as_deref(), Some("acceptEdits"));
    assert_eq!(
        stage.look(|s| s.fresh().mode()).as_deref(),
        Some("plan"),
        "新开的会话"
    );

    // Codex 的计划由应用换模式。
    let mut stage = Stage::new(false, |app, _| {
        app.agent.chat.get_mut().backend = Backend::Codex;
        app.agent
            .chat
            .get_mut()
            .apply(Event::History(vec![Past::Proposal {
                text: "1. 做".into(),
                actionable: true,
            }]));
    });
    let revise = Op::Proposal {
        revision: stage.look(|s| s.proposal_card()).unwrap(),
        reply: PlanReply::Revise(None),
    };
    assert_eq!(stage.op(revise), Ok(Done::Applied));
    assert_eq!(stage.look(|s| s.mode()).as_deref(), Some("plan"));
    assert_eq!(stage.look(|s| s.fresh().mode()), None);
}

#[test]
fn held_messages_are_released_one_at_a_time_in_order() {
    let done = || Event::TurnDone {
        status: "completed".into(),
        error: None,
    };
    for parked in [false, true] {
        let mut stage = Stage::running(parked, &[]);
        assert_eq!(stage.op(Op::SendNext), Err(Refused::NothingHeld));
        stage.look(|s| {
            for text in ["一", "二"] {
                s.queue_for_test(text);
            }
            s.flow.pause();
        });
        assert!(stage.look(|s| s.queue_held()));
        assert_eq!(stage.op(Op::SendNext), Ok(Done::Sent));
        assert_eq!(stage.op(Op::SendNext), Err(Refused::Busy), "点了两下");
        stage.look(|s| {
            s.approvals.push_back(alula_agent::chat::Approval {
                id: Json::Number(1.0),
                what: ApprovalKind::Plan,
                remember: alula_agent::chat::Remember::No,
                decisions: vec![Decision::Allow],
            });
        });
        assert_eq!(stage.op(Op::SendNext), Err(Refused::Asking));
        stage.look(|s| s.approvals.clear());
        assert!(stage.look(|s| s.queue_held()), "后面的仍停着");
        // 这一轮答完：换上空闲的进程，第二条还等着放行。
        let dir = stage.dir.path().to_path_buf();
        stage.look(|s| {
            s.apply(done());
            s.chat = Some(start(&dir, &[]));
            assert!(!s.send_waiting());
        });
        assert_eq!(stage.op(Op::SendNext), Ok(Done::Sent));
        assert!(!stage.look(|s| s.queue_held()));
        assert_eq!(stage.op(Op::SendNext), Err(Refused::NothingHeld));
        let said = stage.look(|s| says(s));
        let said: Vec<&str> = said.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(said, ["以前问的", "一", "二"]);
    }
}

#[test]
fn releasing_starts_the_agent_and_waits_until_it_can_send() {
    for parked in [false, true] {
        let mut stage = Stage::new(parked, |app, _| {
            app.agent
                .chat
                .get_mut()
                .push_for_test(EntryKind::User, "以前问的");
            app.agent.chat.get_mut().queue_for_test("一");
            app.agent.chat.get_mut().flow.pause();
        });
        // Agent 关着：还停着，没有丢。
        assert_eq!(stage.op(Op::SendNext), Err(Refused::Off));
        assert!(stage.look(|s| s.queue_held()));
        stage.look(|s| s.flow.failed = true);
        assert_eq!(stage.op(Op::SendNext), Err(Refused::Unavailable));
        // 进程还在打开：放行了，再点一次不会多放一条。
        let dir = stage.dir.path().to_path_buf();
        stage.look(|s| {
            s.flow.failed = false;
            s.flow.opening = true;
            s.chat = Some(start(&dir, &[]));
        });
        assert_eq!(stage.op(Op::SendNext), Ok(Done::Queued));
        assert_eq!(stage.op(Op::SendNext), Err(Refused::Handled));
        let sent = stage.look(|s| {
            s.flow.opening = false;
            s.send_waiting()
        });
        assert!(sent && stage.look(|s| s.flow.waiting.is_empty()));
    }
}

#[test]
fn a_message_that_cannot_start_the_agent_is_not_kept() {
    for parked in [false, true] {
        // 测试里没有事件循环，等于 Agent 关着。
        let mut stage = Stage::new(parked, |app, _| {
            app.agent
                .chat
                .get_mut()
                .push_for_test(EntryKind::User, "以前问的");
        });
        assert_eq!(stage.send(" "), Err(Refused::Invalid));
        let steer = Op::Send(Message {
            steer: true,
            ..Message::plain("追加")
        });
        assert_eq!(stage.op(steer), Err(Refused::NotSteerable), "不为它启动");
        assert_eq!(stage.send("问"), Err(Refused::Off));
        assert!(stage.look(|s| s.flow.waiting.is_empty() && s.entries.len() == 1));
    }
    let missing = launcher(PathBuf::from("F:/no-such/claude.exe"));
    let mut session = Session::default();
    let sent = session.run(Op::Send(Message::plain("问")), &missing);
    assert!(matches!(sent, Err(Refused::NotStarted(_))), "{sent:?}");
    assert!(session.flow.waiting.is_empty());
    let removing = Launcher {
        denied: Some(Refused::Unavailable),
        ..missing
    };
    let sent = session.run(Op::Send(Message::plain("问")), &removing);
    assert_eq!(sent, Err(Refused::Unavailable));
}

#[test]
fn a_finished_plan_is_handled_by_its_revision() {
    for parked in [false, true] {
        let mut stage = Stage::new(parked, |app, _| {
            app.agent.chat.get_mut().backend = Backend::Codex;
            app.agent
                .chat
                .get_mut()
                .apply(Event::History(vec![Past::Proposal {
                    text: "1. 做".into(),
                    actionable: true,
                }]));
        });
        let revision = stage.look(|s| s.proposal_card()).unwrap();
        let reply = |revision, reply| Op::Proposal { revision, reply };
        assert_eq!(
            stage.op(reply(revision + 1, PlanReply::Execute)),
            Err(Refused::Changed)
        );
        // 启动不了：权限不能先放宽。
        assert_eq!(
            stage.op(reply(revision, PlanReply::Execute)),
            Err(Refused::Off)
        );
        assert_eq!(stage.look(|s| s.mode()), None);
        assert_eq!(
            stage.op(reply(revision, PlanReply::Revise(None))),
            Ok(Done::Applied)
        );
        assert_eq!(stage.look(|s| s.mode()).as_deref(), Some("plan"));
        // 已经有了后面的消息。
        stage.look(|s| s.queue_for_test("照做"));
        let comments = PlanReply::Revise(Some("短一点".into()));
        assert_eq!(stage.op(reply(revision, comments)), Err(Refused::Handled));
        stage.look(|s| s.apply(Event::TurnStarted));
        assert_eq!(
            stage.op(reply(revision, PlanReply::Execute)),
            Err(Refused::Handled)
        );
    }
}

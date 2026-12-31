//! 从手机到会话整条走一遍：`alula-remote` 的加密客户端，真实的桥接，假的 `claude`。只听回环地址。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alula_agent::chat::{Backend, Chat, Settings};
use alula_remote::Access;
use alula_remote::test_support::{Client, Phone as Handset, code, image_args, text};
use winc_config::Json;

use winit::event::WindowEvent;

mod manage;
mod order;

use super::panel::{PhoneHit, PhoneLight};
use super::*;
use crate::app::App;
use crate::app::agent::chat::remote::Op;
use crate::app::agent::chat::{
    Attachment, EntryKind, Record, Session, remember, saved, use_file_for_test,
};
use crate::app::agent::hub::tests::{opened, says};
use crate::app::snapshot::blank_app;
use crate::winc::{Winc, WindowKey};

const QUESTIONS: &str = r#"{"type":"control_request","request_id":"q1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which","header":"A","multiSelect":false,"options":[{"label":"x","description":""},{"label":"y","description":""}]},{"question":"What","header":"B","multiSelect":true,"options":[{"label":"m","description":""},{"label":"n","description":""}]}]}}}"#;

fn command(id: &str) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":"can_use_tool","tool_name":"Bash","input":{{"command":"ls {id}"}}}}}}"#
    )
}

fn delta(text: &str) -> String {
    format!(
        r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
    )
}

/// 一行送出的内容，或者 `None` 是等一秒。
type Script<'a> = &'a [Option<String>];

/// 假的 `claude`：照 `script` 送出各行，然后不退出。
fn claude(dir: &Path, script: Script<'_>) -> PathBuf {
    let windows = cfg!(windows);
    let wait = |seconds: u32| match windows {
        true => format!("ping -n {} 127.0.0.1 >nul\r\n", seconds + 1),
        false => format!("sleep {seconds}\n"),
    };
    let mut body = String::from(if windows {
        "@echo off\r\n"
    } else {
        "#!/bin/sh\n"
    });
    for line in script {
        body += &match line {
            Some(line) if windows => format!("echo {line}\r\n"),
            Some(line) => format!("echo '{line}'\n"),
            None => wait(1),
        };
    }
    body += &wait(60);
    let file = dir.join(if windows { "claude.cmd" } else { "claude" });
    winc_backend::testing::write_script(&file, &body);
    file
}

/// 两个窗口：第一个里有一段会话，第二个是空白的。`parked` 时关掉第一个，会话停放着。
struct Desk {
    winc: Winc,
    first: WindowKey,
    second: WindowKey,
    id: u64,
    _dir: tempfile::TempDir,
    state: tempfile::TempDir,
}

impl Desk {
    fn new(parked: bool, script: Script<'_>) -> Self {
        let (dir, state) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut winc = Winc::new(None, None);
        let first = winc.add_detached(opened(dir.path()));
        let second = winc.add_detached(blank_app(false));
        let program = claude(dir.path(), script);
        let app = winc.app(first);
        app.sync_agent_folder();
        let mut chat = app.agent.chat.get_mut();
        chat.push_for_test(EntryKind::User, "以前问的");
        chat.agent_mode = Some("default".to_owned());
        let settings = Settings::default();
        let started = Chat::start(
            Backend::Claude,
            dir.path(),
            &settings,
            None,
            Some(&program),
            || {},
        );
        chat.chat = Some(started.unwrap());
        let id = chat.id;
        drop(chat);
        let view = &mut app.agent.view;
        view.input.set_text("写到一半");
        view.attachments.push(Attachment::File("a.txt".into()));
        if parked {
            app.request_close_window();
        }
        winc.open_phone_for_test(state.path());
        Self {
            winc,
            first,
            second,
            id,
            _dir: dir,
            state,
        }
    }

    fn hub<R>(&mut self, f: impl FnOnce(&mut crate::app::agent::hub::DeskHub) -> R) -> R {
        let shared = std::rc::Rc::clone(&self.winc.app(self.second).link.shared);
        f(&mut shared.agents.borrow_mut())
    }

    fn look<R>(&mut self, f: impl FnOnce(&mut Session) -> R) -> R {
        let id = self.id;
        if self.winc.keys().contains(&self.first) {
            return f(&mut self.winc.app(self.first).agent.chat.get_mut());
        }
        self.hub(|hub| f(hub.parked_mut().find(|s| s.id == id).unwrap()))
    }

    /// 在另一个线程上当手机，这个线程当界面线程，直到手机那边做完。
    fn while_phone<R: Send>(&mut self, job: impl FnOnce() -> R + Send) -> R {
        std::thread::scope(|scope| {
            let phone = scope.spawn(job);
            while !phone.is_finished() {
                self.winc.turn_for_test(&[self.id]);
                std::thread::sleep(Duration::from_millis(2));
            }
            let done = match phone.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            };
            self.catch_up();
            done
        })
    }

    /// 处理完已经叫过的，把攒着的状态送出去。
    fn catch_up(&mut self) {
        self.winc.turn_for_test(&[self.id]);
        while self.hub(|hub| hub.phone.due.is_some()) {
            std::thread::sleep(Duration::from_millis(5));
            self.winc.turn_for_test(&[]);
        }
    }

    fn wait(&mut self, ready: impl Fn(&mut Session) -> bool) {
        let since = Instant::now();
        while !self.look(|s| ready(s)) {
            assert!(since.elapsed() < Duration::from_secs(30), "没有等到");
            self.winc.turn_for_test(&[self.id]);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 在窗口里点出二维码，用手机扫，配上 `access`。
    fn pair(&mut self, access: Access) -> (Handset, Client, Json) {
        let second = self.second;
        let app = self.winc.app(second);
        app.open_phone_panel(false);
        app.overlays.phone.as_mut().unwrap().access = access;
        app.ask_phone(PhoneAction::Pair(access));
        self.catch_up();
        let (port, link) = self.hub(|hub| match &hub.phone.pairing {
            Pairing::Waiting(offer) => (
                hub.phone.server.as_ref().unwrap().port(),
                offer.link.as_str().to_owned(),
            ),
            other => panic!("没有二维码：{other:?}"),
        });
        let paired = self.while_phone(move || Handset::pair(port, &link));
        assert!(
            self.hub(|hub| matches!(&hub.phone.pairing, Pairing::Paired(n) if n == "测试手机"))
        );
        paired
    }

    fn session(&self) -> String {
        format!("s{}", self.id)
    }

    /// 电脑上的草稿、附件没有动。
    fn draft_is_untouched(&mut self) {
        let first = self.first;
        let (text, attached) = if self.winc.keys().contains(&first) {
            let view = &self.winc.app(first).agent.view;
            (view.input.text().to_owned(), view.attachments.len())
        } else {
            self.look(|s| {
                let (input, attachments) = s.draft.as_ref().unwrap();
                (input.text().to_owned(), attachments.len())
            })
        };
        assert_eq!((text.as_str(), attached), ("写到一半", 1));
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.look(Session::release);
        }
    }
}

fn list<'a>(json: &'a Json, key: &str) -> &'a [Json] {
    (json.get(key).and_then(Json::as_array)).unwrap_or_default()
}

fn flag(json: &Json, key: &str) -> bool {
    json.get(key).and_then(Json::as_bool).unwrap()
}

/// 等到会话 `id` 变成 `ready` 的样子。
fn until(client: &mut Client, id: &str, ready: impl Fn(&Json) -> bool) -> Json {
    loop {
        let data = client.event("sessions");
        let found = (list(&data, "changed").iter()).find(|s| text(s, "id") == id && ready(s));
        if let Some(found) = found {
            return found.clone();
        }
    }
}

#[test]
fn a_phone_pairs_reads_and_follows_the_answer() {
    for parked in [false, true] {
        let script = [
            None,
            Some(delta("one ")),
            None,
            Some(delta("two")),
            Some(r#"{"type":"result","subtype":"success","is_error":false}"#.to_owned()),
        ];
        let mut desk = Desk::new(parked, &script);
        let id = desk.session();
        let (_, mut client, hello) = desk.pair(Access::Operate);
        assert_eq!(text(&hello, "access"), "operate");
        // 第二个窗口里的空白会话不列出。
        let sessions = list(&hello, "sessions");
        assert_eq!(sessions.len(), 1, "{sessions:?}");
        let session = &sessions[0];
        assert_eq!(text(session, "id"), id);
        assert_eq!(text(session, "title"), "以前问的");
        assert_eq!(text(session, "agent"), "claude");
        assert_eq!(text(session, "mode"), "default");
        assert!(!flag(session, "full_auto"));

        let said = desk.while_phone(|| {
            let open = client.ok("session.open", &format!(r#"{{"session":"{id}"}}"#));
            assert_eq!(text(&list(&open, "entries")[0], "text"), "以前问的");
            let send = client.id();
            let args = format!(r#"{{"session":"{id}","text":"手机问的","when":"queue"}}"#);
            client.send(&send, "message.send", &args);
            let reply = client.answer(&send).unwrap();
            assert_eq!(text(reply.get("data").unwrap(), "as"), "sent");

            // 照约定合并事件：同一条目的后续内容用 `append` 送来。
            let (mut asked, mut answer, mut took) = (0, String::new(), false);
            while !took {
                let data = client.event("entries");
                for entry in list(&data, "entries") {
                    if text(entry, "sent") == send {
                        assert_eq!(text(entry, "text"), "手机问的");
                        asked += 1;
                    }
                    if text(entry, "kind") == "agent" {
                        answer = text(entry, "text").to_owned();
                        took = entry.get("took").is_some();
                    }
                }
                for more in list(&data, "append") {
                    answer += text(more, "text");
                }
            }
            assert_eq!(asked, 1, "带着编号，只出现一次");
            answer
        });
        assert_eq!(said, "one two");
        desk.draft_is_untouched();

        // 答完还没看；在手机上看过就算看过。
        desk.while_phone(|| {
            let args = format!(r#"{{"session":"{id}"}}"#);
            client.ok("session.seen", &args);
        });
        assert_eq!(desk.look(|s| s.unseen), None);
    }
}

#[test]
fn the_computer_stays_awake_only_while_a_session_is_running() {
    for parked in [false, true] {
        let done = r#"{"type":"result","subtype":"success","is_error":false}"#;
        let script = [None, None, None, None, Some(done.to_owned())];
        let mut desk = Desk::new(parked, &script);
        let ask = format!(
            r#"{{"session":"{}","text":"问","when":"queue"}}"#,
            desk.session()
        );
        let awake = |desk: &mut Desk| desk.hub(|hub| hub.phone.awake.is_some());
        let (_, mut client, _) = desk.pair(Access::Operate);
        assert!(!awake(&mut desk), "都闲着");
        desk.while_phone(|| client.ok("message.send", &ask));
        assert!(awake(&mut desk), "在回答");
        desk.wait(|s| !s.busy());
        desk.catch_up();
        assert!(!awake(&mut desk), "答完了");

        desk.while_phone(|| client.ok("message.send", &ask));
        assert!(awake(&mut desk), "又在回答");
        desk.winc.close_phone_for_test();
        assert!(desk.look(|s| s.busy()));
        assert!(!awake(&mut desk), "手机远程关掉了");
    }
}

#[test]
fn messages_queue_hold_join_and_stop_from_the_phone() {
    for parked in [false, true] {
        let mut desk = Desk::new(parked, &[]);
        let id = desk.session();
        let (_, mut client, _) = desk.pair(Access::Operate);
        let args = |text: &str, when: &str| {
            format!(r#"{{"session":"{id}","text":"{text}","when":"{when}"}}"#)
        };
        let only = format!(r#"{{"session":"{id}"}}"#);
        desk.while_phone(|| {
            let sent = |client: &mut Client, text_: &str, when| {
                text(&client.ok("message.send", &args(text_, when)), "as").to_owned()
            };
            assert_eq!(
                client.err("message.send", &args("早了", "now")),
                "not_possible"
            );
            assert_eq!(client.err("queue.next", &only), "not_possible");
            assert_eq!(client.err("turn.stop", &only), "not_possible");
            assert_eq!(sent(&mut client, "一", "queue"), "sent");
            assert_eq!(sent(&mut client, "加一句", "now"), "steered");

            let queued = client.id();
            client.send(&queued, "message.send", &args("二", "queue"));
            let reply = client.answer(&queued).unwrap();
            assert_eq!(text(reply.get("data").unwrap(), "as"), "queued");
            let session = until(&mut client, &id, |s| !list(s, "queue").is_empty());
            assert_eq!(text(&list(&session, "queue")[0], "sent"), queued);
            assert!(!flag(&session, "held"));

            // 停下以后排着的停住，后来的也等着；还在回答时不能放行。
            client.ok("turn.stop", &only);
            assert_eq!(sent(&mut client, "三", "queue"), "held");
            let session = until(&mut client, &id, |s| list(s, "queue").len() == 2);
            assert!(flag(&session, "held"));
        });
        desk.look(|s| {
            // 假的 Agent 不会说这一轮停下了，替它说。
            s.apply(alula_agent::chat::Event::TurnDone {
                status: "interrupted".to_owned(),
                error: None,
            });
        });
        desk.draft_is_untouched();
        let said = desk.look(|s| says(s));
        let said: Vec<&str> = said.iter().map(|(_, text)| text.as_str()).collect();
        assert_eq!(said, ["以前问的", "一", "加一句"]);
        let sent = desk.look(|s| s.entries.iter().filter(|e| e.sent.is_some()).count());
        assert_eq!(sent, 2);
    }
}

/// 图片存成文件，随消息作为图片交给 Agent；对话里带着它们，同样的只存一份。
#[test]
fn images_from_the_phone_reach_the_agent_as_images() {
    use alula_agent::chat::Input;
    for parked in [false, true] {
        let mut desk = Desk::new(parked, &[]);
        alula_host::media::use_folder_for_test(Some(desk.state.path().to_path_buf()));
        let id = desk.session();
        let (_, mut client, _) = desk.pair(Access::Operate);
        let args = |text: &str, when: &str| {
            format!(r#"{{"session":"{id}","text":"{text}","when":"{when}","images":["b","a"]}}"#)
        };
        desk.while_phone(|| {
            let put = |client: &mut Client| {
                for image in ["a", "b"] {
                    client.ok("image.put", &image_args(image));
                }
            };
            put(&mut client);
            assert_eq!(
                client.err("message.send", &args("早了", "now")),
                "not_possible"
            );
            put(&mut client);
            client.ok("message.send", &args("看图", "queue"));
            put(&mut client);
            client.ok("message.send", &args("再看", "queue"));
        });
        let said = desk.look(|s| says(s));
        assert_eq!(said.last().unwrap().1, "看图");
        let shown = desk.look(|s| s.entries.last().unwrap().images.clone());
        let sizes: Vec<_> = shown.iter().map(|image| image.size().unwrap()).collect();
        assert_eq!(sizes, [(98, 3), (97, 3)]);
        let input = desk.look(|s| s.flow.waiting_input_for_test());
        let [Input::Text(text), Input::Image(b), Input::Image(a)] = &input[..] else {
            panic!("应该是文字和两张图片：{input:?}");
        };
        assert_eq!(text, "再看");
        assert!(a != b && a.is_file() && b.is_file());
        let folder = desk.state.path().join("media");
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 2);
        alula_host::media::use_folder_for_test(None);
        desk.draft_is_untouched();
    }
}

#[test]
fn a_held_message_is_released_one_at_a_time() {
    let mut desk = Desk::new(false, &[]);
    let id = desk.session();
    desk.look(|s| {
        s.queue_for_test("甲");
        s.queue_for_test("乙");
        s.flow.pause();
    });
    let (_, mut client, hello) = desk.pair(Access::Operate);
    let session = &list(&hello, "sessions")[0];
    assert!(flag(session, "held") && list(session, "queue").len() == 2);
    let only = format!(r#"{{"session":"{id}"}}"#);
    desk.while_phone(|| {
        client.ok("queue.next", &only);
        let session = until(&mut client, &id, |s| list(s, "queue").len() == 1);
        assert!(flag(&session, "held"), "后面的仍停着");
        assert_eq!(client.err("queue.next", &only), "not_possible", "正在回答");
    });
    let said = desk.look(|s| says(s));
    assert_eq!(said.last(), Some(&(EntryKind::User, "甲".to_owned())));
}

#[test]
fn approvals_are_answered_once_from_either_side() {
    for parked in [false, true] {
        let script = [Some(command("r1")), Some(command("r2"))];
        let mut desk = Desk::new(parked, &script);
        desk.wait(|s| s.approvals.len() == 2);
        let id = desk.session();
        let (_, mut client, hello) = desk.pair(Access::Operate);
        let session = &list(&hello, "sessions")[0];
        assert_eq!(text(session, "state"), "asking");
        let card = list(session, "cards")[0].clone();
        assert_eq!(text(&card, "command"), "ls r1");
        let answer = |card: &Json, decision: &str| {
            let card = text(card, "id");
            format!(r#"{{"session":"{id}","card":"{card}","answer":{{"decision":"{decision}"}}}}"#)
        };
        let next = desk.while_phone(|| {
            assert_eq!(
                client.err("card.answer", &answer(&card, "cancel")),
                "bad_request"
            );
            client.ok("card.answer", &answer(&card, "allow"));
            assert_eq!(
                client.err("card.answer", &answer(&card, "deny")),
                "already_handled"
            );
            let session = until(&mut client, &id, |s| {
                (list(s, "cards").first()).is_some_and(|c| text(c, "command") == "ls r2")
            });
            list(&session, "cards")[0].clone()
        });
        // 第二张在电脑上先答了，手机上的还没撤掉。
        desk.look(|s| assert!(s.approve(alula_agent::chat::Decision::Deny)));
        desk.while_phone(|| {
            assert_eq!(
                client.err("card.answer", &answer(&next, "allow")),
                "already_handled"
            );
        });
        let notes = desk.look(|s| {
            let notes = s.entries.iter().filter(|e| e.kind == EntryKind::Note);
            notes.filter(|e| e.text.contains("ls r")).count()
        });
        assert_eq!(notes, 2, "每个请求只记一次");
    }
}

#[test]
fn a_group_of_questions_is_answered_whole_or_not_at_all() {
    for parked in [false, true] {
        let mut desk = Desk::new(parked, &[Some(QUESTIONS.to_owned())]);
        desk.wait(|s| !s.questions.is_empty());
        let id = desk.session();
        let (_, mut client, hello) = desk.pair(Access::Operate);
        let card = list(&list(&hello, "sessions")[0], "cards")[0].clone();
        assert_eq!(list(&card, "questions").len(), 2);
        let answer = |answers: &str| {
            let card = text(&card, "id");
            format!(r#"{{"session":"{id}","card":"{card}","answer":{{"answers":{answers}}}}}"#)
        };
        let wrong = [
            // 第一个对、第二个不对：一个也不能答。
            r#"[{"options":[0]},{"options":[7]}]"#,
            r#"[{"options":[0]},{"options":[]}]"#,
            r#"[{"options":[0]}]"#,
            r#"[{"options":[0],"text":"两样都有"},{"options":[0]}]"#,
        ];
        desk.while_phone(|| {
            for wrong in wrong {
                assert_eq!(client.err("card.answer", &answer(wrong)), "bad_request");
            }
        });
        assert_eq!(desk.look(|s| s.questions[0].step), 0);
        desk.while_phone(|| {
            let right = r#"[{"options":[1]},{"options":[0,1],"text":"还有别的"}]"#;
            client.ok("card.answer", &answer(right));
        });
        let note = desk.look(|s| {
            assert!(s.questions.is_empty());
            s.entries.last().unwrap().text.clone()
        });
        for said in ["y", "m", "n", "还有别的"] {
            assert!(note.contains(said), "{note}");
        }
    }
}

/// 核对在会话里再做一遍，不只靠服务；电脑上答了第一个以后，手机上只剩第二个。
#[test]
fn the_rest_of_a_group_can_be_answered_after_the_computer_started_it() {
    use crate::app::agent::chat::remote::{Op, Refused, Written};
    let mut desk = Desk::new(false, &[Some(QUESTIONS.to_owned())]);
    desk.wait(|s| !s.questions.is_empty());
    let written = |options: &[usize]| Written {
        options: options.to_vec(),
        text: String::new(),
    };
    let card = desk.look(|s| s.question_card()).unwrap();
    let half = Op::AnswerAll {
        card,
        answers: vec![written(&[0]), written(&[9])],
    };
    let id = desk.id;
    assert_eq!(desk.winc.agent_op(id, half), Err(Refused::Invalid));
    assert_eq!(desk.look(|s| s.questions[0].step), 0);

    let (_, mut client, hello) = desk.pair(Access::Operate);
    let old = list(&list(&hello, "sessions")[0], "cards")[0].clone();
    let first = desk.first;
    let app = desk.winc.app(first);
    app.press_agent_chat(crate::app::agent::chat::ChatHit::Choose(0));
    let id = desk.session();
    desk.while_phone(|| {
        let session = until(&mut client, &id, |s| {
            (list(s, "cards").first()).is_some_and(|c| list(c, "questions").len() == 1)
        });
        let answer = |card: &Json, answers: &str| {
            let card = text(card, "id");
            format!(r#"{{"session":"{id}","card":"{card}","answer":{{"answers":{answers}}}}}"#)
        };
        let both = answer(&old, r#"[{"options":[0]},{"options":[0]}]"#);
        assert_eq!(client.err("card.answer", &both), "already_handled");
        let card = &list(&session, "cards")[0];
        client.ok("card.answer", &answer(card, r#"[{"options":[1]}]"#));
    });
    assert!(desk.look(|s| s.questions.is_empty()));
}

#[test]
fn only_a_trusted_device_turns_on_full_auto_and_revoking_takes_it_back() {
    for parked in [false, true] {
        let mut desk = Desk::new(parked, &[]);
        let id = desk.session();
        let set = |mode: &str| format!(r#"{{"session":"{id}","mode":"{mode}"}}"#);
        let full = set("bypassPermissions");
        let (_, mut reader, _) = desk.pair(Access::Read);
        let (_, mut operator, _) = desk.pair(Access::Operate);
        let (trusted, mut owner, _) = desk.pair(Access::FullAuto);
        desk.while_phone(|| {
            for op in ["turn.stop", "queue.next"] {
                let only = format!(r#"{{"session":"{id}"}}"#);
                assert_eq!(reader.err(op, &only), "forbidden");
            }
            assert_eq!(reader.err("mode.set", &set("plan")), "forbidden");
            assert_eq!(reader.err("mode.set", &full), "forbidden");
            operator.ok("mode.set", &set("plan"));
            assert_eq!(operator.err("mode.set", &full), "forbidden");
            let mode = owner.ok("mode.set", &full);
            assert_eq!(text(&mode, "mode"), "bypassPermissions");
            until(&mut operator, &id, |s| flag(s, "full_auto"));
        });
        let mode = |desk: &mut Desk| desk.look(|s| s.mode());
        assert_eq!(mode(&mut desk).as_deref(), Some("bypassPermissions"));
        let usual = |s: &mut Session| {
            s.settings
                .get(&Backend::Claude)
                .and_then(|s| s.mode.clone())
        };
        assert_eq!(desk.look(usual), None, "平时用的不变");

        // 撤销别的设备不影响它；撤销开启它的那台，切回去。
        let devices = desk.hub(|hub| hub.phone.devices.clone());
        assert_eq!(devices.len(), 3);
        let revoke = |desk: &mut Desk, at: usize| {
            let second = desk.second;
            let action = PhoneAction::Revoke(devices[at].id.clone());
            desk.winc.app(second).ask_phone(action);
            desk.winc.settle_for_test();
        };
        revoke(&mut desk, 1);
        assert_eq!(mode(&mut desk).as_deref(), Some("bypassPermissions"));
        revoke(&mut desk, 2);
        assert_eq!(mode(&mut desk).as_deref(), Some("default"));
        desk.while_phone(|| {
            assert_eq!(operator.bye(), "revoked");
            assert_eq!(owner.bye(), "revoked");
            let mut again = trusted.dial();
            let hello = again.ask("hello", r#"{"protocol":3,"app":"test"}"#);
            assert_eq!(code(&hello.unwrap()), "not_paired");
        });
        assert_eq!(desk.hub(|hub| hub.phone.devices.len()), 1);
    }
}

/// 送给手机以后 Agent 说的配置变宽了：按现在的核对，不按手机看到的。
#[test]
fn a_mode_that_became_full_auto_needs_the_access_for_it() {
    use alula_agent::chat::Access as Width;
    let mut desk = Desk::new(false, &[]);
    desk.look(|s| {
        s.release();
        s.backend = Backend::Codex;
        s.agent_mode = Some("read-only".to_owned());
        drop(s.apply(alula_agent::chat::Event::ConfiguredAccess(Width::Ask)));
    });
    let id = desk.session();
    let (_, mut client, _) = desk.pair(Access::Operate);
    let args = format!(r#"{{"session":"{id}","mode":"config"}}"#);
    let sent = client.id();
    client.send(&sent, "mode.set", &args);
    // 请求到了、还没取走时配置变了。
    let waiting = Instant::now();
    while !desk.hub(|hub| hub.phone.woken.load(std::sync::atomic::Ordering::Acquire)) {
        assert!(waiting.elapsed() < Duration::from_secs(30), "没有等到");
        std::thread::sleep(Duration::from_millis(2));
    }
    desk.look(|s| drop(s.apply(alula_agent::chat::Event::ConfiguredAccess(Width::Full))));
    let reply = desk.while_phone(|| client.answer(&sent).unwrap());
    assert_eq!(code(&reply), "forbidden");
}

#[test]
fn turning_it_off_says_goodbye_and_paired_devices_come_back() {
    let mut desk = Desk::new(false, &[]);
    let (_, mut client, _) = desk.pair(Access::Operate);
    let first = desk.first;
    let shown = |desk: &mut Desk| desk.winc.app(first).phone_status();
    assert_eq!(shown(&mut desk), Some(PhoneLight::Online));
    assert!(desk.winc.app(first).phone_status_tip().contains('1'));
    desk.winc.close_phone_for_test();
    assert_eq!(desk.while_phone(|| client.bye()), "disabled");
    assert_eq!(shown(&mut desk), None);
    let since = Instant::now();
    while desk.hub(|hub| hub.phone.stopping.is_some()) {
        assert!(since.elapsed() < Duration::from_secs(30), "没有停下");
        desk.winc.settle_for_test();
        std::thread::sleep(Duration::from_millis(5));
        let state = desk.state.path().to_path_buf();
        desk.winc.open_phone_for_test(&state);
    }
    // 设备列表存着，重新打开以后还在，只是不在线。
    let devices = desk.hub(|hub| hub.phone.devices.clone());
    assert_eq!(devices.len(), 1);
    assert!(!devices[0].online);
}

#[test]
fn closing_the_card_withdraws_the_code() {
    let mut desk = Desk::new(false, &[]);
    let second = desk.second;
    desk.winc.app(second).open_phone_panel(true);
    desk.winc.settle_for_test();
    assert!(desk.hub(|hub| matches!(hub.phone.pairing, Pairing::Waiting(_))));
    // 窗口直接没了、卡片没来得及关也一样。
    desk.winc.app(second).overlays.phone = None;
    desk.winc.settle_for_test();
    let left = desk.hub(|hub| {
        assert!(matches!(hub.phone.pairing, Pairing::Idle));
        hub.phone.server.as_ref().unwrap().pairing()
    });
    assert_eq!(left, None);
}

#[test]
fn a_busy_port_and_damaged_files_are_explained() {
    let state = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(blank_app(false));
    let status = |winc: &mut Winc| -> (Status, Option<String>) {
        let app: &mut App = winc.app(key);
        let tip = app.phone_status().map(|_| app.phone_status_tip());
        let status = app.link.shared.agents.borrow().phone.status.clone();
        (status, tip)
    };
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    winc.app(key).link.shared.agents.borrow_mut().phone.test = Some(state.path().to_path_buf());
    winc.start_phone_for_test(port);
    let (failed, tip) = status(&mut winc);
    assert_eq!(failed, Status::Failed(Problem::PortInUse));
    assert!(tip.unwrap().contains(&port.to_string()));

    winc.settle_for_test();
    assert_eq!(status(&mut winc).0, Status::On, "换了端口就好了");
    winc.close_phone_for_test();

    // 存着的私钥坏了：不启动，也不悄悄换一把；用户决定重置以后才换。
    let file = state.path().join("phone-key-v2.bin");
    if cfg!(target_os = "macos") && !file.exists() {
        return;
    }
    std::fs::write(&file, b"").unwrap();
    let since = Instant::now();
    while status(&mut winc).0 != Status::Failed(Problem::Damaged) {
        assert!(since.elapsed() < Duration::from_secs(30), "没有等到");
        winc.open_phone_for_test(state.path());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read(&file).unwrap(), b"");
    let app = winc.app(key);
    app.open_phone_panel(false);
    crate::app::snapshot::shoot_if_asked(app, "phone-damaged");
    let hits = &app.overlays.phone.as_ref().unwrap().hits;
    assert!(hits.iter().any(|(_, hit)| *hit == PhoneHit::Reset));
    app.ask_phone(PhoneAction::Reset);
    winc.settle_for_test();
    assert_eq!(status(&mut winc).0, Status::On);
}

const FULL: &str = "bypassPermissions";

/// 会话记录写在临时目录里，用完换回「不读不写」。
struct Records(tempfile::TempDir);

impl Records {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        use_file_for_test(Some(dir.path().join("agent-chat.json")));
        Self(dir)
    }

    /// 唯一的一条。
    fn only(&self) -> Record {
        let mut saved = crate::app::agent::chat::load_saved();
        assert_eq!(saved.len(), 1);
        saved.remove(0)
    }

    /// 记下来的权限模式，和是哪台设备开的。
    fn mode(&self) -> (Option<String>, Option<String>) {
        let record = self.only();
        (record.settings.and_then(|s| s.mode), record.raised_by)
    }

    /// 让文件写不进去（像是更新的版本写的），或恢复。
    fn lock(&self, locked: bool) {
        let file = self.0.path().join("agent-chat.json");
        let text = std::fs::read_to_string(&file).unwrap();
        let json = Json::parse(&text).unwrap();
        let version = json.get("version").and_then(Json::as_number).unwrap() as u64;
        let to = if locked { version + 90 } else { version - 90 };
        let swap = |v: u64| format!("\"version\":{v}");
        assert!(text.contains(&swap(version)), "{text}");
        std::fs::write(&file, text.replace(&swap(version), &swap(to))).unwrap();
    }
}

impl Drop for Records {
    fn drop(&mut self) {
        use_file_for_test(None);
    }
}

impl Desk {
    fn recorded(&mut self) {
        self.look(|s| {
            s.session = Some("rec1".to_owned());
            remember(s, None);
        });
    }

    fn set_mode(&mut self, client: &mut Client, mode: &str) {
        let args = format!(r#"{{"session":"{}","mode":"{mode}"}}"#, self.session());
        self.while_phone(|| client.ok("mode.set", &args));
    }

    fn mode(&mut self) -> String {
        self.look(|s| s.mode()).unwrap()
    }

    /// 撤销第 `at` 台设备。
    fn revoke(&mut self, at: usize) {
        let second = self.second;
        revoke(&mut self.winc, second, at);
    }
}

fn revoke(winc: &mut Winc, key: WindowKey, at: usize) {
    let app = winc.app(key);
    let id = app.link.shared.agents.borrow().phone.devices[at].id.clone();
    app.ask_phone(PhoneAction::Revoke(id));
    winc.settle_for_test();
}

fn devices(winc: &mut Winc, key: WindowKey) -> usize {
    let app = winc.app(key);
    app.link.shared.agents.borrow().phone.devices.len()
}

/// 会话在切换时有没有记录、重启以后有没有打开，撤销都切得回来。
#[test]
fn full_auto_is_taken_back_after_a_restart() {
    for (recorded, reopened) in [(true, false), (true, true), (false, false), (false, true)] {
        let records = Records::new();
        let mut desk = Desk::new(false, &[]);
        if recorded {
            desk.recorded();
        }
        let (_, mut owner, _) = desk.pair(Access::FullAuto);
        desk.set_mode(&mut owner, FULL);
        if !recorded {
            desk.recorded();
        }
        let device = desk.hub(|hub| hub.phone.devices[0].id.clone());
        assert_eq!(records.mode(), (Some(FULL.to_owned()), Some(device)));
        let state = desk.state.path().to_path_buf();
        let kept = tempfile::tempdir().unwrap();
        for file in std::fs::read_dir(&state).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), kept.path().join(file.file_name())).unwrap();
        }
        let folder = desk._dir.path().to_path_buf();
        let stale = records.only();
        desk.look(Session::release);

        // 另一个进程：只有存下来的东西。
        let mut winc = Winc::new(None, None);
        let key = winc.add_detached(opened(&folder));
        winc.open_phone_for_test(kept.path());
        if reopened {
            winc.app(key).resume_agent_record(&stale);
            winc.settle_for_test();
            assert_eq!(winc.app(key).agent.chat.get().mode().as_deref(), Some(FULL));
        }
        revoke(&mut winc, key, 0);
        assert_eq!(devices(&mut winc, key), 0);
        assert_eq!(records.mode(), (Some("default".to_owned()), None));
        if !reopened {
            // 列表里画着的还是旧的那条，点开也不会又是全自动。
            winc.app(key).resume_agent_record(&stale);
        }
        let chat = winc.app(key).agent.chat.get();
        assert_eq!(chat.mode().as_deref(), Some("default"));
    }
}

#[test]
fn a_remote_turned_off_and_on_still_knows_who_turned_it_on() {
    let records = Records::new();
    let mut desk = Desk::new(true, &[]);
    let (_, mut owner, _) = desk.pair(Access::FullAuto);
    desk.set_mode(&mut owner, FULL);
    desk.winc.close_phone_for_test();
    // 关着的时候才有了记录，又换了编号（Claude 续上时会这样）。
    desk.recorded();
    desk.look(|s| {
        s.session = Some("rec2".to_owned());
        remember(s, Some("rec1"));
    });
    let state = desk.state.path().to_path_buf();
    let since = Instant::now();
    while desk.hub(|hub| hub.phone.status != Status::On) {
        assert!(since.elapsed() < Duration::from_secs(30), "没有启动");
        desk.winc.open_phone_for_test(&state);
        std::thread::sleep(Duration::from_millis(5));
    }
    desk.revoke(0);
    assert_eq!(desk.mode(), "default");
    assert_eq!(records.mode(), (Some("default".to_owned()), None));
}

#[test]
fn nothing_changes_when_the_owner_cannot_be_saved() {
    let records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let (_, mut owner, _) = desk.pair(Access::FullAuto);
    let args = format!(r#"{{"session":"{}","mode":"{FULL}"}}"#, desk.session());
    records.lock(true);
    let refused = desk.while_phone(|| owner.err("mode.set", &args));
    assert_eq!(refused, "failed");
    assert_eq!(desk.mode(), "default");
    assert_eq!(desk.look(|s| s.raised_by.clone()), None);
    records.lock(false);
    desk.set_mode(&mut owner, FULL);

    // 撤销时存不下：不能忘了是它开的，先让它只能看，再撤销一次才算。
    records.lock(true);
    desk.revoke(0);
    let left = desk.hub(|hub| hub.phone.devices.clone());
    assert_eq!((left.len(), left[0].access), (1, Access::Read));
    records.lock(false);
    desk.revoke(0);
    assert_eq!(desk.hub(|hub| hub.phone.devices.len()), 0);
    assert_eq!(records.mode(), (Some("default".to_owned()), None));
}

#[test]
fn a_mode_changed_on_the_computer_is_no_longer_the_devices() {
    let records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let (_, mut owner, _) = desk.pair(Access::FullAuto);
    desk.set_mode(&mut owner, FULL);
    let id = desk.id;
    let pick = |desk: &mut Desk, mode: &str| {
        desk.winc
            .agent_op(id, Op::Mode(Some(mode.to_owned())))
            .unwrap();
    };
    pick(&mut desk, "default");
    assert_eq!(records.mode(), (Some("default".to_owned()), None));
    pick(&mut desk, FULL);
    // 本来就是全自动，设备又选一次：不算它的。
    desk.set_mode(&mut owner, FULL);
    assert_eq!(records.mode(), (Some(FULL.to_owned()), None));
    desk.revoke(0);
    assert_eq!(desk.mode(), FULL, "是电脑上自己开的");
}

#[test]
fn the_last_device_to_turn_it_on_owns_it() {
    let _records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let (_, mut a, _) = desk.pair(Access::FullAuto);
    let (_, mut b, _) = desk.pair(Access::FullAuto);
    let (_, _c, _) = desk.pair(Access::FullAuto);
    desk.set_mode(&mut a, FULL);
    desk.set_mode(&mut b, FULL);
    let ids = desk.hub(|hub| hub.phone.devices.clone());
    let by = |desk: &mut Desk| desk.look(|s| s.raiser().map(str::to_owned));
    assert_eq!(by(&mut desk).as_ref(), Some(&ids[0].id), "已经是 a 开的");
    desk.set_mode(&mut b, "plan");
    assert_eq!(by(&mut desk), None);
    desk.set_mode(&mut b, FULL);
    assert_eq!(by(&mut desk).as_ref(), Some(&ids[1].id));
    desk.revoke(0);
    assert_eq!(desk.mode(), FULL);

    // 降低 b 的权限不会切回，卡片上说还有几段；撤销才切回。
    let second = desk.second;
    let app = desk.winc.app(second);
    app.open_phone_panel(false);
    app.ask_phone(PhoneAction::Access(ids[1].id.clone(), Access::Read));
    desk.winc.settle_for_test();
    assert_eq!(desk.mode(), FULL);
    assert_eq!(
        desk.hub(|hub| hub.phone.raised.get(&ids[1].id).copied()),
        Some(1)
    );
    desk.revoke(0);
    assert_eq!(desk.mode(), "default");
}

/// 设备列表坏了、只能重置时，不知道有哪些设备，由它们开启的也都切回。
#[test]
fn resetting_takes_back_what_every_device_turned_on() {
    let records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let (_, mut owner, _) = desk.pair(Access::FullAuto);
    desk.set_mode(&mut owner, FULL);
    let second = desk.second;
    desk.winc.app(second).ask_phone(PhoneAction::Reset);
    desk.winc.settle_for_test();
    assert_eq!(desk.mode(), "default");
    assert_eq!(records.mode(), (Some("default".to_owned()), None));
}

/// 没打开的记录也列给手机，打开时在后台续上，编号不变。
#[test]
fn sessions_from_the_history_are_listed_and_opened() {
    let records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let add = |session: &str, archived: bool| {
        let mut record = records.only();
        (record.session, record.updated) = (session.to_owned(), 5);
        (record.title, record.archived) = (format!("问过 {session}"), archived);
        record
    };
    let mut moved = add("moved", false);
    moved.dir += "-没有这个目录";
    for record in [add("old", false), add("archived", true), moved] {
        saved::add_for_test(record);
    }
    let (_, mut client, hello) = desk.pair(Access::Operate);
    let sessions = list(&hello, "sessions");
    let mut titles: Vec<&str> = sessions.iter().map(|s| text(s, "title")).collect();
    titles.sort_unstable();
    assert_eq!(
        titles,
        ["以前问的", "问过 moved", "问过 old"],
        "开着的只列一次"
    );
    let find = |title: &str| {
        (sessions.iter())
            .find(|s| text(s, "title") == title)
            .unwrap()
    };
    let old = find("问过 old");
    assert_eq!(text(old, "record"), "claude:old");
    assert_eq!(text(old, "state"), "idle");
    assert_eq!(old.get("touched").and_then(Json::as_number), Some(5000.0));
    let (old, moved) = (
        text(old, "id").to_owned(),
        text(find("问过 moved"), "id").to_owned(),
    );
    let parked = |desk: &mut Desk| {
        desk.hub(|hub| {
            hub.parked()
                .filter_map(Session::record_key)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(parked(&mut desk), [], "只列出来不打开");

    // 记录变了重新列，编号不变。
    saved::rename(Backend::Claude, "old", Some("新名字".to_owned()));
    desk.while_phone(|| {
        let session = until(&mut client, &old, |s| text(s, "title") == "新名字");
        assert_eq!(text(&session, "record"), "claude:old");
        // 目录不在了的续不上。
        let open = |id: &str| format!(r#"{{"session":"{id}"}}"#);
        assert_eq!(client.err("session.open", &open(&moved)), "not_found");
        client.ok("session.open", &open(&old));
        client.ok(
            "mode.set",
            &format!(r#"{{"session":"{old}","mode":"plan"}}"#),
        );
    });
    assert_eq!(parked(&mut desk), [(Backend::Claude, "old".to_owned())]);
    let id = desk.hub(|hub| hub.parked().next().unwrap().id);
    assert_eq!(format!("s{id}"), old);
    assert_eq!(
        desk.hub(|hub| hub.parked().next().unwrap().mode())
            .as_deref(),
        Some("plan")
    );
}

/// 仓库里的子目录算在仓库下，查到以前先按目录。
#[test]
fn sessions_belong_to_their_repository() {
    let records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let repo = tempfile::tempdir().unwrap();
    for name in [".git", "sub"] {
        winc_backend::fs::create_dir_all(repo.path().join(name)).unwrap();
    }
    winc_backend::fs::write(repo.path().join(".git/HEAD"), "ref: refs/heads/main").unwrap();
    let mut record = records.only();
    record.session = "inside".to_owned();
    record.dir = repo.path().join("sub").to_string_lossy().into_owned();
    saved::add_for_test(record);
    let root = repo.path().to_string_lossy().into_owned();
    let (_, mut client, hello) = desk.pair(Access::Read);
    let path = |s: &Json| text(s.get("project").unwrap(), "path").to_owned();
    let found = (list(&hello, "sessions").iter())
        .find(|s| text(s, "record") == "claude:inside")
        .unwrap();
    assert_eq!(text(found, "folder"), "sub");
    if path(found) != root {
        let id = text(found, "id").to_owned();
        desk.while_phone(|| until(&mut client, &id, |s| path(s) == root));
    }
}

/// 系统状态优先于焦点。活动时答完的那一轮，离开后重连也不补发。
#[test]
fn system_presence_follows_the_desktop_across_apps_and_results() {
    use alula_agent::chat::Event;
    let mut desk = Desk::new(false, &[]);
    desk.winc.app(desk.first).window.focused = false;
    desk.winc.simulate_presence(Some(true));
    let id = desk.session();
    let (_, mut client, hello) = desk.pair(Access::Read);
    assert!(flag(&hello, "present"));
    let finish = |desk: &mut Desk, client: &mut Client| {
        desk.look(|s| {
            s.apply(Event::TurnStarted);
            s.apply(Event::TurnDone {
                status: "completed".into(),
                error: None,
            });
        });
        desk.while_phone(|| until(client, &id, |s| text(s, "state") == "done"))
    };
    let first = finish(&mut desk, &mut client);
    assert!(flag(&first, "quiet_done"));
    // 锁屏时系统仍可能把正在显示会话的窗口报告为有焦点。
    desk.winc.app(desk.first).window.focused = true;
    desk.winc.simulate_presence(Some(false));
    let away = desk.while_phone(|| client.event("present"));
    assert!(!flag(&away, "present"));
    let second = finish(&mut desk, &mut client);
    assert!(second.get("quiet_done").is_none());
    assert_ne!(first.get("result_at"), second.get("result_at"));
    desk.winc.simulate_presence(None);
}

/// 取不到系统状态时，窗口有焦点、刚操作过才算人在。
#[test]
fn a_device_hears_when_the_user_leaves_the_computer() {
    let mut desk = Desk::new(false, &[]);
    let (_, mut client, hello) = desk.pair(Access::Read);
    let present = |json: &Json| json.get("present").and_then(Json::as_bool);
    assert_eq!(present(&hello), Some(false));
    let mut hears = |desk: &mut Desk| {
        let client = &mut client;
        present(&desk.while_phone(move || client.event("present")))
    };
    let input = |desk: &mut Desk| desk.winc.note_presence(&WindowEvent::Focused(true));
    let focus = |desk: &mut Desk, on: bool| {
        for key in [desk.first, desk.second] {
            desk.winc.app(key).window.focused = on;
        }
    };
    focus(&mut desk, true);
    input(&mut desk);
    assert_eq!(hears(&mut desk), Some(true));
    let long_ago = Instant::now().checked_sub(Duration::from_secs(121));
    desk.hub(|hub| hub.phone.touched = long_ago);
    assert_eq!(hears(&mut desk), Some(false));
    input(&mut desk);
    assert_eq!(hears(&mut desk), Some(true));
    focus(&mut desk, false);
    assert_eq!(hears(&mut desk), Some(false));
}

fn model(id: &str, efforts: &[&str]) -> alula_agent::chat::ModelInfo {
    alula_agent::chat::ModelInfo {
        id: id.to_owned(),
        name: id.to_owned(),
        description: String::new(),
        efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
        default_effort: efforts.first().map(|e| (*e).to_owned()),
        is_default: id == "big",
    }
}

/// 手机上换模型只改这一段，不改电脑上平时用的。
#[test]
fn a_phone_changes_the_model_of_one_session() {
    for parked in [false, true] {
        let records = Records::new();
        let mut desk = Desk::new(parked, &[]);
        desk.recorded();
        desk.look(|s| s.models = vec![model("big", &["low", "high"]), model("small", &[])]);
        let id = desk.session();
        let (_, mut client, _) = desk.pair(Access::Operate);
        let set = |rest: &str| format!(r#"{{"session":"{id}",{rest}}}"#);
        desk.while_phone(|| {
            let only = format!(r#"{{"session":"{id}"}}"#);
            let options = client.ok("session.options", &only);
            assert_eq!(list(&options, "models").len(), 2);
            assert_eq!(text(&options, "model"), "big");
            assert_eq!(text(&options, "effort"), "low");
            client.ok("model.set", &set(r#""effort":"high""#));
            let options = client.ok("session.options", &only);
            assert_eq!(text(&options, "effort"), "high");
            // 没有的模型，和这个模型没有的强度。
            for bad in [
                r#""model":"none""#,
                r#""effort":"max""#,
                r#""model":"small","effort":"high""#,
            ] {
                assert_eq!(client.err("model.set", &set(bad)), "bad_request", "{bad}");
            }
            client.ok("model.set", &set(r#""model":"small""#));
            until(&mut client, &id, |s| {
                text(s, "model").eq_ignore_ascii_case("small") && text(s, "effort").is_empty()
            });
        });
        let settings = records.only().settings.unwrap();
        assert_eq!(settings.model.as_deref(), Some("small"));
        assert_eq!(saved::Saved::load().settings.len(), 0, "平时用的不变");
        desk.draft_is_untouched();
    }
}

/// 新建对话只能在这台电脑的文件夹里，权限要够，没启动成时什么都不留下。
#[test]
fn a_phone_starts_sessions_only_where_and_how_it_may() {
    let records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let folder = desk._dir.path().to_path_buf();
    let mut other = records.only();
    let elsewhere = tempfile::tempdir().unwrap();
    other.session = "other".to_owned();
    other.dir = elsewhere.path().to_string_lossy().into_owned();
    let mut gone = other.clone();
    gone.session = "gone".to_owned();
    gone.dir += "-没有这个目录";
    for record in [other, gone] {
        saved::add_for_test(record);
    }
    let (_, mut client, _) = desk.pair(Access::Operate);
    let quoted = |path: &Path| winc_config::Json::String(path.to_string_lossy().into()).compact();
    let start = |project: &Path, rest: &str| {
        let project = quoted(project);
        format!(r#"{{"project":{project},"text":"新的问题",{rest}}}"#)
    };
    desk.while_phone(|| {
        let options = client.ok("start.options", "{}");
        let paths: Vec<&str> = (list(&options, "projects").iter())
            .map(|p| text(p, "path"))
            .collect();
        let expected = [&folder, elsewhere.path()].map(|p| p.to_string_lossy().into_owned());
        assert_eq!(paths, expected, "开着的在前，没有了的不列");
        let agents: Vec<&str> = (list(&options, "agents").iter())
            .map(|a| text(a, "id"))
            .collect();
        assert_eq!(agents, ["claude", "codex", "antigravity"]);

        let outside = tempfile::tempdir().unwrap();
        let claude = r#""agent":"claude","mode":"default""#;
        for bad in [&outside.path().join("没有"), Path::new("相对的")] {
            let refused = client.err("session.start", &start(bad, claude));
            assert_eq!(refused, "not_found");
        }
        // 没用过的文件夹也能选；测试里没有事件循环，启动不了。
        let refused = client.err("session.start", &start(outside.path(), claude));
        assert_eq!(refused, "not_possible");

        winc_backend::fs::create_dir_all(outside.path().join("里面")).unwrap();
        let args = format!(r#"{{"path":{}}}"#, quoted(outside.path()));
        let listed = client.ok("folder.list", &args);
        let names: Vec<&str> = (list(&listed, "folders").iter())
            .map(|f| text(f, "name"))
            .collect();
        assert_eq!(names, ["里面"]);
        assert_eq!(
            client.err("folder.list", r#"{"path":"相对的"}"#),
            "not_found"
        );
        for (rest, code) in [
            (r#""agent":"other","mode":"default""#, "bad_request"),
            (
                r#""agent":"claude","mode":"bypassPermissions""#,
                "forbidden",
            ),
            (r#""agent":"claude","mode":"没有的""#, "forbidden"),
            (
                r#""agent":"claude","mode":"default","model":"没有的""#,
                "bad_request",
            ),
            // 测试里没有事件循环，启动不了。
            (claude, "not_possible"),
            // 不是仓库，建不了工作树；写错了也不能当成直接在这里开始。
            (
                r#""agent":"claude","mode":"default","worktree":true"#,
                "not_possible",
            ),
            (r#""agent":"claude","worktree":"yes""#, "bad_request"),
        ] {
            let args = start(&folder, rest);
            assert_eq!(client.err("session.start", &args), code, "{rest}");
        }
    });
    assert_eq!(desk.hub(|hub| hub.parked().count()), 0, "什么都不留下");
    desk.draft_is_untouched();
}

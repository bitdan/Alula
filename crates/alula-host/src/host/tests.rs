//! 没有任何窗口时整条走一遍：真的手机服务和加密客户端，假的 `claude`，只听回环地址的随机端口。
//!
//! [`Service`] 的主循环就是后台服务该写的那样，见 [`super`]。

mod files;
mod finish;
mod issues;
mod manage;
mod progress;
mod pulls;
mod transfer;

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use alula_remote::test_support::{Client, Phone as Handset, code, text};
use alula_remote::{Access, Device};
use winc_config::Json;

use super::*;
use crate::chat::EntryKind;
use crate::chat::phone::session_id as parse_id;
use crate::hub::NoticeKind;
use crate::phone::{Pairing, PhoneAction, Status};
use crate::testing::{Approvals, git, repo};

/// 等不到时让测试失败的上限，正常时用不到。
const PATIENCE: Duration = Duration::from_secs(30);

/// 没有窗口的外壳。
struct Bare {
    hub: AgentHub,
    settings: AgentSettings,
    approvals: Approvals,
    /// 设置填好了。
    ready: bool,
    post: Post,
    told: Vec<Notice>,
    /// 怎么移到废纸篓；没有时为 `None`。
    bin: Option<Bin>,
}

impl Shell for Bare {
    type Approvals = Approvals;

    fn lend(&mut self) -> Lent<'_, impl DerefMut<Target = AgentHub>> {
        Lent {
            hub: &mut self.hub,
            settings: &self.settings,
        }
    }

    fn approvals(
        &mut self,
    ) -> Option<(
        impl DerefMut<Target = AgentHub>,
        &AgentSettings,
        &mut Approvals,
    )> {
        (self.ready).then_some((&mut self.hub, &self.settings, &mut self.approvals))
    }

    fn post(&self) -> Option<Post> {
        Some(Arc::clone(&self.post))
    }

    fn leaving(&self) -> bool {
        false
    }

    fn tell(&mut self, notice: Notice) {
        self.told.push(notice);
    }

    fn home(&self) -> Option<PathBuf> {
        None
    }

    fn trash(&self, _dir: &Path) -> Option<Bin> {
        self.bin
    }
}

/// 没有窗口的服务：一个通道收事件。
struct Service {
    shell: Bare,
    events: Receiver<Event>,
    dir: tempfile::TempDir,
}

impl Service {
    /// 手机服务已经开着；`script` 是假的 `claude` 要做的，见 [`claude`]。
    fn new(script: &[Step<'_>]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        saved::use_file_for_test(Some(dir.path().join("agent-chat.json")));
        let mut settings = AgentSettings::with_program(Backend::Claude, claude(dir.path(), script));
        settings.enabled = true;
        settings.worktree_root = Some(dir.path().join("trees").display().to_string());
        let mut hub = AgentHub::default();
        let state = dir.path().join("state");
        hub.phone.test = Some(state);
        let (sender, events) = mpsc::channel();
        let mut service = Self {
            shell: Bare {
                hub,
                settings,
                approvals: Approvals::new(dir.path()),
                ready: true,
                post: Arc::new(move |event| _ = sender.send(event)),
                told: Vec::new(),
                bin: None,
            },
            events,
            dir,
        };
        service.host().settle();
        assert_eq!(service.shell.hub.phone.status, Status::On);
        service
    }

    fn host(&mut self) -> Host<'_, Bare> {
        Host::new(&mut self.shell)
    }

    /// 主循环转一圈。
    fn turn(&mut self) {
        // 测试里另一个线程可能已经做完了，不能一直等。
        let most = Duration::from_millis(5);
        let wait = (self.host().tick()).map_or(most, |at| {
            at.saturating_duration_since(Instant::now()).min(most)
        });
        let Ok(first) = self.events.recv_timeout(wait) else {
            return;
        };
        let events: Vec<Event> = std::iter::once(first)
            .chain(self.events.try_iter())
            .collect();
        for event in events {
            self.host().event(event);
        }
        self.host().settle();
    }

    /// 在另一个线程上当手机，这个线程跑主循环，直到手机那边做完。
    fn serve<R: Send>(&mut self, phone: impl FnOnce() -> R + Send) -> R {
        std::thread::scope(|scope| {
            let phone = scope.spawn(phone);
            while !phone.is_finished() {
                self.turn();
            }
            match phone.join() {
                Ok(done) => done,
                Err(panic) => std::panic::resume_unwind(panic),
            }
        })
    }

    /// 一直转到 `ready`。
    fn until(&mut self, ready: impl Fn(&mut Self) -> bool) {
        let since = Instant::now();
        while !ready(self) {
            assert!(since.elapsed() < PATIENCE, "没有等到");
            self.turn();
        }
    }

    /// 发起配对，返回端口和链接。
    fn offer(&mut self, access: Access) -> (u16, String) {
        self.host().phone_action(PhoneAction::Pair(access));
        let phone = &self.shell.hub.phone;
        match &phone.pairing {
            Pairing::Waiting(offer) => (
                phone.server.as_ref().unwrap().port(),
                offer.link.as_str().to_owned(),
            ),
            other => panic!("没有二维码：{other:?}"),
        }
    }

    /// 配上一台权限是 `access` 的手机。
    fn pair(&mut self, access: Access) -> (Handset, Client, Json) {
        let (port, link) = self.offer(access);
        let paired = self.serve(move || Handset::pair(port, &link));
        self.until(|s| matches!(&s.shell.hub.phone.pairing, Pairing::Paired(n) if n == "测试手机"));
        paired
    }

    fn devices(&self) -> Vec<Device> {
        self.shell.hub.phone.devices.clone()
    }

    /// 让假的 `claude` 往下走一步。
    fn let_go(&self, gate: &str) {
        std::fs::write(self.dir.path().join(gate), "").unwrap();
    }

    /// 在这里新建对话的参数。
    fn start(&self, project: &Path, rest: &str) -> String {
        let project = Json::String(project.to_string_lossy().into()).compact();
        format!(r#"{{"project":{project},"agent":"claude","mode":"default",{rest}}}"#)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.host().stop();
        saved::use_file_for_test(None);
    }
}

/// 假的 `claude` 做的一步。
enum Step<'a> {
    /// 送出一行。
    Say(String),
    /// 等测试放行：目录里出现这个文件。
    Wait(&'a str),
}

/// 照 `script` 一步步做，然后不退出。
fn claude(dir: &Path, script: &[Step<'_>]) -> PathBuf {
    let windows = cfg!(windows);
    let mut body = String::from(match windows {
        true => "@echo off\r\n",
        false => "#!/bin/sh\n",
    });
    for step in script {
        body += &match step {
            Step::Say(line) if windows => format!("echo {line}\r\n"),
            Step::Say(line) => format!("echo '{line}'\n"),
            Step::Wait(gate) => {
                let file = dir.join(gate).display().to_string();
                match windows {
                    true => format!(
                        ":{gate}\r\nif not exist \"{file}\" (ping -n 1 127.0.0.1 >nul & goto {gate})\r\n"
                    ),
                    false => format!("while [ ! -e '{file}' ]; do sleep 0.05; done\n"),
                }
            }
        };
    }
    body += match windows {
        true => "ping -n 61 127.0.0.1 >nul\r\n",
        false => "sleep 60\n",
    };
    let file = dir.join(if windows { "claude.cmd" } else { "claude" });
    winc_backend::testing::write_script(&file, &body);
    file
}

fn delta(text: &str) -> Step<'static> {
    Step::Say(format!(
        r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"{text}"}}}}}}"#
    ))
}

fn command(id: &str) -> Step<'static> {
    Step::Say(format!(
        r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":"can_use_tool","tool_name":"Bash","input":{{"command":"ls {id}"}}}}}}"#
    ))
}

fn done() -> Step<'static> {
    Step::Say(r#"{"type":"result","subtype":"success","is_error":false}"#.to_owned())
}

fn list<'a>(json: &'a Json, key: &str) -> &'a [Json] {
    (json.get(key).and_then(Json::as_array)).unwrap_or_default()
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

/// 手机手里的一段对话：照约定合并，见 `protocol/README.md`。
#[derive(Default)]
struct Talk {
    generation: String,
    rev: f64,
    /// 编号、种类、文字和手机给的编号。
    entries: Vec<(String, String, String, String)>,
    finished: bool,
}

impl Talk {
    fn take(&mut self, data: &Json) {
        if data.get("reset").and_then(Json::as_bool) == Some(true) {
            self.entries.clear();
        }
        self.generation = text(data, "gen").to_owned();
        self.rev = data.get("rev").and_then(Json::as_number).unwrap();
        for entry in list(data, "entries") {
            let [id, kind, said, sent] =
                ["id", "kind", "text", "sent"].map(|key| text(entry, key).to_owned());
            self.finished |= entry.get("took").is_some();
            match self.entries.iter_mut().find(|e| e.0 == id) {
                Some(old) => *old = (id, kind, said, sent),
                None => self.entries.push((id, kind, said, sent)),
            }
        }
        for more in list(data, "append") {
            let old = (self.entries.iter_mut())
                .find(|e| e.0 == text(more, "id"))
                .expect("手里有这一条");
            old.2 += text(more, "text");
        }
    }

    fn follow(&mut self, client: &mut Client, ready: impl Fn(&Self) -> bool) {
        while !ready(self) {
            let data = client.event("entries");
            self.take(&data);
        }
    }

    /// 等到会话 `id` 变成 `ready` 的样子，其间送来的对话也收下。
    fn until(&mut self, client: &mut Client, id: &str, ready: impl Fn(&Json) -> bool) -> Json {
        loop {
            let message = match client.events.pop_front() {
                Some(message) => message,
                None => client.next().expect("没有断开"),
            };
            let data = message.get("data").unwrap();
            match text(&message, "event") {
                "entries" => self.take(data),
                "sessions" => {
                    let mut changed = list(data, "changed").iter();
                    if let Some(found) = changed.find(|s| text(s, "id") == id && ready(s)) {
                        return found.clone();
                    }
                }
                _ => {}
            }
        }
    }

    fn answer(&self) -> String {
        (self.entries.iter().filter(|e| e.1 == "agent"))
            .map(|e| e.2.as_str())
            .collect()
    }

    /// 用户说过的，和各自的编号。
    fn asked(&self) -> Vec<(&str, &str)> {
        (self.entries.iter().filter(|e| e.1 == "user"))
            .map(|e| (e.2.as_str(), e.3.as_str()))
            .collect()
    }
}

#[test]
fn a_phone_goes_all_the_way_without_a_window() {
    let mut service = Service::new(&[
        Step::Wait("asked"),
        delta("one "),
        command("r1"),
        Step::Wait("approved"),
        delta("two "),
        Step::Wait("dropped"),
        delta("three"),
        done(),
    ]);
    let (phone, mut client, hello) = service.pair(Access::Operate);
    assert_eq!(text(&hello, "access"), "operate");
    assert!(list(&hello, "sessions").is_empty());
    // 只听回环地址：不说自己在哪里，手机才不会换成连不上的。
    assert_eq!(hello.get("addresses"), None);

    // 新建对话，发出第一条消息。
    let folder = tempfile::tempdir().unwrap();
    let start = service.start(folder.path(), r#""text":"第一个问题""#);
    let mut talk = Talk::default();
    let id = service.serve(|| {
        let options = client.ok("start.options", "{}");
        let agents = list(&options, "agents");
        let claude = agents.iter().find(|a| text(a, "id") == "claude").unwrap();
        assert_eq!(claude.get("missing").and_then(Json::as_bool), Some(false));
        let id = text(&client.ok("session.start", &start), "session").to_owned();
        talk.take(&client.ok("session.open", &format!(r#"{{"session":"{id}"}}"#)));
        assert_eq!(talk.asked().len(), 1);
        assert_eq!(talk.asked()[0].0, "第一个问题");
        id
    });

    // 收到审批，答复；再答一次不算。
    service.let_go("asked");
    service.serve(|| {
        let session = talk.until(&mut client, &id, |s| !list(s, "cards").is_empty());
        assert_eq!(text(&session, "state"), "asking");
        let card = &list(&session, "cards")[0];
        assert_eq!(text(card, "command"), "ls r1");
        let answer = |decision: &str| {
            let card = text(card, "id");
            format!(r#"{{"session":"{id}","card":"{card}","answer":{{"decision":"{decision}"}}}}"#)
        };
        client.ok("card.answer", &answer("allow"));
        assert_eq!(
            client.err("card.answer", &answer("deny")),
            "already_handled"
        );
    });
    assert!(service.shell.hub.parked().all(|s| s.approvals.is_empty()));

    // 排上第二条，刚送到就断网；断开时任务接着做。
    service.let_go("approved");
    let again = format!(r#"{{"session":"{id}","text":"第二个问题","when":"queue"}}"#);
    let sent = client.id();
    service.serve(|| {
        talk.follow(&mut client, |t| t.answer().contains("two"));
        client.send(&sent, "message.send", &again);
        client.answer(&sent).unwrap();
        client.drop_line();
    });
    service.let_go("dropped");
    service.until(|s| {
        let session = s.shell.hub.parked().next().unwrap();
        (session.entries.iter()).any(|e| e.text.contains("three"))
    });

    // 重新连上：只补缺的，没收到答复的那条照原编号再发一次，不会多问一遍。
    let mut client = service.serve(|| {
        let mut client = phone.dial();
        client.hello();
        let args = format!(
            r#"{{"session":"{id}","gen":"{}","rev":{}}}"#,
            talk.generation, talk.rev
        );
        let caught = client.ok("session.open", &args);
        assert_ne!(caught.get("reset").and_then(Json::as_bool), Some(true));
        talk.take(&caught);
        client.send(&sent, "message.send", &again);
        let reply = client.answer(&sent).unwrap();
        assert_eq!(reply.get("ok"), Some(&Json::Bool(true)));
        talk.follow(&mut client, |t| t.finished && t.asked().len() == 2);
        client
    });
    assert_eq!(talk.answer(), "one two three", "没有缺，也没有重复");
    let asked = talk.asked();
    assert_eq!(asked[1], ("第二个问题", sent.as_str()));
    let session = service.shell.hub.parked().next().unwrap();
    let said = (session.entries.iter()).filter(|e| e.kind == EntryKind::User);
    assert_eq!(said.count(), 2);

    // 撤销以后马上断开，不能再连。
    let device = service.devices().remove(0).id;
    (service.host()).phone_action(PhoneAction::Revoke(device));
    service.serve(|| {
        assert_eq!(client.bye(), "revoked");
        let hello = phone.dial().ask("hello", r#"{"protocol":3,"app":"test"}"#);
        assert_eq!(code(&hello.unwrap()), "not_paired");
    });
    assert!(service.devices().is_empty());
}

mod schedules;

#[test]
fn scheduled_chat_uses_regular_approval_and_cannot_run_twice() {
    use crate::schedule::{Error, Plan, Repeat, Schedule};
    let mut service = Service::new(&[command("scheduled")]);
    let dir = service.dir.path().to_owned();
    let mut schedule = Schedule::load(dir.join("schedules")).unwrap();
    let now = schedule.now().unwrap();
    let plan = Plan {
        name: "check".into(),
        prompt: "inspect".into(),
        project: dir,
        backend: Backend::Claude,
        mode: "default".into(),
        model: None,
        effort: None,
        repeat: Repeat::Daily,
        time: now.time,
    };
    schedule.save(None, plan, now).unwrap();
    schedule.run_now(1).unwrap();
    service.shell.hub.schedule = schedule;
    service.until(|s| s.shell.hub.parked.iter().any(|chat| chat.asking()));
    assert_eq!(service.shell.hub.schedule.run_now(1), Err(Error::Busy));
    let chats = &service.shell.hub.parked;
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].mode().as_deref(), Some("default"));
    assert_eq!(
        service.shell.hub.schedule.tasks()[0].runs[0].session,
        Some(chats[0].id)
    );
}

#[test]
fn a_device_that_may_only_read_changes_nothing() {
    let mut service = Service::new(&[command("r1")]);
    let folder = tempfile::tempdir().unwrap();
    let start = service.start(folder.path(), r#""text":"问""#);
    let (_, mut owner, _) = service.pair(Access::Operate);
    let (id, card) = service.serve(|| {
        let id = text(&owner.ok("session.start", &start), "session").to_owned();
        let session = until(&mut owner, &id, |s| !list(s, "cards").is_empty());
        (id, text(&list(&session, "cards")[0], "id").to_owned())
    });

    let (_, mut reader, hello) = service.pair(Access::Read);
    assert_eq!(list(&hello, "sessions").len(), 1, "看得到");
    service.serve(|| {
        let only = format!(r#"{{"session":"{id}"}}"#);
        reader.ok("session.open", &only);
        let answer =
            format!(r#"{{"session":"{id}","card":"{card}","answer":{{"decision":"allow"}}}}"#);
        let send = format!(r#"{{"session":"{id}","text":"问","when":"queue"}}"#);
        let mode = format!(r#"{{"session":"{id}","mode":"plan"}}"#);
        for (op, args) in [
            ("card.answer", &answer),
            ("message.send", &send),
            ("mode.set", &mode),
            ("turn.stop", &only),
            ("queue.next", &only),
            ("session.start", &start),
        ] {
            assert_eq!(reader.err(op, args), "forbidden", "{op}");
        }
    });
    assert_eq!(service.shell.hub.parked().count(), 1);
    let session = service.shell.hub.parked().next().unwrap();
    assert_eq!(session.approvals.len(), 1, "卡片还在等");
}

/// 只有能开全自动的设备开得了；撤销它以后切回来。
#[test]
fn full_auto_needs_the_access_for_it_and_ends_with_the_device() {
    const FULL: &str = "bypassPermissions";
    let mut service = Service::new(&[]);
    let folder = tempfile::tempdir().unwrap();
    let start = service.start(folder.path(), r#""text":"问""#);
    let wild = start.replace("default", FULL);
    let (_, mut operator, _) = service.pair(Access::Operate);
    let (_, mut owner, _) = service.pair(Access::FullAuto);
    service.serve(|| {
        assert_eq!(operator.err("session.start", &wild), "forbidden");
        let id = text(&operator.ok("session.start", &start), "session").to_owned();
        let set = format!(r#"{{"session":"{id}","mode":"{FULL}"}}"#);
        assert_eq!(operator.err("mode.set", &set), "forbidden");
        owner.ok("mode.set", &set);
    });
    let mode = |service: &Service| service.shell.hub.parked().next().unwrap().mode();
    assert_eq!(mode(&service).as_deref(), Some(FULL));
    let owner = service.devices().remove(1).id;
    (service.host()).phone_action(PhoneAction::Revoke(owner));
    assert_eq!(mode(&service).as_deref(), Some("default"));
}

/// 有准备命令、没人同意过的仓库，和在它的新工作树里新建对话的参数。
fn asking_for_a_tree(service: &Service) -> (PathBuf, String) {
    let repo = repo(service.dir.path());
    let start = service.start(&repo, r#""text":"Fix login","worktree":true"#);
    (repo, start)
}

/// 新建一段，等到问准备命令的卡片，返回会话和卡片。
fn setup_card(client: &mut Client, start: &str) -> (String, Json) {
    let id = text(&client.ok("session.start", start), "session").to_owned();
    let card = next_setup(client, &id, "");
    (id, card)
}

/// 会话 `id` 的下一张准备命令的卡片，不是编号为 `old` 的那张。
fn next_setup(client: &mut Client, id: &str, old: &str) -> Json {
    let session = until(client, id, |s| {
        list(s, "cards")
            .first()
            .is_some_and(|c| text(c, "id") != old)
    });
    assert_eq!(text(&session, "state"), "asking");
    let card = list(&session, "cards")[0].clone();
    assert_eq!(text(&card, "kind"), "setup");
    card
}

fn answer(id: &str, card: &Json, decision: &str) -> String {
    let card = text(card, "id");
    format!(r#"{{"session":"{id}","card":"{card}","answer":{{"decision":"{decision}"}}}}"#)
}

fn trees(repo: &Path) -> usize {
    git(repo, &["worktree", "list"]).lines().count()
}

/// 没同意过的先问：同意以前什么都不建、不启动；断线后照原编号重答，也只运行一次。
#[test]
fn a_setup_command_runs_only_after_someone_allows_it() {
    let mut service = Service::new(&[]);
    let (repo, start) = asking_for_a_tree(&service);
    let (phone, mut client, _) = service.pair(Access::FullAuto);

    // 设置还没填好时不做，也不问。
    service.shell.ready = false;
    let refused = service.serve(|| client.err("session.start", &start));
    assert_eq!(refused, "not_possible");
    assert_eq!(service.shell.hub.parked().count(), 0);
    service.shell.ready = true;

    // 全自动的会话也要问。
    let start = start.replace("default", "bypassPermissions");
    let (id, card) = service.serve(|| {
        let (id, card) = setup_card(&mut client, &start);
        assert!(!text(&card, "command").is_empty());
        assert_eq!(text(&card, "folder"), ".");
        assert!(text(&card, "repo").ends_with("repo"));
        assert_eq!(list(&card, "decisions").len(), 2, "没有「以后都允许」");
        // 等的时候可以接着发，只是排着。
        let more = format!(r#"{{"session":"{id}","text":"还有","when":"queue"}}"#);
        assert_eq!(text(&client.ok("message.send", &more), "as"), "queued");
        let forever = answer(&id, &card, "allow_remember");
        assert_eq!(client.err("card.answer", &forever), "bad_request");
        (id, card)
    });
    let waiting = service.shell.hub.parked().next().unwrap();
    assert!(waiting.chat.is_none() && waiting.dir == repo);
    assert_eq!(trees(&repo), 1);
    assert!(service.shell.approvals.approved.is_empty());

    let allow = answer(&id, &card, "allow");
    let sent = client.id();
    service.serve(|| {
        client.send(&sent, "card.answer", &allow);
        client.answer(&sent).unwrap();
        client.drop_line();
    });
    service.until(|s| s.shell.hub.parked().all(|session| session.chat.is_some()));
    service.serve(|| {
        let mut client = phone.dial();
        client.hello();
        client.send(&sent, "card.answer", &allow);
        let again = client.answer(&sent).unwrap();
        assert_eq!(again.get("ok"), Some(&Json::Bool(true)), "同一个请求");
        assert_eq!(client.err("card.answer", &allow), "already_handled");
    });
    assert_eq!(trees(&repo), 2);
    assert_eq!(service.shell.approvals.approved.len(), 1);
    let session = service.shell.hub.parked().next().unwrap();
    assert!(session.dir.join("ran").exists() && !repo.join("ran").exists());
    let said = (session.entries.iter()).filter(|e| e.kind == EntryKind::User);
    assert_eq!(said.map(|e| e.text.as_str()).next(), Some("Fix login"));

    // 同意过的内容不再问。
    service.serve(|| {
        let mut client = phone.dial();
        client.hello();
        client.ok("session.start", &start.replace("Fix login", "Next"));
    });
    assert!(service.shell.hub.parked().all(|s| s.approvals.is_empty()));
}

#[test]
fn refusing_the_setup_command_leaves_nothing() {
    let mut service = Service::new(&[]);
    let (repo, start) = asking_for_a_tree(&service);
    let (_, mut client, _) = service.pair(Access::Operate);
    let (_, mut reader, _) = service.pair(Access::Read);
    service.serve(|| {
        let (id, card) = setup_card(&mut client, &start);
        let allow = answer(&id, &card, "allow");
        assert_eq!(reader.err("card.answer", &allow), "forbidden");
        client.ok("card.answer", &answer(&id, &card, "deny"));
        // 会话没了，再答也不算。
        assert!(["already_handled", "not_found"].contains(&&*client.err("card.answer", &allow)));
    });
    service.until(|s| s.shell.hub.parked().count() == 0);

    // 停止和拒绝一样。
    service.serve(|| {
        let (id, _) = setup_card(&mut client, &start);
        client.ok("turn.stop", &format!(r#"{{"session":"{id}"}}"#));
    });
    service.until(|s| s.shell.hub.parked().count() == 0);

    // 没答就退出：没有留下记录，也没有运行过。
    service.serve(|| setup_card(&mut client, &start));
    service.host().stop();
    assert!(saved::load_saved().is_empty());
    assert_eq!(trees(&repo), 1);
    assert_eq!(git(&repo, &["branch", "--list"]).lines().count(), 1);
    assert!(service.shell.approvals.approved.is_empty());
}

/// 问着的时候命令变了：同意的不是现在这份，换一张卡片重问。
#[test]
fn a_changed_setup_command_is_asked_again() {
    let mut service = Service::new(&[]);
    let (repo, start) = asking_for_a_tree(&service);
    let (_, mut client, _) = service.pair(Access::Operate);
    let (id, card) = service.serve(|| setup_card(&mut client, &start));

    // 只改了环境变量也算。
    let command = &mut service.shell.approvals.command;
    command.env.push(("CI".into(), "1".into()));
    service.serve(|| {
        let allow = answer(&id, &card, "allow");
        assert_eq!(client.err("card.answer", &allow), "already_handled");
        let next = next_setup(&mut client, &id, text(&card, "id"));
        assert_eq!(list(&next, "env"), [Json::String("CI=1".into())]);
    });
    assert!(service.shell.approvals.approved.is_empty());

    // 答复以后、动手以前又变了，同样不运行。
    let session = service.shell.hub.parked_mut().next().unwrap();
    assert!(session.approve(alula_agent::chat::Decision::Allow));
    service.shell.approvals.command.args.push("x".into());
    service.host().settle();
    assert!(service.shell.approvals.approved.is_empty());
    assert_eq!(trees(&repo), 1);
    let session = service.shell.hub.parked().next().unwrap();
    assert!(session.asking() && session.chat.is_none());
    service.shell.approvals.command.args.clear();

    // 没有窗口、设置也没有了的时候答不了，卡片留着。
    let id_now = parse_id(&id).unwrap();
    let op = |service: &mut Service| {
        let card = service.shell.hub.parked().next().unwrap().approval_card();
        let decision = alula_agent::chat::Decision::Allow;
        let op = Op::Approve {
            card: card.unwrap(),
            decision,
        };
        service.host().op(id_now, op)
    };
    service.shell.ready = false;
    assert!(op(&mut service).is_err());
    service.shell.ready = true;
    assert!(op(&mut service).is_err(), "内容又变回去了，换卡片");
    assert!(op(&mut service).is_ok());
    service.host().settle();
    service.until(|s| s.shell.hub.parked().all(|session| session.chat.is_some()));
    assert_eq!(trees(&repo), 2);
}

/// 问着的时候会话被停掉：排着的消息不会改在项目里发出去。
#[test]
fn a_session_that_stops_while_asking_starts_nothing() {
    let mut service = Service::new(&[]);
    let (_, start) = asking_for_a_tree(&service);
    let (_, mut client, _) = service.pair(Access::Operate);
    service.serve(|| setup_card(&mut client, &start));
    let session = service.shell.hub.parked_mut().next().unwrap();
    session.stop();
    assert!(session.approvals.is_empty() && session.prep.is_none());
    assert!(session.flow.waiting_for_test().is_empty());
}

/// 没有窗口时没人在用电脑；配对由发起的一方结束，收尾不会替它作废。
#[test]
fn nobody_is_at_the_computer_and_the_code_lasts_until_it_is_withdrawn() {
    let mut service = Service::new(&[]);
    service.shell.hub.phone.touched = Some(Instant::now());
    let (_, _client, hello) = service.pair(Access::Read);
    assert_eq!(hello.get("present").and_then(Json::as_bool), Some(false));

    service.offer(Access::Read);
    for _ in 0..3 {
        service.host().settle();
        service.turn();
    }
    let left = |service: &Service| service.shell.hub.phone.server.as_ref().unwrap().pairing();
    assert!(left(&service).is_some_and(|left| left <= Duration::from_secs(5 * 60)));
    service.host().phone_action(PhoneAction::StopPairing);
    assert_eq!(left(&service), None);
}

/// 指挥派的活在工作树里做：没有窗口也建得起来，设置没填好时先等着。
#[test]
fn delegated_worktrees_are_made_without_a_window() {
    use crate::chat::lead::test_support::{lead, run};
    use alula_agent::chat::{Decision, Event as Said};

    let mut service = Service::new(&[]);
    let repo = repo(service.dir.path());
    let mut session = lead("lead");
    session.dir.clone_from(&repo);
    let args = r#"{"place":"worktree","title":"Fix login","task":"task text"}"#;
    session.apply(Said::HostToolCall {
        id: Json::String("call".into()),
        name: "delegate".into(),
        arguments: Json::parse(args).unwrap(),
    });
    // 审批里写明要运行的准备命令，答复就是同意它。
    let plan = session.tree_plan(&service.shell.settings, &service.shell.approvals);
    session.links.plan = Some(plan);
    let hub = &mut service.shell.hub;
    run(hub, &mut session);
    assert!(session.approve(Decision::Allow));
    run(hub, &mut session);
    let waiting = |service: &Service| {
        (service.shell.hub.parked()).any(|s| s.links.worker.is_some() && s.links.pending.is_some())
    };
    assert!(waiting(&service));

    service.shell.ready = false;
    service.host().settle();
    assert!(waiting(&service), "设置没填好，等着");
    assert_eq!(git(&repo, &["worktree", "list"]).lines().count(), 1);

    service.shell.ready = true;
    service.host().settle();
    assert!(!waiting(&service));
    service.until(|_| git(&repo, &["worktree", "list"]).lines().count() == 2);
    session.stop();
}

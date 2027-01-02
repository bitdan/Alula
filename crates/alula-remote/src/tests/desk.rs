//! 假的电脑：一个「界面线程」拿着服务和几段假会话，像真的调用方那样处理请求。

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use winc_config::Json;
use zeroize::Zeroizing;

use super::client::Client;
use crate::hub::{Timing, lock};
use crate::limits::{PULLS, TASK_OUTPUT};
use crate::noise::{Identity, PublicKey};
use crate::*;

/// 存在内存里。
#[derive(Default)]
pub(super) struct Memory {
    pub(super) key: Mutex<Option<Vec<u8>>>,
    pub(super) journal: Mutex<Option<String>>,
    pub(super) receipts: Mutex<Option<String>>,
    pub(super) devices: Mutex<Option<String>>,
    /// 为真时存设备列表会失败。
    pub(super) broken: Mutex<bool>,
    /// 存着的图片，和一共存过几张。
    pub(super) images: Mutex<(BTreeMap<PathBuf, Vec<u8>>, usize)>,
}

impl Storage for Memory {
    fn load_key(&self) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        Ok(lock(&self.key).clone().map(Zeroizing::new))
    }

    fn save_key(&self, key: &[u8]) -> io::Result<()> {
        *lock(&self.key) = Some(key.to_vec());
        Ok(())
    }

    fn load_journal(&self) -> Option<String> {
        lock(&self.journal).clone()
    }

    fn save_journal(&self, data: &str) {
        *lock(&self.journal) = Some(data.to_owned());
    }

    fn load_receipts(&self) -> io::Result<Option<String>> {
        Ok(lock(&self.receipts).clone())
    }

    fn save_receipts(&self, receipts: &str) -> io::Result<()> {
        if *lock(&self.broken) {
            return Err(io::Error::other("disk full"));
        }
        *lock(&self.receipts) = Some(receipts.to_owned());
        Ok(())
    }

    fn load_devices(&self) -> io::Result<Option<String>> {
        Ok(lock(&self.devices).clone())
    }

    fn save_devices(&self, devices: &str) -> io::Result<()> {
        if *lock(&self.broken) {
            return Err(io::Error::other("disk full"));
        }
        *lock(&self.devices) = Some(devices.to_owned());
        Ok(())
    }

    fn save_image(&self, jpeg: &[u8]) -> io::Result<PathBuf> {
        if *lock(&self.broken) {
            return Err(io::Error::other("disk full"));
        }
        let mut images = lock(&self.images);
        images.1 += 1;
        let file = PathBuf::from(format!("{}.jpg", images.1));
        images.0.insert(file.clone(), jpeg.to_vec());
        Ok(file)
    }

    fn drop_image(&self, image: &Path) {
        lock(&self.images).0.remove(image);
    }
}

/// 一段假对话。
#[derive(Default)]
pub(super) struct Talk {
    entries: Vec<(u64, Entry<'static>)>,
    stamp: u64,
}

pub(super) fn entry(kind: EntryKind, text: impl Into<String>) -> Entry<'static> {
    Entry {
        kind,
        text: Cow::Owned(text.into()),
        sent: None,
        tool: None,
        took: None,
        tokens: None,
        ended: None,
        revert: false,
        images: Vec::new(),
    }
}

impl Talk {
    pub(super) fn push(&mut self, entry: Entry<'static>) {
        self.stamp += 1;
        self.entries.push((self.stamp, entry));
    }

    pub(super) fn say(&mut self, text: impl Into<String>) {
        self.push(entry(EntryKind::Agent, text));
    }

    /// 改第 `at` 个条目。
    pub(super) fn edit(&mut self, at: usize, change: impl FnOnce(&mut Entry<'static>)) {
        self.stamp += 1;
        let (stamp, entry) = &mut self.entries[at];
        *stamp = self.stamp;
        change(entry);
    }

    /// 接在最后一条后面。
    pub(super) fn stream(&mut self, text: &str) {
        let last = self.entries.len() - 1;
        self.edit(last, |entry| entry.text.to_mut().push_str(text));
    }

    pub(super) fn truncate(&mut self, len: usize) {
        self.entries.truncate(len);
    }
}

impl Conversation for Talk {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn stamp(&self, at: usize) -> u64 {
        self.entries[at].0
    }

    fn entry(&self, at: usize) -> Entry<'_> {
        let entry = &self.entries[at].1;
        let tool = entry.tool.as_ref().map(|tool| Tool {
            title: Cow::Borrowed(&*tool.title),
            result: Cow::Borrowed(&*tool.result),
            state: tool.state,
            detail: Cow::Borrowed(&*tool.detail),
            format: tool.format,
            file: tool.file.clone(),
        });
        Entry {
            kind: entry.kind,
            text: Cow::Borrowed(&*entry.text),
            sent: entry.sent.as_deref().map(Cow::Borrowed),
            tool,
            took: entry.took,
            tokens: entry.tokens,
            ended: entry.ended,
            revert: entry.revert,
            images: entry.images.clone(),
        }
    }
}

fn changed(path: &str) -> ChangedFile {
    ChangedFile {
        path: path.to_owned(),
        from: None,
        change: Change::Update,
        lines: Some((1, 0)),
        guess: false,
        outside: false,
    }
}

pub(super) fn session(id: &str) -> Session {
    let mode = |id: &str, full_auto| Mode {
        id: id.to_owned(),
        name: id.to_owned(),
        full_auto,
    };
    Session {
        id: id.to_owned(),
        record: Some(format!("claude:{id}")),
        title: format!("会话 {id}"),
        agent: "claude".to_owned(),
        folder: "Winc".to_owned(),
        project: None,
        branch: None,
        state: State::Idle,
        brief: None,
        since: None,
        result_at: None,
        quiet_done: false,
        touched: 1,
        mode: "default".to_owned(),
        full_auto: false,
        modes: vec![mode("default", false), mode("auto", true)],
        model: "Opus".to_owned(),
        effort: String::new(),
        carry: vec!["codex".to_owned()],
        steer: true,
        fork: Fork::Any,
        can: vec![Can::ForkAll, Can::Pin, Can::Rename, Can::Delete],
        pinned: false,
        unread: false,
        background: false,
        pulls: None,
        queue: Vec::new(),
        held: false,
        cards: Vec::new(),
    }
}

pub(super) fn command_card(id: &str, command: impl Into<String>) -> Card {
    Card {
        id: id.to_owned(),
        what: CardKind::Command {
            command: command.into(),
            folder: "F:/project".to_owned(),
            reason: String::new(),
        },
        decisions: vec![Decision::Allow, Decision::Deny],
        remember: None,
    }
}

/// 假的应用状态，在界面线程上。
#[derive(Default)]
pub(super) struct Fake {
    pub(super) sessions: Vec<Session>,
    pub(super) talks: HashMap<String, Talk>,
    pub(super) progress: HashMap<String, Progress>,
    /// 真正做过的事。
    pub(super) done: Vec<String>,
    /// 随消息收到的图片。
    pub(super) images: Vec<PathBuf>,
    /// 为真时消息发不出去。
    pub(super) refuse: bool,
    /// 为真时请求先不处理。
    pub(super) hold: bool,
    pub(super) held: Vec<Request>,
}

impl Fake {
    pub(super) fn session(&mut self, id: &str) -> &mut Session {
        self.sessions.iter_mut().find(|s| s.id == id).unwrap()
    }

    pub(super) fn talk(&mut self, id: &str) -> &mut Talk {
        self.talks.entry(id.to_owned()).or_default()
    }

    /// 把现在的样子全告诉服务。
    pub(super) fn publish(&self, server: &Server) {
        server.set_sessions(self.sessions.clone());
        for (id, talk) in &self.talks {
            server.update(id, talk);
        }
        for session in self.sessions.iter().filter(|s| server.is_watched(&s.id)) {
            let now = self.progress.get(&session.id).cloned();
            server.set_progress(&session.id, now.unwrap_or_default());
        }
    }

    pub(super) fn handle(&mut self, server: &Server, request: Request) {
        let Request { key, call, .. } = request;
        let Some(id) = call.session().map(str::to_owned) else {
            self.done.push(format!("{call:?}"));
            let reply = match call {
                Call::Start { .. } if self.refuse => {
                    let why = Failure::new(Code::Failed, "agent is gone");
                    return server.reply(key, Err(why));
                }
                Call::Start {
                    start,
                    sent,
                    images,
                } => {
                    self.images.extend(images);
                    self.sessions.push(session("new"));
                    let mut asked = entry(EntryKind::User, start.text);
                    asked.sent = Some(sent.into());
                    self.talk("new").push(asked);
                    self.publish(server);
                    Reply::Started("new".to_owned())
                }
                Call::Folders { path } => Reply::Folders(Folders {
                    path,
                    ..Folders::default()
                }),
                _ => Reply::StartOptions(StartOptions {
                    agent: "claude".to_owned(),
                    ..StartOptions::default()
                }),
            };
            return server.reply(key, Ok(reply));
        };
        if !self.sessions.iter().any(|s| s.id == id) {
            return server.reply(key, Err(Failure::new(Code::NotFound, "gone")));
        }
        if let Call::Load { .. } = call {
            server.show(key, self.talk(&id));
            return self.publish(server);
        }
        self.done.push(format!("{call:?}"));
        let reply = match call {
            Call::Send { .. } if self.refuse => Err(Failure::new(Code::Failed, "agent is gone")),
            Call::Send {
                text, now, sent, ..
            } if self.session(&id).held && !now => {
                let sent = Some(sent);
                self.session(&id).queue.push(Queued {
                    text,
                    sent,
                    images: 0,
                });
                Ok(Reply::Sent(Sent::Held))
            }
            Call::SendNext { .. } => {
                let session = self.session(&id);
                match session.held {
                    true => {
                        let queued = session.queue.remove(0);
                        session.held = !session.queue.is_empty();
                        let mut asked = entry(EntryKind::User, queued.text);
                        asked.sent = queued.sent.map(Into::into);
                        self.talk(&id).push(asked);
                        Ok(Reply::Done)
                    }
                    false => Err(Failure::new(Code::NotPossible, "queue is not held")),
                }
            }
            Call::Send {
                text,
                now,
                sent,
                images,
                ..
            } => {
                self.images.extend(images);
                let mut asked = entry(EntryKind::User, text);
                asked.sent = Some(sent.into());
                self.talk(&id).push(asked);
                Ok(Reply::Sent(match now {
                    true => Sent::Steered,
                    false => Sent::Sent,
                }))
            }
            Call::Answer { card, .. } => {
                let cards = &mut self.session(&id).cards;
                match cards.iter().position(|c| c.id == card) {
                    Some(at) => {
                        cards.remove(at);
                        Ok(Reply::Done)
                    }
                    None => Err(Failure::new(Code::AlreadyHandled, "card is gone")),
                }
            }
            Call::SetMode { mode, .. } => {
                let session = self.session(&id);
                session.full_auto = mode == "auto";
                session.mode.clone_from(&mode);
                Ok(Reply::Mode(mode))
            }
            Call::Options { .. } => Ok(Reply::Options(ModelOptions {
                model: Some(self.session(&id).model.clone()),
                ..ModelOptions::default()
            })),
            Call::SetModel { model, .. } => {
                self.session(&id).model = model.unwrap_or_default();
                Ok(Reply::Done)
            }
            Call::Carry { agent, .. } => Ok(Reply::Started(agent)),
            Call::Fork { at, .. } => Ok(Reply::Started(match at {
                Some(at) => format!("fork{at}"),
                None => "fork".to_owned(),
            })),
            Call::Restore { record } => Ok(Reply::Started(record)),
            Call::Changes { .. } => Ok(Reply::Changes(Changes {
                files: vec![changed("a.rs")],
                ..Changes::default()
            })),
            Call::Diff { path, .. } => Ok(Reply::Diff(FileDiff {
                file: changed(&path),
                diff: Ok("+x\n".repeat(FILE_TEXT / 2)),
            })),
            Call::File { path, .. } => Ok(Reply::File(FileText {
                path,
                size: 9,
                text: Err(Unseen::Binary),
                preview: None,
                cut: false,
            })),
            Call::Output { task, .. } if task == "gone" => {
                Err(Failure::new(Code::NotFound, "no such task"))
            }
            Call::Output { task, mark, .. } => Ok(Reply::Output(TaskOutput {
                task,
                command: "npm run dev".to_owned(),
                output: "line\n".repeat(TASK_OUTPUT / 4),
                cut: false,
                unreadable: false,
                known: mark,
            })),
            Call::Pulls { .. } => {
                let pull = |number| Pull {
                    number,
                    repo: "bitdan/Alula".to_owned(),
                    url: format!("https://github.com/bitdan/Alula/pull/{number}"),
                    info: None,
                };
                let count = PULLS as u64 + 1;
                Ok(Reply::Pulls((1..=count).rev().map(pull).collect()))
            }
            Call::Finish { what, .. } => Ok(match what {
                Finish::ReadyPull | Finish::CheckTree | Finish::WritePull { .. } => {
                    Reply::Finish(Finished::Halt(Why::Changed.into()))
                }
                Finish::CreatePull { order, .. } => Reply::Finish(Finished::Pull(Pull {
                    number: 1,
                    repo: "me/app".to_owned(),
                    url: "https://github.com/me/app/pull/1".to_owned(),
                    info: Some(PullInfo {
                        title: order.title,
                        state: PullState::Draft,
                        added: 0,
                        deleted: 0,
                    }),
                })),
                Finish::PullDetail { url } => {
                    Reply::Finish(Finished::Halt(Halt::because(Why::Gh, url)))
                }
                Finish::PrepareHand { mark, .. } => Reply::Finish(Finished::Hand {
                    hand: mark,
                    text: "看这里".to_owned(),
                }),
                Finish::SendHand { .. } => Reply::Sent(Sent::Queued),
                Finish::Revert { at } => {
                    self.talk(&id).truncate(at);
                    Reply::Finish(Finished::Question(format!("第 {at} 条")))
                }
                Finish::RemoveTree { .. } => {
                    self.sessions.retain(|s| s.id != id);
                    self.publish(server);
                    Reply::Done
                }
            }),
            Call::Quota => Ok(Reply::Quota(Vec::new())),
            Call::PreviewArchived { record } => Ok(Reply::ArchivePreview(crate::ArchivePreview {
                messages: vec![(true, record)],
                more: false,
            })),
            Call::Archived => Ok(Reply::Archive(Archive {
                sessions: Vec::new(),
                more: false,
            })),
            _ => Ok(Reply::Done),
        };
        server.reply(key, reply);
        self.publish(server);
    }
}

type Job = Box<dyn FnOnce(&Server, &mut Fake) + Send>;

enum Message {
    Wake,
    Job(Job),
    Stop(Reason),
}

pub(super) struct Desk {
    pub(super) port: u16,
    pub(super) key: PublicKey,
    pub(super) storage: Arc<Memory>,
    messages: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

/// 测试不等 80 毫秒；其他时间不变，用不到。
pub(super) fn quick() -> Timing {
    Timing {
        interval: std::time::Duration::from_millis(1),
        batch_interval: std::time::Duration::from_millis(1),
        ..Timing::default()
    }
}

pub(super) fn options() -> Options {
    Options {
        port: 0,
        loopback: true,
        name: "TEST-PC".to_owned(),
        version: "0.0.0".to_owned(),
        too_large_text: "请到电脑上处理".to_owned(),
        courier: None,
        gallery: None,
    }
}

impl Desk {
    pub(super) fn new() -> Self {
        Self::with(Arc::default(), quick())
    }

    pub(super) fn with(storage: Arc<Memory>, timing: Timing) -> Self {
        Self::start(options(), storage, timing)
    }

    pub(super) fn start(options: Options, storage: Arc<Memory>, timing: Timing) -> Self {
        let (messages, inbox) = channel();
        let wake = messages.clone();
        let wake = Box::new(move || drop(wake.send(Message::Wake)));
        let server = Server::start_with(options, storage.clone(), wake, timing).unwrap();
        let port = server.port();
        let private = lock(&storage.key).clone().unwrap();
        let key = Identity::from_private(&private).unwrap().public;
        let thread = std::thread::spawn(move || {
            let mut fake = Fake::default();
            for message in inbox {
                match message {
                    Message::Wake => {
                        while let Some(request) = server.try_recv() {
                            match fake.hold && !matches!(request.call, Call::Load { .. }) {
                                true => fake.held.push(request),
                                false => fake.handle(&server, request),
                            }
                        }
                    }
                    Message::Job(job) => job(&server, &mut fake),
                    Message::Stop(reason) => return server.stop(reason),
                }
            }
        });
        Self {
            port,
            key,
            storage,
            messages,
            thread: Some(thread),
        }
    }

    /// 在界面线程上做一件事，等它做完。
    pub(super) fn run<R: Send + 'static>(
        &self,
        job: impl FnOnce(&Server, &mut Fake) -> R + Send + 'static,
    ) -> R {
        let (tx, rx) = channel();
        let job: Job = Box::new(move |server, fake| drop(tx.send(job(server, fake))));
        self.messages.send(Message::Job(job)).unwrap();
        rx.recv().expect("界面线程没有出错")
    }

    /// 改假的状态，再告诉服务。
    pub(super) fn change(&self, change: impl FnOnce(&mut Fake) + Send + 'static) {
        self.run(move |server, fake| {
            change(fake);
            fake.publish(server);
        });
    }

    pub(super) fn done(&self) -> Vec<String> {
        self.run(|_, fake| fake.done.clone())
    }

    /// 等到界面线程上的 `check` 为真：每次有动静时看一次，不靠固定的等待时间。
    pub(super) fn until(&self, check: impl Fn(&Server, &Fake) -> bool + Send + Copy + 'static) {
        let start = std::time::Instant::now();
        while !self.run(move |server, fake| check(server, fake)) {
            assert!(start.elapsed() < super::client::PATIENCE, "等得太久");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    pub(super) fn stop(mut self, reason: Reason) {
        self.messages.send(Message::Stop(reason)).unwrap();
        self.thread.take().unwrap().join().unwrap();
    }

    /// 二维码里的一次性密码。
    pub(super) fn secret(&self, access: Access) -> String {
        let link = self.run(move |server, _| server.begin_pairing(&[], access).unwrap());
        let query = link.as_str().split_once("&s=").unwrap().1;
        query.split('&').next().unwrap().to_owned()
    }

    pub(super) fn dial(&self, me: &Identity) -> Client {
        Client::dial(self.port, me, &self.key).0
    }

    /// 配对一台新设备，还没打招呼。
    pub(super) fn pair(&self, access: Access) -> (Identity, Client) {
        let me = Identity::generate().unwrap();
        let secret = self.secret(access);
        let mut client = self.dial(&me);
        let args = format!(r#"{{"secret":"{secret}","name":"平板","platform":"ios"}}"#);
        assert_eq!(
            client
                .ok("pair", &args)
                .get("access")
                .and_then(Json::as_str),
            Some(access.name())
        );
        (me, client)
    }

    /// 配对并打招呼。
    pub(super) fn join(&self, access: Access) -> (Identity, Client) {
        let (me, mut client) = self.pair(access);
        client.hello();
        (me, client)
    }

    /// 配过对的设备重新连上。
    pub(super) fn back(&self, me: &Identity) -> Client {
        let mut client = self.dial(me);
        client.hello();
        client
    }
}

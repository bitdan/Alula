//! 一个连接的线程：握手、收请求、送答复和事件。
//!
//! socket 是非阻塞的，没事做时停在 [`Poll`] 上，等 socket 能读写，或 [`Line`] 叫醒。要送的一次只准备
//! 一条，写完再看现在差什么，所以慢的连接不占内存，也不影响别的线程。
//!
//! 写不动时才等它能写，平时只等它能读：没东西要写的 socket 总是能写的，Windows 上每次读空都会因此马上被
//! 叫醒，线程就一直空转。

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::net::{Shutdown, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mio::net::TcpStream;
use mio::{Events, Interest, Poll, Token};
use tungstenite::handshake::HandshakeError;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::StatusCode;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Bytes, Error, Message, WebSocket};

use crate::device::encode_key;
use crate::hub::{Handled, Hub, Line, Note, Opening, Reason, View};
use crate::limits::*;
use crate::message::{Code, Failure, Incoming, Op, event, failure, parse, success, unsupported};
use crate::mirror::Batch;
use crate::noise::{Channel, PublicKey};
use crate::transfer::{Seen, news};
use crate::write::Object;

/// socket 的标记。
pub(crate) const SOCKET: Token = Token(0);
/// 叫醒的标记，建 [`Line`] 时用。
pub(crate) const WAKE: Token = Token(1);

/// 升级的时候最多等这么久就再试一次：只等能读，万一是写不动就靠它。
const UPGRADE_TICK: Duration = Duration::from_millis(250);

/// 连接结束了：断开、超时或对方不守约定。都不用告诉谁。
pub(crate) struct Ended;

pub(crate) type Step<T = ()> = Result<T, Ended>;

/// 要不要等。
#[derive(PartialEq, Eq)]
enum Next {
    /// 还有能做的。
    Go,
    /// 没有了，等 socket 或叫醒。
    Wait,
}

/// 握手到了哪一步。
enum Stage {
    /// 等第一条握手消息。
    Handshake,
    /// 握手完了，但对方可能只是重放了以前的消息：什么都不做，等第一条能解密的。
    Unproven(Channel, PublicKey),
    /// 对方有那把私钥。
    Proven(Channel, PublicKey),
}

struct Conn<'a> {
    hub: &'a Hub,
    line: &'a Line,
    id: u64,
    poll: Poll,
    events: Events,
    ws: WebSocket<TcpStream>,
    stage: Stage,
    paired: bool,
    greeted: bool,
    capabilities: crate::codec::Capabilities,
    encoded: Option<Vec<u8>>,
    read_first: bool,
    transfer_turn: bool,
    next_transfer: Instant,
    /// App 在后台：多等一会儿再断开。
    background: bool,
    /// 配对输错的次数。
    wrong: u32,
    view: View,
    /// 刚打过招呼，还没说给互传那一边：App 会不会互传。
    introduce: Option<bool>,
    /// 互传的记录告诉它到哪里了；App 不会互传时没有。
    transfers: Option<Seen>,
    opening: HashMap<String, Opening>,
    /// 还没答复的请求个数。
    in_flight: usize,
    /// 要送的 JSON，和第一条已经送了多少字节。
    out: VecDeque<String>,
    sent: usize,
    /// 已经取来、还没写成 JSON 的变化。
    batches: VecDeque<(String, Batch)>,
    started: Instant,
    /// 最近一次收到消息，或写不动以后又写动了。只是写进了系统缓冲区不算：对方断网了也写得进去。
    alive: Instant,
    /// 上次写的时候对方收得慢，没写完。
    blocked: bool,
    /// 登记的是等能写，不是等能读。
    writable: bool,
    /// 最早什么时候能再送事件。
    next_event: Option<Instant>,
    /// 正在断开：最晚等到什么时候，有没有发过关闭帧。
    closing: Option<(Instant, bool)>,
    /// `out` 的最后一条在告诉对方已经撤销。
    told: bool,
}

/// 处理一个连接，直到它断开。
pub(crate) fn run(hub: &Hub, stream: TcpStream, line: &Arc<Line>, poll: Poll, id: u64) {
    /// 不管怎么结束都要注销。
    struct Leave<'a>(&'a Hub, u64);
    impl Drop for Leave<'_> {
        fn drop(&mut self) {
            self.0.leave(self.1);
        }
    }
    let _leave = Leave(hub, id);
    let files = Cell::new(false);
    let _ = connect(hub, stream, line, poll, id, &files).and_then(|mut conn| {
        if files.get() {
            let Conn {
                poll, events, ws, ..
            } = conn;
            return crate::carry::run(hub, line, id, poll, events, ws);
        }
        let ended = conn.run();
        let _ = conn.ws.get_ref().shutdown(Shutdown::Both);
        ended
    });
}

/// 升级请求的 `Origin` 能不能接受：没有，或者就是所连的地址。
///
/// 浏览器一定会带 `Origin`，网页改不掉。React Native 在安卓上也会自动带上，内容是所连的地址，App 去不掉，
/// 所以和 `Host` 相同的要放行。同时要求 `Host` 是 IP：网页可以让自己的域名解析到这台电脑，那时两个头
/// 也相同；而用 IP 打开的网页只能是这个服务自己的，它不提供网页。
fn origin_allowed(request: &Request) -> bool {
    let only = |name| {
        let mut values = request.headers().get_all(name).iter();
        values.next().filter(|_| values.next().is_none())
    };
    if !request.headers().contains_key("origin") {
        return true;
    }
    let (Some(origin), Some(host)) = (only("origin"), only("host")) else {
        return false;
    };
    let (Ok(origin), Ok(host)) = (origin.to_str(), host.to_str()) else {
        return false;
    };
    origin.strip_prefix("http://") == Some(host) && host.parse::<SocketAddr>().is_ok()
}

/// 升级请求能不能接受。走的是文件的路径时把 `files` 设成真，那只在支持互传或取图时有。
fn check(
    hub: &Hub,
    files: &Cell<bool>,
    request: &Request,
    response: Response,
) -> Result<Response, ErrorResponse> {
    let refuse = |status| {
        let mut refused = ErrorResponse::new(None);
        *refused.status_mut() = status;
        Err(refused)
    };
    if !origin_allowed(request) {
        return refuse(StatusCode::FORBIDDEN);
    }
    match request.uri().path() {
        PATH => {}
        FILES_PATH if hub.courier.is_some() || hub.gallery.is_some() => files.set(true),
        _ => return refuse(StatusCode::NOT_FOUND),
    }
    Ok(response)
}

pub(crate) fn wait(poll: &mut Poll, events: &mut Events, until: Instant) -> Step {
    let left = until.saturating_duration_since(Instant::now());
    match poll.poll(events, Some(left)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::Interrupted => Ok(()),
        Err(_) => Err(Ended),
    }
}

/// WebSocket 的升级。
fn connect<'a>(
    hub: &'a Hub,
    mut stream: TcpStream,
    line: &'a Line,
    mut poll: Poll,
    id: u64,
    files: &Cell<bool>,
) -> Step<Conn<'a>> {
    let started = Instant::now();
    let _ = stream.set_nodelay(true);
    let readable = Interest::READABLE;
    (poll.registry().register(&mut stream, SOCKET, readable)).map_err(|_| Ended)?;
    let mut events = Events::with_capacity(8);
    let config = WebSocketConfig::default()
        .max_message_size(Some(NOISE_MESSAGE))
        .max_frame_size(Some(NOISE_MESSAGE));
    let check = |request: &Request, response| check(hub, files, request, response);
    let mut attempt = tungstenite::accept_hdr_with_config(stream, check, Some(config));
    let ws = loop {
        match attempt {
            Ok(ws) => break ws,
            Err(HandshakeError::Failure(_)) => return Err(Ended),
            Err(HandshakeError::Interrupted(half)) => {
                if hub.stopping().is_some() || started.elapsed() >= hub.timing.handshake {
                    return Err(Ended);
                }
                let until = started + hub.timing.handshake;
                let until = until.min(Instant::now() + UPGRADE_TICK);
                wait(&mut poll, &mut events, until)?;
                attempt = half.handshake();
            }
        }
    };
    Ok(Conn {
        hub,
        line,
        id,
        poll,
        events,
        ws,
        stage: Stage::Handshake,
        paired: false,
        greeted: false,
        capabilities: crate::codec::Capabilities::negotiate(None),
        encoded: None,
        read_first: false,
        transfer_turn: false,
        next_transfer: started,
        background: false,
        wrong: 0,
        view: View::default(),
        introduce: None,
        transfers: None,
        opening: HashMap::new(),
        in_flight: 0,
        out: VecDeque::new(),
        sent: 0,
        batches: VecDeque::new(),
        started,
        alive: started,
        blocked: false,
        writable: false,
        next_event: None,
        closing: None,
        told: false,
    })
}

impl Conn<'_> {
    fn run(&mut self) -> Step {
        loop {
            for note in self.line.notes() {
                self.note(note)?;
            }
            let next = match self.pump()? {
                // 上一条没写完：不读新的，也不看有什么变化。
                Next::Wait => Next::Wait,
                Next::Go if self.closing.is_some() => self.close()?,
                Next::Go => self.work()?,
            };
            if next == Next::Wait {
                let until = self.deadline()?;
                self.expect()?;
                #[cfg(test)]
                self.hub
                    .waits
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                wait(&mut self.poll, &mut self.events, until)?;
            }
        }
    }

    /// 写不动时等能写，这时不读新的；平时等能读。
    fn expect(&mut self) -> Step {
        if self.writable == self.blocked {
            return Ok(());
        }
        self.writable = self.blocked;
        let interest = match self.writable {
            true => Interest::WRITABLE,
            false => Interest::READABLE,
        };
        let stream = self.ws.get_mut();
        (self.poll.registry().reregister(stream, SOCKET, interest)).map_err(|_| Ended)
    }

    /// 最晚什么时候要醒来；已经超时的返回 [`Ended`]。
    fn deadline(&self) -> Step<Instant> {
        let now = Instant::now();
        let timing = &self.hub.timing;
        let idle = match self.background {
            true => timing.background,
            false => timing.idle,
        };
        let mut limit = self.alive + idle;
        if !matches!(self.stage, Stage::Proven(..)) {
            limit = limit.min(self.started + timing.handshake);
        } else if !self.paired {
            limit = limit.min(self.started + timing.unpaired);
        }
        if let Some((until, _)) = self.closing {
            limit = limit.min(until);
        }
        if now >= limit {
            return Err(Ended);
        }
        let moved = self.transfers.is_some() && self.line.is_moved();
        if self.greeted
            && !self.blocked
            && self.closing.is_none()
            && self.out.is_empty()
            && self.encoded.is_none()
        {
            if self.line.is_marked() {
                limit = limit.min(if self.line.is_urgent() {
                    now
                } else {
                    self.next_event.unwrap_or(now)
                });
            }
            if moved {
                limit = limit.min(self.next_transfer);
            }
        }
        Ok(limit)
    }

    // ---- 送出 ----

    /// 尽量送出排好的。都送完了返回 [`Next::Go`]。
    fn pump(&mut self) -> Step<Next> {
        loop {
            match self.ws.flush() {
                Ok(()) => {}
                Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                    self.blocked = true;
                    return Ok(Next::Wait);
                }
                Err(_) => return Err(Ended),
            }
            if std::mem::take(&mut self.blocked) {
                self.alive = Instant::now();
            }
            if self.encoded.is_none()
                && self.sent == 0
                && let Some(frame) = self
                    .out
                    .front()
                    .and_then(|json| self.capabilities.json_frame(json))
            {
                self.out.pop_front();
                self.encoded = Some(frame);
            }
            let Some(body) = self
                .encoded
                .as_deref()
                .or_else(|| self.out.front().map(String::as_bytes))
            else {
                return Ok(Next::Go);
            };
            let (Stage::Unproven(channel, _) | Stage::Proven(channel, _)) = &mut self.stage else {
                return Err(Ended);
            };
            let (sealed, next) = (channel.seal(body, self.sent)).map_err(|_| Ended)?;
            match next {
                Some(at) => self.sent = at,
                None => {
                    self.sent = 0;
                    if self.encoded.take().is_none() {
                        self.out.pop_front();
                    }
                }
            }
            self.write(sealed)?;
        }
    }

    /// 交给 WebSocket。上一条已经写完，缓冲区放得下，不会真的去写。
    fn write(&mut self, bytes: Vec<u8>) -> Step {
        match self.ws.write(Message::Binary(Bytes::from(bytes))) {
            Ok(()) => Ok(()),
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            Err(_) => Err(Ended),
        }
    }

    fn push(&mut self, json: String) {
        debug_assert!(
            json.len() <= COMPUTER_MESSAGE,
            "一条消息太长：{}",
            json.len()
        );
        self.out.push_back(json);
    }

    // ---- 断开 ----

    /// 说完已经排好的和 `bye`（没有原因时不说）就断开。
    fn finish(&mut self, bye: Option<Reason>) {
        if self.closing.is_some() {
            return;
        }
        self.closing = Some((Instant::now() + self.hub.timing.close, false));
        self.batches.clear();
        if let Some(reason) = bye
            && matches!(self.stage, Stage::Proven(..))
        {
            let data = Object::new().text("reason", reason.name()).done();
            self.push(event("bye", &data));
            self.told = reason == Reason::Revoked;
        }
    }

    /// 等对方也关上：马上关的话，没读完的数据会让对方收不到最后几条。
    fn close(&mut self) -> Step<Next> {
        if let Some((_, said @ false)) = &mut self.closing {
            *said = true;
            let _ = self.ws.close(None);
            return Ok(Next::Go);
        }
        match self.ws.read() {
            Ok(_) => Ok(Next::Go),
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(Next::Wait),
            Err(_) => Err(Ended),
        }
    }

    // ---- 收到别的线程的 ----

    fn note(&mut self, note: Note) -> Step {
        match note {
            Note::Bye(Reason::Revoked) => {
                // 还没送的内容不能再给它。送了一半的收不回来，也就没法再说 `bye`。
                // 这里可能已经先发现撤销了：排好的那句原因留着，已经送走的话这时是空的。
                let why = self.out.pop_back().filter(|_| self.told);
                self.out.clear();
                self.encoded = None;
                if self.sent > 0 {
                    return Err(Ended);
                }
                self.out.extend(why);
                self.finish(Some(Reason::Revoked));
            }
            Note::Bye(reason) => {
                // 送了一半的先送完，其余的不送了。
                if self.sent == 0 {
                    self.encoded = None;
                }
                self.out
                    .truncate(usize::from(self.sent > 0 && self.encoded.is_none()));
                self.finish(Some(reason));
            }
            _ if self.closing.is_some() => {}
            Note::Reply(json) => {
                self.in_flight = self.in_flight.saturating_sub(1);
                self.push(json);
            }
            Note::Event(json) if self.greeted => self.push(json),
            Note::Event(_) => {}
            Note::Loaded(id, result) => {
                self.in_flight = self.in_flight.saturating_sub(1);
                let Some(opening) = self.opening.remove(&id) else {
                    return Ok(());
                };
                let reply = match result {
                    Ok(()) => {
                        let Stage::Proven(_, key) = &self.stage else {
                            return Err(Ended);
                        };
                        (self.hub).open(self.id, key, &id, opening, &mut self.view)
                    }
                    Err(why) => {
                        self.hub.open_failed(self.id, &opening.session);
                        Some(failure(&id, &why))
                    }
                };
                match reply {
                    Some(reply) => self.push(reply),
                    // 已经撤销，`bye` 就在路上。
                    None => self.finish(Some(Reason::Revoked)),
                }
            }
        }
        Ok(())
    }

    // ---- 收到 App 的 ----

    /// 排好的都送完了：送变化，或读下一条。
    fn work(&mut self) -> Step<Next> {
        if !self.batches.is_empty() {
            self.queue_entries();
            return Ok(Next::Go);
        }
        let now = Instant::now();
        // Give incoming commands a turn even when both event sources are busy.
        if std::mem::take(&mut self.read_first) && self.read_request(now)? == Next::Go {
            return Ok(Next::Go);
        }
        let dirty = self.greeted && self.line.is_marked();
        if dirty && self.next_event.is_none() {
            self.next_event = Some(now + self.hub.timing.batch_interval);
        }
        let due = dirty && (self.line.is_urgent() || self.next_event.is_none_or(|at| now >= at));
        // 上一轮已写完才取最新状态，慢连接不积压过期地址和在线状态。
        if self.greeted && !due {
            let latest = self.line.take_latest();
            self.out.extend(latest.present);
            self.out.extend(latest.addresses);
            if !self.out.is_empty() {
                self.read_first = true;
                return Ok(Next::Go);
            }
        }
        // Give transfer notifications a turn between sustained stream updates.
        if (!due || self.introduce.is_some() || (self.transfer_turn && !self.line.is_urgent()))
            && self.work_transfers(now)?
        {
            self.transfer_turn = false;
            return Ok(Next::Go);
        }
        if due {
            let Stage::Proven(_, key) = &self.stage else {
                return Err(Ended);
            };
            match (self.hub).changes(self.id, key, self.line, &mut self.view) {
                Some(changes) => {
                    self.transfer_turn = true;
                    self.batches = changes.entries.into();
                    if let Some(data) = changes.sessions {
                        self.push(event("sessions", &data));
                    }
                    for data in changes.progress {
                        self.push(event("progress", &data));
                    }
                    self.queue_entries();
                    self.next_event = None;
                    if self.encoded.is_some() || !self.out.is_empty() || !self.batches.is_empty() {
                        self.read_first = true;
                    }
                }
                None => self.finish(Some(Reason::Revoked)),
            }
            return Ok(Next::Go);
        }
        self.read_request(now)
    }

    fn queue_entries(&mut self) {
        let mut bytes = self.out.iter().map(String::len).sum::<usize>();
        while self.out.len() < crate::batch::COUNT && bytes < SEGMENT_BODY {
            let Some((session, batch)) = self.batches.pop_front() else {
                break;
            };
            if self.view.open.contains_key(&session) {
                if self.capabilities.append
                    && self.out.is_empty()
                    && self.batches.is_empty()
                    && let Some(frame) = batch.protobuf(&session)
                {
                    self.encoded = Some(self.capabilities.append_frame(frame));
                    return;
                }
                let json = event("entries", &batch.event(&session));
                bytes += json.len();
                self.push(json);
            }
        }
        crate::batch::pack(&mut self.out, self.capabilities.batch);
    }

    fn read_request(&mut self, now: Instant) -> Step<Next> {
        if self.in_flight >= MAX_IN_FLIGHT {
            return Ok(Next::Wait);
        }
        match self.ws.read() {
            Ok(Message::Binary(bytes)) => {
                self.alive = now;
                self.receive(&bytes)?;
            }
            Ok(Message::Ping(_) | Message::Pong(_)) => self.alive = now,
            // 对方要关：把回应送出去就行。
            Ok(Message::Close(_)) => self.closing = Some((now + self.hub.timing.close, true)),
            // 只用二进制消息。
            Ok(Message::Text(_) | Message::Frame(_)) => return Err(Ended),
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => return Ok(Next::Wait),
            Err(_) => return Err(Ended),
        }
        Ok(Next::Go)
    }

    /// 说给互传那一边，或者送互传的变化。返回做了没有。
    fn work_transfers(&mut self, now: Instant) -> Step<bool> {
        let (Some(courier), Stage::Proven(_, key)) = (&self.hub.courier, &self.stage) else {
            return Ok(false);
        };
        let device = encode_key(key);
        if let Some(able) = self.introduce.take() {
            let seen = courier.hello(&device, able);
            self.transfers = able.then_some(seen);
            self.line.mark_moved();
            self.hub.check_transfers(device);
            return Ok(true);
        }
        let Some(seen) = &mut self.transfers else {
            return Ok(false);
        };
        if now < self.next_transfer || !self.line.take_moved() {
            return Ok(false);
        }
        let items = courier.changes(&device, seen);
        if !items.is_empty() {
            // 可能还有没给完的。
            self.line.mark_moved();
            self.push(event("transfers", &news(&items)));
            self.next_transfer = now + self.hub.timing.interval;
            self.read_first = true;
        }
        Ok(true)
    }

    fn receive(&mut self, bytes: &[u8]) -> Step {
        let limit = match self.paired {
            true => APP_MESSAGE,
            false => UNPAIRED_MESSAGE,
        };
        let (message, key) = match &mut self.stage {
            Stage::Handshake => {
                let (reply, channel, key) =
                    (self.hub.identity.respond(bytes)).map_err(|_| Ended)?;
                self.stage = Stage::Unproven(channel, key);
                return self.write(reply);
            }
            Stage::Unproven(channel, key) => {
                // 上限按配没配过对算，解密以前也要先查：只是查，没有告诉对方什么。
                let limit = match self.hub.is_paired(key) {
                    true => APP_MESSAGE,
                    false => UNPAIRED_MESSAGE,
                };
                let message = channel.open(bytes, limit).map_err(|_| Ended)?;
                let key = *key;
                let stage = std::mem::replace(&mut self.stage, Stage::Handshake);
                if let Stage::Unproven(channel, key) = stage {
                    self.stage = Stage::Proven(channel, key);
                }
                self.paired = self.hub.identify(self.id, key);
                (message, key)
            }
            Stage::Proven(channel, key) => (channel.open(bytes, limit).map_err(|_| Ended)?, *key),
        };
        match message.as_deref().map(parse) {
            Some(Incoming::Request(id, op)) => self.request(&key, id, op),
            Some(Incoming::Garbage) => return Err(Ended),
            Some(Incoming::Ignored) | None => {}
        }
        Ok(())
    }

    fn request(&mut self, key: &PublicKey, id: String, op: Result<Op, Failure>) {
        // 撤销以后，这个连接上什么都不能再做。
        self.paired = self.hub.is_paired(key);
        if !self.paired && !matches!(op, Ok(Op::Pair { .. })) {
            let why = Failure::new(Code::NotPaired, "unknown device");
            self.push(failure(&id, &why));
            self.told = true;
            return self.finish(None);
        }
        let op = match op {
            Ok(op) => op,
            Err(why) => return self.push(failure(&id, &why)),
        };
        match op {
            Op::Pair {
                secret,
                name,
                platform,
            } => match self.hub.pair(key, secret.as_ref(), &name, &platform) {
                Ok(access) => {
                    self.paired = true;
                    let data = Object::new().text("access", access.name()).done();
                    self.push(success(&id, &data));
                }
                Err(why) => {
                    self.push(failure(&id, &why));
                    self.wrong += 1;
                    if self.wrong >= PAIRING_TRIES {
                        self.finish(None);
                    }
                }
            },
            Op::Hello { protocol, .. } if protocol != u64::from(crate::PROTOCOL) => {
                self.push(unsupported(&id));
            }
            Op::Hello {
                address,
                transfer,
                capabilities,
                ..
            } => match (self.hub).hello(
                self.id,
                key,
                address.as_deref(),
                capabilities,
                &mut self.view,
            ) {
                Some(data) => {
                    self.greeted = true;
                    self.capabilities = capabilities;
                    self.introduce = Some(transfer);
                    // The peer cannot use negotiated codecs until it receives hello.
                    self.encoded = Some(success(&id, &data).into_bytes());
                }
                None => self.finish(Some(Reason::Revoked)),
            },
            _ if !self.greeted => {
                let why = Failure::new(Code::BadRequest, "say hello first");
                self.push(failure(&id, &why));
            }
            op => self.command(key, id, op),
        }
    }

    fn command(&mut self, key: &PublicKey, id: String, op: Op) {
        let op = match op {
            Op::Media(_) => {
                let why = Failure::new(Code::BadRequest, "use a file connection");
                return self.push(failure(&id, &why));
            }
            Op::Transfer(ask) => {
                return match self.hub.ask_transfer(self.id, *key, id, ask) {
                    Some(Handled::Reply(reply)) => self.push(reply),
                    Some(Handled::Wait) => self.in_flight += 1,
                    None => self.finish(Some(Reason::Revoked)),
                };
            }
            op => op,
        };
        match &op {
            Op::Open {
                session,
                since,
                progress,
            } => {
                if self.opening.contains_key(&id) {
                    // 同一个编号还没答复：不用再开一次。
                    return;
                }
                let opening = Opening {
                    session: session.clone(),
                    since: since.clone(),
                    progress: *progress,
                    listen: true,
                };
                self.opening.insert(id.clone(), opening);
            }
            Op::Ping { background } => self.background = *background,
            Op::Close { session } => {
                for opening in self.opening.values_mut() {
                    opening.listen &= opening.session != *session;
                }
            }
            _ => {}
        }
        let opens = matches!(op, Op::Open { .. });
        match (self.hub).handle(self.id, key, &id, op, &mut self.view) {
            Some(Handled::Reply(json)) => {
                if opens {
                    self.opening.remove(&id);
                }
                self.push(json);
            }
            Some(Handled::Wait) => self.in_flight += 1,
            None => self.finish(Some(Reason::Revoked)),
        }
    }
}

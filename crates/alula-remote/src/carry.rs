//! 文件的连接（约定第 12 节）：和对话的连接一样握手、一样认设备，只传文件的内容。
//!
//! 单独一个线程、单独一个 socket，读写磁盘也在这里，对话的连接不等它。一条连接可以一个接一个传许多文件，同一时刻只有
//! 一个。
//!
//! 流量控制：收方说自己有了开头的多少字节，发方没得到确认的不超过 [`TRANSFER_WINDOW`]。电脑收得慢时不读 socket，对方
//! 自然写不动；窗口是给手机的：手机上的 WebSocket 库会把写不出去的都攒在内存里。

use std::io::ErrorKind;
use std::net::Shutdown;
use std::sync::Arc;
use std::time::Instant;

use mio::net::TcpStream;
use mio::{Events, Interest, Poll};
use tungstenite::{Bytes, Error, Message, WebSocket};

use crate::conn::{Ended, SOCKET, Step, wait};
use crate::device::encode_key;
use crate::hub::{Hub, Line, Note, Reason};
use crate::limits::*;
use crate::message::{Code, Failure, Incoming as Parsed, Op, bad, event, failure, parse, success};
use crate::noise::{Channel, Frame, PublicKey};
use crate::transfer::{Ask, Courier, Incoming, Item, Outgoing, answer, news};
use crate::write::Object;

/// 正在传的文件。
enum Task {
    None,
    /// 收，和上次说到了多少。
    In(Box<dyn Incoming>, u64),
    Out(Sending),
}

/// 正在送的文件。
struct Sending {
    source: Box<dyn Outgoing>,
    /// 送到了哪里，对方确认到了哪里。
    sent: u64,
    acked: u64,
    /// 读完了，等对方核对。
    ended: bool,
}

struct Wire<'a> {
    hub: &'a Hub,
    line: &'a Line,
    poll: Poll,
    events: Events,
    ws: WebSocket<TcpStream>,
    /// 最近一次收到东西，或写不动以后又写动了。
    alive: Instant,
    blocked: bool,
    /// 登记的是等能写，不是等能读。
    writable: bool,
}

/// 处理一条文件的连接，直到它断开。
pub(crate) fn run(
    hub: &Hub,
    line: &Arc<Line>,
    id: u64,
    poll: Poll,
    events: Events,
    ws: WebSocket<TcpStream>,
) -> Step {
    let mut wire = Wire {
        hub,
        line,
        poll,
        events,
        ws,
        alive: Instant::now(),
        blocked: false,
        writable: false,
    };
    let ended = serve(&mut wire, id);
    let _ = wire.ws.get_ref().shutdown(Shutdown::Both);
    ended
}

fn serve(wire: &mut Wire<'_>, id: u64) -> Step {
    let hub = wire.hub;
    let Some(courier) = hub.courier.as_deref() else {
        return Err(Ended);
    };
    let until = Instant::now() + hub.timing.handshake;
    let first = wire.wait_for(until)?;
    let (reply, mut channel, key) = hub.identity.respond(&first).map_err(|_| Ended)?;
    wire.write(reply)?;
    // 第一条握手消息可以是重放的：能解密下一条才算数。
    let sealed = wire.wait_for(until)?;
    let frame = (channel.open_frame(&sealed, FILES_MESSAGE)).map_err(|_| Ended)?;
    let mut carry = Carry {
        wire,
        courier,
        channel,
        key,
        device: encode_key(&key),
        task: Task::None,
        buffer: vec![0; SEGMENT_BODY + 1],
    };
    if !hub.carry(id, key) {
        if let Frame::Json(Some(json)) = frame
            && let Parsed::Request(id, _) = parse(&json)
        {
            let why = Failure::new(Code::NotPaired, "unknown device");
            carry.say(&failure(&id, &why))?;
        }
        return carry.close();
    }
    carry.frame(frame)?;
    carry.run()
}

impl Wire<'_> {
    /// 握手时等一条消息；说了要断开就不等了。
    fn wait_for(&mut self, until: Instant) -> Step<Bytes> {
        loop {
            if self.hub.stopping().is_some() || Instant::now() >= until {
                return Err(Ended);
            }
            if self.flush()?
                && let Some(bytes) = self.read()?
            {
                return Ok(bytes);
            }
            self.pause(until)?;
        }
    }

    /// 写完了没有。
    fn flush(&mut self) -> Step<bool> {
        match self.ws.flush() {
            Ok(()) => {
                if std::mem::take(&mut self.blocked) {
                    self.alive = Instant::now();
                }
                Ok(true)
            }
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                self.blocked = true;
                Ok(false)
            }
            Err(_) => Err(Ended),
        }
    }

    /// 交给 WebSocket，写不动时留在它的缓冲区里，由 [`Wire::flush`] 送完。
    fn write(&mut self, bytes: Vec<u8>) -> Step {
        match self.ws.write(Message::Binary(Bytes::from(bytes))) {
            Ok(()) => Ok(()),
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            Err(_) => Err(Ended),
        }
    }

    /// 下一条消息；还没有时为 `None`。
    fn read(&mut self) -> Step<Option<Bytes>> {
        loop {
            match self.ws.read() {
                Ok(Message::Binary(bytes)) => {
                    self.alive = Instant::now();
                    return Ok(Some(bytes));
                }
                Ok(Message::Ping(_) | Message::Pong(_)) => self.alive = Instant::now(),
                Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => return Ok(None),
                Ok(_) | Err(_) => return Err(Ended),
            }
        }
    }

    /// 停下来，等 socket 或叫醒，最晚到 `until`。
    fn pause(&mut self, until: Instant) -> Step {
        if self.writable != self.blocked {
            self.writable = self.blocked;
            let interest = match self.writable {
                true => Interest::WRITABLE,
                false => Interest::READABLE,
            };
            let stream = self.ws.get_mut();
            (self.poll.registry().reregister(stream, SOCKET, interest)).map_err(|_| Ended)?;
        }
        wait(&mut self.poll, &mut self.events, until)
    }
}

struct Carry<'a, 'w> {
    wire: &'a mut Wire<'w>,
    courier: &'w dyn Courier,
    channel: Channel,
    key: PublicKey,
    device: String,
    task: Task,
    /// 读文件用的，第一个字节留给标志。
    buffer: Vec<u8>,
}

impl Carry<'_, '_> {
    fn run(&mut self) -> Step {
        loop {
            for note in self.wire.line.notes() {
                if let Note::Bye(reason) = note {
                    return self.bye(reason);
                }
            }
            if self.wire.line.take_moved() {
                self.look()?;
            }
            // 上一条没写完时不读新的，也不读文件。
            if self.wire.flush()? {
                if let Some(bytes) = self.wire.read()? {
                    let frame = self.channel.open_frame(&bytes, FILES_MESSAGE);
                    self.frame(frame.map_err(|_| Ended)?)?;
                    continue;
                }
                if self.send_some()? {
                    continue;
                }
            }
            let until = self.wire.alive + self.wire.hub.timing.idle;
            if Instant::now() >= until {
                return Err(Ended);
            }
            self.wire.pause(until)?;
        }
    }

    fn say(&mut self, json: &str) -> Step {
        let mut from = Some(0);
        while let Some(at) = from {
            let (sealed, next) = (self.channel.seal(json.as_bytes(), at)).map_err(|_| Ended)?;
            self.wire.write(sealed)?;
            from = next;
        }
        Ok(())
    }

    fn bye(&mut self, reason: Reason) -> Step {
        // 先放开文件：断开以前要等对方，这时可能已经在另一条连接上接着传。
        self.task = Task::None;
        let data = Object::new().text("reason", reason.name()).done();
        self.say(&event("bye", &data))?;
        self.close()
    }

    /// 等对方也关上，见 `Conn::close`。
    fn close(&mut self) -> Step {
        let until = Instant::now() + self.wire.hub.timing.close;
        let _ = self.wire.ws.close(None);
        while Instant::now() < until {
            if self.wire.flush()? {
                while self.wire.read()?.is_some() {}
            }
            self.wire.pause(until)?;
        }
        Err(Ended)
    }

    /// 这个文件的事完了：告诉对方结果。
    fn end(&mut self, item: Item) -> Step {
        self.task = Task::None;
        self.say(&event("transfers", &news(&[item])))
    }

    /// 记录有变化：正在传的可能被取消了，或者对方在另一条连接上说收好了。
    fn look(&mut self) -> Step {
        let over = match &mut self.task {
            Task::None => None,
            Task::In(file, _) => file.over(),
            Task::Out(sending) => sending.source.over(),
        };
        over.map_or(Ok(()), |item| self.end(item))
    }

    /// 窗口里还有地方就送一段。返回做了没有。
    fn send_some(&mut self) -> Step<bool> {
        let Task::Out(sending) = &mut self.task else {
            return Ok(false);
        };
        let room = TRANSFER_WINDOW.saturating_sub(sending.sent - sending.acked);
        if sending.ended || room == 0 {
            return Ok(false);
        }
        let most = SEGMENT_BODY.min(usize::try_from(room).unwrap_or(SEGMENT_BODY));
        match sending.source.read(&mut self.buffer[1..=most]) {
            Ok(0) => sending.ended = true,
            Ok(len) => {
                sending.sent += len as u64;
                let sealed = self.channel.seal_bytes(&mut self.buffer[..=len]);
                self.wire.write(sealed.map_err(|_| Ended)?)?;
            }
            Err(item) => self.end(*item)?,
        }
        Ok(true)
    }

    fn frame(&mut self, frame: Frame) -> Step {
        match frame {
            Frame::Json(None) => Ok(()),
            Frame::Json(Some(json)) => match parse(&json) {
                Parsed::Request(id, op) => self.request(&id, op),
                Parsed::Ignored => Ok(()),
                Parsed::Garbage => Err(Ended),
            },
            Frame::Have(have) => {
                if let Task::Out(sending) = &mut self.task {
                    // 说得比送出去的还多，两边已经对不上了。
                    if have > sending.sent {
                        return Err(Ended);
                    }
                    if have > sending.acked {
                        sending.acked = have;
                        sending.source.acked(have);
                    }
                }
                Ok(())
            }
            // 没在收：刚取消或没收成，路上的还没停。
            Frame::Bytes(bytes) => match &self.task {
                Task::In(..) => self.take(&bytes[1..]),
                _ => Ok(()),
            },
        }
    }

    fn take(&mut self, bytes: &[u8]) -> Step {
        let Task::In(file, told) = &mut self.task else {
            return Ok(());
        };
        let over = file.take(bytes);
        let have = file.have();
        if have - *told >= TRANSFER_ACK || (over.is_some() && have > *told) {
            *told = have;
            let sealed = self.channel.seal_have(have).map_err(|_| Ended)?;
            self.wire.write(sealed)?;
        }
        over.map_or(Ok(()), |item| self.end(item))
    }

    fn request(&mut self, id: &str, op: Result<Op, Failure>) -> Step {
        let ask = match op {
            Ok(Op::Ping { .. }) => return self.say(&success(id, "{}")),
            Ok(Op::Transfer(ask)) => ask,
            Ok(_) => return self.say(&failure(id, &bad("this connection is for files"))),
            Err(why) => return self.say(&failure(id, &why)),
        };
        let started = match ask {
            Ask::Put { item } => {
                self.task = Task::None;
                let line = self.wire.line;
                let stop = || line.is_leaving();
                (self.courier.put(&self.device, &item, &stop)).map(|file| {
                    let have = file.have();
                    (Task::In(file, have), have)
                })
            }
            Ask::Get { item, at } => {
                self.task = Task::None;
                (self.courier.get(&self.device, &item, at)).map(|source| {
                    let sending = Sending {
                        source,
                        sent: at,
                        acked: at,
                        ended: false,
                    };
                    (Task::Out(sending), at)
                })
            }
            ask => {
                let result = answer(self.courier, &self.device, ask);
                self.check_paired()?;
                return self.say(&match result {
                    Ok(data) => success(id, &data),
                    Err(why) => failure(id, &why),
                });
            }
        };
        self.check_paired()?;
        match started {
            Ok((task, have)) => {
                self.task = task;
                self.say(&success(id, &Object::new().number("have", have).done()))?;
                // 可能本来就收完了，只差核对。
                self.take(&[])
            }
            Err(why) => self.say(&failure(id, &why)),
        }
    }

    /// 做事的时候撤销了：断开，`bye` 就在 `line` 里也不用说了。
    fn check_paired(&mut self) -> Step {
        match self.wire.hub.still_paired(&self.key, &self.device) {
            true => Ok(()),
            false => Err(Ended),
        }
    }
}

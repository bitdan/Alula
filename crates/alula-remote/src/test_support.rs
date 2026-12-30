//! 测试用的 App：照约定连接、加密、收发，不用服务端的收发代码（除了加密的分段）。
//!
//! 本 crate 的测试直接用 [`Client`]；`winc-app` 的测试打开 `test-support` 特性，用 [`Phone`]。

#![allow(
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    clippy::should_implement_trait,
    missing_docs
)]

mod files;

use std::collections::VecDeque;
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

use tungstenite::handshake::client::Request;
use tungstenite::{Bytes, Message, WebSocket};
use winc_config::Json;

use crate::noise::{Channel, Identity, PublicKey, builder};

/// 等不到时让测试失败的上限，正常时用不到。
pub(crate) const PATIENCE: Duration = Duration::from_secs(30);

pub use files::{Files, Got};

pub struct Client {
    pub(crate) ws: WebSocket<TcpStream>,
    pub(crate) channel: Channel,
    /// 等答复时先收到的事件。
    pending: VecDeque<Json>,
    pub events: VecDeque<Json>,
    next: u32,
}

/// 连接断开了。
#[derive(Debug, PartialEq, Eq)]
pub struct Closed;

pub(crate) fn upgrade(port: u16, path: &str) -> Request {
    Request::builder()
        .uri(format!("ws://127.0.0.1:{port}{path}"))
        .header("host", format!("127.0.0.1:{port}"))
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .body(())
        .unwrap()
}

/// 只做 WebSocket 的升级；被拒绝时返回 `None`。
pub(crate) fn dial(port: u16, request: Request) -> Option<WebSocket<TcpStream>> {
    let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream.set_write_timeout(Some(PATIENCE)).unwrap();
    stream.set_nodelay(true).unwrap();
    tungstenite::client(request, stream).ok().map(|(ws, _)| ws)
}

/// 下一条二进制消息。
pub(crate) fn receive(ws: &mut WebSocket<TcpStream>) -> Result<Bytes, Closed> {
    loop {
        match ws.read() {
            Ok(Message::Binary(bytes)) => return Ok(bytes),
            Ok(Message::Text(_)) => panic!("电脑不发文本消息"),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                panic!("等得太久")
            }
            Err(_) => return Err(Closed),
        }
    }
}

pub(crate) fn send(ws: &mut WebSocket<TcpStream>, bytes: Vec<u8>) {
    // 对方可能已经断开，由随后的读取发现。
    let _ = ws.send(Message::Binary(bytes.into()));
}

impl Client {
    /// 连上并握手，返回的第二项是第一条握手消息。
    pub(crate) fn dial(port: u16, me: &Identity, computer: &PublicKey) -> (Self, Vec<u8>) {
        Self::dial_at(port, "/v2", me, computer)
    }

    pub(crate) fn dial_at(
        port: u16,
        path: &str,
        me: &Identity,
        computer: &PublicKey,
    ) -> (Self, Vec<u8>) {
        let mut ws = dial(port, upgrade(port, path)).expect("升级成功");
        let mut state = (builder().unwrap().local_private_key(me.private()))
            .and_then(|b| b.remote_public_key(computer))
            .and_then(|b| b.build_initiator())
            .unwrap();
        let mut first = vec![0; 1024];
        let len = state.write_message(&[], &mut first).unwrap();
        first.truncate(len);
        send(&mut ws, first.clone());
        let reply = receive(&mut ws).expect("有握手的答复");
        assert_eq!(state.read_message(&reply, &mut [0; 1024]), Ok(0));
        let client = Self {
            ws,
            channel: Channel::new(state).unwrap(),
            pending: VecDeque::new(),
            events: VecDeque::new(),
            next: 0,
        };
        (client, first)
    }

    pub fn id(&mut self) -> String {
        self.next += 1;
        format!("{:p}-{}", &raw const *self.ws.get_ref(), self.next)
    }

    /// 发一条 JSON，每段最多 `most` 个字节。
    pub(crate) fn send_split(&mut self, json: &str, most: usize) {
        let mut from = Some(0);
        while let Some(at) = from {
            let (sealed, next) = (self.channel.seal_some(json.as_bytes(), at, most)).unwrap();
            send(&mut self.ws, sealed);
            from = next;
        }
    }

    pub fn send(&mut self, id: &str, op: &str, args: &str) {
        let json = format!(r#"{{"t":"req","id":"{id}","op":"{op}","args":{args}}}"#);
        self.send_split(&json, crate::limits::SEGMENT_BODY);
    }

    /// 下一条消息。
    pub fn next(&mut self) -> Result<Json, Closed> {
        if let Some(event) = self.pending.pop_front() {
            return Ok(event);
        }
        let packet = self.next_packet()?;
        if text(&packet, "t") != "batch" {
            return Ok(packet);
        }
        self.pending.extend(
            packet
                .get("messages")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .cloned(),
        );
        Ok(self.pending.pop_front().expect("nonempty batch"))
    }

    pub fn next_packet(&mut self) -> Result<Json, Closed> {
        let text = String::from_utf8(self.next_payload()?).unwrap();
        Ok(Json::parse(&text).expect("是 JSON"))
    }

    pub fn next_payload(&mut self) -> Result<Vec<u8>, Closed> {
        loop {
            let bytes = receive(&mut self.ws)?;
            let limit = crate::limits::COMPUTER_MESSAGE;
            let message = self
                .channel
                .open(&bytes, limit)
                .expect("能解密、不超过上限");
            if let Some(message) = message {
                return Ok(message);
            }
        }
    }

    /// 等编号是 `id` 的答复，先收到的事件留着。
    pub fn answer(&mut self, id: &str) -> Result<Json, Closed> {
        loop {
            let message = self.next()?;
            match text(&message, "t") {
                "event" => self.events.push_back(message),
                "res" if text(&message, "id") == id => return Ok(message),
                _ => panic!("没在等的答复"),
            }
        }
    }

    /// 发请求，等答复。
    pub fn ask(&mut self, op: &str, args: &str) -> Result<Json, Closed> {
        let id = self.id();
        self.send(&id, op, args);
        self.answer(&id)
    }

    /// 发请求，应该成功，返回 `data`。
    pub fn ok(&mut self, op: &str, args: &str) -> Json {
        let reply = self.ask(op, args).expect("没有断开");
        assert_eq!(reply.get("ok"), Some(&Json::Bool(true)), "{op}: {reply:?}");
        reply.get("data").expect("有 data").clone()
    }

    /// 发请求，应该失败，返回错误码。
    pub fn err(&mut self, op: &str, args: &str) -> String {
        code(&self.ask(op, args).expect("没有断开"))
    }

    pub fn hello(&mut self) -> Json {
        self.ok(
            "hello",
            r#"{"protocol":2,"app":"test","capabilities":{"eventBatch":32}}"#,
        )
    }

    /// 同 [`Client::hello`]，说自己会互传。
    pub fn hello_with_transfer(&mut self) -> Json {
        let args =
            r#"{"protocol":2,"app":"test","capabilities":{"eventBatch":32},"transfer":true}"#;
        self.ok("hello", args)
    }

    /// 下一个名为 `name` 的事件的 `data`，跳过别的事件。
    pub fn event(&mut self, name: &str) -> Json {
        loop {
            let message = match self.events.pop_front() {
                Some(message) => message,
                None => self.next().expect("没有断开"),
            };
            if text(&message, "event") == name {
                return message.get("data").unwrap().clone();
            }
        }
    }

    /// 等电脑断开，返回 `bye` 的原因；没说时为空。
    pub fn bye(&mut self) -> String {
        let mut reason = String::new();
        loop {
            let message = match self.events.pop_front() {
                Some(message) => message,
                None => match self.next() {
                    Ok(message) => message,
                    Err(Closed) => return reason,
                },
            };
            if text(&message, "event") == "bye" {
                reason = text(message.get("data").unwrap(), "reason").to_owned();
            }
        }
    }

    /// 像断网一样断开，不打招呼。
    pub fn drop_line(self) {
        let _ = self.ws.get_ref().shutdown(Shutdown::Both);
    }
}

pub fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_default()
}

pub fn code(reply: &Json) -> String {
    let error = reply
        .get("error")
        .unwrap_or_else(|| panic!("应该失败：{reply:?}"));
    text(error, "code").to_owned()
}

/// 一张能通过核对的小图片，编号不同内容也不同，用一条 `image.put` 传完的参数。
pub fn image_args(image: &str) -> String {
    let jpeg = crate::images::tiny_jpeg(image.bytes().map(u16::from).sum(), 3);
    let data = data_encoding::BASE64.encode(&jpeg);
    let size = jpeg.len();
    format!(r#"{{"image":"{image}","size":{size},"at":0,"data":"{data}"}}"#)
}

/// 一台测试用的手机：有自己的密钥，从配对链接认识电脑。
pub struct Phone {
    me: Identity,
    computer: PublicKey,
    port: u16,
}

impl Phone {
    /// 用链接 `link` 配对本机端口 `port` 上的电脑，并打招呼；返回连接和 `hello` 的答复。
    pub fn pair(port: u16, link: &str) -> (Self, Client, Json) {
        let query = link.split_once('?').expect("有参数").1;
        let part = |key: &str| {
            (query.split('&').filter_map(|pair| pair.split_once('=')))
                .find(|(name, _)| *name == key)
                .expect("链接里有这一项")
                .1
        };
        let phone = Self {
            me: Identity::generate().unwrap(),
            computer: crate::device::decode(part("k")).expect("是公钥"),
            port,
        };
        let mut client = Client::dial(port, &phone.me, &phone.computer).0;
        let secret = part("s");
        let args = format!(r#"{{"secret":"{secret}","name":"测试手机","platform":"android"}}"#);
        client.ok("pair", &args);
        let hello = client.hello();
        (phone, client, hello)
    }

    /// 重新连上，还没打招呼。
    pub fn dial(&self) -> Client {
        Client::dial(self.port, &self.me, &self.computer).0
    }
}

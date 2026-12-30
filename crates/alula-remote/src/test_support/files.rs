//! 测试用的 App 的文件连接（约定第 12 节）。

use winc_config::Json;

use super::{Client, Closed, Phone, receive, send, text};
use crate::limits::{FILES_PATH, SEGMENT_BODY};
use crate::noise::Frame;
#[cfg(test)]
use crate::noise::{Identity, PublicKey};

/// 一条文件的连接。
pub struct Files(Client);

/// 电脑送来的一样东西。
#[derive(Debug, PartialEq)]
pub enum Got {
    /// 请求的答复。
    Reply(Json),
    /// 事件的名字和 `data`。
    Event(String, Json),
    /// 文件的一段内容。
    Bytes(Vec<u8>),
    /// 电脑有了开头的多少字节。
    Have(u64),
}

impl Phone {
    /// 已经配过对的手机 `me`，电脑在本机端口 `port` 上。
    #[cfg(test)]
    pub(crate) fn of(port: u16, computer: PublicKey, me: Identity) -> Self {
        Self { me, computer, port }
    }

    /// 电脑换了端口（重启过）。
    pub fn move_to(&mut self, port: u16) {
        self.port = port;
    }

    /// 打开一条文件的连接；电脑不支持时返回 `None`。
    pub fn dial_files(&self) -> Option<Files> {
        super::dial(self.port, super::upgrade(self.port, FILES_PATH))?;
        let (client, _) = Client::dial_at(self.port, FILES_PATH, &self.me, &self.computer);
        Some(Files(client))
    }
}

impl Files {
    /// 发一个请求，不等答复。
    pub fn send(&mut self, op: &str, args: &str) -> String {
        let id = self.0.id();
        self.0.send(&id, op, args);
        id
    }

    /// 发一个请求，等它的答复；路上的内容和事件跳过。
    pub fn ask(&mut self, op: &str, args: &str) -> Json {
        let id = self.send(op, args);
        loop {
            match self.next().expect("没有断开") {
                Got::Reply(reply) if text(&reply, "id") == id => return reply,
                _ => {}
            }
        }
    }

    /// 发文件的内容，切成一段一段。对方断开了也不管，由随后的读取发现。
    pub fn send_bytes(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(SEGMENT_BODY) {
            let mut plain = vec![0];
            plain.extend_from_slice(part);
            let sealed = self.0.channel.seal_bytes(&mut plain).unwrap();
            send(&mut self.0.ws, sealed);
        }
    }

    /// 说自己有了开头的多少字节。
    pub fn send_have(&mut self, have: u64) {
        let sealed = self.0.channel.seal_have(have).unwrap();
        send(&mut self.0.ws, sealed);
    }

    /// 电脑送来的下一样。
    pub fn next(&mut self) -> Result<Got, Closed> {
        loop {
            let bytes = receive(&mut self.0.ws)?;
            let limit = crate::limits::COMPUTER_MESSAGE;
            let mut buffer = Vec::new();
            let frame = self
                .0
                .channel
                .open_frame(&bytes, limit, &mut buffer)
                .expect("能解密");
            return Ok(match frame {
                Frame::Json(None) => continue,
                Frame::Json(Some(json)) => {
                    let json = Json::parse(&String::from_utf8(json).unwrap()).unwrap();
                    match text(&json, "t") {
                        "event" => {
                            let data = json.get("data").unwrap().clone();
                            Got::Event(text(&json, "event").to_owned(), data)
                        }
                        _ => Got::Reply(json),
                    }
                }
                Frame::Bytes(bytes) => Got::Bytes(bytes.to_vec()),
                Frame::Have(have) => Got::Have(have),
            });
        }
    }

    /// 像断网一样断开。
    pub fn drop_line(self) {
        self.0.drop_line();
    }
}

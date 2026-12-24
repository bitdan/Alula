//! 回答途中追加内容。Claude 在下一次工具调用结束时读到它；这一轮不再用工具时，等这一轮结束后自己
//! 接着答，不会丢。打断时还没读到的要先撤回，否则打断后它又会接着答。

use super::{Handled, Input, Json, Session, field, user_line};
use crate::chat::Event;

/// 撤回请求的编号前缀，后面是消息的编号。
const PREFIX: &str = "winc-withdraw-";

impl Session {
    pub(super) fn add_steer(&mut self, input: &[Input]) -> Option<String> {
        if !self.busy || self.interrupting {
            return None;
        }
        // 编号重复的消息 Claude 会丢掉，续上的会话也算，所以不能用计数。
        let id = crate::carry::uuid(false);
        let line = user_line(input.to_vec(), None, Some(&id));
        self.steers.push((id, input.to_vec()));
        Some(line)
    }

    /// Claude 读到了消息 `id`，或者不会再读它。
    pub(super) fn steer_read(&mut self, id: &str) {
        // 撤回的由撤回的答复处理，那里要把原文还给用户。
        if !self.interrupting {
            self.steers.retain(|(steer, _)| steer != id);
        }
    }

    /// 撤回还没读到的。从后往前撤：退回的内容依次放到队列最前面，正好是原来的顺序。
    pub(super) fn withdraw_steers(&mut self) -> Vec<String> {
        let ids: Vec<String> = (self.steers.iter().rev())
            .map(|(id, _)| id.clone())
            .collect();
        (ids.into_iter())
            .map(|id| {
                let request = Json::object([
                    ("subtype", Json::String("cancel_async_message".into())),
                    ("message_uuid", Json::String(id.clone())),
                ]);
                self.control_request(&format!("{PREFIX}{id}"), request)
            })
            .collect()
    }

    /// 撤回的答复；不是撤回的返回 `false`。
    pub(super) fn withdrawn(&mut self, reply: &Json, out: &mut Handled) -> bool {
        let Some(id) = field(reply, "request_id").strip_prefix(PREFIX) else {
            return false;
        };
        // 旧版本不认识这个请求：消息还在，打断后会接着答。
        if field(reply, "subtype") != "success" {
            return true;
        }
        let Some(at) = self.steers.iter().position(|(steer, _)| steer == id) else {
            return true;
        };
        let (_, input) = self.steers.remove(at);
        let body = reply.get("response").and_then(|r| r.get("cancelled"));
        if body.and_then(Json::as_bool) == Some(true) {
            out.events.push(Event::InputRejected {
                input,
                error: "已打断，追加的内容没有送达".into(),
            });
        }
        true
    }
}

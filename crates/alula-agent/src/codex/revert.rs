//! 回退：`thread/revert` 去掉某一轮和它以后的对话，编号不变，不还原改过的文件。
//!
//! 只有分页保存的会话（`historyMode` 为 `paginated`）才行，旧格式的服务端会拒绝。

use winc_config::Json;

use super::{Pending, Session};

/// 会话是分页保存的。
pub(super) fn paginated(thread: Option<&Json>) -> bool {
    thread
        .and_then(|t| t.get("historyMode"))
        .and_then(Json::as_str)
        == Some("paginated")
}

impl Session {
    /// 请求去掉 `turn` 和它以后的各轮；正在回答、会话不支持时为 `None`。
    pub(super) fn revert_before(&mut self, turn: &str) -> Option<String> {
        if self.busy() || !self.paginated {
            return None;
        }
        let params = Json::object([
            ("threadId", Json::String(self.thread.clone()?)),
            ("beforeTurnId", Json::String(turn.to_owned())),
        ]);
        Some(self.request("thread/revert", params, Pending::Revert(turn.to_owned())))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::chat::{Event, Input, Past, Protocol as _};

    fn opened(mode: &str) -> (Session, Vec<Event>) {
        let mut s = Session::default();
        s.opening(Path::new("F:/w"), Some("t"));
        let user = |text: &str| {
            format!(r#"{{"type":"userMessage","content":[{{"type":"text","text":"{text}"}}]}}"#)
        };
        let events = s
            .handle(&format!(
                r#"{{"id":2,"result":{{"model":"m","thread":{{"id":"t","historyMode":"{mode}","turns":[
                    {{"id":"a","items":[{},{}]}},{{"items":[{}]}}]}}}}}}"#,
                user("一"),
                user("途中补充"),
                user("没有编号")
            ))
            .events;
        (s, events)
    }

    #[test]
    fn questions_carry_the_id_of_the_turn_they_started() {
        let (mut s, events) = opened("paginated");
        assert!(events.contains(&Event::CanRevert));
        assert!(events.contains(&Event::History(vec![
            Past::Turn("a".into()),
            Past::User("一".into()),
            Past::User("途中补充".into()),
            Past::User("没有编号".into()),
        ])));
        s.ask(vec![Input::Text("二".into())]);
        let id = s.next_id;
        let out = s.handle(&format!(
            r#"{{"id":{id},"result":{{"turn":{{"id":"b"}}}}}}"#
        ));
        assert_eq!(out.events, [Event::TurnId("b".into())]);
    }

    #[test]
    fn reverting_waits_for_an_idle_paginated_thread() {
        let (mut s, events) = opened("legacy");
        assert!(!events.contains(&Event::CanRevert));
        assert!(s.revert("a").is_none(), "旧格式");

        for (reply, expected) in [
            (
                r#""result":{"thread":{"id":"t","turns":[]}}"#,
                Event::Reverted("a".into()),
            ),
            (
                r#""error":{"message":"turn not found"}"#,
                Event::RevertFailed("turn not found".into()),
            ),
        ] {
            let (mut s, _) = opened("paginated");
            let line = s.revert("a").unwrap();
            let sent = Json::parse(&line).unwrap();
            assert_eq!(
                sent.get("method").and_then(Json::as_str),
                Some("thread/revert")
            );
            assert_eq!(
                sent.get("params"),
                Json::parse(r#"{"threadId":"t","beforeTurnId":"a"}"#).as_ref()
            );
            assert!(s.busy() && s.revert("a").is_none(), "做完以前不能再来");
            let id = s.next_id;
            assert_eq!(
                s.handle(&format!(r#"{{"id":{id},{reply}}}"#)).events,
                [expected]
            );
            assert!(!s.busy());
            s.ask(vec![Input::Text("问".into())]);
            assert!(s.revert("a").is_none(), "正在回答");
        }
    }

    #[test]
    fn a_fork_can_stop_before_a_turn() {
        use crate::chat::Cut;
        for (cut, expected) in [
            (None, r#"{"threadId":"t","cwd":"w","excludeTurns":true}"#),
            (
                Some(Cut::Before("a".into())),
                r#"{"threadId":"t","cwd":"w","beforeTurnId":"a","excludeTurns":true}"#,
            ),
        ] {
            let sent = Session::default().fork(Path::new("w"), "t", cut.as_ref());
            let request = Json::parse(&sent[2]).unwrap();
            assert_eq!(
                request.get("method").and_then(Json::as_str),
                Some("thread/fork")
            );
            assert_eq!(request.get("params"), Json::parse(expected).as_ref());
        }
    }
}

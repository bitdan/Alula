//! 服务端支持哪些协作模式：建立会话时顺带问一次实验性的 `collaborationMode/list`，没有「规划」时
//! 界面不再提供它。
//!
//! 0.179.0 实测的答复是 `{"data":[{"name":"Plan","mode":"plan","model":null,
//! "reasoning_effort":"medium"},{"name":"Default","mode":"default",…}]}`，`mode` 可以是 `null`。
//! 旧版本没有这个请求、报错、一直不答复或格式不认识时都当成不知道，照旧提供。

use winc_config::Json;

use super::{Pending, Session};

/// 请求用的保留编号，理由同 `account`。
const MODES_ID: u64 = (1 << 40) + 1;

impl Session {
    /// 问支持哪些协作模式。
    pub(super) fn modes_request(&mut self) -> String {
        self.pending.insert(MODES_ID, Pending::Modes);
        Json::object([
            ("id", Json::Number(MODES_ID as f64)),
            ("method", Json::String("collaborationMode/list".into())),
            ("params", Json::object(Vec::<(&str, Json)>::new())),
        ])
        .compact()
    }
}

/// 答复里有没有「规划」；看不明白时为 `None`。
pub(super) fn has_plan(result: &Json) -> Option<bool> {
    let list = result.get("data").and_then(Json::as_array)?;
    let mut clear = true;
    for item in list {
        match item.get("mode").and_then(Json::as_str) {
            Some("plan") => return Some(true),
            Some(_) => {}
            None => clear = false,
        }
    }
    clear.then_some(false)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::chat::{Event, Input, Protocol as _, Settings};

    const DEFAULT: &str =
        r#"{"name":"Default","mode":"default","model":null,"reasoning_effort":null}"#;

    /// 建立会话，`collaborationMode/list` 的答复是 `body`。
    fn replied(body: &str) -> (Session, Vec<Event>) {
        let mut s = Session::default();
        let sent = s.opening(Path::new("F:/w"), None);
        let asked = (sent.iter())
            .map(|line| Json::parse(line).unwrap())
            .find(|m| m.get("method").and_then(Json::as_str) == Some("collaborationMode/list"))
            .unwrap();
        let id = asked.get("id").unwrap().compact();
        let out = s.handle(&format!(r#"{{"id":{id},{body}}}"#));
        assert!(out.send.is_empty() && !s.busy());
        (s, out.events)
    }

    fn listed(items: &str) -> (Session, Vec<Event>) {
        replied(&format!(r#""result":{{"data":[{items}]}}"#))
    }

    #[test]
    fn only_a_clear_answer_without_plan_takes_it_away() {
        // 本机 Codex 0.179.0 的原样答复。
        let real = format!(
            r#"{{"name":"Plan","mode":"plan","model":null,"reasoning_effort":"medium"}},{DEFAULT}"#
        );
        assert_eq!(listed(&real).1, [Event::PlanMode(true)]);
        assert_eq!(listed(DEFAULT).1, [Event::PlanMode(false)]);
        assert_eq!(listed("").1, [Event::PlanMode(false)]);
        for unknown in [
            r#""error":{"code":-32600,"message":"unknown variant `collaborationMode/list`"}"#,
            r#""result":{}"#,
            r#""result":{"data":null}"#,
            r#""result":{"data":[{"name":"Plan","mode":null}]}"#,
            r#""result":{"data":["plan"]}"#,
        ] {
            assert!(replied(unknown).1.is_empty(), "{unknown}");
        }
    }

    #[test]
    fn without_plan_the_turn_stays_read_only_and_asks_for_nothing_unknown() {
        for (items, mode) in [(DEFAULT, "default"), (r#"{"mode":"plan"}"#, "plan")] {
            let (mut s, _) = listed(items);
            s.handle(r#"{"id":2,"result":{"model":"gpt-x","thread":{"id":"th1"}}}"#);
            s.configure(&Settings {
                mode: Some("plan".into()),
                ..Settings::default()
            });
            let turn = &s.ask(vec![Input::Text("hi".into())])[0];
            let wanted = format!(r#""collaborationMode":{{"mode":"{mode}""#);
            assert!(turn.contains(&wanted), "{turn}");
            assert!(turn.contains(r#""type":"readOnly""#), "{turn}");
            assert!(turn.contains(r#""approvalPolicy":"on-request""#), "{turn}");
        }
    }

    #[test]
    fn one_shot_sessions_do_not_ask() {
        let sent = Session::default().opening_one_shot(Path::new("F:/w"));
        assert!(
            !sent
                .iter()
                .any(|line| line.contains("collaborationMode/list"))
        );
    }
}

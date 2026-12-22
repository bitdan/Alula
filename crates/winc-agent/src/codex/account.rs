//! 登录状态：建立会话时顺带问一次 `account/read`，没登录就马上告诉用户，不用等第一个问题出错。
//!
//! 只有当前的模型供应商要用 `OpenAI` 登录（`requiresOpenaiAuth`）、又没有账号时才算没登录；自定义
//! 供应商不要求它，不会误报。

use winc_config::Json;

use super::{Pending, Session};

/// 请求用的保留编号：同时只有一个在路上，不占用其他请求依次递增的编号。
const ACCOUNT_ID: u64 = 1 << 40;

impl Session {
    /// 问登录状态。
    pub(super) fn account_request(&mut self) -> String {
        self.pending.insert(ACCOUNT_ID, Pending::Account);
        Json::object([
            ("id", Json::Number(ACCOUNT_ID as f64)),
            ("method", Json::String("account/read".into())),
            ("params", Json::object(Vec::<(&str, Json)>::new())),
        ])
        .compact()
    }
}

/// `account/read` 的答复说的是没登录。
pub(super) fn signed_out(result: &Json) -> bool {
    result.get("requiresOpenaiAuth").and_then(Json::as_bool) == Some(true)
        && result.get("account").is_none_or(|a| *a == Json::Null)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::chat::Event;

    fn reply(body: &str) -> Vec<Event> {
        let mut s = Session::default();
        let sent = s.opening(Path::new("F:/w"), None);
        let asked = Json::parse(sent.last().unwrap()).unwrap();
        assert_eq!(
            asked.get("method").and_then(Json::as_str),
            Some("account/read")
        );
        let id = asked.get("id").unwrap().compact();
        let out = s.handle(&format!(r#"{{"id":{id},{body}}}"#));
        assert!(out.send.is_empty() && !s.busy());
        out.events
    }

    #[test]
    fn only_a_missing_openai_account_counts_as_signed_out() {
        assert_eq!(
            reply(r#""result":{"account":null,"requiresOpenaiAuth":true}"#),
            [Event::SignedOut]
        );
        for fine in [
            // 自定义供应商。
            r#""result":{"account":null,"requiresOpenaiAuth":false}"#,
            r#""result":{"account":{"type":"apiKey"},"requiresOpenaiAuth":true}"#,
            r#""result":{"account":{"type":"chatgpt","email":null,"planType":"pro"},"requiresOpenaiAuth":true}"#,
            // 旧版本、请求失败。
            r#""result":{"account":null}"#,
            r#""result":{}"#,
            r#""error":{"code":-32600,"message":"unknown variant `account/read`"}"#,
        ] {
            assert!(reply(fine).is_empty(), "{fine}");
        }
    }

    #[test]
    fn one_shot_sessions_do_not_ask() {
        use crate::chat::Protocol as _;
        let sent = Session::default().opening_one_shot(Path::new("F:/w"));
        assert!(!sent.iter().any(|line| line.contains("account/read")));
    }
}

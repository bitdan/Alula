//! 会话的名字和归档：和 Codex 自己的列表保持一致。
//!
//! 改名用 `thread/name/set`，成功后服务端照样发来 `thread/name/updated`：自己改的那次不再报给界面，
//! 免得来回改。归档、取消归档用 `thread/archive`、`thread/unarchive`，会话不能正被别的进程写着。
//!
//! 归档了的会话不能续上，也不能分叉：打开时先取消归档再试一次；分叉完再把原会话归档回去。

use winc_config::Json;

use super::{Pending, Session};
use crate::chat::{Event, Handled};
use crate::sessions::Change;

/// 续上或分叉的请求，会话归档了时取消归档以后重发。
#[derive(Debug)]
pub(super) struct Reopen {
    thread: String,
    params: Json,
    fork: bool,
}

/// `thread` 编号作参数。
fn thread_params(thread: &str) -> Json {
    Json::object([("threadId", Json::String(thread.to_owned()))])
}

/// 名字只要第一行，去掉两头的空白；空的是 `None`。
pub(super) fn name(text: Option<&Json>) -> Option<String> {
    let line = text?.as_str()?.trim().lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}

impl Session {
    /// 续上或分叉 `thread`。
    pub(super) fn open_thread(&mut self, thread: &str, params: Json, fork: bool) -> String {
        self.reopen = Some(Reopen {
            thread: thread.to_owned(),
            params: params.clone(),
            fork,
        });
        self.send_open(thread, params, fork)
    }

    /// 发出续上或分叉的请求。答复里不要各轮，另外分页读（见 [`super::turns`]）；重发时也一样，前一次
    /// 出错的答复已经把 `paged` 清掉了。
    fn send_open(&mut self, thread: &str, mut params: Json, fork: bool) -> String {
        self.paged = true;
        if let Json::Object(params) = &mut params {
            params.insert("excludeTurns".into(), Json::Bool(true));
        }
        if fork {
            self.request("thread/fork", params, Pending::Fork(thread.to_owned()))
        } else {
            self.request("thread/resume", params, Pending::ThreadStart)
        }
    }

    /// 会话打不开：是因为归档了时先取消归档，返回是否这样做了。只试一次。
    pub(super) fn unarchive_to_open(&mut self, error: &str, out: &mut Handled) -> bool {
        let Some(reopen) = self.reopen.take() else {
            return false;
        };
        if !error.contains("is archived") {
            return false;
        }
        let params = thread_params(&reopen.thread);
        let kind = Pending::Unarchive(reopen, error.to_owned());
        out.send
            .push(self.request("thread/unarchive", params, kind));
        true
    }

    /// 取消归档了，再打开一次。
    pub(super) fn unarchived(&mut self, reopen: Reopen, out: &mut Handled) {
        if reopen.fork {
            self.rearchive = Some(reopen.thread.clone());
        }
        let line = self.send_open(&reopen.thread, reopen.params, reopen.fork);
        out.send.push(line);
    }

    /// 分叉有了结果：原会话是为它取消归档的，归档回去。
    pub(super) fn archive_again(&mut self, out: &mut Handled) {
        if let Some(thread) = self.rearchive.take() {
            let params = thread_params(&thread);
            out.send
                .push(self.request("thread/archive", params, Pending::Other));
        }
    }

    fn set_name(&mut self, thread: &str, name: &str, kind: Pending) -> String {
        let params = Json::object([
            ("threadId", Json::String(thread.to_owned())),
            ("name", Json::String(name.to_owned())),
        ]);
        self.request("thread/name/set", params, kind)
    }

    /// 给正在用的会话改名。
    pub(super) fn rename_thread(&mut self, name: &str) -> Option<String> {
        let thread = self.thread.clone()?;
        self.naming.push(name.to_owned());
        Some(self.set_name(&thread, name, Pending::Name(name.to_owned())))
    }

    /// 改名没成，不会有对应的通知。
    pub(super) fn rename_failed(&mut self, name: &str) {
        if let Some(at) = self.naming.iter().position(|n| n == name) {
            self.naming.remove(at);
        }
    }

    /// `thread/name/updated`：自己改的不用再说。
    pub(super) fn name_updated(&mut self, params: &Json, out: &mut Handled) {
        let Some(name) = name(params.get("threadName")) else {
            return;
        };
        if let Some(at) = self.naming.iter().position(|n| *n == name) {
            self.naming.remove(at);
            return;
        }
        out.events.push(Event::SessionTitle(name));
    }

    /// 对没开着的会话 `id` 做 `change`。
    pub(super) fn change_thread(&mut self, id: &str, change: &Change) -> String {
        match change {
            Change::Rename(name) => self.set_name(id, name, Pending::Change { unarchive: false }),
            Change::Archive(on) => {
                let method = if *on {
                    "thread/archive"
                } else {
                    "thread/unarchive"
                };
                let kind = Pending::Change { unarchive: !*on };
                self.request(method, thread_params(id), kind)
            }
        }
    }
}

/// 要取消归档的会话本来就没归档：目的已经达到。自动归档只在本地，就是这样。
pub(super) fn was_not_archived(error: &str) -> bool {
    error.contains("no archived rollout found")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::chat::Protocol as _;

    const ARCHIVED: &str = "session old is archived. Run `codex unarchive old` first.";

    fn method(line: &str) -> (String, String, String) {
        let json = Json::parse(line).unwrap();
        let text = |j: Option<&Json>| j.and_then(Json::as_str).unwrap_or_default().to_owned();
        (
            json.get("id").unwrap().compact(),
            text(json.get("method")),
            text(json.get("params").and_then(|p| p.get("threadId"))),
        )
    }

    fn error(id: &str, message: &str) -> String {
        format!(r#"{{"id":{id},"error":{{"code":-32600,"message":"{message}"}}}}"#)
    }

    #[test]
    fn names_come_in_but_our_own_do_not_come_back() {
        let mut s = Session::default();
        s.opening(Path::new("F:/w"), Some("t"));
        assert!(s.rename("早了").is_none(), "会话还没建立");
        let out = s.handle(
            r#"{"id":2,"result":{"thread":{"id":"t","name":" 修登录 \n第二行","turns":[{}]},"model":"m"}}"#,
        );
        assert!(out.events.contains(&Event::SessionTitle("修登录".into())));

        let (id, name, thread) = method(&s.rename("我的名字").unwrap());
        assert_eq!((name.as_str(), thread.as_str()), ("thread/name/set", "t"));
        assert!(!s.busy());
        assert!(
            s.handle(&format!(r#"{{"id":{id},"result":{{}}}}"#))
                .events
                .is_empty()
        );
        let updated = |thread: &str, name: &str| {
            format!(
                r#"{{"method":"thread/name/updated","params":{{"threadId":"{thread}","threadName":{name}}}}}"#
            )
        };
        let mine = updated("t", r#""我的名字""#);
        assert!(s.handle(&mine).events.is_empty(), "自己改的");
        // 之后别处又改成同样的，或者 Codex 自己起的，照常报。
        assert_eq!(
            s.handle(&mine).events,
            [Event::SessionTitle("我的名字".into())]
        );
        for quiet in [updated("other", r#""x""#), updated("t", "null")] {
            assert!(s.handle(&quiet).events.is_empty());
        }

        // 没成的不算在等。
        let (id, ..) = method(&s.rename("没改成").unwrap());
        assert_eq!(
            s.handle(&error(&id, "unknown variant")).events,
            [Event::RenameFailed("unknown variant".into())]
        );
        assert_eq!(s.handle(&updated("t", r#""没改成""#)).events.len(), 1);
    }

    #[test]
    fn an_archived_session_is_unarchived_and_opened_once() {
        let mut s = Session::default();
        s.opening(Path::new("F:/w"), Some("old"));
        let out = s.handle(&error("2", ARCHIVED));
        assert!(out.events.is_empty());
        let (id, name, thread) = method(&out.send[0]);
        assert_eq!(
            (name.as_str(), thread.as_str()),
            ("thread/unarchive", "old")
        );
        let out = s.handle(&format!(r#"{{"id":{id},"result":{{}}}}"#));
        let (id, name, thread) = method(&out.send[0]);
        assert_eq!((name.as_str(), thread.as_str()), ("thread/resume", "old"));
        // 还是打不开：不再绕圈。
        let out = s.handle(&error(&id, ARCHIVED));
        assert!(out.send.is_empty());
        assert_eq!(out.events, [Event::OpenFailed(ARCHIVED.into())]);
    }

    #[test]
    fn a_failed_unarchive_reports_why_the_session_did_not_open() {
        let mut s = Session::default();
        s.opening(Path::new("F:/w"), Some("old"));
        let (id, ..) = method(&s.handle(&error("2", ARCHIVED)).send[0]);
        assert_eq!(
            s.handle(&error(&id, "denied")).events,
            [Event::OpenFailed(ARCHIVED.into())]
        );
    }

    #[test]
    fn forking_an_archived_session_archives_it_again() {
        for reply in [
            r#""result":{"thread":{"id":"child","turns":[{}]},"model":"m"}"#,
            r#""error":{"message":"no"}"#,
        ] {
            let mut s = Session::default();
            s.fork(Path::new("F:/w"), "old", None);
            let (id, ..) = method(&s.handle(&error("2", ARCHIVED)).send[0]);
            let out = s.handle(&format!(r#"{{"id":{id},"result":{{}}}}"#));
            let (id, name, _) = method(&out.send[0]);
            assert_eq!(name, "thread/fork");
            let out = s.handle(&format!(r#"{{"id":{id},{reply}}}"#));
            let (_, name, thread) = method(&out.send[0]);
            assert_eq!((name.as_str(), thread.as_str()), ("thread/archive", "old"));
        }
    }

    #[test]
    fn changes_to_a_closed_session_only_name_that_session() {
        for (change, expected) in [
            (Change::Rename("新".into()), "thread/name/set"),
            (Change::Archive(true), "thread/archive"),
            (Change::Archive(false), "thread/unarchive"),
        ] {
            let ask = || {
                let mut s = Session::default();
                let sent = s.changing("x", &change);
                assert_eq!(sent.len(), 3, "只握手和这一个请求");
                let (id, name, thread) = method(&sent[2]);
                assert_eq!((name.as_str(), thread.as_str()), (expected, "x"));
                (s, id)
            };
            let (mut s, id) = ask();
            assert_eq!(
                s.handle(&format!(r#"{{"id":{id},"result":{{}}}}"#)).events,
                [Event::SessionChanged]
            );
            let (mut s, id) = ask();
            // 本来就没归档：只有取消归档时算成了。
            let missing = "no archived rollout found for thread id x";
            let expected = match change {
                Change::Archive(false) => Event::SessionChanged,
                _ => Event::Error(missing.into()),
            };
            assert_eq!(s.handle(&error(&id, missing)).events, [expected]);
        }
    }
}

//! 测试用的 App 手里的副本：照约定第 8 节合并，和电脑上的比较。

use std::collections::BTreeMap;

use winc_config::Json;

use super::client::text;
use super::desk::Talk;
use crate::Conversation;
use crate::limits::{ENTRY_DETAIL, ENTRY_TEXT};
use crate::write::clip;

/// 手里的一个条目。
#[derive(Debug, Clone, Default, PartialEq)]
struct Held {
    rev: u64,
    kind: String,
    text: String,
    cut: Option<u64>,
    detail: String,
    detail_cut: Option<u64>,
}

#[derive(Default)]
pub(super) struct Replica {
    pub(super) chain: String,
    pub(super) rev: u64,
    held: BTreeMap<u64, Held>,
    more: bool,
}

pub(super) fn number(json: &Json, key: &str) -> Option<u64> {
    json.get(key).and_then(Json::as_number).map(|n| n as u64)
}

pub(super) fn items<'a>(json: &'a Json, key: &str) -> &'a [Json] {
    (json.get(key).and_then(Json::as_array)).unwrap_or_default()
}

impl Replica {
    /// 重新打开时带上的参数。
    pub(super) fn args(&self, session: &str) -> String {
        let (chain, rev) = (&self.chain, self.rev);
        format!(r#"{{"session":"{session}","gen":"{chain}","rev":{rev}}}"#)
    }

    fn take(&mut self, entry: &Json) {
        let at = number(entry, "at").expect("有 at");
        let first = self.held.keys().next().copied();
        // 比手里最早的还早：以后往前翻时会取到。
        if first.is_some_and(|first| at < first) {
            return;
        }
        self.insert(at, entry);
    }

    fn insert(&mut self, at: u64, entry: &Json) {
        let tool = entry.get("tool").unwrap_or(&Json::Null);
        let held = Held {
            rev: number(entry, "rev").unwrap(),
            kind: text(entry, "kind").to_owned(),
            text: text(entry, "text").to_owned(),
            cut: number(entry, "cut"),
            detail: text(tool, "detail").to_owned(),
            detail_cut: number(tool, "cut"),
        };
        if self.held.get(&at).is_none_or(|old| old.rev <= held.rev) {
            self.held.insert(at, held);
        }
    }

    /// 合并 `session.open` 的答复或 `entries` 事件；对不上、要重新打开时返回假。
    pub(super) fn merge(&mut self, data: &Json) -> bool {
        let reset = data.get("reset").and_then(Json::as_bool).unwrap();
        if reset {
            self.held.clear();
            self.chain = text(data, "gen").to_owned();
            self.more = data.get("more").and_then(Json::as_bool).expect("有 more");
        } else if text(data, "gen") != self.chain {
            return false;
        }
        assert!(items(data, "entries").len() <= 50);
        for entry in items(data, "entries") {
            self.take(entry);
        }
        for piece in items(data, "append") {
            let at = text(piece, "id")[1..].parse().unwrap();
            let Some(held) = self.held.get_mut(&at) else {
                continue;
            };
            if Some(held.rev) != number(piece, "base") {
                return false;
            }
            held.rev = number(piece, "rev").unwrap();
            held.text.push_str(text(piece, "text"));
            held.cut = number(piece, "cut");
            held.detail.push_str(text(piece, "detail"));
            held.detail_cut = number(piece, "detail_cut");
        }
        self.rev = number(data, "rev").unwrap();
        true
    }

    /// 合并 `session.before` 的答复。
    pub(super) fn merge_before(&mut self, data: &Json) {
        for entry in items(data, "entries") {
            self.insert(number(entry, "at").unwrap(), entry);
        }
        self.more = data.get("more").and_then(Json::as_bool).unwrap();
    }

    pub(super) fn first(&self) -> Option<String> {
        self.held.keys().next().map(|at| format!("e{at}"))
    }

    /// 手里的和 `talk` 末尾的一样。
    pub(super) fn matches(&self, talk: &Talk) -> bool {
        let first = self.held.keys().next().copied().unwrap_or(0) as usize;
        let same = |at: usize| {
            let (now, Some(held)) = (talk.entry(at), self.held.get(&(at as u64))) else {
                return false;
            };
            let cut = |text: &str, limit| {
                let shown = clip(text, limit);
                let cut = (shown.len() < text.len()).then_some(text.len() as u64);
                (shown.to_owned(), cut)
            };
            let detail = now.tool.as_ref().map_or("", |tool| &tool.detail);
            held.kind == now.kind.name()
                && (held.text.clone(), held.cut) == cut(&now.text, ENTRY_TEXT)
                && (held.detail.clone(), held.detail_cut) == cut(detail, ENTRY_DETAIL)
        };
        self.held.len() + first == talk.len()
            && self.more == (first > 0)
            && (first..talk.len()).all(same)
    }
}

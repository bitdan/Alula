//! 续上或分叉会话时分页读出已有的各轮。
//!
//! 直接在 `thread/resume`、`thread/fork` 的答复里要全部各轮，对分页保存的会话已经弃用，Codex 会
//! 发一条 `deprecationNotice`。所以请求时带上 `excludeTurns`，答复到了再用 `thread/turns/list` 一页页
//! 读，读完补进原来的答复，当作刚收到一样处理。读的时候问题照旧排队，到达的通知先留着，次序不变。
//!
//! 旧版 Codex 不认识 `excludeTurns`，答复里仍有各轮，直接用；不支持分页时退回一次要全部。

use super::{Event, Handled, Json, Pending, Session};

/// 一页最多几轮。
const PAGE: f64 = 100.0;

/// 正在读的历史。
#[derive(Debug)]
pub(super) struct Loading {
    /// 续上或分叉的请求和它的答复。
    id: Json,
    kind: Pending,
    message: Json,
    thread: String,
    turns: Vec<Json>,
    cursor: Option<String>,
    /// 读的时候到达的通知和请求。
    held: Vec<String>,
}

fn turns_of(message: &Json) -> Option<&[Json]> {
    let result = message.get("result")?;
    result.get("thread")?.get("turns")?.as_array()
}

impl Session {
    /// 正在读历史时把服务端的通知和请求留到读完再处理，返回是否留下了。
    pub(super) fn hold(&mut self, message: &Json, line: &str) -> bool {
        let Some(loading) = &mut self.loading else {
            return false;
        };
        let held = message.get("method").is_some();
        if held {
            loading.held.push(line.to_owned());
        }
        held
    }

    /// 答复和读历史有关时在这里处理；无关的把请求的种类还回去，照常处理。
    pub(super) fn load_turns(
        &mut self,
        id: &Json,
        kind: Pending,
        message: &Json,
        out: &mut Handled,
    ) -> Option<Pending> {
        match kind {
            Pending::ThreadStart | Pending::Fork(_) if std::mem::take(&mut self.paged) => {
                let thread = (message.get("result"))
                    .and_then(|r| r.get("thread")?.get("id")?.as_str())
                    .filter(|t| !t.is_empty());
                let same = matches!((&kind, thread), (Pending::Fork(from), Some(t)) if from == t);
                let sent = turns_of(message).is_some_and(|t| !t.is_empty());
                let Some(thread) = thread.filter(|_| !same && !sent) else {
                    return Some(kind);
                };
                self.loading = Some(Box::new(Loading {
                    id: id.clone(),
                    kind,
                    message: message.clone(),
                    thread: thread.to_owned(),
                    turns: Vec::new(),
                    cursor: None,
                    held: Vec::new(),
                }));
                out.send.extend(self.next_turns());
            }
            Pending::Turns => {
                let loading = self.loading.as_mut()?;
                let result = message.get("result");
                let Some(page) = result.and_then(|r| r.get("data")?.as_array()) else {
                    // 不支持分页：一次要全部。会话已经打开，再续一次只是重新接上。
                    let thread = Json::String(loading.thread.clone());
                    let params = Json::object([("threadId", thread)]);
                    out.send
                        .push(self.request("thread/resume", params, Pending::AllTurns));
                    return None;
                };
                loading.turns.extend_from_slice(page);
                let next = (result.and_then(|r| r.get("nextCursor")?.as_str()))
                    .filter(|c| !page.is_empty() && loading.cursor.as_deref() != Some(c))
                    .map(str::to_owned);
                loading.cursor = next;
                if loading.cursor.is_some() {
                    out.send.extend(self.next_turns());
                } else {
                    self.turns_loaded(out);
                }
            }
            Pending::AllTurns => {
                let loading = self.loading.as_mut()?;
                if let Some(turns) = turns_of(message) {
                    loading.turns = turns.to_vec();
                }
                let error = message
                    .get("error")
                    .and_then(|e| e.get("message")?.as_str());
                let error = error.map(str::to_owned);
                self.turns_loaded(out);
                // 历史读不出来时会话照样能用。
                out.events.extend(error.map(Event::Hint));
            }
            kind => return Some(kind),
        }
        None
    }

    fn next_turns(&mut self) -> Option<String> {
        let loading = self.loading.as_ref()?;
        let mut params = vec![
            ("threadId", Json::String(loading.thread.clone())),
            ("itemsView", Json::String("full".into())),
            ("sortDirection", Json::String("asc".into())),
            ("limit", Json::Number(PAGE)),
        ];
        if let Some(cursor) = &loading.cursor {
            params.push(("cursor", Json::String(cursor.clone())));
        }
        Some(self.request("thread/turns/list", Json::object(params), Pending::Turns))
    }

    /// 读完了：各轮补进原来的答复，再处理它和留着的通知。
    fn turns_loaded(&mut self, out: &mut Handled) {
        let Some(loading) = self.loading.take() else {
            return;
        };
        let Loading {
            id,
            kind,
            mut message,
            turns,
            held,
            ..
        } = *loading;
        if let Json::Object(message) = &mut message
            && let Some(Json::Object(result)) = message.get_mut("result")
            && let Some(Json::Object(thread)) = result.get_mut("thread")
        {
            thread.insert("turns".into(), Json::Array(turns));
        }
        if let Some(number) = id.as_number() {
            self.pending.insert(number as u64, kind);
        }
        self.response(&id, &message, out);
        for line in held {
            let handled = self.handle(&line);
            out.events.extend(handled.events);
            out.send.extend(handled.send);
        }
    }
}

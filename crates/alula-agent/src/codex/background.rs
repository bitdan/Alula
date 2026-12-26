//! Codex 的后台命令（它叫 background terminal）。
//!
//! 命令超过等待时间还没结束时，Codex 先把已有的输出交给模型，命令留着接着跑。协议里没有「转到后台」的
//! 通知：命令开始后模型又说话了，或者这一轮结束了它还没完成，就是在后台。结束时照常报
//! `item/completed`，这一轮已经结束也一样。
//!
//! 一轮结束时用实验性的 `thread/backgroundTerminals/list` 核对，去掉已经不在的；停止用
//! `thread/backgroundTerminals/terminate`。旧版本没有这两个请求：核对时不管，停止时说明没停成。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use winc_config::Json;

use super::{Pending, Session};
use crate::chat::{Background, BackgroundEnd, BackgroundKind, Event, Handled, OUTPUT_LIMIT};

/// 还没结束的命令，按条目编号。
#[derive(Debug, Default)]
pub(super) struct Commands(HashMap<String, Running>);

#[derive(Debug)]
struct Running {
    /// 停止时用的编号。
    process: String,
    command: String,
    since: Instant,
    /// 上报过在后台运行。
    shown: bool,
}

fn field<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::as_str).unwrap_or_default()
}

impl Commands {
    /// 一个条目开始了。
    pub(super) fn started(&mut self, item: &Json, out: &mut Handled) {
        match field(item, "type") {
            // 只有这种来源的命令能留在后台。
            "commandExecution" if field(item, "source") == "unifiedExecStartup" => {
                let process = field(item, "processId");
                if process.is_empty() {
                    return;
                }
                let running = Running {
                    process: process.to_owned(),
                    command: command(item),
                    since: Instant::now(),
                    shown: false,
                };
                self.0.insert(field(item, "id").to_owned(), running);
            }
            // 模型要等各条命令都交回结果才会再说话。
            "agentMessage" | "reasoning" => self.show(out),
            _ => {}
        }
    }

    /// 还没结束的都在后台了。
    fn show(&mut self, out: &mut Handled) {
        let mut waiting: Vec<_> = self.0.iter_mut().filter(|(_, r)| !r.shown).collect();
        waiting.sort_by_key(|(_, r)| r.since);
        for (id, running) in waiting {
            running.shown = true;
            out.events.push(Event::Background(Background::Started {
                id: id.clone(),
                kind: BackgroundKind::Command,
                title: String::new(),
                command: running.command.clone(),
                ran: running.since.elapsed(),
            }));
        }
    }

    /// 一个条目完成了。
    pub(super) fn completed(&mut self, item: &Json, out: &mut Handled) {
        let id = field(item, "id");
        let Some(running) = self.0.remove(id) else {
            return;
        };
        if !running.shown {
            return;
        }
        let number = |key: &str| item.get(key).and_then(Json::as_number);
        let exit = number("exitCode").map(|n| n as i64);
        let ok = field(item, "status") == "completed" && exit.is_none_or(|code| code == 0);
        out.events.push(Event::Background(Background::Ended {
            id: id.to_owned(),
            end: match ok {
                true => BackgroundEnd::Done,
                false => BackgroundEnd::Failed,
            },
            exit,
            error: None,
            took: number("durationMs").map(|ms| Duration::from_millis(ms.max(0.0) as u64)),
            output: Some(tail(field(item, "aggregatedOutput")).to_owned()),
        }));
    }
}

/// 命令全文，去掉外面包的 shell。
fn command(item: &Json) -> String {
    let actions = item.get("commandActions").and_then(Json::as_array);
    match actions {
        // 认不出在做什么的一条是原样的命令；认得出的只是概括。
        Some([one]) if field(one, "type") == "unknown" && !field(one, "command").is_empty() => {
            field(one, "command").to_owned()
        }
        _ => field(item, "command").to_owned(),
    }
}

/// 末尾的 [`OUTPUT_LIMIT`] 个字符。
fn tail(text: &str) -> &str {
    let from = text.char_indices().rev().nth(OUTPUT_LIMIT - 1);
    from.map_or(text, |(at, _)| &text[at..])
}

impl Session {
    /// 一轮结束了：还没完成的命令留在后台，再问一遍哪些还在。
    pub(super) fn keep_background(&mut self, out: &mut Handled) {
        self.background.show(out);
        let ids: Vec<String> = self.background.0.keys().cloned().collect();
        let Some(thread) = self.thread.clone().filter(|_| !ids.is_empty()) else {
            return;
        };
        let params = Json::object([("threadId", Json::String(thread))]);
        let method = "thread/backgroundTerminals/list";
        out.send
            .push(self.request(method, params, Pending::Background(ids)));
    }

    /// 核对的答复：问的时候还在、现在不在列表里的已经没有了。
    pub(super) fn background_listed(&mut self, asked: &[String], result: &Json, out: &mut Handled) {
        // 有下一页时说不准，不动。
        let more = result.get("nextCursor").is_some_and(|c| *c != Json::Null);
        let Some(list) = (result.get("data").and_then(Json::as_array)).filter(|_| !more) else {
            return;
        };
        let live = |id: &str| list.iter().any(|t| field(t, "itemId") == id);
        for id in asked.iter().filter(|id| !live(id)) {
            if self.background.0.remove(id).is_some_and(|r| r.shown) {
                let update = Background::ended(id, BackgroundEnd::Unknown);
                out.events.push(Event::Background(update));
            }
        }
    }

    pub(super) fn stop_command(&mut self, id: &str) -> Option<String> {
        let process = self.background.0.get(id)?.process.clone();
        let params = Json::object([
            ("threadId", Json::String(self.thread.clone()?)),
            ("processId", Json::String(process)),
        ]);
        let method = "thread/backgroundTerminals/terminate";
        Some(self.request(method, params, Pending::StopBackground(id.to_owned())))
    }

    /// 停止的答复；`error` 是请求失败的原因。停下的命令另外报完成。
    pub(super) fn command_stopped(
        &mut self,
        id: String,
        result: &Json,
        error: Option<&str>,
        out: &mut Handled,
    ) {
        let done = result.get("terminated").and_then(Json::as_bool) == Some(true);
        if !done && self.background.0.contains_key(&id) {
            let error = error.map(str::to_owned);
            let update = Background::StopFailed { id, error };
            out.events.push(Event::Background(update));
        }
    }
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod tests;

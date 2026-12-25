//! 加载期间的通知只用来恢复对话，历史差异不能当作刚写入的文件。
use super::{Event, Handled, Json, Pending, Session, array, field, string, text, updates};
use crate::chat::{Past, SessionInfo, ToolAction, ToolOutcome, clip_output};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct History {
    pub past: Vec<Past>,
    message: String,
    /// 回放的工具按编号合并：`tool_call` 和它的 `tool_call_update` 是同一条。
    tools: HashMap<String, (usize, updates::Tool, String)>,
    sessions: Vec<SessionInfo>,
    cursors: HashSet<String>,
}

/// 回放的提问没有编号，压缩命令和它后面的提问会连着来。命令自己的参数以空白开头，
/// 不是空白开头的就是下一条提问。
fn ends_at_compact(message: &str, next: &str) -> bool {
    message == "/compact" && !next.starts_with(char::is_whitespace)
}

impl History {
    pub(super) fn replay(&mut self, update: &Json) {
        let value = text(field(update, "content"), "text");
        let id = text(update, "messageId");
        match text(update, "sessionUpdate") {
            role @ ("user_message_chunk" | "agent_message_chunk") if !value.is_empty() => {
                let user = role == "user_message_chunk";
                if id == self.message
                    && let Some(last) = self.past.last_mut()
                {
                    match last {
                        Past::Assistant(s) if !user => return s.push_str(value),
                        // 「计划」权限下的提问，`agy` 回放时在前面加上 `/plan`，不是用户写的。
                        Past::User(s)
                            if user && s == "/plan" && value.starts_with(char::is_whitespace) =>
                        {
                            *s = value.trim_start().into();
                            return;
                        }
                        Past::User(s) if user && !ends_at_compact(s, value) => {
                            return s.push_str(value);
                        }
                        _ => {}
                    }
                }
                self.message = id.into();
                self.past.push(if user {
                    Past::User(value.into())
                } else {
                    Past::Assistant(value.into())
                });
            }
            "tool_call" | "tool_call_update" => self.tool(update),
            _ => {}
        }
    }

    fn tool(&mut self, update: &Json) {
        let id = text(update, "toolCallId");
        if id.is_empty() {
            return;
        }
        let status = text(update, "status");
        let at = match self.tools.get_mut(id) {
            Some((at, tool, last)) => {
                tool.merge(update);
                if !status.is_empty() {
                    *last = status.into();
                }
                *at
            }
            None => {
                let mut tool = updates::Tool::default();
                tool.merge(update);
                let at = self.past.len();
                self.past.push(Past::Step {
                    text: String::new(),
                    ok: true,
                    output: String::new(),
                });
                self.tools.insert(id.into(), (at, tool, status.into()));
                at
            }
        };
        let (_, tool, status) = &self.tools[id];
        let output = clip_output(&tool.output);
        self.past[at] = match &tool.command {
            Some(command) => Past::Tool {
                action: ToolAction::Command(command.clone()),
                outcome: ToolOutcome {
                    exit: tool.exit,
                    status: status.clone(),
                    output,
                },
            },
            None => Past::Step {
                text: tool.title.clone(),
                ok: status != "failed",
                output,
            },
        };
    }
}

impl Session {
    pub(super) fn list(&mut self) -> Vec<String> {
        if !self.options.history || self.pending.values().any(|p| matches!(p, Pending::List)) {
            return vec![];
        }
        self.history.sessions.clear();
        self.history.cursors.clear();
        let params = Json::object([("cwd", string(&self.cwd))]);
        vec![self.request("session/list", params, Pending::List)]
    }

    pub(super) fn listed(&mut self, result: &Json, out: &mut Handled) {
        for item in array(result, "sessions") {
            let id = text(item, "sessionId");
            let title = text(item, "title");
            if !id.is_empty() {
                self.history.sessions.push(SessionInfo {
                    id: id.into(),
                    title: if title.is_empty() { id } else { title }.into(),
                    updated: timestamp(text(item, "updatedAt")).unwrap_or_default(),
                });
            }
        }
        let cursor = text(result, "nextCursor");
        if !cursor.is_empty() && self.history.cursors.insert(cursor.into()) {
            let params = Json::object([("cwd", string(&self.cwd)), ("cursor", string(cursor))]);
            out.send
                .push(self.request("session/list", params, Pending::List));
        } else {
            let mut sessions = std::mem::take(&mut self.history.sessions);
            sessions.sort_by_key(|s| std::cmp::Reverse(s.updated));
            out.events.push(Event::Sessions(sessions));
        }
    }
}

// RFC 3339 转 Unix 秒，忽略小数秒。
pub(crate) fn timestamp(value: &str) -> Option<u64> {
    let number = |i, j| value.get(i..j)?.parse::<i64>().ok();
    let y = number(0, 4)?;
    let m = number(5, 7)?;
    let day = number(8, 10)?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    let year = y - i64::from(m <= 2);
    let month = if m <= 2 { m + 9 } else { m - 3 };
    let days =
        365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 719469;
    let mut seconds =
        days * 86400 + number(11, 13)? * 3600 + number(14, 16)? * 60 + number(17, 19)?;
    if !value.ends_with('Z') {
        let at = value.len().checked_sub(6)?;
        let offset = number(at + 1, at + 3)? * 3600 + number(at + 4, at + 6)? * 60;
        seconds += match value.as_bytes()[at] {
            b'+' => -offset,
            b'-' => offset,
            _ => return None,
        };
    }
    seconds.try_into().ok()
}

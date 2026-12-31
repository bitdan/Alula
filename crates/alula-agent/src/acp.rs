//! ACP v1：每行一条 JSON-RPC 消息，双向请求的编号互不干扰。

mod held;
mod history;
pub(crate) mod lines;
mod options;
mod requests;
#[cfg(test)]
mod tests;
mod updates;

use std::collections::HashMap;
use std::path::Path;

use crate::chat::{Cut, Decision, Event, Handled, Input, Protocol, Settings};
pub(crate) use history::timestamp;
pub use options::{Choice, FULL_AUTO, SessionOptions};
use winc_config::Json;

#[derive(Default)]
pub(crate) struct Session {
    next: u32,
    pending: HashMap<String, Pending>,
    cwd: String,
    resume: Option<String>,
    /// 分叉的来源编号，只用于 session/fork。
    fork: Option<String>,
    id: Option<String>,
    options: SessionOptions,
    initial_edits: bool,
    images: bool,
    history: history::History,
    /// 只列历史会话，不建立会话。
    only_list: bool,
    queued: Option<Vec<Input>>,
    turn: Option<Turn>,
    requests: HashMap<String, requests::Request>,
    /// Agent 的命令里有 [`COMPACT`]。
    can_compact: bool,
    /// 说过话。空会话里的 [`COMPACT`] 会被 Agent 当成普通提问。
    talked: bool,
}

/// 压缩上下文的命令。
const COMPACT: &str = "/compact";

enum Pending {
    Initialize,
    Open,
    Fork(String),
    List,
    /// 改模型或思考强度：选项编号。
    Configure(String),
    Mode(String),
    Prompt(Vec<Input>),
    Steer(Vec<Input>),
}

#[derive(Default)]
struct Turn {
    started: bool,
    cancelling: bool,
    thinking: bool,
    message: Option<String>,
    held: held::Held,
    failed: bool,
    /// 这一轮是压缩：成功时没有任何回答，出现的文字就是失败原因。
    compacting: Option<String>,
    tools: HashMap<String, updates::Tool>,
}

fn string(s: impl Into<String>) -> Json {
    Json::String(s.into())
}

fn text<'a>(obj: &'a Json, key: &str) -> &'a str {
    obj.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn array<'a>(obj: &'a Json, key: &str) -> &'a [Json] {
    obj.get(key).and_then(Json::as_array).unwrap_or_default()
}

fn field<'a>(obj: &'a Json, key: &str) -> &'a Json {
    obj.get(key).unwrap_or(&Json::Null)
}

impl Session {
    fn request(&mut self, method: &str, params: Json, pending: Pending) -> String {
        self.next += 1;
        self.pending.insert(self.next.to_string(), pending);
        Json::object([
            ("jsonrpc", string("2.0")),
            ("id", Json::Number(self.next.into())),
            ("method", string(method)),
            ("params", params),
        ])
        .compact()
    }

    fn initialized(&mut self, result: &Json, out: &mut Handled) {
        let caps = field(result, "agentCapabilities");
        let sessions = field(caps, "sessionCapabilities");
        let load = field(caps, "loadSession").as_bool() == Some(true)
            || field(sessions, "load").as_object().is_some();
        // 分叉还要能加载新会话，才能把旧对话读回来。
        let forkable = field(sessions, "fork").as_object().is_some();
        if field(result, "protocolVersion").as_number() != Some(1.0)
            || ((self.resume.is_some() || self.fork.is_some()) && !load)
            || (self.fork.is_some() && !forkable)
        {
            out.events.push(Event::IncompatibleSession);
            return;
        }
        self.options.history = load && field(sessions, "list").as_object().is_some();
        if self.only_list {
            if self.options.history {
                out.send.extend(self.list());
            } else {
                out.events.push(Event::IncompatibleSession);
            }
            return;
        }
        self.images = field(field(caps, "promptCapabilities"), "image").as_bool() == Some(true);
        let mut params = vec![
            ("cwd", string(&self.cwd)),
            ("mcpServers", Json::Array(vec![])),
        ];
        let (method, pending) = if let Some(source) = self.fork.take() {
            params.push(("sessionId", string(&source)));
            ("session/fork", Pending::Fork(source))
        } else if let Some(id) = &self.resume {
            params.push(("sessionId", string(id)));
            ("session/load", Pending::Open)
        } else {
            ("session/new", Pending::Open)
        };
        out.send
            .push(self.request(method, Json::object(params), pending));
    }

    // 分叉不重放历史：拿到新编号后再加载它，旧对话随加载的通知回来。
    fn forked(&mut self, source: &str, result: &Json, out: &mut Handled) {
        let id = text(result, "sessionId");
        if id.is_empty() || id == source {
            out.events
                .push(Event::OpenFailed("session/fork: sessionId".into()));
            return;
        }
        // 之后只用新编号：回放和提问都认它，原会话不再碰。
        self.resume = Some(id.to_owned());
        let params = Json::object([
            ("cwd", string(&self.cwd)),
            ("mcpServers", Json::Array(vec![])),
            ("sessionId", string(id)),
        ]);
        out.send
            .push(self.request("session/load", params, Pending::Open));
    }

    fn opened(&mut self, result: &Json, out: &mut Handled) {
        let id = self
            .resume
            .take()
            .unwrap_or_else(|| text(result, "sessionId").to_owned());
        if id.is_empty() {
            out.events.push(Event::IncompatibleSession);
            return;
        }
        if !self.history.past.is_empty() {
            self.talked = true;
            out.events
                .push(Event::History(std::mem::take(&mut self.history.past)));
        }
        self.id = Some(id.clone());
        out.events.push(Event::Session(id));
        self.options.update(result, out);
        if self.initial_edits && self.options.current.mode.as_deref() == Some("default") {
            let changes = self.change_options(&Settings {
                mode: Some(options::ACCEPT_EDITS.into()),
                ..Settings::default()
            });
            if !changes.is_empty() {
                out.send.extend(changes);
                return;
            }
        }
        self.ready(out);
    }

    fn ready(&mut self, out: &mut Handled) {
        self.initial_edits = false;
        out.events.push(Event::Ready {
            model: self.options.current.model.clone().unwrap_or_default(),
        });
        if let Some(input) = self.queued.take() {
            out.send.extend(self.ask(input));
        }
    }

    fn response(&mut self, id: &Json, message: &Json, out: &mut Handled) {
        let Some(pending) = self.pending.remove(&id.compact()) else {
            return;
        };
        if let Some(error) = message.get("error").filter(|e| e.as_object().is_some()) {
            if field(error, "code").as_number() == Some(-32000.0) {
                let input = match pending {
                    Pending::Prompt(input) | Pending::Steer(input) => Some(input),
                    _ => self.queued.take(),
                };
                self.turn = None;
                out.events.push(Event::AuthenticationRequired(input));
                return;
            }
            let reason = text(error, "message").to_owned();
            if matches!(
                pending,
                Pending::Initialize | Pending::Open | Pending::Fork(_)
            ) {
                let cause = crate::failure::antigravity(&reason);
                out.events.extend(cause.map(Event::Cause));
            }
            match pending {
                Pending::Initialize | Pending::Open | Pending::Fork(_) => {
                    out.events.push(Event::OpenFailed(reason))
                }
                Pending::Prompt(_) => self.finish("failed", Some(reason), out),
                Pending::Steer(input) => out.events.push(Event::InputRejected {
                    input,
                    error: reason,
                }),
                Pending::List => {
                    out.events.push(Event::Sessions(Vec::new()));
                    out.events.push(Event::Error(reason));
                }
                Pending::Mode(_) => {
                    self.options.mode_answered(None, out);
                    if self.initial_edits {
                        self.ready(out);
                        return;
                    }
                    out.events.push(Event::Error(reason));
                }
                Pending::Configure(id) => {
                    self.options.answered(&id);
                    out.events.push(Event::Error(reason));
                }
            }
            return;
        }
        let result = field(message, "result");
        match pending {
            Pending::Initialize => self.initialized(result, out),
            Pending::Open => self.opened(result, out),
            Pending::Fork(source) => self.forked(&source, result, out),
            Pending::List => self.listed(result, out),
            Pending::Configure(id) => {
                self.options.answered(&id);
                self.options.update(result, out);
            }
            Pending::Mode(mode) => {
                self.options.mode_answered(Some(mode), out);
                if self.initial_edits {
                    self.ready(out);
                }
            }
            Pending::Prompt(_) => {
                let usage = result.get("usage").and_then(crate::chat::TurnUsage::acp);
                if self.turn.is_some()
                    && let Some(usage) = usage.filter(|u| !u.is_empty())
                {
                    out.events.push(Event::TurnUsage(usage));
                }
                self.finish(text(result, "stopReason"), None, out)
            }
            // 追加的提问只得到确认，原提问的答复才结束这一轮。
            Pending::Steer(_) => {}
        }
    }

    fn finish(&mut self, reason: &str, error: Option<String>, out: &mut Handled) {
        let Some(mut turn) = self.turn.take() else {
            return;
        };
        turn.end_thinking(out);
        self.talked = true;
        let mut error = error;
        let compacting = turn.compacting.is_some();
        if let Some(text) = turn.compacting.take() {
            let text = text.trim().trim_start_matches('⚠').trim();
            if !text.is_empty() {
                turn.failed = true;
                error = error.or_else(|| Some(text.into()));
            }
        }
        if reason != "cancelled"
            && let Some(said) = turn.held.error()
        {
            turn.failed = true;
            error = error.or(Some(said));
        }
        out.events.extend(turn.held.release().map(Event::Text));
        let compacted = compacting && error.is_none();
        let status = match reason {
            "cancelled" => "interrupted",
            "end_turn" | "stop_sequence" if !turn.failed => "completed",
            _ => "failed",
        };
        out.send.extend(self.cancel_requests());
        if compacted && status == "completed" {
            out.events.push(Event::Compaction(true));
        }
        // 打断压缩时已经收到的文字不算出错。
        let error = error.filter(|_| status != "interrupted");
        let cause = error.as_deref().and_then(crate::failure::antigravity);
        out.events.extend(cause.map(Event::Cause));
        out.events.push(Event::TurnDone {
            status: status.into(),
            error,
        });
    }

    fn image(&self, path: &Path) -> Option<Json> {
        if !self.images {
            return None;
        }
        let block = crate::claude::image::block(path)?;
        let source = block.get("source")?;
        Some(Json::object([
            ("type", string("image")),
            ("mimeType", source.get("media_type")?.clone()),
            ("data", source.get("data")?.clone()),
        ]))
    }

    fn prompt(&self, input: &[Input]) -> Json {
        let blocks = input
            .iter()
            .filter_map(|part| match part {
                Input::Text(s) => Some(Json::object([
                    ("type", string("text")),
                    ("text", string(s)),
                ])),
                // 不支持图片块或超出限制时，按普通文件附件附上路径。
                Input::Image(path) => Some(self.image(path).unwrap_or_else(|| {
                    Json::object([
                        ("type", string("text")),
                        ("text", string(path.display().to_string())),
                    ])
                })),
                Input::Skill { .. } => None,
            })
            .collect();
        Json::object([
            ("sessionId", string(self.id.as_deref().unwrap_or_default())),
            ("prompt", Json::Array(blocks)),
        ])
    }
}

impl Protocol for Session {
    fn opening(&mut self, cwd: &Path, resume: Option<&str>) -> Vec<String> {
        self.cwd = cwd.display().to_string();
        self.resume = resume.map(str::to_owned);
        // 只提供表单，不授权文件系统和终端。
        let forms = Json::object([("form", Json::Object(Default::default()))]);
        let info = Json::object([
            ("name", string(winc_version::product::COMMAND)),
            ("version", string(winc_version::VERSION)),
        ]);
        let params = Json::object([
            ("protocolVersion", Json::Number(1.0)),
            ("clientCapabilities", Json::object([("elicitation", forms)])),
            ("clientInfo", info),
        ]);
        vec![self.request("initialize", params, Pending::Initialize)]
    }

    fn listing(&mut self, cwd: &Path) -> Vec<String> {
        self.only_list = true;
        self.opening(cwd, None)
    }

    fn fork(&mut self, cwd: &Path, source: &str, _cut: Option<&Cut>) -> Vec<String> {
        self.fork = Some(source.to_owned());
        self.opening(cwd, None)
    }

    fn ask(&mut self, input: Vec<Input>) -> Vec<String> {
        if self.id.is_none() || self.initial_edits {
            self.queued = Some(input);
            return vec![];
        }
        if self.turn.is_some() {
            return self.steer(&input).into_iter().collect();
        }
        let compact = matches!(&input[..], [Input::Text(s)] if s.trim() == COMPACT);
        self.turn = Some(Turn {
            compacting: (compact && self.can_compact && self.talked).then(String::new),
            ..Turn::default()
        });
        vec![self.request(
            "session/prompt",
            self.prompt(&input),
            Pending::Prompt(input),
        )]
    }

    fn steer(&mut self, input: &[Input]) -> Option<String> {
        // 压缩时没有可以追加的回答。
        let turn = self.turn.as_ref()?;
        if turn.cancelling || turn.compacting.is_some() {
            return None;
        }
        Some(self.request(
            "session/prompt",
            self.prompt(input),
            Pending::Steer(input.to_vec()),
        ))
    }

    fn compact_context(&mut self) -> Option<String> {
        if self.busy() || self.id.is_none() || !self.can_compact || !self.talked {
            return None;
        }
        self.ask(vec![Input::Text(COMPACT.into())]).pop()
    }

    fn interrupt(&mut self) -> Vec<String> {
        self.queued = None;
        let Some(turn) = &mut self.turn else {
            return vec![];
        };
        turn.cancelling = true;
        let mut send = vec![
            Json::object([
                ("jsonrpc", string("2.0")),
                ("method", string("session/cancel")),
                (
                    "params",
                    Json::object([("sessionId", string(self.id.as_deref().unwrap_or_default()))]),
                ),
            ])
            .compact(),
        ];
        send.extend(self.cancel_requests());
        send
    }

    fn approve(&mut self, id: &Json, decision: Decision) -> Vec<String> {
        self.permission_reply(id, decision).into_iter().collect()
    }

    fn answer(&mut self, id: &Json, answers: Option<Vec<Vec<String>>>) -> Vec<String> {
        self.form_reply(id, answers).into_iter().collect()
    }

    fn configure(&mut self, settings: &Settings) -> Vec<String> {
        if self.id.is_none() && self.resume.is_none() && self.fork.is_none() {
            self.initial_edits = settings.mode.as_deref() == Some(options::ACCEPT_EDITS);
        }
        self.change_options(settings)
    }

    fn busy(&self) -> bool {
        self.turn.is_some() || self.queued.is_some()
    }

    fn handle(&mut self, line: &str) -> Handled {
        let mut out = Handled::default();
        let Some(message) = Json::parse(line) else {
            return out;
        };
        let params = field(&message, "params");
        match (
            message.get("method").and_then(Json::as_str),
            message.get("id"),
        ) {
            (Some(method), Some(id)) => self.incoming(method, id, params, &mut out),
            (Some("session/update"), None) => {
                let session = text(params, "sessionId");
                if session.is_empty()
                    || self.id.as_deref().or(self.resume.as_deref()) == Some(session)
                {
                    self.update(field(params, "update"), &mut out);
                }
            }
            (None, Some(id)) => self.response(id, &message, &mut out),
            _ => {}
        }
        out
    }
}

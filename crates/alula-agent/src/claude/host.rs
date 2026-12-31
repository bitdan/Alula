//! 应用提供的进程内 MCP 服务，消息走 Claude 的控制请求。

use std::collections::HashMap;
use std::sync::LazyLock;

use winc_config::Json;

use super::{control_response, field};
use crate::chat::{Event, Handled, HostTool};

const SERVER: &str = "alula";

pub(crate) fn add_host_args<'a>(args: &mut Vec<&'a str>, tools: &[HostTool], dir: Option<&'a str>) {
    static CONFIG: LazyLock<String> = LazyLock::new(|| {
        let server = Json::object([
            ("type", Json::String("sdk".into())),
            ("name", Json::String(SERVER.into())),
        ]);
        Json::object([("mcpServers", Json::object([(SERVER, server)]))]).compact()
    });
    if !tools.is_empty() {
        if let Some(dir) = dir {
            args.extend(["--add-dir", dir]);
        }
        args.extend(["--mcp-config", CONFIG.as_str()]);
    }
}

#[derive(Debug, Default)]
pub(super) struct Server {
    pub tools: Vec<HostTool>,
    /// 控制请求编号 → JSON-RPC 编号；两种取消消息各用一种编号。
    pub pending: HashMap<String, Json>,
}

fn empty() -> Json {
    Json::Object(Default::default())
}

fn error(code: i32, message: &str) -> Json {
    Json::object([
        ("code", Json::Number(code.into())),
        ("message", Json::String(message.into())),
    ])
}

fn reply(control: &Json, id: Json, result: Result<Json, Json>) -> String {
    let body = match result {
        Ok(value) => ("result", value),
        Err(value) => ("error", value),
    };
    let rpc = Json::object([("jsonrpc", Json::String("2.0".into())), ("id", id), body]);
    control_response(control, Ok(Json::object([("mcp_response", rpc)])))
}

impl Server {
    pub fn initialize(&self, suggestions: bool) -> Json {
        let mut fields = vec![("subtype", Json::String("initialize".into()))];
        if suggestions {
            fields.push(("promptSuggestions", Json::Bool(true)));
        }
        if !self.tools.is_empty() {
            fields.push((
                "sdkMcpServers",
                Json::Array(vec![Json::String(SERVER.into())]),
            ));
        }
        Json::object(fields)
    }

    pub fn accepts(&self, request: &Json) -> bool {
        !self.tools.is_empty() && field(request, "server_name") == SERVER
    }

    fn has(&self, name: &str) -> bool {
        !name.is_empty() && self.tools.iter().any(|tool| tool.name == name)
    }

    pub fn owns(&self, name: &str) -> bool {
        name.strip_prefix("mcp__")
            .and_then(|rest| rest.split_once("__"))
            .is_some_and(|(server, tool)| server == SERVER && self.has(tool))
    }

    fn list(&self) -> Json {
        let tools = self
            .tools
            .iter()
            .map(|tool| {
                Json::object([
                    ("name", Json::String(tool.name.clone())),
                    ("description", Json::String(tool.description.clone())),
                    ("inputSchema", tool.schema.clone()),
                    (
                        "_meta",
                        Json::object([("anthropic/alwaysLoad", Json::Bool(true))]),
                    ),
                ])
            })
            .collect();
        Json::object([("tools", Json::Array(tools))])
    }

    pub fn answer(&mut self, control: &Json, result: Result<String, String>) -> Option<String> {
        let id = self.pending.remove(control.as_str()?)?;
        let failed = result.is_err();
        let block = Json::object([
            ("type", Json::String("text".into())),
            (
                "text",
                Json::String(result.unwrap_or_else(|message| message)),
            ),
        ]);
        let mut fields = vec![("content", Json::Array(vec![block]))];
        if failed {
            fields.push(("isError", Json::Bool(true)));
        }
        Some(reply(control, id, Ok(Json::object(fields))))
    }

    fn cancel(&mut self, id: &Json, out: &mut Handled) {
        let Some(key) = self
            .pending
            .iter()
            .find_map(|(key, rpc)| (rpc == id).then(|| key.clone()))
        else {
            return;
        };
        // MCP 只取消内层调用，外层控制请求仍需答复。
        self.pending.remove(&key);
        let control = Json::String(key);
        out.send.push(reply(
            &control,
            id.clone(),
            Err(error(-32800, "调用已取消")),
        ));
        out.events.push(Event::Resolved(control));
    }

    pub fn handle(&mut self, control: Json, request: &Json, interrupting: bool, out: &mut Handled) {
        let msg = request.get("message").unwrap_or(&Json::Null);
        let params = msg.get("params").unwrap_or(&Json::Null);
        let method = field(msg, "method");
        let id = msg.get("id").cloned().unwrap_or(Json::Null);
        let notification = matches!(
            method,
            "notifications/initialized" | "notifications/cancelled"
        );
        let id = if notification && msg.get("id").is_none() {
            Json::Number(0.0)
        } else {
            id
        };
        let result = match method {
            "" => Err(error(-32600, "缺少方法名")),
            _ if msg
                .get("jsonrpc")
                .is_some_and(|v| v.as_str() != Some("2.0")) =>
            {
                Err(error(-32600, "协议版本无效"))
            }
            "initialize" => {
                let version = field(params, "protocolVersion");
                if version.is_empty() {
                    Err(error(-32602, "缺少协议版本"))
                } else {
                    Ok(Json::object([
                        ("protocolVersion", Json::String(version.into())),
                        (
                            "instructions",
                            Json::String(
                                self.tools
                                    .iter()
                                    .map(|tool| format!("{}: {}", tool.name, tool.description))
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            ),
                        ),
                        ("capabilities", Json::object([("tools", empty())])),
                        (
                            "serverInfo",
                            Json::object([
                                ("name", Json::String(SERVER.into())),
                                ("version", Json::String(winc_version::VERSION.into())),
                            ]),
                        ),
                    ]))
                }
            }
            "notifications/initialized" => Ok(empty()),
            "notifications/cancelled" => {
                if let Some(target) = params.get("requestId") {
                    self.cancel(target, out);
                }
                Ok(empty())
            }
            "tools/list" => Ok(self.list()),
            "tools/call" => {
                let name = field(params, "name");
                let key = control.as_str().unwrap_or_default();
                let arguments = params.get("arguments").cloned().unwrap_or_else(empty);
                if !self.has(name) || !matches!(arguments, Json::Object(_)) {
                    Err(error(-32602, "工具名或参数无效"))
                } else if key.is_empty()
                    || !matches!(id, Json::String(_) | Json::Number(_))
                    || self.pending.contains_key(key)
                    || self.pending.values().any(|rpc| rpc == &id)
                {
                    Err(error(-32600, "请求编号无效或重复"))
                } else if interrupting {
                    Err(error(-32800, "调用已取消"))
                } else {
                    self.pending.insert(key.to_owned(), id);
                    out.events.push(Event::HostToolCall {
                        id: control,
                        name: name.to_owned(),
                        arguments,
                    });
                    return;
                }
            }
            _ => Err(error(-32601, "不支持这个方法")),
        };
        out.send.push(reply(&control, id, result));
    }
}

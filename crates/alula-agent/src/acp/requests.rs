//! 只答复能完整表达的请求，审批原样回传服务端提供的选项编号。
use super::{Event, Handled, Json, Session, array, field, string, text};
use crate::chat::{Approval, ApprovalKind, Decision, Question, Remember};
use crate::elicit;

pub(super) enum Request {
    Permission(Json, Vec<(Decision, String)>, Json),
    Form(Question),
}

fn reply(id: &Json, result: Json) -> String {
    Json::object([
        ("jsonrpc", string("2.0")),
        ("id", id.clone()),
        ("result", result),
    ])
    .compact()
}

fn permission(id: &Json, option: Option<&str>) -> String {
    let outcome = match option {
        Some(value) => Json::object([("outcome", string("selected")), ("optionId", string(value))]),
        None => Json::object([("outcome", string("cancelled"))]),
    };
    reply(id, Json::object([("outcome", outcome)]))
}

fn form(id: &Json, action: &str, content: Json) -> String {
    if content == Json::Null {
        return reply(id, Json::object([("action", string(action))]));
    }
    reply(
        id,
        Json::object([("action", string(action)), ("content", content)]),
    )
}

impl Session {
    pub(super) fn incoming(&mut self, method: &str, id: &Json, params: &Json, out: &mut Handled) {
        let session = text(params, "sessionId");
        let cancelled = self.turn.as_ref().is_some_and(|t| t.cancelling)
            || (!session.is_empty() && Some(session) != self.id.as_deref());
        match method {
            "session/request_permission" => {
                if cancelled || self.turn.is_none() {
                    out.send.push(permission(id, None));
                    return;
                }
                let mut options = Vec::new();
                for item in array(params, "options") {
                    let decision = match text(item, "kind") {
                        "allow_once" => Decision::Allow,
                        "allow_always" => Decision::AllowAndRemember,
                        "reject_once" => Decision::Deny,
                        _ => continue,
                    };
                    let value = text(item, "optionId");
                    if !value.is_empty() && !options.iter().any(|(d, _)| *d == decision) {
                        options.push((decision, value.to_owned()));
                    }
                }
                let tool = field(params, "toolCall");
                let mut preview = self
                    .turn
                    .as_ref()
                    .and_then(|t| t.tools.get(text(tool, "toolCallId")))
                    .cloned()
                    .unwrap_or_default();
                preview.merge(tool);
                if options.is_empty()
                    || preview.title.is_empty()
                        && preview.changes.is_empty()
                        && preview.detail.is_empty()
                {
                    out.send.push(permission(id, None));
                    out.events.push(Event::ApprovalUnsupported);
                    return;
                }
                let what = if !preview.changes.is_empty() {
                    ApprovalKind::Files {
                        reason: Some(preview.title),
                        changes: preview.changes,
                    }
                } else if let Some(command) = preview.command {
                    ApprovalKind::Command {
                        command,
                        reason: Some(preview.title),
                    }
                } else {
                    ApprovalKind::Tool {
                        name: preview.title,
                        detail: preview.detail,
                    }
                };
                let remember = if options
                    .iter()
                    .any(|(d, _)| *d == Decision::AllowAndRemember)
                {
                    Remember::Always
                } else {
                    Remember::No
                };
                let decisions = options.iter().map(|(d, _)| *d).collect();
                let allowed =
                    self.options.approves() && options.iter().any(|(d, _)| *d == Decision::Allow);
                self.requests.insert(
                    id.compact(),
                    Request::Permission(id.clone(), options, tool.clone()),
                );
                // 全自动只用「允许一次」，不替用户留下长期规则；命令照常由工具通知显示。
                if allowed {
                    out.send.extend(self.permission_reply(id, Decision::Allow));
                    return;
                }
                out.events.push(Event::Approval(Approval {
                    id: id.clone(),
                    what,
                    remember,
                    decisions,
                }));
            }
            "elicitation/create" => {
                if cancelled {
                    out.send.push(form(id, "cancel", Json::Null));
                    return;
                }
                let schema = field(params, "requestedSchema");
                let request = elicit::Form {
                    server: params
                        .get("serverName")
                        .and_then(Json::as_str)
                        .unwrap_or("Antigravity"),
                    message: text(params, "message"),
                    schema,
                    order: None,
                };
                if matches!(text(params, "mode"), "form" | "")
                    && let Some(question) = elicit::question(id, &request)
                {
                    self.requests
                        .insert(id.compact(), Request::Form(question.clone()));
                    out.events.push(Event::Question(question));
                } else {
                    out.send.push(form(id, "decline", Json::Null));
                    out.events.push(Event::ElicitationUnsupported);
                }
            }
            _ => {
                let error = Json::object([
                    ("code", Json::Number(-32601.0)),
                    ("message", string("Method not found")),
                ]);
                out.send.push(
                    Json::object([
                        ("jsonrpc", string("2.0")),
                        ("id", id.clone()),
                        ("error", error),
                    ])
                    .compact(),
                );
            }
        }
    }

    pub(super) fn permission_reply(&mut self, id: &Json, decision: Decision) -> Option<String> {
        let key = id.compact();
        let Request::Permission(_, options, tool) = self.requests.get(&key)? else {
            return None;
        };
        let value = options.iter().find(|(d, _)| *d == decision)?;
        let line = permission(id, Some(&value.1));
        // 有的工具只在审批时给出差异，完成通知只有状态。拒绝时不保留预览。
        let call = text(tool, "toolCallId");
        if decision != Decision::Deny
            && !call.is_empty()
            && let Some(turn) = &mut self.turn
        {
            turn.tools.entry(call.into()).or_default().merge(tool);
        }
        self.requests.remove(&key);
        Some(line)
    }

    pub(super) fn form_reply(
        &mut self,
        id: &Json,
        answers: Option<Vec<Vec<String>>>,
    ) -> Option<String> {
        let key = id.compact();
        let Request::Form(question) = self.requests.get(&key)? else {
            return None;
        };
        let (action, content) = elicit::reply(question, answers);
        self.requests.remove(&key);
        Some(form(id, action, content))
    }

    pub(super) fn cancel_requests(&mut self) -> Vec<String> {
        self.requests
            .drain()
            .map(|(_, req)| match req {
                Request::Permission(id, _, _) => permission(&id, None),
                Request::Form(question) => form(&question.id, "cancel", Json::Null),
            })
            .collect()
    }
}

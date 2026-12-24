//! Claude 发来的、不是普通工具审批的控制请求：批准计划（`ExitPlanMode`）、MCP 服务要输入
//! （`elicitation`），以及收回请求（`control_cancel_request`）。

use std::path::Path;

use winc_config::Json;

use super::{Session, control_response, field, is_plan_file};
use crate::chat::{Approval, ApprovalKind, Decision, Event, Handled, Remember};
use crate::elicit::{self, Form};

/// 规划完成时调用的工具。
pub(super) const EXIT_PLAN: &str = "ExitPlanMode";

impl Session {
    /// 计划写好了，这一轮停下等用户批准：计划作为一条显示，卡片上是批准的几种方式。
    ///
    /// 「允许并记住」是批准以后改文件不再问（切到 `acceptEdits`）；只允许时回到规划之前的模式；
    /// 拒绝的理由是修改意见，Claude 照着接着改。
    pub(super) fn plan_ready(&mut self, id: Json, input: Json, out: &mut Handled) {
        let key = id.as_str().unwrap_or_default().to_owned();
        let plan = plan_text(&input);
        if !plan.is_empty() {
            out.events.push(Event::Proposal {
                id: key.clone(),
                text: plan,
                done: true,
            });
        }
        let edits = Json::Array(vec![Json::object([
            ("type", Json::String("setMode".into())),
            ("mode", Json::String("acceptEdits".into())),
            ("destination", Json::String("session".into())),
        ])]);
        self.asked.insert(key, (input, edits));
        out.events.push(Event::Approval(Approval {
            id,
            what: ApprovalKind::Plan,
            remember: Remember::Session,
            decisions: vec![Decision::AllowAndRemember, Decision::Allow, Decision::Deny],
        }));
    }

    /// MCP 服务要用户输入；卡片表达不了的（网址方式、数字……）拒绝。
    pub(super) fn elicit(&mut self, id: &Json, request: &Json, out: &mut Handled) {
        let form = Form {
            server: field(request, "mcp_server_name"),
            message: field(request, "message"),
            schema: request.get("requested_schema").unwrap_or(&Json::Null),
            order: request.get("property_order").and_then(Json::as_array),
        };
        let question = matches!(field(request, "mode"), "" | "form")
            .then(|| elicit::question(id, &form))
            .flatten();
        if let Some(question) = question {
            let key = id.as_str().unwrap_or_default().to_owned();
            self.elicitations.insert(key, question.clone());
            out.events.push(Event::Question(question));
        } else {
            out.send.push(elicit_reply(id, "decline", Json::Null));
            out.events.push(Event::ElicitationUnsupported);
        }
    }

    /// Claude 收回了请求（例如打断时）：对应的卡片不用答了。
    pub(super) fn cancelled(&mut self, message: &Json, out: &mut Handled) {
        let Some(id) = message.get("request_id") else {
            return;
        };
        let key = id.as_str().unwrap_or_default();
        self.asked.remove(key);
        self.questions.remove(key);
        self.elicitations.remove(key);
        self.host.pending.remove(key);
        out.events.push(Event::Resolved(id.clone()));
    }
}

/// 要批准的计划。以计划文件为准，批准后 Claude 照着做的是它：同时改文件和交计划时，参数里带的是
/// 改之前的。只读 Claude 自己放计划的目录。
fn plan_text(input: &Json) -> String {
    let file = Path::new(field(input, "planFilePath"));
    (is_plan_file(file).then(|| std::fs::read_to_string(file).ok()))
        .flatten()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| field(input, "plan").to_owned())
        .trim()
        .to_owned()
}

/// 用户的话作为拒绝的理由。它出现在工具的结果里，不说明是谁说的，Claude 会当成来路不明的内容而
/// 不照做；说法和 Claude Code 自己的一样。
pub(super) fn said_by_user(text: &str) -> String {
    format!(
        "The user doesn't want to proceed with this tool use. The tool use was rejected. \
         To tell you how to proceed, the user said:\n{text}"
    )
}

/// 对 `elicitation` 的答复。
pub(super) fn elicit_reply(id: &Json, action: &str, content: Json) -> String {
    let mut fields = vec![("action", Json::String(action.into()))];
    if content != Json::Null {
        fields.push(("content", content));
    }
    control_response(id, Ok(Json::object(fields)))
}

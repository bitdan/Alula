//! MCP form requests share the question card but use a typed RPC response.

use super::{Event, Handled, Json, Question, Session};
use crate::elicit::{self, Form};

impl Session {
    pub(super) fn elicit(&mut self, id: &Json, params: &Json, out: &mut Handled) {
        if let Some(question) = form(id, params) {
            self.elicitations.insert(id.compact(), question.clone());
            out.events.push(Event::Question(question));
        } else {
            out.send.push(reply(id, "decline", Json::Null));
            out.events.push(Event::ElicitationUnsupported);
        }
    }
}

fn form(id: &Json, params: &Json) -> Option<Question> {
    let text = |key: &str| params.get(key).and_then(Json::as_str);
    if text("mode")? != "form" {
        return None;
    }
    let form = Form {
        server: text("serverName")?,
        message: text("message")?,
        schema: params.get("requestedSchema")?,
        order: None,
    };
    elicit::question(id, &form)
}

pub(super) fn reply(id: &Json, action: &str, content: Json) -> String {
    let result = Json::object([
        ("action", Json::String(action.into())),
        ("content", content),
        ("_meta", Json::Null),
    ]);
    Json::object([("id", id.clone()), ("result", result)]).compact()
}

pub(super) fn answer(form: &Question, answers: Option<Vec<Vec<String>>>) -> String {
    let (action, content) = elicit::reply(form, answers);
    reply(&form.id, action, content)
}

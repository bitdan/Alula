//! MCP 服务向用户要输入（elicitation）的表单：把 JSON Schema 变成问题卡片，再把答案变回内容。
//! Claude 和 Codex 共用，收发的外壳各自在自己的模块里。
//!
//! 只接受卡片能如实表达的表单：每一项是文字或单选，没有别的约束。其余的一律不接，免得用户看不到
//! 限制就答了。

use std::collections::BTreeMap;

use winc_config::Json;

use crate::chat::{Question, QuestionItem, QuestionOption};

/// 一个表单请求。
pub(crate) struct Form<'a> {
    /// 哪个 MCP 服务。
    pub server: &'a str,
    /// 它要输入的原因。
    pub message: &'a str,
    /// 各项的 JSON Schema。
    pub schema: &'a Json,
    /// 各项原来的先后；没给时按名字排。
    pub order: Option<&'a [Json]>,
}

fn text<'a>(object: &'a Json, key: &str) -> Option<&'a str> {
    object.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

/// 表单变成问题；有卡片表达不了的内容时为 `None`。
pub(crate) fn question(id: &Json, form: &Form<'_>) -> Option<Question> {
    let Form {
        server,
        message,
        schema,
        order,
    } = *form;
    if server.trim().is_empty()
        || message.trim().is_empty()
        || text(schema, "type")? != "object"
        || schema
            .as_object()?
            .keys()
            .any(|key| !matches!(key.as_str(), "$schema" | "type" | "properties" | "required"))
    {
        return None;
    }
    let fields = schema.get("properties")?.as_object()?;
    if fields.is_empty() {
        return None;
    }
    if let Some(required) = schema.get("required") {
        for key in required.as_array()? {
            fields.get(key.as_str()?)?;
        }
    }
    let mut items = Vec::new();
    for (key, field) in fields {
        // 没有隐藏的输入、约束、嵌套和默认值。
        if key.trim().is_empty()
            || text(field, "type")? != "string"
            || field
                .as_object()?
                .keys()
                .any(|k| !matches!(k.as_str(), "type" | "title" | "description" | "enum"))
        {
            return None;
        }
        let mut options = Vec::new();
        if let Some(values) = field.get("enum") {
            for value in values.as_array()? {
                let label = value.as_str()?.trim();
                if label.is_empty() || Some(label) != value.as_str() {
                    return None;
                }
                options.push(QuestionOption {
                    label: label.to_owned(),
                    description: String::new(),
                });
            }
            if options.is_empty() {
                return None;
            }
        }
        let title = text(field, "title").unwrap_or(key);
        let mut question = format!("{message}\n{title}");
        if let Some(detail) = text(field, "description") {
            question.push_str(&format!(" — {detail}"));
        }
        items.push(QuestionItem {
            header: format!("MCP · {server} / {key}"),
            question,
            other: options.is_empty(),
            options,
            multi: false,
            key: key.clone(),
        });
    }
    if let Some(order) = order {
        items.sort_by_key(|item| {
            (order.iter())
                .position(|key| key.as_str() == Some(&item.key))
                .unwrap_or(usize::MAX)
        });
    }
    Some(Question {
        id: id.clone(),
        items,
    })
}

/// 答案变成答复：动作（`accept`、`decline`、`cancel`）和内容。答案和问题对不上时拒绝。
pub(crate) fn reply(form: &Question, answers: Option<Vec<Vec<String>>>) -> (&'static str, Json) {
    let Some(answers) = answers else {
        return ("cancel", Json::Null);
    };
    let mut content = BTreeMap::new();
    if answers.len() == form.items.len() {
        for (item, answer) in form.items.iter().zip(answers) {
            let [value] = answer.as_slice() else { break };
            if !item.other && !item.options.iter().any(|o| o.label == *value) {
                break;
            }
            content.insert(item.key.clone(), Json::String(value.clone()));
        }
    }
    if content.len() == form.items.len() {
        ("accept", Json::Object(content))
    } else {
        ("decline", Json::Null)
    }
}

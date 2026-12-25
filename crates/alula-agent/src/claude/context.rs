//! Claude 的上下文用量控制请求。旧版不支持时不打扰用户。

use winc_config::Json;

use super::{INIT_ID, Session, answered, field};
use crate::chat::context::{Category, CategoryName, ContextUsage, Details, Kind, count};
use crate::chat::{Event, Handled};

const PREFIX: &str = "winc-context-";

#[derive(Debug, Default)]
pub(super) struct Requests {
    pending: Option<String>,
    refresh: bool,
    unsupported: bool,
}

impl Session {
    pub(super) fn usage_request(&mut self) -> Option<String> {
        if self.usage.unsupported || self.usage.pending.is_some() {
            return None;
        }
        self.next_id += 1;
        let id = format!("{PREFIX}{}", self.next_id);
        let request = Json::object([("subtype", Json::String("get_context_usage".into()))]);
        let line = self.control_request(&id, request);
        self.usage.pending = Some(id);
        Some(line)
    }

    pub(super) fn refresh_usage(&mut self, out: &mut Handled) {
        if out.events.iter().any(|e| {
            matches!(
                e,
                Event::Ready { .. } | Event::TurnDone { .. } | Event::Compaction(true)
            )
        }) {
            // 旧请求发出后又结束了一轮或完成了压缩，等它回来再补问一次。
            self.usage.refresh = self.usage.pending.is_some();
            out.send.extend(self.usage_request());
        }
    }

    pub(super) fn control_answer(&mut self, response: Option<&Json>, out: &mut Handled) {
        let Some(reply) = response else { return };
        if self.withdrawn(reply, out) || self.task_stopped(reply, out) {
            return;
        }
        let id = field(reply, "request_id");
        if !id.starts_with(PREFIX) {
            answered(response, out);
            // `system/init` 要等第一个问题才来；续上的会话在那之前就该看得到用量。
            if id == INIT_ID && field(reply, "subtype") == "success" {
                out.send.extend(self.usage_request());
            }
            return;
        }
        if self.usage.pending.as_deref() != Some(id) {
            return;
        }
        self.usage.pending = None;
        match field(reply, "subtype") {
            "success" => {
                if let Some(usage) = reply.get("response").and_then(parse) {
                    out.events.push(Event::Context(Box::new(usage)));
                }
            }
            "error" => self.usage.unsupported = true,
            _ => {}
        }
        if std::mem::take(&mut self.usage.refresh) {
            out.send.extend(self.usage_request());
        }
    }
}

fn category(item: &Json) -> Option<Category> {
    use CategoryName::*;
    let id = field(item, "id");
    let name = match id {
        "system_prompt" => SystemPrompt,
        "system_tools" | "system_tools_deferred" => SystemTools,
        "mcp_tools" | "mcp_tools_deferred" => McpTools,
        "mcp_instructions" => McpInstructions,
        "custom_agents" => CustomAgents,
        "memory_files" => MemoryFiles,
        "skills" => Skills,
        "messages" => Messages,
        "autocompact_buffer" => Buffer,
        "free_space" => Free,
        _ => match field(item, "name") {
            "" if id.is_empty() => return None,
            "" => Other(id.to_owned()),
            other => Other(other.to_owned()),
        },
    };
    let kind = match field(item, "kind") {
        "used" => Kind::Used,
        "deferred" => Kind::Deferred,
        "buffer" => Kind::Buffer,
        "free" => Kind::Free,
        _ if item.get("isDeferred").and_then(Json::as_bool) == Some(true)
            || id.ends_with("_deferred") =>
        {
            Kind::Deferred
        }
        _ if name == Buffer => Kind::Buffer,
        _ if name == Free => Kind::Free,
        _ => Kind::Used,
    };
    Some(Category {
        name,
        tokens: count(item, "tokens")?,
        kind,
    })
}

fn parse(body: &Json) -> Option<ContextUsage> {
    let mut categories: Vec<_> = body
        .get("categories")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(category)
        .collect();
    categories.sort_by_key(|c| c.kind == Kind::Deferred);
    let used = count(body, "totalTokens").or_else(|| {
        categories
            .iter()
            .filter(|c| c.kind == Kind::Used)
            .map(|c| c.tokens)
            .reduce(u64::saturating_add)
    })?;
    let mut usage = ContextUsage::new(used, count(body, "maxTokens"));
    if usage.max.is_some()
        && let Some(percent) = count(body, "percentage").filter(|&n| n <= 100)
    {
        usage.percent = Some(percent as u8);
    }
    if body.get("isAutoCompactEnabled").and_then(Json::as_bool) != Some(false) {
        usage.auto_compact_at = count(body, "autoCompactThreshold").filter(|&n| n > 0);
    }
    usage.categories = categories;
    let skills = body.get("skills").and_then(|s| s.get("skillFrontmatter"));
    for (name, list, key) in [
        (CategoryName::McpTools, body.get("mcpTools"), "name"),
        (CategoryName::MemoryFiles, body.get("memoryFiles"), "path"),
        (CategoryName::CustomAgents, body.get("agents"), "agentType"),
        (CategoryName::Skills, skills, "name"),
    ] {
        let Some(list) = list.and_then(Json::as_array) else {
            continue;
        };
        let mut items: Vec<_> = list
            .iter()
            .filter_map(|item| {
                let label = field(item, key);
                if label.is_empty() {
                    return None;
                }
                Some((label.to_owned(), count(item, "tokens")?))
            })
            .collect();
        if !items.is_empty() {
            items.sort_by_key(|item| std::cmp::Reverse(item.1));
            usage.details.push(Details { name, items });
        }
    }
    Some(usage)
}

//! 子代理的工具调用按 `parent_tool_use_id` 归到对应的任务。

use super::{Json, detail, field, is_agent};
use crate::chat::{AgentDetail, Handled};

pub(super) fn tool(parent: &str, id: &str, name: &str, input: &Json, out: &mut Handled) {
    if is_agent(name) {
        out.agent_detail(id, AgentDetail::Prompt, field(input, "prompt"));
    }
    if !parent.is_empty() {
        let target = match name {
            "Bash" | "PowerShell" => field(input, "command").chars().take(512).collect(),
            _ => detail(name, input),
        };
        out.agent_detail(parent, AgentDetail::Activity, &format!("{name} {target}"));
    }
}

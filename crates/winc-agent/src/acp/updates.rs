//! 增量通知。审批里的预览不算写入，只有成功结束的工具才记入改动列表。
use super::{Event, Handled, Json, Session, Turn, array, field, text};
use crate::chat::context::{ContextUsage, count};
use crate::chat::{FileChange, PlanStep, StepStatus, ToolAction, ToolOutcome, clip_output};
use crate::commands::SlashCommand;
use std::ops::Range;
use winc_core::diff::{LineHunk, line_hunks, lines};

impl Session {
    pub(super) fn update(&mut self, update: &Json, out: &mut Handled) {
        let kind = text(update, "sessionUpdate");
        // ACP 没有单独的开始通知，收到本轮的首条内容时报告一次。
        if matches!(
            kind,
            "agent_message_chunk"
                | "agent_thought_chunk"
                | "tool_call"
                | "tool_call_update"
                | "plan"
        ) && let Some(turn) = &mut self.turn
            && !turn.started
        {
            turn.started = true;
            out.events.push(Event::TurnStarted);
        }
        match kind {
            "config_option_update" => self.options.update(update, out),
            "current_mode_update" => {
                let mode = text(update, "currentModeId").to_owned();
                self.options.mode_changed(mode, out);
            }
            "available_commands_update" => {
                let commands: Vec<_> = array(update, "availableCommands")
                    .iter()
                    .filter_map(|cmd| {
                        let name = text(cmd, "name").trim_start_matches('/');
                        (!name.is_empty()).then(|| SlashCommand {
                            name: name.into(),
                            description: text(cmd, "description").into(),
                            hint: text(field(cmd, "input"), "hint").into(),
                            skill: None,
                        })
                    })
                    .collect();
                self.can_compact = commands.iter().any(|c: &SlashCommand| c.name == "compact");
                out.events.push(Event::Commands(commands));
            }
            "session_info_update" => {
                let title = text(update, "title").trim();
                if !title.is_empty() {
                    out.events.push(Event::SessionTitle(title.into()));
                }
            }
            // 用量不是本轮内容，回合内外和历史回放里都直接上报。
            // 压缩时报的是压缩请求自己的用量，比压缩前还大；压缩后的用量要到下次回答才有。
            "usage_update" if self.turn.as_ref().is_some_and(|t| t.compacting.is_some()) => {}
            "usage_update" => {
                if let Some(used) = count(update, "used").filter(|&n| n > 0) {
                    let usage = ContextUsage::new(used, count(update, "size"));
                    out.events.push(Event::Context(Box::new(usage)));
                }
            }
            _ if self.resume.is_some() => self.history.replay(update),
            "plan" => {
                let steps = array(update, "entries")
                    .iter()
                    .map(|step| PlanStep {
                        text: text(step, "content").into(),
                        status: StepStatus::parse(text(step, "status")),
                    })
                    .collect();
                out.events.push(Event::Plan(steps));
            }
            _ => {
                if let Some(turn) = &mut self.turn {
                    match kind {
                        "agent_message_chunk" | "agent_thought_chunk" => {
                            turn.chunk(update, kind == "agent_thought_chunk", out)
                        }
                        "tool_call" | "tool_call_update" => turn.tool(update, out),
                        _ => {}
                    }
                }
            }
        }
    }
}

impl Turn {
    pub(super) fn end_thinking(&mut self, out: &mut Handled) {
        if std::mem::take(&mut self.thinking) {
            out.events.push(Event::ThinkingDone);
        }
    }

    fn chunk(&mut self, update: &Json, thinking: bool, out: &mut Handled) {
        let value = text(field(update, "content"), "text");
        if thinking {
            if !self.thinking {
                self.thinking = true;
                out.events.push(Event::Thinking(String::new()));
            }
            if !value.is_empty() {
                out.events.push(Event::Thinking(value.into()));
            }
            return;
        }
        self.end_thinking(out);
        if let Some(text) = &mut self.compacting {
            text.push_str(value);
            return;
        }
        let id = text(update, "messageId");
        if self.message.as_deref() != Some(id) {
            out.events.extend(self.held.release().map(Event::Text));
            if self.message.is_some() {
                out.events.push(Event::MessageDone);
            }
            self.message = Some(id.into());
            self.held = Default::default();
        }
        out.events.extend(self.held.push(value).map(Event::Text));
    }

    fn tool(&mut self, update: &Json, out: &mut Handled) {
        self.end_thinking(out);
        out.events.extend(self.held.release().map(Event::Text));
        let id = text(update, "toolCallId").to_owned();
        if id.is_empty() {
            return;
        }
        let status = text(update, "status");
        let tool = self.tools.entry(id.clone()).or_default();
        tool.merge(update);
        let action = match &tool.command {
            Some(command) => ToolAction::Command(command.clone()),
            None => ToolAction::Dynamic(tool.title.clone()),
        };
        let outcome = matches!(status, "completed" | "failed" | "cancelled").then(|| ToolOutcome {
            exit: tool.exit,
            status: status.into(),
            output: clip_output(&tool.output),
        });
        let done = outcome.is_some();
        out.events.push(Event::ToolActivity {
            id: id.clone(),
            action,
            outcome,
        });
        if done
            && let Some(tool) = self.tools.remove(&id)
            && status == "completed"
        {
            if let Some(text) = tool.plan {
                // 计划写在它自己的目录里，不算改了项目的文件。
                out.events.push(Event::Proposal {
                    id,
                    text,
                    done: true,
                });
            } else if !tool.changes.is_empty() {
                out.events.push(Event::Files(tool.changes));
            }
        }
    }
}

#[derive(Default, Clone)]
pub(super) struct Tool {
    pub title: String,
    pub detail: String,
    pub command: Option<String>,
    pub changes: Vec<FileChange>,
    pub output: String,
    /// 命令的退出码；失败的命令也可能报 `completed`，只看状态会当成成功。
    pub exit: Option<i64>,
    /// 写的是请用户确认的计划：全文。
    pub plan: Option<String>,
}

// agy 在 Windows 盘符路径前可能多给一个斜杠。保留其他路径的原始写法。
fn tool_path(path: &str) -> &str {
    #[cfg(windows)]
    if let [b'/', drive, b':', b'/' | b'\\', ..] = path.as_bytes()
        && drive.is_ascii_alphabetic()
    {
        return &path[1..];
    }
    path
}

pub(super) fn tool_title(title: &str) -> String {
    match title.strip_prefix("File ") {
        Some(path) => format!("File {}", tool_path(path)),
        None => title.into(),
    }
}

impl Tool {
    pub(super) fn merge(&mut self, item: &Json) {
        let title = text(item, "title");
        if !title.is_empty() {
            self.title = tool_title(title);
        }
        if let Some(input) = item.get("rawInput").filter(|v| **v != Json::Null) {
            self.detail = input.compact();
            let asks = input
                .get("ArtifactMetadata")
                .and_then(|m| m.get("RequestFeedback"));
            self.plan = (asks.and_then(Json::as_bool) == Some(true))
                .then(|| text(input, "Content").to_owned())
                .filter(|plan| !plan.trim().is_empty());
            self.command = input
                .get("CommandLine")
                .and_then(Json::as_str)
                .or_else(|| input.get("command").and_then(Json::as_str))
                .map(str::to_owned);
        }
        if self.detail.is_empty() {
            self.detail = array(item, "locations")
                .iter()
                .map(|v| tool_path(text(v, "path")))
                .collect::<Vec<_>>()
                .join("\n");
        }
        let mut messages = Vec::new();
        for block in array(item, "content") {
            match text(block, "type") {
                "diff" => {
                    if let Some(change) = file_change(block) {
                        self.changes.retain(|c| c.path != change.path);
                        self.changes.push(change);
                    }
                }
                "content" => messages.push(text(field(block, "content"), "text")),
                _ => {}
            }
        }
        if !messages.is_empty() {
            self.output = clip_output(&messages.join("\n"));
        } else if let Some(raw) = item.get("rawOutput").filter(|v| **v != Json::Null) {
            self.output = raw
                .as_str()
                .map(clip_output)
                .unwrap_or_else(|| clip_output(&raw.compact()));
        }
        if let Some(code) = item
            .get("rawOutput")
            .and_then(|raw| raw.get("exit_code"))
            .and_then(Json::as_number)
            .filter(|n| n.fract() == 0.0)
        {
            self.exit = Some(code as i64);
        }
    }
}

fn file_change(block: &Json) -> Option<FileChange> {
    let path = block.get("path")?.as_str().filter(|p| !p.is_empty())?;
    let old = match block.get("oldText") {
        None | Some(Json::Null) => None,
        Some(v) => Some(v.as_str()?),
    };
    let new = match block.get("newText")? {
        Json::Null => None,
        v => Some(v.as_str()?),
    };
    if old == new {
        return None;
    }
    let kind = if old.is_none() {
        "add"
    } else if new.is_none() {
        "delete"
    } else {
        "update"
    };
    Some(FileChange {
        path: tool_path(path).into(),
        kind: kind.into(),
        original: Some(old.unwrap_or_default().into()),
        written: new.map(str::to_owned),
        diff: diff(old.unwrap_or_default(), new.unwrap_or_default()),
    })
}

// 每处改动一段，不带没变的行：界面按这里的 `+`、`-` 计数。核对写入另用全文。
fn diff(old: &str, new: &str) -> String {
    let (a, b) = (lines(old), lines(new));
    let mut patch = String::new();
    for LineHunk { old, new } in line_hunks(old, new) {
        // 没有行的一侧写它前面那一行的行号。
        let range =
            |r: &Range<usize>| format!("{},{}", r.start + usize::from(!r.is_empty()), r.len());
        patch.push_str(&format!("@@ -{} +{} @@\n", range(&old), range(&new)));
        for (mark, lines) in [('-', &a[old]), ('+', &b[new])] {
            for line in lines {
                patch.push(mark);
                patch.push_str(line);
                if !line.ends_with('\n') {
                    patch.push_str("\n\\ No newline at end of file\n");
                }
            }
        }
    }
    patch
}

//! Claude 的后台任务。2.1.358 实际送来的顺序：
//!
//! - 开始：`background_tasks_changed`（现在在后台的全部任务）、`task_started`，接着是工具的结果，里面有
//!   输出文件的路径（`backgroundTaskId`、`backgroundOutputPath`）；
//! - 结束：`task_updated`（`patch.status`）、`task_notification`（结果、用时、输出文件）、
//!   `background_tasks_changed`；
//! - 停止：控制请求 `stop_task`。先来上面三条，再来答复；编号不存在时也答成功。
//!
//! 运行得稍久的前台命令也有 `task_started`，`is_backgrounded` 为假，只有转到后台才上报。

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use winc_config::Json;

use super::{Session, field, is_agent};
use crate::chat::{Background, BackgroundEnd, BackgroundKind, Event, Handled};

/// 停止请求的编号前缀，后面是任务的编号。
const PREFIX: &str = "winc-stop-";

/// 见过的任务，按编号。
#[derive(Debug, Default)]
pub(super) struct Tasks(HashMap<String, Task>);

#[derive(Debug)]
struct Task {
    kind: BackgroundKind,
    /// 开始它的那次工具调用；子代理的 [`Event::SubAgent`] 用的是这个编号。
    tool: String,
    title: String,
    command: String,
    since: Instant,
    /// 上报过开始。
    shown: bool,
    running: bool,
}

impl Tasks {
    pub(super) fn agent_detail(&self, message: &Json, out: &mut Handled) {
        use crate::chat::AgentDetail;
        let task = self.0.get(field(message, "task_id"));
        let tool = match task {
            Some(t) if t.kind == BackgroundKind::Agent => &t.tool,
            Some(_) => return,
            None => field(message, "tool_use_id"),
        };
        match field(message, "subtype") {
            "task_progress" => {
                out.agent_detail(tool, AgentDetail::Activity, field(message, "description"))
            }
            "task_notification" => {
                out.agent_detail(tool, AgentDetail::Activity, field(message, "summary"))
            }
            "task_updated" => {
                if let Some(patch) = message.get("patch") {
                    out.agent_detail(tool, AgentDetail::Output, field(patch, "error"));
                }
            }
            _ => {}
        }
    }

    /// 工具调用 `tool` 开始的子代理还在后台运行：调用已经返回，但它还没做完。
    pub(super) fn agent_running(&self, tool: &str) -> bool {
        (self.0.values()).any(|t| t.tool == tool && t.shown && t.running)
    }

    /// 上报 `id` 在后台运行；没见过、已经结束或上报过的不报。
    fn show(&mut self, id: &str, out: &mut Handled) {
        let Some(task) = self.0.get_mut(id).filter(|t| t.running && !t.shown) else {
            return;
        };
        task.shown = true;
        out.events.push(Event::Background(Background::Started {
            id: id.to_owned(),
            kind: task.kind,
            title: task.title.clone(),
            command: task.command.clone(),
            ran: task.since.elapsed(),
        }));
        if task.kind == BackgroundKind::Agent {
            out.events.push(Event::SubAgent {
                id: task.tool.clone(),
                title: task.title.clone(),
                done: None,
            });
        }
    }

    /// 任务结束；没上报过开始的（一直在前台）不报。
    fn end(&mut self, update: Background, out: &mut Handled) {
        let Background::Ended { id, end, .. } = &update else {
            return;
        };
        let Some(task) = self.0.get_mut(id) else {
            return;
        };
        let first = std::mem::replace(&mut task.running, false);
        if !task.shown {
            self.0.remove(id);
            return;
        }
        if first && task.kind == BackgroundKind::Agent {
            out.events.push(Event::SubAgent {
                id: task.tool.clone(),
                title: String::new(),
                done: Some(*end == BackgroundEnd::Done),
            });
        }
        out.events.push(Event::Background(update));
    }
}

impl Session {
    /// 处理和后台任务有关的 `system` 消息；不是的返回假。
    pub(super) fn background(&mut self, message: &Json, out: &mut Handled) -> bool {
        match field(message, "subtype") {
            "task_started" => self.task_started(message, out),
            "task_updated" => self.task_updated(message, out),
            "task_notification" => self.task_notified(message, out),
            "background_tasks_changed" => self.tasks_changed(message, out),
            _ => return false,
        }
        true
    }

    fn task_started(&mut self, message: &Json, out: &mut Handled) {
        let id = field(message, "task_id");
        let flag = |key: &str| message.get(key).and_then(Json::as_bool);
        // `skip_transcript` 是 Claude Code 自己的杂务，不是用户要的。
        if id.is_empty() || flag("skip_transcript") == Some(true) {
            return;
        }
        let tool = field(message, "tool_use_id");
        let (name, input) = match self.tools.get(tool) {
            Some((name, input)) => (name.as_str(), input),
            None => ("", &Json::Null),
        };
        let kind = match field(message, "task_type") {
            "local_agent" => BackgroundKind::Agent,
            _ if is_agent(name) => BackgroundKind::Agent,
            "local_bash" => BackgroundKind::Command,
            _ => BackgroundKind::Other,
        };
        // 旧版本没有 `is_backgrounded`，看调用时有没有要求放到后台。
        let background = flag("is_backgrounded").unwrap_or_else(|| {
            input.get("run_in_background").and_then(Json::as_bool) == Some(true)
        });
        // 接着用做完的子代理时编号不变，仍算原来那一个。
        let known = self.background.0.get(id).map(|t| t.tool.clone());
        let task = Task {
            kind,
            tool: known.unwrap_or_else(|| match tool {
                "" => id.to_owned(),
                tool => tool.to_owned(),
            }),
            title: field(message, "description").to_owned(),
            command: field(input, "command").to_owned(),
            since: Instant::now(),
            shown: false,
            running: true,
        };
        self.background.0.insert(id.to_owned(), task);
        if background {
            self.background.show(id, out);
        }
    }

    fn task_updated(&mut self, message: &Json, out: &mut Handled) {
        let id = field(message, "task_id");
        let Some(patch) = message.get("patch") else {
            return;
        };
        if patch.get("is_backgrounded").and_then(Json::as_bool) == Some(true) {
            self.background.show(id, out);
        }
        let Some(end) = ended(field(patch, "status")) else {
            return;
        };
        let mut update = Background::ended(id, end);
        if let Background::Ended { error, .. } = &mut update {
            *error = said(field(patch, "error"));
        }
        self.background.end(update, out);
    }

    fn task_notified(&mut self, message: &Json, out: &mut Handled) {
        let id = field(message, "task_id");
        let Some(end) = ended(field(message, "status")) else {
            return;
        };
        self.output_file(id, field(message, "output_file"), out);
        let summary = field(message, "summary");
        let exit = exit_code(summary);
        let took = message.get("duration_ms").and_then(Json::as_number);
        let update = Background::Ended {
            id: id.to_owned(),
            end,
            exit,
            // 说得出退出码的不用再说一遍。
            error: said(summary).filter(|_| end == BackgroundEnd::Failed && exit.is_none()),
            took: took.map(|ms| Duration::from_millis(ms.max(0.0) as u64)),
            output: None,
        };
        self.background.end(update, out);
    }

    /// 现在在后台的全部任务：补上转到后台的，去掉没说一声就没有了的。
    fn tasks_changed(&mut self, message: &Json, out: &mut Handled) {
        let Some(tasks) = message.get("tasks").and_then(Json::as_array) else {
            return;
        };
        let now: Vec<&str> = tasks.iter().map(|t| field(t, "task_id")).collect();
        for id in &now {
            self.background.show(id, out);
        }
        let mut gone: Vec<String> = (self.background.0.iter())
            .filter(|(id, t)| t.shown && t.running && !now.contains(&id.as_str()))
            .map(|(id, _)| id.clone())
            .collect();
        gone.sort();
        for id in gone {
            let update = Background::ended(&id, BackgroundEnd::Unknown);
            self.background.end(update, out);
        }
    }

    /// 工具的结构化结果里说命令放到了后台、输出写在哪里。
    pub(super) fn task_output(&mut self, result: Option<&Json>, out: &mut Handled) {
        let Some(result) = result else { return };
        let id = field(result, "backgroundTaskId");
        if !id.is_empty() {
            self.background.show(id, out);
            self.output_file(id, field(result, "backgroundOutputPath"), out);
        }
    }

    /// 子代理的文件是它的整段记录，不是给人看的输出，不报。
    fn output_file(&self, id: &str, file: &str, out: &mut Handled) {
        let file = PathBuf::from(file);
        let wanted =
            (self.background.0.get(id)).is_some_and(|t| t.shown && t.kind != BackgroundKind::Agent);
        if wanted && file.is_absolute() {
            let id = id.to_owned();
            let update = Background::Output { id, file };
            out.events.push(Event::Background(update));
        }
    }

    pub(super) fn stop_task(&mut self, id: &str) -> Option<String> {
        let task = self.background.0.get(id)?;
        if !task.running {
            return None;
        }
        let request = Json::object([
            ("subtype", Json::String("stop_task".into())),
            ("task_id", Json::String(id.to_owned())),
        ]);
        Some(self.control_request(&format!("{PREFIX}{id}"), request))
    }

    /// 停止的答复；不是停止的返回假。
    pub(super) fn task_stopped(&mut self, reply: &Json, out: &mut Handled) -> bool {
        let Some(id) = field(reply, "request_id").strip_prefix(PREFIX) else {
            return false;
        };
        // 停下来的消息在答复之前就到了；还在运行就是没停成，哪怕答的是成功。
        if self.background.0.get(id).is_some_and(|t| t.running) {
            out.events.push(Event::Background(Background::StopFailed {
                id: id.to_owned(),
                error: said(field(reply, "error")),
            }));
        }
        true
    }
}

fn said(text: &str) -> Option<String> {
    Some(text.trim().to_owned()).filter(|t| !t.is_empty())
}

/// 状态说明任务结束了时，是怎么结束的。`task_updated` 把停止写成 `killed`，通知里是 `stopped`。
fn ended(status: &str) -> Option<BackgroundEnd> {
    Some(match status {
        "completed" => BackgroundEnd::Done,
        "failed" => BackgroundEnd::Failed,
        "killed" | "stopped" => BackgroundEnd::Stopped,
        _ => return None,
    })
}

/// 说明里的退出码：`… completed (exit code 0)`、`… failed with exit code 3`。
fn exit_code(summary: &str) -> Option<i64> {
    let (_, code) = summary.rsplit_once("exit code ")?;
    code.trim_end_matches(')').parse().ok()
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod tests;

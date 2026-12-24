//! 给 Claude 的工具说明和参数检查。

use alula_agent::chat::HostTool;
use winc_config::Json;

use super::{Call, number};

pub(in crate::app::agent) fn tools() -> Vec<HostTool> {
    fn tool(name: &str, description: &str, keys: &[(&str, &str)]) -> HostTool {
        let properties = keys
            .iter()
            .map(|&(k, help)| {
                let kind = if k == "id" { "integer" } else { "string" };
                (
                    k,
                    Json::object([
                        ("type", Json::String(kind.into())),
                        ("description", Json::String(help.into())),
                    ]),
                )
            })
            .collect::<Vec<_>>();
        let required = keys.iter().map(|&(k, _)| Json::String(k.into())).collect();
        HostTool {
            name: name.into(),
            description: description.into(),
            schema: Json::object([
                ("type", Json::String("object".into())),
                ("properties", Json::object(properties)),
                ("required", Json::Array(required)),
            ]),
        }
    }

    let id = ("id", "Task number returned by delegate in this session.");
    vec![
        tool(
            "delegate",
            "The user enabled 'Claude leads, Codex implements'. Investigate and define scope. \
             Delegate implementation even for small changes. Codex cannot see this conversation. \
             Write a self-contained task with the goal, verified state and file names, required \
             behavior and edge cases, exclusions and checks to run. An automatic message will \
             deliver the result. Do not poll. For here, do not edit this folder meanwhile. Check the actual diff \
             and run targeted checks before accepting. Use follow_up for corrections, then integrate reviewed worktree tasks and report \
             to the user including anything unverified.",
            &[
                (
                    "place",
                    "Use here for a single task. Use worktree only for several independent tasks touching different files. A new worktree has no build cache. At most three can run at once.",
                ),
                (
                    "title",
                    "Short task title in the user's language, at most 100 characters.",
                ),
                (
                    "task",
                    "Complete instructions with scope, files, edge cases and checks. Use the user's language: they read this before approving.",
                ),
            ],
        ),
        tool(
            "follow_up",
            "After reviewing the diff and running targeted checks, request corrections to an idle task. \
             Give the location, problem and expected result. Never resume an interrupted task unless the user asks. \
             Wait for the automatic report without polling or editing the folder. Review again before integrate for worktree tasks.",
            &[
                id,
                (
                    "message",
                    "Correction request with location, problem and expected result.",
                ),
            ],
        ),
        tool(
            "integrate",
            "Only after reviewing the diff, merge one worktree task at a time into the lead directory as uncommitted changes. Then run checks again there because tasks that pass individually may fail together.",
            &[id],
        ),
        tool(
            "status",
            "Get state, activity, changed files and rework count on request. Do not poll.",
            &[id],
        ),
        tool(
            "stop",
            "Interrupt a task's current turn, if running.",
            &[id],
        ),
    ]
}

/// 参数检查通过后的工具请求。
pub(super) enum Request {
    Delegate {
        title: String,
        task: String,
        worktree: bool,
    },
    FollowUp {
        id: u32,
        message: String,
    },
    Integrate(u32),
    Status(u32),
    Stop(u32),
}

impl Call {
    pub(super) fn request(&self) -> Result<Request, String> {
        let field = |key: &str| {
            self.args
                .get(key)
                .and_then(Json::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| format!("{key} must be a non-empty string"))
        };
        let id = || {
            number(&self.args, "id")
                .filter(|n| *n > 0)
                .ok_or("id must be a positive integer")
        };
        Ok(match self.name.as_str() {
            "delegate" => {
                let title = field("title")?;
                if title.chars().count() > 100 {
                    return Err("title exceeds 100 characters".into());
                }
                Request::Delegate {
                    title,
                    task: field("task")?,
                    worktree: match field("place")?.as_str() {
                        "here" => false,
                        "worktree" => true,
                        _ => return Err("place must be here or worktree".into()),
                    },
                }
            }
            "follow_up" => Request::FollowUp {
                id: id()?,
                message: field("message")?,
            },
            "integrate" => Request::Integrate(id()?),
            "status" => Request::Status(id()?),
            "stop" => Request::Stop(id()?),
            _ => return Err("Unknown tool".into()),
        })
    }
}

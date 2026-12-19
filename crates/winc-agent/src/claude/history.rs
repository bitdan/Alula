//! 从会话文件里读出已有的消息：提问、回答的文字，用过的工具和它们的结果。

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

use winc_config::Json;

use super::{Done, blocks, field, project_dir, requests, result_text, tool_done, user_text};
use crate::chat::{Event, Past, ToolAction, ToolOutcome};

/// 会话 `id` 里已有的消息。
pub(crate) fn past(cwd: &Path, id: &str) -> Vec<Past> {
    let path = project_dir(cwd).map(|d| d.join(format!("{id}.jsonl")));
    let Some(file) = path.and_then(|p| std::fs::File::open(p).ok()) else {
        return Vec::new();
    };
    read(BufReader::new(file).lines().map_while(Result::ok))
}

fn read(lines: impl Iterator<Item = String>) -> Vec<Past> {
    let mut out = Vec::new();
    // 还没读到结果的工具：在 `out` 里的位置、名字、参数。
    let mut tools: HashMap<String, (usize, String, Json)> = HashMap::new();
    for line in lines {
        let Some(message) = Json::parse(&line) else {
            continue;
        };
        if message.get("isSidechain").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        match field(&message, "type") {
            "user" => {
                let result = message.get("toolUseResult");
                for block in blocks(&message) {
                    if field(block, "type") == "tool_result"
                        && let Some((at, name, input)) = tools.remove(field(block, "tool_use_id"))
                        && let Some(item) = out.get_mut(at)
                    {
                        let done = Done {
                            ok: block.get("is_error").and_then(Json::as_bool) != Some(true),
                            output: result_text(block.get("content")),
                            result,
                        };
                        *item = tool(&name, &input, done);
                    }
                }
                if let Some(text) = user_text(&message) {
                    out.push(Past::User(text));
                }
            }
            "assistant" => {
                for block in blocks(&message) {
                    match field(block, "type") {
                        "text" if !field(block, "text").trim().is_empty() => {
                            out.push(Past::Assistant(field(block, "text").to_owned()));
                        }
                        "tool_use" => {
                            let name = field(block, "name");
                            let input = block.get("input").unwrap_or(&Json::Null);
                            if name == requests::EXIT_PLAN && !field(input, "plan").is_empty() {
                                out.push(Past::Proposal {
                                    text: field(input, "plan").trim().to_owned(),
                                    actionable: false,
                                });
                                continue;
                            }
                            let at = out.len();
                            // 结果读到时换掉；读不到的是没做完就停了。
                            let done = Done {
                                ok: false,
                                output: String::new(),
                                result: None,
                            };
                            out.push(tool(name, input, done));
                            let id = field(block, "id").to_owned();
                            tools.insert(id, (at, name.to_owned(), input.clone()));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// 一个工具，和正在对话时显示的一样。
fn tool(name: &str, input: &Json, done: Done<'_>) -> Past {
    match tool_done(name, input, done) {
        Event::CommandDone {
            command,
            exit,
            status,
            output,
        } => Past::Tool {
            action: ToolAction::Command(command),
            outcome: ToolOutcome {
                exit,
                status,
                output,
            },
        },
        Event::Files(mut changes) => {
            for change in &mut changes {
                (change.original, change.written) = (None, None);
            }
            Past::Files(changes)
        }
        Event::Step { text, ok, output } => Past::Step { text, ok, output },
        _ => Past::Step {
            text: name.to_owned(),
            ok: true,
            output: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lead_note_is_a_separate_final_block_and_never_history() {
        use crate::chat::{Input, LeadNote, Protocol};
        let mut s = super::super::Session::default();
        for note in [LeadNote::Enabled, LeadNote::Disabled] {
            let text = "Question about Alula\nSecond line";
            let sent = s.ask_with_note(vec![Input::Text(text.into())], Some(note));
            let line = Json::parse(&sent[0]).unwrap();
            let [question, extra] = blocks(&line) else {
                panic!("{sent:?}")
            };
            assert_eq!(field(question, "text"), text);
            assert_eq!(field(extra, "type"), "text");
            assert_eq!(field(extra, "text"), note.text());
            assert_eq!(user_text(&line).as_deref(), Some(text));
            assert_eq!(read(sent.into_iter()), [Past::User(text.into())]);
            let merged = Json::object([
                ("type", Json::String("user".into())),
                (
                    "message",
                    Json::object([("content", Json::String(format!("{text}\n{}", note.text())))]),
                ),
            ]);
            assert_eq!(user_text(&merged).as_deref(), Some(text));
        }
        let sent = s.ask(vec![Input::Text("/help".into())]);
        assert_eq!(blocks(&Json::parse(&sent[0]).unwrap()).len(), 1);
    }

    #[test]
    fn alula_names_match_the_live_protocol() {
        use crate::chat::{HostTool, Protocol};
        for tool in ["delegate", "follow_up"] {
            let name = format!("mcp__alula__{tool}");
            let call=r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"NAME","input":{"title":"fix","task":"edit","id":1,"message":"retry"}}]}}"#.replace("NAME",&name);
            let result = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":[{"type":"text","text":"Task 1 accepted"}],"is_error":false}]}}"#;
            let mut live = super::super::Session::default();
            live.set_host_tools(vec![HostTool {
                name: tool.into(),
                description: String::new(),
                schema: Json::Null,
            }]);
            live.handle(&call);
            assert!(
                !live
                    .handle(result)
                    .events
                    .iter()
                    .any(|e| matches!(e, Event::Step { .. }))
            );
            let past = read([call, result.into()].into_iter());
            assert!(matches!(&past[..],[Past::Step{text,ok:true,..}] if text==&name));
        }
    }

    #[test]
    fn tools_come_back_with_their_results() {
        let lines = [
            r#"{"type":"user","message":{"role":"user","content":"跑测试"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Bash","input":{"command":"cargo test"}},{"type":"tool_use","id":"b","name":"Read","input":{"file_path":"x.rs"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"b","content":"fn x() {}"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","is_error":true,"content":"1 failed"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"c","name":"Edit","input":{"file_path":"x.rs","old_string":"a","new_string":"b"}}]}}"#,
            r#"{"type":"user","toolUseResult":{"filePath":"x.rs","originalFile":"a"},"message":{"content":[{"type":"tool_result","tool_use_id":"c","content":"ok"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"好了"}]}}"#,
        ];
        let past = read(lines.into_iter().map(str::to_owned));
        assert_eq!(past.len(), 5);
        assert_eq!(past[0], Past::User("跑测试".into()));
        assert_eq!(
            past[1],
            Past::Tool {
                action: ToolAction::Command("cargo test".into()),
                outcome: ToolOutcome {
                    exit: None,
                    status: "failed".into(),
                    output: "1 failed".into(),
                },
            }
        );
        assert!(matches!(&past[2], Past::Step { ok: true, output, .. } if output == "fn x() {}"));
        assert!(
            matches!(&past[3], Past::Files(list) if list[0].path == "x.rs" && list[0].original.is_none())
        );
        assert_eq!(past[4], Past::Assistant("好了".into()));
    }
}

//! 续上的会话里已有的消息：各轮的提问、回答、命令和改的文件。
//!
//! 审查占两轮：外层那轮只有开始、结束的标记和结论，内层那轮才有审查时运行的命令，还带着 Codex
//! 自己写的提示词。内层是在外层里开的（编号按时间排，它更晚），却排在外层前面。提示词不是用户说的，
//! 换成「开始审查」。

use winc_config::Json;

use super::{activity, file_changes};
use crate::chat::{Event, Handled, Past, PastPicture, TurnEnd};
use std::time::Duration;

fn field<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn items(turn: &Json) -> &[Json] {
    turn.get("items").and_then(Json::as_array).unwrap_or(&[])
}

fn is_review(turn: &Json) -> bool {
    items(turn)
        .iter()
        .any(|item| field(item, "type") == "enteredReviewMode")
}

/// 提问里的一张图片：本机的文件，或者直接带着内容。网上的不去取。
fn picture(part: &Json) -> Option<PastPicture> {
    match field(part, "type") {
        "localImage" => Some(PastPicture::File(field(part, "path").into())),
        "image" => {
            let (head, data) = field(part, "url").split_once(',')?;
            let inline = head.starts_with("data:image/") && head.ends_with(";base64");
            inline.then(|| PastPicture::Data(data.to_owned()))
        }
        _ => None,
    }
}

/// `turns` 是已有的各轮，从早到晚。
pub(super) fn past(turns: &[Json]) -> Vec<Past> {
    let mut out = Vec::new();
    let mut entered = false;
    for (index, turn) in turns.iter().enumerate() {
        let inner = turns
            .get(index + 1)
            .is_some_and(|next| is_review(next) && field(turn, "id") > field(next, "id"));
        if inner {
            out.push(Past::Review { done: false });
            entered = true;
        }
        let answered = (items(turn).iter()).any(|item| {
            field(item, "type") == "agentMessage" && !field(item, "text").trim().is_empty()
        });
        // 途中追加的提问不是新的一轮，只有第一个提问带编号。
        let mut id = Some(field(turn, "id")).filter(|id| !id.is_empty());
        for item in items(turn) {
            let text = field(item, "text");
            match field(item, "type") {
                "userMessage" if !inner => {
                    let parts = item.get("content").and_then(Json::as_array).unwrap_or(&[]);
                    let said: Vec<&str> = (parts.iter())
                        .filter_map(|p| p.get("text").and_then(Json::as_str))
                        .collect();
                    let id = id.take();
                    let pictures: Vec<PastPicture> = parts.iter().filter_map(picture).collect();
                    if !said.is_empty() || !pictures.is_empty() {
                        out.extend(id.map(|id| Past::Turn(id.to_owned())));
                        out.push(Past::User(said.join("\n")));
                    }
                    if !pictures.is_empty() {
                        out.push(Past::Pictures(pictures));
                    }
                }
                "agentMessage" if !text.trim().is_empty() => {
                    out.push(Past::Assistant(text.to_owned()));
                }
                "plan" if !text.trim().is_empty() => out.push(Past::Proposal {
                    text: text.to_owned(),
                    actionable: index + 1 == turns.len() && field(turn, "status") == "completed",
                }),
                "enteredReviewMode" if !std::mem::take(&mut entered) => {
                    out.push(Past::Review { done: false });
                }
                "exitedReviewMode" => {
                    out.push(Past::Review { done: true });
                    // 结论通常在后面的回答里又说一遍。
                    let review = field(item, "review");
                    if !answered && !review.trim().is_empty() {
                        out.push(Past::Assistant(review.to_owned()));
                    }
                }
                // 没改成的不算。
                "fileChange" if matches!(field(item, "status"), "" | "completed") => {
                    let mut changes = file_changes(item);
                    for change in &mut changes {
                        (change.original, change.written) = (None, None);
                    }
                    out.push(Past::Files(changes));
                }
                _ => {
                    let mut handled = Handled::default();
                    activity::tool(item, String::new(), true, &mut handled);
                    out.extend(handled.events.into_iter().filter_map(|event| match event {
                        Event::ToolActivity {
                            action,
                            outcome: Some(outcome),
                            ..
                        } => Some(Past::Tool { action, outcome }),
                        _ => None,
                    }));
                }
            }
        }
        // 审查的内层还没完，外层结束时再算。
        let number = |key| turn.get(key).and_then(Json::as_number);
        let at = number("completedAt").map(|secs| secs as u64);
        if let Some(at) = at.filter(|_| !inner) {
            let took = number("durationMs").map(|ms| Duration::from_millis(ms as u64));
            out.push(Past::Ended(TurnEnd {
                at: Some(at),
                took,
                id: None,
            }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{ToolAction, ToolOutcome};

    #[test]
    fn a_finished_turn_says_when_it_ended() {
        let turns = Json::parse(
            r#"[{"id":"01","status":"completed","completedAt":1700000000,"durationMs":2500,"items":[
                {"type":"userMessage","content":[{"type":"text","text":"问"}]},
                {"type":"agentMessage","text":"答"}]},
            {"id":"02","status":"inProgress","completedAt":null,"items":[
                {"type":"userMessage","content":[{"type":"text","text":"又问"}]}]}]"#,
        )
        .unwrap();
        assert_eq!(
            past(turns.as_array().unwrap()),
            [
                Past::Turn("01".into()),
                Past::User("问".into()),
                Past::Assistant("答".into()),
                Past::Ended(TurnEnd {
                    at: Some(1_700_000_000),
                    took: Some(Duration::from_millis(2500)),
                    id: None,
                }),
                Past::Turn("02".into()),
                Past::User("又问".into()),
            ]
        );
    }

    #[test]
    fn a_question_comes_back_with_its_pictures() {
        let turns = Json::parse(
            r#"[{"id":"01","items":[{"type":"userMessage","content":[{"type":"text","text":"看图"},
                {"type":"localImage","path":"/a.png"},{"type":"image","url":"data:image/png;base64,AA=="},
                {"type":"image","url":"https://example.com/a.png"},{"type":"image","fileId":"f"}]},
                {"type":"userMessage","content":[{"type":"localImage","path":"/b.png"}]}]}]"#,
        )
        .unwrap();
        assert_eq!(
            past(turns.as_array().unwrap()),
            [
                Past::Turn("01".into()),
                Past::User("看图".into()),
                Past::Pictures(vec![
                    PastPicture::File("/a.png".into()),
                    PastPicture::Data("AA==".into())
                ]),
                Past::User(String::new()),
                Past::Pictures(vec![PastPicture::File("/b.png".into())]),
            ]
        );
    }

    #[test]
    fn a_review_keeps_its_commands_and_hides_the_prompt_codex_wrote() {
        let turns = Json::parse(
            r#"[
            {"id":"01","status":"interrupted","items":[
                {"type":"userMessage","content":[{"type":"text","text":"先停一下"}]}]},
            {"id":"03","status":"interrupted","items":[
                {"type":"userMessage","content":[{"type":"text","text":"Review the changes"}]},
                {"type":"commandExecution","command":"git diff","status":"completed","exitCode":0,"aggregatedOutput":"+a"}]},
            {"id":"02","status":"completed","items":[
                {"type":"enteredReviewMode","review":"current changes"},
                {"type":"exitedReviewMode","review":"没有问题"},
                {"type":"agentMessage","text":"没有问题"}]},
            {"id":"04","status":"completed","items":[
                {"type":"enteredReviewMode","review":"current changes"},
                {"type":"exitedReviewMode","review":"还是没有问题"}]}
        ]"#,
        )
        .unwrap();
        assert_eq!(
            past(turns.as_array().unwrap()),
            [
                Past::Turn("01".into()),
                Past::User("先停一下".into()),
                Past::Review { done: false },
                Past::Tool {
                    action: ToolAction::Command("git diff".into()),
                    outcome: ToolOutcome {
                        exit: Some(0),
                        status: "completed".into(),
                        output: "+a".into(),
                    },
                },
                Past::Review { done: true },
                Past::Assistant("没有问题".into()),
                Past::Review { done: false },
                Past::Review { done: true },
                Past::Assistant("还是没有问题".into()),
            ]
        );
    }
}

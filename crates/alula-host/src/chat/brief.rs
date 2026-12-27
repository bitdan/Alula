//! 会话在列表里的一行进展：在等什么、计划做到第几步、出错的原因，或者最后一段回答的开头。电脑的「聊天」、
//! 「总览」和手机用的是同一行。
//!
//! 只用现成的数据，不调用模型。每处理完一个事件就会重新要一次，所以正在回答时不看回答的内容，别的时候也只
//! 从对话的末尾往前找到一段、取它的第一行。

use alula_agent::chat::StepStatus;
use alula_remote::Brief;

use super::{EntryKind, Session, approval_text};
use crate::tasks::TaskState;

/// 一行最多这么多字符，列表里放不下更多。
const MOST: usize = 160;

impl Session {
    /// 列表里的一行进展；只有状态可说时为 `None`。
    pub fn brief(&self) -> Option<Brief> {
        let plain = |text: String| Brief { text, step: None };
        match self.task_state() {
            TaskState::Asking => self.asked().map(plain),
            TaskState::Running if !self.integrating() => self.plan_step(),
            TaskState::Running | TaskState::Preparing => None,
            TaskState::Failed | TaskState::Done | TaskState::Idle => self.last_said().map(plain),
        }
    }

    /// 在等用户答复什么。
    fn asked(&self) -> Option<String> {
        let text = match (self.approvals.front(), self.questions.front()) {
            (Some(approval), _) => super::approval_line(&approval.what)
                .unwrap_or_else(|| approval_text(&approval.what)),
            (None, Some(asking)) => asking.question.items.get(asking.step)?.question.clone(),
            (None, None) => return None,
        };
        first_line(&text)
    }

    /// 计划做到第几步；没有计划，或者是上一轮已经做完的时为 `None`。
    fn plan_step(&self) -> Option<Brief> {
        let step = |status| self.plan.iter().position(|step| step.status == status);
        let at = step(StepStatus::Active).or_else(|| step(StepStatus::Pending))?;
        Some(Brief {
            text: first_line(&self.plan[at].text).unwrap_or_default(),
            step: Some((at + 1, self.plan.len())),
        })
    }

    /// 最后一次提问以后，最后一段回答或出错的开头。对话还没读回来时是记录里的。
    pub(super) fn last_said(&self) -> Option<String> {
        if self.entries.is_empty() {
            return self.saved_brief.clone();
        }
        (self.entries.iter().rev())
            .take_while(|entry| entry.kind != EntryKind::User)
            .filter(|entry| {
                matches!(
                    entry.kind,
                    EntryKind::Agent | EntryKind::Proposal | EntryKind::Error
                )
            })
            .find_map(|entry| first_line(&entry.text))
    }
}

/// `text` 里第一行有字的，去掉 Markdown 的记号，截短。
fn first_line(text: &str) -> Option<String> {
    let mut code = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            code = !code;
            continue;
        }
        // 只有代码时也不说代码。
        if code || line.starts_with('|') {
            continue;
        }
        let line = without_marks(line);
        // 分隔线、空的列表项。
        if line.chars().any(char::is_alphanumeric) {
            return Some(match line.char_indices().nth(MOST) {
                Some((end, _)) => format!("{}…", line[..end].trim_end()),
                None => line,
            });
        }
    }
    None
}

/// 去掉一行开头的标题、引用、列表记号，和里面的粗体、代码、链接的记号。
fn without_marks(line: &str) -> String {
    let mut rest = line;
    loop {
        let next = rest.trim_start_matches(['#', '>']).trim_start();
        let next = (["- ", "* ", "+ ", "[ ] ", "[x] "].iter())
            .find_map(|mark| next.strip_prefix(mark))
            .unwrap_or(next)
            .trim_start();
        if next == rest {
            break;
        }
        rest = next;
    }
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '`' => {}
            '*' if chars.peek() == Some(&'*') => _ = chars.next(),
            // `[文字](网址)` 只留文字。
            ']' if chars.peek() == Some(&'(') => {
                let after: String = chars.clone().skip(1).take_while(|&c| c != ')').collect();
                let open = out.rfind('[');
                if let Some(open) = open.filter(|_| after.contains(['/', '.', '#'])) {
                    out.remove(open);
                    // 左括号、网址和右括号。
                    for _ in 0..after.chars().count() + 2 {
                        chars.next();
                    }
                } else {
                    out.push(c);
                }
            }
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alula_agent::chat::{ApprovalKind, Event, PlanStep, Remember};

    fn text(chat: &Session) -> Option<String> {
        chat.brief().map(|brief| brief.text)
    }

    #[test]
    fn the_first_line_loses_its_marks() {
        let line = |text: &str| first_line(text).unwrap_or_default();
        assert_eq!(line("\n\n## **改好了**\n别的"), "改好了");
        assert_eq!(line("- [x] 跑了 `cargo test`"), "跑了 cargo test");
        assert_eq!(line("见 [说明](docs/a.md) 第 2 节"), "见 说明 第 2 节");
        assert_eq!(line("数组 a[0](见下)"), "数组 a[0](见下)");
        assert_eq!(line("```rust\nfn a() {}\n```\n改成这样"), "改成这样");
        assert_eq!(line("---\n| a | b |\n好"), "好");
        assert_eq!(line("2 * 3 = 6"), "2 * 3 = 6");
        assert_eq!(first_line("```\nx\n```\n---"), None);
        let long = line(&"字".repeat(500));
        assert_eq!(long.chars().count(), MOST + 1);
    }

    #[test]
    fn it_follows_what_the_session_is_doing() {
        let mut chat = Session::default();
        chat.push(EntryKind::User, "修登录");
        assert_eq!(chat.brief(), None);
        chat.apply(Event::TurnStarted);
        chat.apply(Event::Text("先看看代码。".into()));
        assert_eq!(chat.brief(), None, "正在回答时只有状态");

        let step = |text: &str, status| PlanStep {
            text: text.into(),
            status,
        };
        chat.plan = vec![
            step("找原因", StepStatus::Done),
            step("加上重试", StepStatus::Active),
            step("补测试", StepStatus::Pending),
        ];
        let brief = chat.brief().unwrap();
        assert_eq!(
            (brief.text.as_str(), brief.step),
            ("加上重试", Some((2, 3)))
        );

        chat.approvals.push_back(alula_agent::chat::Approval {
            id: winc_config::Json::Null,
            what: ApprovalKind::Command {
                command: "bash -lc 'git push origin fix/login'".into(),
                reason: None,
            },
            decisions: Vec::new(),
            remember: Remember::No,
        });
        assert_eq!(text(&chat).as_deref(), Some("git push origin fix/login"));
        chat.approvals.clear();

        chat.apply(Event::Text("\n\n已经改好。".into()));
        chat.apply(Event::MessageDone);
        chat.apply(Event::Text("**都通过了**，还没提交。".into()));
        chat.apply(Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        assert_eq!(text(&chat).as_deref(), Some("都通过了，还没提交。"));

        // 计划做完了，新的一轮不再说它。
        for step in &mut chat.plan {
            step.status = StepStatus::Done;
        }
        chat.push(EntryKind::User, "再看看");
        chat.apply(Event::TurnStarted);
        assert_eq!(chat.brief(), None);
        chat.apply(Event::TurnDone {
            status: "failed".into(),
            error: Some("连不上".into()),
        });
        assert!(text(&chat).unwrap().contains("连不上"));
    }

    #[test]
    fn a_saved_session_says_what_the_record_says_until_its_talk_is_back() {
        let mut chat = Session {
            saved_brief: Some("上次改好了".into()),
            ..Session::default()
        };
        assert_eq!(text(&chat).as_deref(), Some("上次改好了"));
        chat.push(EntryKind::User, "问");
        assert_eq!(text(&chat), None);
        chat.push(EntryKind::Agent, "答");
        assert_eq!(text(&chat).as_deref(), Some("答"));
    }
}

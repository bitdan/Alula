//! 连着的工具块（运行的命令、思考、读文件、搜索……）折成一行：「运行 3 条命令 · 思考 2 次」，
//! 点开才一块一块列出来。改文件的块带「差异」按钮，要一眼看到，不折；只有一块时也不折。
//!
//! 只在绘制时按对话现在的样子算，不另外记什么；点开的状态记在这一串的第一段上
//! （[`Entry::unfolded`]），这一串后面再加块也还是它。

use winc_i18n::t;

use super::{Entry, EntryKind};
use crate::app::App;

/// 折成一行的一串工具块。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fold {
    /// 第一块是第几段。
    pub start: usize,
    /// 最后一块的下一段。中间可以夹着不显示的空段。
    pub end: usize,
    /// 命令几条、思考几次、别的几步、失败几个。
    pub commands: usize,
    pub thoughts: usize,
    pub steps: usize,
    reads: usize,
    searches: usize,
    pub failed: usize,
}

/// 能折起来的工具块。
fn foldable(entry: &Entry) -> bool {
    entry.kind == EntryKind::Tool
        && entry
            .tool
            .as_deref()
            .is_some_and(|t| t.file.is_none() && !super::lead::report::is_report(&t.detail))
}

/// 不显示的空段（一段回答说完后的分隔之类），不打断一串工具块。
pub(crate) fn blank(entry: &Entry) -> bool {
    entry.kind != EntryKind::Tool && entry.text.trim().is_empty()
}

/// 对话里全部要折的串，按先后。
pub(crate) fn folds(entries: &[Entry]) -> Vec<Fold> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < entries.len() {
        if !foldable(&entries[i]) {
            i += 1;
            continue;
        }
        let mut fold = Fold {
            start: i,
            end: i,
            commands: 0,
            thoughts: 0,
            steps: 0,
            reads: 0,
            searches: 0,
            failed: 0,
        };
        let mut count = 0;
        let mut j = i;
        while j < entries.len() {
            let entry = &entries[j];
            if let Some(tool) = entry.tool.as_deref().filter(|_| foldable(entry)) {
                count += 1;
                if tool.thinking {
                    fold.thoughts += 1;
                } else if tool.title.starts_with("$ ") {
                    fold.commands += 1;
                } else {
                    fold.steps += 1;
                    let name = tool.title.split_whitespace().next().unwrap_or_default();
                    if name == t!("agent-tool-read") {
                        fold.reads += 1;
                    } else if [
                        t!("agent-tool-grep"),
                        t!("agent-tool-glob"),
                        t!("agent-tool-search"),
                    ]
                    .contains(&name)
                    {
                        fold.searches += 1;
                    }
                }
                fold.failed += usize::from(!tool.ok);
                fold.end = j + 1;
            } else if !blank(entry) {
                break;
            }
            j += 1;
        }
        i = fold.end.max(i + 1);
        if count > 1 {
            out.push(fold);
        }
    }
    out
}

impl Fold {
    /// 折起来那一行的字（失败数另外标红，不在这里）。
    pub(crate) fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.commands > 0 {
            parts.push(t!("agent-chat-fold-commands", count = self.commands));
        }
        if self.thoughts > 0 {
            parts.push(t!("agent-chat-fold-thoughts", count = self.thoughts));
        }
        if self.reads > 0 {
            parts.push(t!("agent-chat-fold-reads", count = self.reads));
        }
        if self.searches > 0 {
            parts.push(t!("agent-chat-fold-searches", count = self.searches));
        }
        let other = self.steps - self.reads - self.searches;
        if other > 0 {
            parts.push(t!("agent-chat-fold-steps", count = other));
        }
        parts.join(" · ")
    }

    /// 失败的个数，没有时为 `None`。
    pub(crate) fn failed_text(&self) -> Option<String> {
        (self.failed > 0).then(|| t!("agent-chat-fold-failed", count = self.failed))
    }

    /// 这一串里最后一个工具块的标题：折起来时显示正在做什么。
    pub(crate) fn last_title<'a>(&self, entries: &'a [Entry]) -> Option<&'a str> {
        (entries[self.start..self.end.min(entries.len())].iter())
            .rev()
            .find_map(|e| e.tool.as_deref())
            .map(|t| t.title.as_str())
    }

    /// 这一串后面已经没有要显示的段：还在跑的话，最新的一块就是正在做的事。
    pub(crate) fn at_tail(&self, entries: &[Entry]) -> bool {
        entries[self.end.min(entries.len())..].iter().all(blank)
    }
}

impl App {
    /// 点了折起来的那一行：点开或收起。
    pub(super) fn toggle_agent_fold(&mut self, index: usize) {
        let mut chat = self.agent.chat.get_mut();
        chat.next_revision += 1;
        if let Some(entry) = chat.entries.get_mut(index) {
            entry.unfolded = !entry.unfolded;
            // 点开最后一串时不要被「跟着最新内容」拉走。
            self.agent.view.follow = false;
            self.agent.view.release_find();
        }
        drop(chat);
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tools::Tool;
    use super::*;

    fn tool(title: &str, thinking: bool, ok: bool, file: bool) -> Entry {
        Entry {
            kind: EntryKind::Tool,
            text: title.to_owned(),
            revision: 0,
            tool: Some(Box::new(Tool {
                title: title.to_owned(),
                result: String::new(),
                ok,
                detail: String::new(),
                diff: false,
                file: file.then(|| "a.rs".into()),
                edits: None,
                open: false,
                thinking,
            })),
            took: None,
            tokens: None,
            end: None,
            turn: None,
            unfolded: false,
            sent: None,
            images: Vec::new(),
        }
    }

    fn note(text: &str) -> Entry {
        Entry {
            kind: EntryKind::Note,
            text: text.to_owned(),
            revision: 0,
            tool: None,
            took: None,
            tokens: None,
            end: None,
            turn: None,
            unfolded: false,
            sent: None,
            images: Vec::new(),
        }
    }

    #[test]
    fn runs_of_tools_fold_across_blank_separators() {
        let entries = [
            tool("想了 2 秒", true, true, false),
            note(""),
            tool("$ cargo test", false, false, false),
            tool("Read a.rs", false, true, false),
            tool("修改 a.rs", false, true, true),
            tool("$ git status", false, true, false),
            note("说明"),
            tool("$ ls", false, true, false),
            tool("$ pwd", false, true, false),
            note(""),
        ];
        let folds = folds(&entries);
        assert_eq!(folds.len(), 2);
        let first = &folds[0];
        assert_eq!((first.start, first.end), (0, 4));
        assert_eq!(
            (first.commands, first.thoughts, first.steps, first.failed),
            (1, 1, 1, 1)
        );
        // 改文件的块打断一串；后面只剩一块的不折。
        assert_eq!((folds[1].start, folds[1].end), (7, 9));
        assert!(folds[1].at_tail(&entries));
        assert!(!first.at_tail(&entries));
    }

    #[test]
    fn a_turn_folds_its_tools_and_shows_tokens_under_the_answer() {
        use alula_agent::chat::{Event, ToolAction, ToolOutcome, TurnUsage};
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        app.agent.chat.get_mut().push(EntryKind::User, "跑一下测试");
        app.agent.chat.get_mut().flow.begin_turn();
        let command = |command: &str, exit: i64| Event::ToolActivity {
            id: command.into(),
            action: ToolAction::Command(command.into()),
            outcome: Some(ToolOutcome {
                exit: Some(exit),
                status: if exit == 0 { "completed" } else { "failed" }.into(),
                output: "ok".into(),
            }),
        };
        for event in [
            Event::Thinking("先看看有哪些测试".into()),
            command("cargo test -p alula-agent", 0),
            Event::Step {
                text: "Read src/chat.rs".into(),
                ok: true,
                output: String::new(),
            },
            command("cargo test -p winc-app", 101),
            Event::Thinking("有一个失败".into()),
            Event::Text("winc-app 有一个测试失败。".into()),
            Event::TurnUsage(TurnUsage {
                input: 182_431,
                output: 2_310,
            }),
            Event::TurnDone {
                status: "completed".into(),
                error: None,
            },
        ] {
            app.agent_chat_event(event);
        }
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-fold-tokens");
        let chat = app.agent.chat.get();
        let folds = folds(&chat.entries);
        assert_eq!(folds.len(), 1);
        let fold = &folds[0];
        assert_eq!(
            (fold.commands, fold.thoughts, fold.steps, fold.failed),
            (2, 2, 1, 1)
        );
        let answer = chat.entries.iter().find(|e| e.took.is_some()).unwrap();
        assert_eq!(answer.tokens.map(|t| t.input), Some(182_431));
        let hits = &app.agent.view.hits;
        assert!(
            hits.iter()
                .any(|(_, h)| *h == super::super::ChatHit::Fold(fold.start))
        );
        // 折着时里面的块不画，点不到。
        assert!(
            !hits
                .iter()
                .any(|(_, h)| matches!(h, super::super::ChatHit::Toggle(_)))
        );
        drop(chat);

        app.toggle_agent_fold(fold.start);
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-fold-open");
        let toggles = (app.agent.view.hits.iter())
            .filter(|(_, h)| matches!(h, super::super::ChatHit::Toggle(_)))
            .count();
        assert!(toggles >= 4, "{:?}", app.agent.view.hits);
    }

    #[test]
    fn live_steps_follow_tools_in_both_themes() {
        use crate::app::snapshot::{blank_app, shoot_if_asked};
        use alula_agent::chat::{Event, PlanStep, StepStatus};
        for (dark, name) in [(false, "chat-steps-light"), (true, "chat-steps-dark")] {
            let mut app = blank_app(dark);
            app.agent.chat.get_mut().saved_loaded = true;
            app.show_agent_chat_tab();
            app.agent
                .chat
                .get_mut()
                .push(EntryKind::User, "回答时，按回车直接追加消息。");
            app.agent.chat.get_mut().flow.begin_turn();
            app.agent_chat_event(Event::Text(
                "我会保留排队入口，同时检查追加失败时草稿是否还在。".into(),
            ));
            for text in [
                "Read chat/ui.rs",
                "Read chat/flow.rs",
                "Grep submit_agent_input",
            ] {
                app.agent_chat_event(Event::Step {
                    text: text.into(),
                    ok: true,
                    output: "ok".into(),
                });
            }
            app.agent_chat_event(Event::Text("快捷键已调整，正在检查队列和草稿。".into()));
            app.agent_chat_event(Event::Plan(vec![
                PlanStep {
                    text: "核对发送入口".into(),
                    status: StepStatus::Done,
                },
                PlanStep {
                    text: "验证追加与排队行为".into(),
                    status: StepStatus::Active,
                },
                PlanStep {
                    text: "检查中英文提示".into(),
                    status: StepStatus::Pending,
                },
            ]));
            let groups = folds(&app.agent.chat.get().entries);
            assert_eq!((groups[0].reads, groups[0].searches), (2, 1));
            let index = groups[0].start;
            app.toggle_agent_fold(index);
            shoot_if_asked(&mut app, name);
            let hit = |action| {
                app.agent
                    .view
                    .hits
                    .iter()
                    .any(|(rect, hit)| *hit == action && rect.h > 0.)
            };
            assert!(hit(super::super::ChatHit::Fold(index)));
            assert!(hit(super::super::ChatHit::Toggle(index)));
        }
    }

    #[test]
    fn token_counts_are_short() {
        use alula_host::chat::footer::token_count;
        assert_eq!(token_count(950), "950");
        assert_eq!(token_count(1_234), "1.2k");
        assert_eq!(token_count(182_431), "182k");
        assert_eq!(token_count(1_250_000), "1.25M");
    }
}

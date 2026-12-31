//! 候选和在途请求只属于当前面板，不放进可停放、保存或同步的会话。
use super::EntryKind;
use crate::app::agent::AgentEvent;
use crate::app::{App, UserEvent};
use alula_agent::chat::{Backend, Event};
use std::sync::{Arc, Weak};
use winc_config::Json;
use winit::keyboard::{Key, NamedKey};

#[derive(Debug)]
pub(super) struct Suggestion {
    session: u64,
    turn: u64,
    backend: Backend,
    ticket: Arc<()>,
    started: std::time::Instant,
    text: Option<String>,
}

// 不让模型替用户确认操作；尤其不能把无上下文的「好」填进自动模式。
fn candidate(text: &str) -> Option<String> {
    let text = text.trim();
    if text.starts_with(['/', '@', '!', '`'])
        || text.chars().any(char::is_control)
        || !(4..=100).contains(&text.chars().count())
    {
        return None;
    }
    let lower = text.to_lowercase();
    // 不靠枚举所有危险动作来猜测是否安全。只接受明确的检查、解释、测试类请求。
    let request = lower.trim_start_matches("请").trim_start_matches("please ");
    let concrete = [
        "解释",
        "分析",
        "检查",
        "列出",
        "对比",
        "展示",
        "查看",
        "总结",
        "说明",
        "补充测试",
        "运行测试",
        "跑一下测试",
        "为什么",
        "如何",
        "怎么",
        "哪些",
        "explain ",
        "analyze ",
        "check ",
        "list ",
        "compare ",
        "show ",
        "review ",
        "summarize ",
        "run the test",
        "run tests",
        "add tests",
        "why ",
        "how ",
        "what ",
    ];
    let sensitive = "允许 授权 同意 确认 继续 执行 删除 清空 提交 推送 合并 部署 发布 上传 发送 安装 支付 密码 密钥 批准 回滚 覆盖 重置 上线 approve allow authorize confirm proceed delete remove push commit merge deploy publish upload send install password secret reset force";
    if !concrete
        .iter()
        .any(|prefix| request.starts_with(prefix) && request.len() > prefix.len())
        && !matches!(
            request,
            "运行测试" | "跑一下测试" | "补充测试" | "run tests" | "add tests"
        )
        || sensitive
            .split_whitespace()
            .any(|word| lower.contains(word))
    {
        return None;
    }
    Some(text.to_owned())
}

fn excerpt(text: &str, limit: usize) -> Json {
    Json::String(text.chars().take(limit).collect())
}

impl App {
    fn suggestion_allowed(&self) -> bool {
        let chat = self.agent.chat.get();
        let config = &self.config.agent;
        let enabled = match chat.backend {
            Backend::Antigravity => config.predict,
            Backend::Claude | Backend::Codex => config.suggestions,
        };
        let view = &self.agent.view;
        enabled == Some(true)
            && self.agent_chat_shown()
            && !chat.side
            && !chat.busy()
            && !chat.plan_waiting()
            && chat.questions.is_empty()
            && chat.approvals.is_empty()
            && chat.flow.waiting.is_empty()
            && chat.incoming.is_none()
            && view.input.text().is_empty()
            && view.attachments.is_empty()
            && self.ime.field_preedit.is_empty()
            && view.suggestion.as_ref().is_none_or(|s| {
                (s.text.is_some() || s.started.elapsed() < std::time::Duration::from_secs(15))
                    && (s.session, s.turn, s.backend) == (chat.id, chat.flow.turn(), chat.backend)
            })
    }

    pub(super) fn observe_suggestion(&mut self, event: &Event) -> bool {
        match event {
            Event::Suggestion(text) => {
                self.update_suggestion();
                if let Some(s) = &mut self.agent.view.suggestion
                    && s.backend != Backend::Antigravity
                    && s.text.is_none()
                {
                    s.text = candidate(text);
                    if s.text.is_none() {
                        self.dismiss_suggestion();
                    }
                    self.request_redraw();
                }
            }
            Event::TurnDone { status, error } => {
                self.dismiss_suggestion();
                return status == "completed"
                    && error.is_none()
                    && self.agent.chat.get().flow.in_turn;
            }
            Event::TurnStarted
            | Event::Text(_)
            | Event::Exited(_)
            | Event::Error(_)
            | Event::Reverted(_) => self.dismiss_suggestion(),
            _ => {}
        }
        false
    }

    pub(super) fn begin_suggestion(&mut self) {
        if !self.suggestion_allowed() {
            return;
        }
        let chat = self.agent.chat.get();
        let Some(answer) = chat
            .entries
            .last()
            .filter(|e| e.kind == EntryKind::Agent && !e.text.trim().is_empty())
        else {
            return;
        };
        let ticket = Arc::new(());
        match chat.backend {
            Backend::Antigravity => {
                let Some(proxy) = self.link.proxy.clone() else {
                    return;
                };
                let Some(user) = chat
                    .entries
                    .iter()
                    .rev()
                    .find(|e| e.kind == EntryKind::User)
                else {
                    return;
                };
                let prompt = Json::object([
                    ("user", excerpt(&user.text, 320)),
                    ("assistant", excerpt(&answer.text, 1000)),
                ])
                .compact();
                let weak = Arc::downgrade(&ticket);
                winc_editor::background::spawn_blocking(move || {
                    let text =
                        alula_host::oneshot::OneShot::predict(prompt, || weak.strong_count() == 0);
                    let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Prediction(weak, text)));
                });
            }
            Backend::Codex => {
                if let Some(process) = &chat.chat {
                    process.request_suggestion();
                }
            }
            Backend::Claude => {} // initialize 已请求，result 之后还可能收到一条。
        }
        self.agent.view.suggestion = Some(Suggestion {
            session: chat.id,
            turn: chat.flow.turn(),
            backend: chat.backend,
            ticket,
            started: std::time::Instant::now(),
            text: None,
        });
    }

    pub(in crate::app::agent) fn finish_prediction(
        &mut self,
        ticket: &Weak<()>,
        text: Option<String>,
    ) {
        self.update_suggestion();
        if let Some(s) = &mut self.agent.view.suggestion
            && ticket.ptr_eq(&Arc::downgrade(&s.ticket))
        {
            s.text = text.as_deref().and_then(candidate);
            if s.text.is_none() {
                self.dismiss_suggestion();
            }
            self.request_redraw();
        }
    }

    pub(in crate::app) fn dismiss_suggestion(&mut self) {
        self.agent.view.suggestion = None;
    }

    pub(super) fn update_suggestion(&mut self) {
        if self.agent.view.suggestion.is_some() && !self.suggestion_allowed() {
            self.dismiss_suggestion();
        }
    }

    pub(crate) fn suggestion_text(&self) -> Option<&str> {
        let view = &self.agent.view;
        let text = view.suggestion.as_ref()?.text.as_deref()?;
        (view.menu.is_none() && view.mention.is_none() && self.suggestion_allowed()).then_some(text)
    }

    pub(super) fn suggestion_key(&mut self, key: &Key) -> bool {
        self.update_suggestion();
        if !self.pointer.modifiers.is_empty() || !self.ime.field_preedit.is_empty() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) if self.agent.view.suggestion.is_some() => {
                self.dismiss_suggestion()
            }
            Key::Named(NamedKey::Tab) => {
                let Some(text) = self.suggestion_text().map(str::to_owned) else {
                    return false;
                };
                self.dismiss_suggestion();
                self.edit_field(|field| field.insert(&text));
            }
            _ => return false,
        }
        self.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    const TEXT: &str = "解释一下失败的测试";
    fn answered() -> App {
        let mut app = blank_app(false);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        app.config.agent.suggestions = Some(true);
        {
            let mut chat = app.agent.chat.get_mut();
            chat.backend = Backend::Claude;
            chat.push(EntryKind::User, "测试通过了吗？");
            chat.flow.begin_turn();
        }
        app.agent_chat_event(Event::Text("有一个测试失败了，需要看失败原因吗？".into()));
        app.agent_chat_event(Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        app
    }
    #[test]
    fn suggestion_tab_is_an_editable_draft() {
        let mut app = answered();
        let count = app.agent.chat.get().entries.len();
        app.agent_chat_event(Event::Suggestion(TEXT.into()));
        assert_eq!(app.suggestion_text(), Some(TEXT));
        shoot_if_asked(&mut app, "suggestion");
        let tab = Key::Named(NamedKey::Tab);
        assert!(!app.suggestion_key(&Key::Named(NamedKey::Enter)));
        assert!(app.suggestion_key(&tab));
        assert_eq!(app.agent.view.input.text(), TEXT);
        assert_eq!(app.agent.chat.get().entries.len(), count);
        assert!(!app.suggestion_key(&tab));
        app.edit_field(|f| f.insert("？"));
        assert_eq!(app.agent.view.input.text(), format!("{TEXT}？"));
        shoot_if_asked(&mut app, "suggestion-draft");
    }
    #[test]
    fn stale_suggestions_never_reappear() {
        for action in 0..5 {
            let mut app = answered();
            assert!(app.agent.view.suggestion.is_some());
            match action {
                0 => assert!(app.suggestion_key(&Key::Named(NamedKey::Escape))),
                1 => {
                    app.edit_field(|f| f.insert("x"));
                    app.agent.view.input.set_text("");
                }
                2 => app.agent_chat_event(Event::TurnStarted),
                3 => {
                    app.ime.field_preedit = "ni".into();
                    assert!(!app.suggestion_key(&Key::Named(NamedKey::Tab)));
                    app.ime.field_preedit.clear();
                }
                _ => {
                    app.agent.view.replace_draft(None);
                }
            }
            app.agent_chat_event(Event::Suggestion(TEXT.into()));
            assert_eq!(app.suggestion_text(), None);
        }
    }
    #[test]
    fn no_authorizations_or_commands() {
        for text in [
            "好",
            "NONE",
            "继续推送到远端",
            "Go ahead and deploy",
            "/clear",
            "yes please",
            "abc\nxyz",
        ] {
            assert_eq!(candidate(text), None);
        }
    }
}

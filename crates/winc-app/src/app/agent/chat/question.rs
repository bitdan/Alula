//! Agent 问用户的问题（Claude 的 `AskUserQuestion`、Codex 的 `requestUserInput`）和思考过程。
//!
//! 问题显示成输入框上方的卡片，一次一个问题：单选点一下就答了，多选勾好后点「确定」；可以自己写
//! 答案的问题，在输入框里写好按 `Enter` 就是答案。「跳过」是不回答，Agent 自己接着做。全部答完后
//! 一起交回，对话里记一句答了什么。
//!
//! 思考过程是可折叠的块：思考中写「思考中…」，结束后写用了多久，点开看 Agent 给出的思考内容
//! （有的 Agent 或服务商不给内容，块就点不开）。

use std::time::Instant;

#[cfg(test)]
use alula_agent::chat::Backend;
use alula_agent::chat::{Capability, Question, QuestionItem};
use winc_config::Json;
use winc_i18n::t;

use super::remote::{Done, Op, Refused, Written, applied};
use super::{EntryKind, Session, Tool};
use crate::app::App;

/// 一组正在回答的问题。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Asking {
    /// Agent 问的。
    pub question: Question,
    /// 现在答到第几个问题。
    pub step: usize,
    /// 答好了的问题的答案。
    pub answers: Vec<Vec<String>>,
    /// 多选的问题勾了哪几项。
    pub picked: Vec<usize>,
}

impl Asking {
    /// 现在要答的问题。
    pub(crate) fn item(&self) -> Option<&QuestionItem> {
        self.question.items.get(self.step)
    }
}

impl Session {
    /// 卡片已变，上一帧的点击不能落在后面的另一个请求上（见 `App::agent_chat_hit`）。
    pub(super) fn cards_changed(&mut self) {
        self.cards += 1;
    }

    pub(super) fn resolve_request(&mut self, id: &Json) {
        self.links.calls.retain(|call| call.id != *id);
        self.approvals.retain(|approval| approval.id != *id);
        self.questions.retain(|asking| asking.question.id != *id);
        self.cards_changed();
    }

    /// Codex 异步提问没有 RPC 编号，结束本轮后仍可作为下一轮的输入。
    pub(in crate::app::agent) fn clear_turn_requests(&mut self) {
        self.cancel_calls();
        if !self.backend.supports(Capability::TurnRequests) {
            return;
        }
        self.approvals.clear();
        self.questions
            .retain(|asking| asking.question.id == Json::Null);
        self.cards_changed();
    }

    /// Agent 问了问题：排进卡片。
    pub(super) fn ask_user(&mut self, question: Question) {
        if question.items.is_empty() {
            if let Some(chat) = &self.chat {
                chat.answer(&question.id, Some(Vec::new()));
            }
            return;
        }
        self.questions.push_back(Asking {
            question,
            step: 0,
            answers: Vec::new(),
            picked: Vec::new(),
        });
    }

    /// 开始或接着写一段思考：上一段思考还没结束时接在后面，否则另起一个思考块。
    pub(super) fn think(&mut self, text: &str) {
        self.next_revision += 1;
        let revision = self.next_revision;
        if let Some((index, _)) = self.thinking
            && let Some(entry) = self.entries.get_mut(index)
            && let Some(tool) = entry.tool.as_deref_mut()
        {
            tool.detail.push_str(text);
            entry.revision = revision;
            return;
        }
        self.push_tool(Tool {
            title: t!("agent-chat-thinking").to_owned(),
            result: String::new(),
            ok: true,
            detail: text.to_owned(),
            diff: false,
            file: None,
            open: false,
            thinking: true,
        });
        self.thinking = Some((self.entries.len() - 1, Instant::now()));
    }

    /// 思考结束：块上写用了多久。
    pub(super) fn thought(&mut self) {
        let Some((index, started)) = self.thinking.take() else {
            return;
        };
        self.next_revision += 1;
        let revision = self.next_revision;
        if let Some(entry) = self.entries.get_mut(index)
            && let Some(tool) = entry.tool.as_deref_mut()
        {
            let secs = started.elapsed().as_secs().max(1);
            tool.title = t!("agent-chat-thought", secs = secs);
            tool.detail = tool.detail.trim().to_owned();
            entry.revision = revision;
        }
    }
}

/// 对现在这个问题的答复。
#[derive(Debug)]
pub(crate) enum Reply {
    /// 选了哪几项（单选只有一项）。
    Pick(Vec<usize>),
    /// 自己写的。
    Write(String),
    /// 不回答这一组问题。
    Skip,
}

impl Session {
    /// 答复最前面的问题：到下一个，都答完了就交回。
    pub(super) fn reply_question(&mut self, reply: Reply) -> Result<Done, Refused> {
        let item = self.questions.front().and_then(Asking::item);
        let item = item.ok_or(Refused::Handled)?;
        match reply {
            Reply::Pick(mut picked) => {
                picked.sort_unstable();
                picked.dedup();
                let labels: Option<Vec<String>> = (picked.iter())
                    .map(|&i| item.options.get(i).map(|o| o.label.clone()))
                    .collect();
                let labels = labels
                    .filter(|l| !l.is_empty() && (item.multi || l.len() == 1))
                    .ok_or(Refused::Invalid)?;
                self.answer_step(labels)
            }
            Reply::Write(text) if item.other && !text.trim().is_empty() => {
                self.answer_step(vec![text])
            }
            Reply::Write(_) => Err(Refused::Invalid),
            Reply::Skip => applied(self.skip_question()),
        }
    }

    /// 一次答完剩下的问题：先全部核对，再一起交回。
    pub(super) fn reply_all(&mut self, answers: Vec<Written>) -> Result<Done, Refused> {
        let asking = self.questions.front().ok_or(Refused::Handled)?;
        let left = asking.question.items.get(asking.step..).unwrap_or(&[]);
        if left.is_empty() || left.len() != answers.len() {
            return Err(Refused::Invalid);
        }
        let labels: Option<Vec<_>> = (left.iter().zip(answers))
            .map(|(item, answer)| written_labels(item, answer))
            .collect();
        let mut done = Err(Refused::Invalid);
        for labels in labels.ok_or(Refused::Invalid)? {
            done = Ok(self.answer_step(labels)?);
        }
        done
    }

    /// 答了现在这个问题，到下一个；都答完了就交回。
    fn answer_step(&mut self, answer: Vec<String>) -> Result<Done, Refused> {
        self.cards_changed();
        let asking = self.questions.front_mut().ok_or(Refused::Handled)?;
        asking.answers.push(answer);
        asking.step += 1;
        asking.picked.clear();
        if asking.step < asking.question.items.len() {
            return Ok(Done::NextQuestion);
        }
        let asking = self.questions.pop_front().ok_or(Refused::Handled)?;
        let said: Vec<String> = (asking.question.items.iter().zip(&asking.answers))
            .map(|(item, answer)| {
                let what = if item.header.is_empty() {
                    &item.question
                } else {
                    &item.header
                };
                format!("{what}：{}", answer.join("、"))
            })
            .collect();
        if !self
            .chat
            .as_ref()
            .is_some_and(|chat| chat.answer(&asking.question.id, Some(asking.answers)))
        {
            return Err(Refused::Gone);
        }
        self.push(
            EntryKind::Note,
            t!("agent-chat-answered", answers = said.join("；")),
        );
        Ok(Done::Applied)
    }

    /// 不回答这一组问题，返回是否告诉了 Agent。
    fn skip_question(&mut self) -> bool {
        let Some(asking) = self.questions.pop_front() else {
            return false;
        };
        self.cards_changed();
        if asking.question.id != Json::Null
            && !self
                .chat
                .as_ref()
                .is_some_and(|chat| chat.answer(&asking.question.id, None))
        {
            return false;
        }
        self.push(EntryKind::Note, t!("agent-chat-question-skipped"));
        true
    }
}

/// 对 `item` 的回答写成要交回的文字；选项不存在、单选给了两个、不能自己写或没有答时为 `None`。
fn written_labels(item: &QuestionItem, answer: Written) -> Option<Vec<String>> {
    let mut picked = answer.options;
    picked.sort_unstable();
    picked.dedup();
    let mut labels: Vec<String> = (picked.iter())
        .map(|&i| item.options.get(i).map(|o| o.label.clone()))
        .collect::<Option<_>>()?;
    if !answer.text.trim().is_empty() {
        if !item.other && !item.options.is_empty() {
            return None;
        }
        labels.push(answer.text);
    }
    (labels.len() == 1 || item.multi && !labels.is_empty()).then_some(labels)
}

impl App {
    /// 点了卡片上第 `i` 个答案：单选就答了这个问题，多选勾上或去掉。
    pub(super) fn choose_agent_option(&mut self, i: usize) {
        let Some(asking) = self.agent.chat.questions.front_mut() else {
            return;
        };
        if asking.item().is_some_and(|item| item.multi) {
            if asking.item().is_none_or(|item| i >= item.options.len()) {
                return;
            }
            match asking.picked.iter().position(|&p| p == i) {
                Some(at) => {
                    asking.picked.remove(at);
                }
                None => asking.picked.push(i),
            }
            return;
        }
        self.answer_agent_question(Reply::Pick(vec![i]));
    }

    /// 多选的问题点「确定」：勾了的就是答案。
    pub(super) fn confirm_agent_options(&mut self) {
        if let Some(asking) = self.agent.chat.questions.front() {
            let picked = asking.picked.clone();
            self.answer_agent_question(Reply::Pick(picked));
        }
    }

    /// 输入框里按了 `Enter`：有能自己写答案的问题时，写的就是答案，返回是否用掉了。
    pub(super) fn answer_agent_question_text(&mut self, text: &str) -> bool {
        let writable = (self.agent.chat.questions.front())
            .and_then(Asking::item)
            .is_some_and(|item| item.other);
        if writable {
            self.answer_agent_question(Reply::Write(text.to_owned()));
        }
        writable
    }

    /// 答复卡片上的问题。
    pub(super) fn answer_agent_question(&mut self, reply: Reply) {
        if let Some(card) = self.agent.chat.question_card() {
            // 没答成时卡片已经换掉，或者什么都没选，不用另外提示。
            let _ = self.run_agent_op(Op::Answer { card, reply });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ChatHit, approval_text};
    use super::*;
    use alula_agent::chat::{Approval, ApprovalKind, Decision, Event, Permission, Remember};

    fn queued(id: Json) -> Asking {
        Asking {
            question: Question {
                id,
                items: Vec::new(),
            },
            step: 0,
            answers: Vec::new(),
            picked: Vec::new(),
        }
    }

    fn approval(id: Json) -> Approval {
        Approval {
            id,
            what: ApprovalKind::Permissions {
                permissions: vec![
                    Permission::Read("C:/source".into()),
                    Permission::Write("C:/output".into()),
                    Permission::Network,
                ],
                reason: None,
            },
            remember: Remember::No,
            decisions: vec![Decision::Allow, Decision::Deny],
        }
    }

    #[test]
    fn resolving_a_request_does_not_retarget_old_buttons_to_the_next_card() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.show_agent_chat_tab();
        let chat = &mut app.agent.chat;
        chat.approvals.push_back(approval(Json::Number(1.0)));
        chat.approvals.push_back(approval(Json::Number(2.0)));
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-two-approvals");
        let at = |app: &App, wanted: ChatHit| {
            let (rect, _) = (app.agent.view.hits.iter())
                .find(|(_, hit)| *hit == wanted)
                .unwrap();
            app.agent_chat_hit(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
        };
        let allow = ChatHit::Approve(Decision::Allow);
        assert_eq!(at(&app, allow), Some(allow));
        app.agent_chat_event(Event::Resolved(Json::Number(1.0)));
        assert_eq!(app.agent.chat.approvals.len(), 1);
        assert_eq!(app.agent.chat.approvals[0].id, Json::Number(2.0));
        assert_ne!(at(&app, allow), Some(allow), "drawn for the first request");
        assert_eq!(at(&app, ChatHit::Send), Some(ChatHit::Send));
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-next-approval");
        assert_eq!(at(&app, allow), Some(allow), "redrawn for the second");
    }

    #[test]
    fn resolving_a_question_keeps_the_others() {
        let mut chat = Session::default();
        chat.questions.push_back(queued(Json::String("1".into())));
        chat.questions.push_back(queued(Json::Null));
        chat.resolve_request(&Json::String("1".into()));
        assert_eq!(chat.questions.len(), 1);
        assert_eq!(chat.questions[0].question.id, Json::Null);
        assert_eq!(chat.cards, 1);
    }

    #[test]
    fn only_async_codex_questions_outlive_the_turn() {
        let mut chat = Session {
            backend: Backend::Codex,
            ..Session::default()
        };
        chat.approvals.push_back(approval(Json::Number(1.0)));
        chat.questions.push_back(queued(Json::Number(2.0)));
        chat.questions.push_back(queued(Json::Null));
        chat.clear_turn_requests();
        assert!(chat.approvals.is_empty());
        assert_eq!(chat.questions.len(), 1);
        assert_eq!(chat.questions[0].question.id, Json::Null);
    }

    #[test]
    fn permissions_include_every_path_and_network_access() {
        let text = approval_text(&approval(Json::Number(1.0)).what);
        assert!(text.contains("C:/source") && text.contains("C:/output"));
        assert!(text.contains(t!("agent-chat-permission-network")));
    }

    #[test]
    fn thinking_fills_one_block_until_it_ends() {
        let mut chat = Session::default();
        chat.think("");
        chat.think("look at ");
        chat.think("the code ");
        assert_eq!(chat.entries.len(), 1);
        chat.thought();
        chat.think("again");
        assert_eq!(chat.entries.len(), 2);
        let first = chat.entries[0].tool.as_deref().unwrap();
        assert!(first.thinking && !first.open);
        assert_eq!(first.detail, "look at the code");
        assert_ne!(first.title, t!("agent-chat-thinking"));
        // 已经结束的不会再结束一次。
        chat.thought();
        chat.thought();
        assert!(chat.thinking.is_none());
    }
}

//! 问题卡片上的点击和输入框里写的答案，见 [`super`]。

use super::super::remote::Op;
use super::{Asking, Reply};
use crate::app::App;

impl App {
    /// 点了卡片上第 `i` 个答案：单选就答了这个问题，多选勾上或去掉。
    pub(in crate::app::agent::chat) fn choose_agent_option(&mut self, i: usize) {
        let mut chat = self.agent.chat.get_mut();
        let Some(asking) = chat.questions.front_mut() else {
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
        drop(chat);
        self.answer_agent_question(Reply::Pick(vec![i]));
    }

    /// 多选的问题点「确定」：勾了的就是答案。
    pub(in crate::app::agent::chat) fn confirm_agent_options(&mut self) {
        let asking = self
            .agent
            .chat
            .get()
            .questions
            .front()
            .map(|a| a.picked.clone());
        if let Some(picked) = asking {
            self.answer_agent_question(Reply::Pick(picked));
        }
    }

    /// 输入框里按了 `Enter`：有能自己写答案的问题时，写的就是答案，返回是否用掉了。
    pub(in crate::app::agent::chat) fn answer_agent_question_text(&mut self, text: &str) -> bool {
        let writable = (self.agent.chat.get().questions.front())
            .and_then(Asking::item)
            .is_some_and(|item| item.other);
        if writable {
            self.answer_agent_question(Reply::Write(text.to_owned()));
        }
        writable
    }

    /// 答复卡片上的问题。
    pub(in crate::app::agent::chat) fn answer_agent_question(&mut self, reply: Reply) {
        let card = self.agent.chat.get().question_card();
        if let Some(card) = card {
            // 没答成时卡片已经换掉，或者什么都没选，不用另外提示。
            let _ = self.run_agent_op(Op::Answer { card, reply });
        }
    }
}

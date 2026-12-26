//! 每轮回答下面的「复制」，见 [`super`]。

use winc_i18n::t;

use crate::app::App;

impl App {
    /// 点了第 `index` 段下面的「复制」：复制这一轮的回答。
    pub(in crate::app::agent::chat) fn copy_agent_answer(&mut self, index: usize) {
        let text = self.agent.chat.get().answer_text(index);
        if text.is_empty() {
            return;
        }
        self.set_clipboard(text, false);
        self.flash(t!("agent-chat-answer-copied"));
    }
}

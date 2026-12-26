//! 丢弃命令可能改的文件：说明原因、问用户、确认以后再丢，见 [`super`]。

use std::path::Path;

use winc_i18n::t;

use super::Doubt;
use crate::app::agent::AgentEvent;
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, UserEvent};

impl App {
    /// 第 `index` 个改动可能是命令做的：问用户 `question`，同意了才丢弃。
    pub(in crate::app::agent::chat::tools) fn ask_discard_guess(
        &mut self,
        index: usize,
        question: &str,
    ) {
        let chat = self.agent.chat.get();
        let Some(change) = chat.changes.get(index) else {
            return;
        };
        let (id, path) = (chat.id, change.path.clone());
        drop(chat);
        self.show_alert(
            question,
            t!("agent-chat-discard-guess-detail"),
            vec![
                AlertButton::cancel(t!("common-cancel")),
                AlertButton::destructive(t!("agent-chat-discard")),
            ],
            None,
            move |i, _| {
                (i == 1).then(|| UserEvent::Agent(AgentEvent::DiscardGuess(id, path.clone())))
            },
        );
    }

    /// 「全部丢弃」以后说一声留下了几个不能确定的。
    pub(in crate::app::agent::chat::tools) fn tell_skipped_guesses(&mut self) {
        let left = self.agent.chat.get().guessed_changes();
        if left > 0 {
            self.flash(t!("agent-chat-discard-guesses-left", count = left));
        }
    }

    /// 确认了丢弃会话 `id` 里 `path` 可能由命令做的改动；仍要核对文件没有再变过。
    pub(in crate::app::agent) fn discard_guess(&mut self, id: u64, path: &Path) {
        let chat = self.agent.chat.get();
        let index = (chat.changes.iter()).position(|c| c.path == path && c.doubt == Doubt::Guessed);
        // 确认期间可能换了会话，或者用户又动了这个文件。
        if let Some(index) = index.filter(|_| chat.id == id) {
            drop(chat);
            self.discard_checked(index, true);
        }
    }
}

#[cfg(test)]
impl App {
    /// 点两次「全部丢弃」。
    pub(in crate::app::agent) fn discard_all_for_test(&mut self) {
        self.discard_agent_changes();
        self.discard_agent_changes();
    }

    /// 点第 `index` 个改动的「丢弃」。
    pub(in crate::app::agent) fn discard_for_test(&mut self, index: usize) -> bool {
        self.discard_agent_change(index)
    }
}

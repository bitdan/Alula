//! 只控制桌面空白会话的预热。恢复历史、接续任务和主动发送仍按原路径启动。

use crate::app::App;

impl App {
    pub(super) fn should_warm_agent_chat(&self, resume: Option<&str>) -> bool {
        if resume.is_none()
            && (self.agent_wants_worktree() || self.agent.chat.get().existing_tree.is_some())
        {
            return false;
        }
        if self.config.agent.prewarm != Some(false) || resume.is_some() {
            return true;
        }
        let chat = self.agent.chat.get();
        chat.task.is_some() || chat.links.worker.is_some() || !chat.untouched()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Backend, EntryKind, Message, Op, Restore};
    use crate::app::agent::Waker;
    use crate::app::agent::hub::tests::{fake_claude, opened};

    #[test]
    fn prewarm_defaults_on_and_only_skips_blank_chats() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path());
        app.agent.chat.get_mut().restore = Restore::Nothing;
        assert!(app.should_warm_agent_chat(None));
        app.config.agent.prewarm = Some(false);
        assert!(!app.should_warm_agent_chat(None));
        assert!(app.should_warm_agent_chat(Some("history")));
        app.agent
            .chat
            .get_mut()
            .push_for_test(EntryKind::User, "hello");
        assert!(app.should_warm_agent_chat(None));
    }

    #[test]
    fn first_send_starts_a_cold_chat() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path());
        app.config.agent.prewarm = Some(false);
        app.config.agent.claude_path = Some(fake_claude(dir.path()).to_string_lossy().into_owned());
        app.agent.chat.get_mut().backend = Backend::Claude;
        app.agent.chat.get_mut().restore = Restore::Nothing;
        let resume = app.take_restore();
        assert!(!app.should_warm_agent_chat(resume.as_deref()));
        // 测试窗口没有事件循环，给桌面启动器补上唤醒回调。
        let mut launcher = app.agent_launcher();
        launcher.waker = Some(Waker::new(|_| {}));
        let mut chat = app.agent.chat.get_mut();
        assert!(chat.chat.is_none());
        chat.run(Op::Send(Message::plain("hello")), &launcher)
            .unwrap();
        assert!(chat.chat.is_some());
        chat.release();
    }
}

//! 把已经排队的用户消息追加到当前轮次。

use super::{Session, lead, pictures};

impl Session {
    /// 执行者的报告需要单独开一轮，不能当作普通消息追加。
    pub fn can_steer_next(&self) -> bool {
        self.busy()
            && self.can_steer()
            && self.incoming.is_none()
            && !self.links.blocked
            && self.questions.is_empty()
            && self.approvals.is_empty()
            && self
                .flow
                .waiting
                .front()
                .is_some_and(|next| lead::report::body(&next.input).is_none())
    }

    /// 直接使用入队时准备好的附件和技能；协议接受后才移除队首。
    pub fn steer_next(&mut self) -> bool {
        if !self.can_steer_next() || !self.workspace_valid() {
            return false;
        }
        let Some(next) = self.flow.waiting.front() else {
            return false;
        };
        if !self
            .chat
            .as_ref()
            .is_some_and(|chat| chat.steer(&next.input))
        {
            return false;
        }
        let images = pictures::sent(&next.input);
        self.push_asked(next.shown.clone(), next.sent.clone(), images);
        self.flow.remove_next();
        true
    }
}

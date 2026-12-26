//! 窗口正在看的会话，窗口里别的地方都从这里借。

use crate::app::agent::chat::Session;

/// 一个窗口正在看的会话。
#[derive(Debug, Default)]
pub(crate) struct Shown {
    session: Session,
}

impl Shown {
    /// 借来看。
    pub(crate) fn get(&self) -> &Session {
        &self.session
    }

    /// 借来改。
    pub(crate) fn get_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// 换成看 `next`，返回原来的。
    pub(crate) fn replace(&mut self, next: Session) -> Session {
        std::mem::replace(&mut self.session, next)
    }
}

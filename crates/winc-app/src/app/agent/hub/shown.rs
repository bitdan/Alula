//! 窗口正在看的会话，窗口里别的地方都从这里借。

use std::cell::{Ref, RefCell, RefMut};

use crate::app::agent::chat::Session;

/// 一个窗口正在看的会话。
#[derive(Debug, Default)]
pub(crate) struct Shown {
    session: RefCell<Session>,
}

impl Shown {
    /// 借来看。
    pub(crate) fn get(&self) -> Ref<'_, Session> {
        self.session.borrow()
    }

    /// 借来改。
    pub(crate) fn get_mut(&mut self) -> RefMut<'_, Session> {
        self.session.borrow_mut()
    }

    /// 借给核心。
    pub(crate) fn lend(&mut self) -> &mut Session {
        self.session.get_mut()
    }

    /// 换成看 `next`，返回原来的。
    pub(crate) fn replace(&mut self, next: Session) -> Session {
        self.session.replace(next)
    }
}

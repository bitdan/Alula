//! 窗口正在看的会话。会话归核心（[`AgentHub::seat`](super::AgentHub::seat)），窗口只有它的座位，要用
//! 时来借。
//!
//! 借着会话就是借着整个 `DeskHub`：这时再借 `link.shared.agents` 来改会 panic。先把要用的取出来，
//! 放开会话，再去改。

use std::cell::{Ref, RefMut};
use std::rc::Rc;

use alula_host::hub::Seat;

use crate::app::agent::chat::Session;
use crate::winc::Shared;

/// 一个窗口正在看的会话；窗口没了，会话跟着结束（要留着的先停放）。
#[derive(Debug)]
pub(crate) struct Shown {
    shared: Rc<Shared>,
    seat: Seat,
}

impl Default for Shown {
    /// 窗口还没建好：先放在自己的一份状态里，由 [`Shown::join`] 搬到共用的。
    fn default() -> Self {
        let shared = Rc::<Shared>::default();
        let seat = shared.agents.borrow_mut().seat(Session::default());
        Self { shared, seat }
    }
}

impl Shown {
    /// 借来看。
    pub(crate) fn get(&self) -> Ref<'_, Session> {
        Ref::map(self.shared.agents.borrow(), |hub| hub.seated(&self.seat))
    }

    /// 借来改。
    pub(crate) fn get_mut(&mut self) -> RefMut<'_, Session> {
        let hub = self.shared.agents.borrow_mut();
        RefMut::map(hub, |hub| hub.seated_mut(&self.seat))
    }

    /// 换成看 `next`，返回原来的。
    pub(crate) fn replace(&mut self, next: Session) -> Session {
        self.shared.agents.borrow_mut().reseat(&self.seat, next)
    }

    /// 它的座位。
    pub(crate) fn seat(&self) -> &Seat {
        &self.seat
    }

    /// 窗口接上了共用的状态 `shared`：会话搬过去，排在别的窗口后面。
    pub(crate) fn join(&mut self, shared: &Rc<Shared>) {
        if Rc::ptr_eq(&self.shared, shared) {
            return;
        }
        let session = self.replace(Session::default());
        let seat = shared.agents.borrow_mut().seat(session);
        // 原来的座位随原来的 `Shown` 收回。
        *self = Self {
            shared: Rc::clone(shared),
            seat,
        };
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        // 结束进程要等一会儿，先放开状态。测试 panic 时可能正借着，那时不用收。
        let session = match self.shared.agents.try_borrow_mut() {
            Ok(mut hub) => hub.unseat(&self.seat),
            Err(_) => None,
        };
        drop(session);
    }
}

#[cfg(test)]
mod tests;

//! 各窗口正在看的会话。
//!
//! 窗口只记着座位的编号（[`Seat`]），要用时来借。换看别的一段时在原来的座位上换
//! （[`AgentHub::reseat`]），所以各段的先后就是窗口的先后。没有窗口的外壳没有座位。

use super::AgentHub;
use crate::chat::Session;

/// 一个窗口的座位：里面总有一段会话，可能是空白的。
#[derive(Debug, PartialEq, Eq)]
pub struct Seat(u64);

/// 各窗口的座位，按窗口的先后。
#[derive(Debug, Default)]
pub(super) struct Shown {
    seats: Vec<(u64, Session)>,
    /// 用过的最大编号；收回的不再用。
    last: u64,
}

impl AgentHub {
    /// 加一个座位，放上 `session`，排在最后。
    pub fn seat(&mut self, session: Session) -> Seat {
        self.shown.last += 1;
        self.shown.seats.push((self.shown.last, session));
        Seat(self.shown.last)
    }

    /// 收回座位，交出上面的会话。
    pub fn unseat(&mut self, seat: &Seat) -> Option<Session> {
        let at = (self.shown.seats.iter()).position(|(id, _)| *id == seat.0)?;
        Some(self.shown.seats.remove(at).1)
    }

    /// 座位上换成 `next`，返回原来的。
    ///
    /// # Panics
    ///
    /// 座位已经收回时。
    pub fn reseat(&mut self, seat: &Seat, next: Session) -> Session {
        std::mem::replace(self.seated_mut(seat), next)
    }

    /// 座位上的会话。
    ///
    /// # Panics
    ///
    /// 座位已经收回时。
    pub fn seated(&self, seat: &Seat) -> &Session {
        let found = (self.shown.seats.iter()).find(|(id, _)| *id == seat.0);
        &found.expect("座位已经收回").1
    }

    /// 座位上的会话，可以改。
    ///
    /// # Panics
    ///
    /// 座位已经收回时。
    pub fn seated_mut(&mut self, seat: &Seat) -> &mut Session {
        let found = (self.shown.seats.iter_mut()).find(|(id, _)| *id == seat.0);
        &mut found.expect("座位已经收回").1
    }

    /// 各窗口正在看的会话，按窗口的先后。
    pub fn shown(&self) -> impl Iterator<Item = &Session> {
        self.shown.seats.iter().map(|(_, session)| session)
    }

    /// 开着的全部会话：先是各窗口正在看的，再是停放着的。
    pub fn open(&self) -> impl Iterator<Item = &Session> {
        self.shown().chain(self.parked())
    }

    /// 开着的全部会话，可以改；先后同 [`AgentHub::open`]。
    pub fn open_mut(&mut self) -> impl Iterator<Item = &mut Session> {
        let shown = self.shown.seats.iter_mut().map(|(_, session)| session);
        shown.chain(&mut self.parked)
    }
}

#[cfg(test)]
mod tests;

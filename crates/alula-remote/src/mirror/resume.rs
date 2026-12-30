//! 断线重开时复用流式追加。只保留长度，不复制正文或延长旧快照的寿命。

use std::collections::VecDeque;

use super::{Cursor, GROWING, Slot};

const LIMIT: usize = 256;

#[derive(Clone)]
pub(super) struct Growth {
    pub(super) at: usize,
    pub(super) base: u64,
    pub(super) next: u64,
    pub(super) text: usize,
    pub(super) detail: usize,
}

#[derive(Clone, Default)]
pub(super) struct Recent(pub(super) VecDeque<Growth>);

impl Recent {
    pub(super) fn record(&mut self, at: usize, slot: &Slot, next: u64) {
        if self.0.len() == LIMIT {
            self.0.pop_front();
        }
        self.0.push_back(Growth {
            at,
            base: slot.rev,
            next,
            text: slot.shown.text.text.len(),
            detail: slot.shown.detail().map_or(0, |d| d.text.len()),
        });
    }

    pub(super) fn restore(&self, cursor: &mut Cursor) {
        // 每个条目至多一个区间包含游标。之后发生过重写的由 changes 排除。
        for growth in self.0.iter().rev() {
            if growth.next <= cursor.rev {
                break;
            }
            if growth.base <= cursor.rev {
                cursor
                    .growing
                    .push((growth.at, growth.base, growth.text, growth.detail));
                if cursor.growing.len() == GROWING {
                    break;
                }
            }
        }
    }
}

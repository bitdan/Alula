//! 每条连接只记最高的待发优先级，数据仍由 Hub 按游标取最新差异。
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::hub::lock;

/// 只覆盖完整快照。答复、权限变化和断开通知仍按原顺序投递。
#[derive(Default)]
pub(crate) struct Latest {
    pub(crate) present: Option<String>,
    pub(crate) addresses: Option<String>,
}

impl Latest {
    pub(crate) fn replace(queue: &Mutex<Self>, update: impl FnOnce(&mut Self)) -> bool {
        let mut queued = lock(queue);
        let wake = queued.present.is_none() && queued.addresses.is_none();
        update(&mut queued);
        wake
    }
}

const CLEAN: u8 = 0;
const NORMAL: u8 = 1;
const URGENT: u8 = 2;

#[derive(Default)]
pub(crate) struct Pending(AtomicU8);

impl Pending {
    /// 首次变化或审批插队时唤醒，连续输出不重复唤醒。
    pub(crate) fn mark(&self, urgent: bool) -> bool {
        let priority = if urgent { URGENT } else { NORMAL };
        self.0.fetch_max(priority, Ordering::SeqCst) < priority
    }

    pub(crate) fn marked(&self) -> bool {
        self.0.load(Ordering::SeqCst) != CLEAN
    }

    pub(crate) fn urgent(&self) -> bool {
        self.0.load(Ordering::SeqCst) == URGENT
    }

    pub(crate) fn clear(&self) {
        self.0.store(CLEAN, Ordering::SeqCst);
    }
}

#[test]
fn approval_wakes_a_sleeping_stream_once_and_cannot_be_downgraded() {
    let pending = Pending::default();
    assert!(pending.mark(false));
    assert!(!pending.mark(false));
    assert!(pending.mark(true));
    assert!(!pending.mark(true));
    assert!(!pending.mark(false));
    assert!(pending.urgent());
    pending.clear();
    assert!(!pending.marked());
    assert!(pending.mark(false));
    assert!(!pending.urgent());
}

#[test]
fn blocked_writer_keeps_only_the_last_snapshot_of_each_kind() {
    let queue = Mutex::default();
    assert!(Latest::replace(&queue, |q| q.present = Some("true".into())));
    for i in 0..1000 {
        assert!(!Latest::replace(&queue, |q| q.addresses = Some(i.to_string())));
    }
    assert!(!Latest::replace(&queue, |q| q.present = Some("false".into())));
    let latest = std::mem::take(&mut *lock(&queue));
    assert_eq!(latest.present.as_deref(), Some("false"));
    assert_eq!(latest.addresses.as_deref(), Some("999"));
    assert!(Latest::replace(&queue, |q| q.present = Some("true".into())));
}

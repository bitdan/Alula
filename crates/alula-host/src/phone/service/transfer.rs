//! 设备互传跟着服务启动和停止，接收文件夹跟着设置（见 [`crate::phone::transfer`]）。

use std::time::{Duration, Instant};

use super::super::store::Store;
use super::super::transfer::{Transfers, folder};
use crate::data::testing;
use crate::host::{Host, Shell};

/// 隔这么久看一次有没有等得太久的。
const SWEEP: Duration = Duration::from_secs(60);

/// 记录存在 `store` 旁边。测试不碰用户的「下载」目录。
pub(super) fn open(store: &Store) -> Transfers {
    let dir = store.transfers();
    let downloads = match testing() {
        true => Some(dir.with_file_name("Downloads")),
        false => folder::downloads(),
    };
    Transfers::new(dir, downloads)
}

impl<S: Shell> Host<'_, S> {
    /// 处理完一个事件后：接收文件夹和设置一致，等得太久的不等了，记录变了就重画。
    pub(super) fn settle_transfers(&mut self) {
        let Some(transfers) = self.hub().phone.transfers.clone() else {
            return;
        };
        transfers.set_folder(self.0.lend().settings.transfer_folder.clone());
        let now = Instant::now();
        let due = (self.hub().phone.swept).is_none_or(|last| now >= last + SWEEP);
        if due {
            self.hub().phone.swept = Some(now);
            transfers.sweep();
        }
        let version = transfers.version();
        let old = std::mem::replace(&mut self.hub().phone.transfers_seen, version);
        if old != version {
            self.0.redraw();
        }
    }
}

//! 发一个文件：算 SHA-256，从断开的地方接着读。原文件变了就不发了。

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use alula_remote::{Code, Failure, Goods, Item, Leg, Lost, Outgoing};
use sha2::{Digest, Sha256};

use super::incoming::hex;
use super::{Transfers, keep, millis};

/// 文件的大小和修改时间；不是文件、读不到时为 `None`。
pub(super) fn stamp(file: &Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(file).ok().filter(|m| m.is_file())?;
    Some((meta.len(), millis(meta.modified().ok()?)))
}

/// 正在送的一个文件。
struct Sending {
    transfers: Transfers,
    device: String,
    id: String,
    hold: u64,
    file: File,
    /// 读到了哪里。
    at: u64,
    size: u64,
    first: Item,
}

impl Transfers {
    /// 在后台给这些文件算 SHA-256，一个一个来。
    pub(super) fn prepare_later(&self, items: Vec<(String, String)>) {
        if items.is_empty() {
            return;
        }
        // 服务停了就不算了，下次启动再来。
        let shared = Arc::downgrade(&self.0);
        winc_editor::background::spawn_blocking(move || {
            for (device, id) in items {
                let live = || shared.upgrade().map(Transfers);
                let Some(path) = live().and_then(|all| all.wanted(&device, &id)) else {
                    continue;
                };
                let wanted = || live().is_some_and(|all| all.wanted(&device, &id).is_some());
                let sum = sum(&path, wanted);
                if let Some(all) = live() {
                    all.prepared(&device, &id, sum);
                }
            }
        });
    }

    /// 还要算的文件在哪里。
    fn wanted(&self, device: &str, id: &str) -> Option<std::path::PathBuf> {
        let book = self.book();
        let record = book.find(device, id)?;
        (record.preparing && !record.leg.is_over()).then(|| record.path.clone())?
    }

    fn prepared(&self, device: &str, id: &str, sum: Option<String>) {
        if self.wanted(device, id).is_none() {
            return;
        }
        let sum = sum.filter(|_| self.is_same(device, id));
        let Some(sum) = sum else {
            self.settle(device, id, Leg::Failed(Lost::Changed));
            return;
        };
        self.book().change(device, id, |record| {
            if let Goods::File { sha256, .. } = &mut record.goods {
                *sha256 = sum;
            }
            record.preparing = false;
        });
        let _ = self.save(device);
        self.nudge();
    }

    /// 原文件还在，和发的时候一样。
    pub(super) fn is_same(&self, device: &str, id: &str) -> bool {
        let known = {
            let book = self.book();
            (book.find(device, id)).and_then(|r| Some((r.path.clone()?, (r.size(), r.modified))))
        };
        known.is_some_and(|(path, known)| stamp(&path) == Some(known))
    }

    /// 设备连上了：等着发给它的文件，原文件没了或变了的不发了。
    pub(super) fn drop_changed(&self, device: &str) {
        let waiting: Vec<String> = (self.records(device).into_iter())
            .filter(|r| !r.incoming && r.leg == Leg::Waiting && r.path.is_some())
            .map(|r| r.id)
            .collect();
        for id in waiting {
            if !self.is_same(device, &id) {
                self.settle(device, &id, Leg::Failed(Lost::Changed));
            }
        }
    }

    pub(super) fn hand_out(
        &self,
        device: &str,
        id: &str,
        at: u64,
    ) -> Result<Box<dyn Outgoing>, Failure> {
        let path = {
            let book = self.book();
            let record = (book.find(device, id).filter(|r| !r.preparing))
                .ok_or_else(super::courier::unknown)?;
            let file = record.path.clone().filter(|_| !record.incoming);
            let Some(path) = file else {
                let what = "not a file for this device";
                return Err(Failure::new(Code::NotPossible, what));
            };
            if record.leg.is_over() {
                return Err(super::courier::over());
            }
            if at > record.size() {
                return Err(Failure::new(Code::BadRequest, "past the end of the file"));
            }
            path
        };
        let opened = File::open(&path).and_then(|mut file| {
            file.seek(SeekFrom::Start(at))?;
            Ok(file)
        });
        let file = opened.ok().filter(|_| self.is_same(device, id));
        let Some(file) = file else {
            self.settle(device, id, Leg::Failed(Lost::Changed));
            return Err(Failure::new(Code::Failed, "the file is gone or changed"));
        };
        let sending = {
            let mut book = self.book();
            book.hold += 1;
            let hold = book.hold;
            // 打开文件的时候可能刚被取消。
            if book.find(device, id).is_none_or(|r| r.leg.is_over()) {
                return Err(super::courier::over());
            }
            let record = book.change(device, id, |r| {
                (r.hold, r.have, r.leg) = (hold, at, Leg::Moving);
            });
            let record = record.ok_or_else(super::courier::unknown)?;
            Sending {
                transfers: self.clone(),
                device: device.to_owned(),
                id: id.to_owned(),
                hold,
                file,
                at,
                size: record.size(),
                first: record.item(keep()),
            }
        };
        self.nudge();
        Ok(Box::new(sending))
    }
}

/// 整个文件的 SHA-256；读不了，或者 `wanted` 说不用算了时为 `None`。
fn sum(path: &Path, wanted: impl Fn() -> bool) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    while wanted() {
        match file.read(&mut buffer).ok()? {
            0 => return Some(hex(&hash.finalize())),
            len => hash.update(&buffer[..len]),
        }
    }
    None
}

impl Outgoing for Sending {
    fn read(&mut self, bytes: &mut [u8]) -> Result<usize, Box<Item>> {
        if let Some(item) = self.over() {
            return Err(Box::new(item));
        }
        let left = usize::try_from(self.size - self.at).unwrap_or(usize::MAX);
        let most = bytes.len().min(left);
        let len = self.file.read(&mut bytes[..most]).unwrap_or(0);
        self.at += len as u64;
        // 变短了、读不了，或者读的时候被改了。
        let whole = self.at == self.size;
        if (len == 0 && !whole) || (whole && !self.transfers.is_same(&self.device, &self.id)) {
            let leg = Leg::Failed(Lost::Changed);
            let settled = self.transfers.settle(&self.device, &self.id, leg);
            return Err(Box::new(settled.unwrap_or_else(|| self.first.clone())));
        }
        Ok(len)
    }

    fn acked(&mut self, have: u64) {
        let have = have.min(self.size);
        self.transfers.progress(&self.device, &self.id, have);
    }

    fn over(&mut self) -> Option<Item> {
        self.transfers
            .check(&self.device, &self.id, self.hold, &self.first)
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        self.transfers.let_go(&self.device, &self.id, self.hold);
    }
}

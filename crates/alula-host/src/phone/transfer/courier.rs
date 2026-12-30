//! 手机那一边：约定里的各个请求落到记录上。都在连接的线程上调用。

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alula_remote::{
    Code, Courier, Failure, Goods, Incoming, Item, Leg, Lost, Nudge, Outgoing, Parcel, Place, Seen,
};

use super::incoming::Landing;
use super::{PENDING, Record, Transfers, folder, keep, lock, name, record};

/// 一次最多给这么多条。
const PAGE: usize = 50;
/// 一次给的文字加起来到这么多字节就不再加。写成 JSON 最多变成 6 倍，仍放得进一条消息。
const PAGE_TEXT: usize = 512 * 1024;

/// 没有记录认领的文件，这么久没动过才清掉。
const STRAY: Duration = Duration::from_secs(60 * 60);

pub(super) fn unknown() -> Failure {
    Failure::new(Code::NotFound, "no such item")
}

pub(super) fn over() -> Failure {
    Failure::new(Code::AlreadyHandled, "the item is finished")
}

/// 从 `records` 里取一页，返回取到的和还有没有。
fn page<'a>(records: impl Iterator<Item = &'a Record>) -> (Vec<&'a Record>, bool) {
    let (mut taken, mut text) = (Vec::new(), 0);
    for record in records {
        if taken.len() >= PAGE || text >= PAGE_TEXT {
            return (taken, true);
        }
        text += record.text_len();
        taken.push(record);
    }
    (taken, false)
}

impl Transfers {
    /// 读回设备 `device` 的记录。坏了的放到一边，从空的开始：记录丢了不该让手机连不上。
    fn load(&self, device: &str) -> Vec<Record> {
        let Some(file) = self.file_of(device) else {
            return Vec::new();
        };
        let text = match std::fs::read_to_string(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
            text => text.ok(),
        };
        let Some(mut records) = text.as_deref().and_then(record::read) else {
            let _ = std::fs::rename(&file, file.with_extension("damaged"));
            return Vec::new();
        };
        for record in &mut records {
            let Some(folder) = record.folder.clone().filter(|_| record.incoming) else {
                continue;
            };
            let part = folder::pending(&folder).map(|dir| dir.join(&record.part));
            let kept = part.and_then(std::fs::symlink_metadata);
            // 刚换成正式的名字就断电了：已经收下了。
            let landed = (record.path.as_deref())
                .filter(|_| kept.is_err())
                .and_then(|path| std::fs::symlink_metadata(path).ok())
                .is_some_and(|meta| meta.is_file() && meta.len() == record.size());
            if landed {
                (record.leg, record.have, record.folder) = (Leg::Done, record.size(), None);
            } else {
                record.path = None;
                record.have = kept.map_or(0, |meta| meta.len()).min(record.size());
            }
        }
        records
    }

    /// 清掉接收文件夹里没有记录认领的：设备已经撤销，或者记录没来得及存下。刚建的可能是正要记下的，不动。
    fn clear_strays(&self) {
        let mut folders: HashSet<PathBuf> = (self.find_folder(false).ok())
            .and_then(|folder| winc_config::files::canonicalize(folder).ok())
            .into_iter()
            .collect();
        let known: HashSet<String> = {
            let book = self.book();
            let all = book.shelves.values().flatten();
            let all = all.filter(|r| r.folder.is_some());
            folders.extend(all.clone().filter_map(|r| r.folder.clone()));
            all.map(|r| r.part.clone()).collect()
        };
        for folder in folders {
            let dir = folder.join(name::PENDING);
            // 只看已经有的，不为了清理去建。
            if !std::fs::symlink_metadata(&dir).is_ok_and(|meta| meta.is_dir()) {
                continue;
            }
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let ours = (name.strip_suffix(".part")).is_some_and(|stem| {
                    stem.len() == 32 && stem.bytes().all(|b| b.is_ascii_hexdigit())
                });
                let old = (entry.metadata().and_then(|meta| meta.modified()).ok())
                    .and_then(|at| at.elapsed().ok())
                    .is_some_and(|age| age >= STRAY);
                if ours && old && !known.contains(&name) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }
}

impl Courier for Transfers {
    fn begin(&self, devices: &[String], nudge: Nudge) {
        *lock(&self.0.nudge) = Some(Arc::new(nudge));
        let keep: HashSet<PathBuf> = devices.iter().filter_map(|d| self.file_of(d)).collect();
        for entry in std::fs::read_dir(&self.0.dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            // 撤销到一半就退出了，或者重置过全部设备。
            if path.extension().is_some_and(|e| e == "json") && !keep.contains(&path) {
                let _ = std::fs::remove_file(path);
            }
        }
        for device in devices {
            let mut records = self.load(device);
            let mut book = self.book();
            for record in &mut records {
                book.rev += 1;
                record.rev = book.rev;
            }
            if !records.is_empty() {
                book.shelves.insert(device.clone(), records);
            }
        }
        // 接收文件夹可能在连不上的网络盘上，不等它。
        let all = self.clone();
        winc_editor::background::spawn_blocking(move || all.clear_strays());
        self.sweep();
        let preparing: Vec<(String, String)> = {
            let book = self.book();
            let all = (book.shelves.iter()).flat_map(|(d, s)| s.iter().map(move |r| (d, r)));
            all.filter(|(_, r)| r.preparing && !r.leg.is_over())
                .map(|(device, r)| (device.clone(), r.id.clone()))
                .collect()
        };
        self.prepare_later(preparing);
    }

    fn end(&self) {
        *lock(&self.0.saving) = true;
    }

    fn forget(&self, device: &str) {
        let leftovers = {
            let mut book = self.book();
            book.able.remove(device);
            let ids: Vec<String> = (book.shelves.get(device).into_iter().flatten())
                .map(|r| r.id.clone())
                .collect();
            let left: Vec<_> = (ids.iter())
                .filter_map(|id| super::take_leftover(&mut book, device, id))
                .collect();
            if book.shelves.remove(device).is_some() {
                book.rev += 1;
            }
            left
        };
        self.discard(leftovers);
        if let Some(file) = self.file_of(device) {
            // 等正在写的写完，免得删了又写出来。
            let ended = lock(&self.0.saving);
            if !*ended {
                let _ = std::fs::remove_file(file);
            }
        }
        self.nudge();
    }

    fn hello(&self, device: &str, able: bool) -> Seen {
        self.book().able.insert(device.to_owned(), able);
        Seen {
            rev: 0,
            start: self.book().rev,
        }
    }

    fn check(&self, device: &str) {
        self.sweep();
        self.drop_changed(device);
    }

    fn changes(&self, device: &str, seen: &mut Seen) -> Vec<Item> {
        let book = self.book();
        let new = |r: &&Record| {
            r.rev > seen.rev && !r.preparing && (r.rev > seen.start || !r.leg.is_over())
        };
        let mut records: Vec<&Record> = (book.shelves.get(device).into_iter().flatten())
            .filter(new)
            .collect();
        records.sort_by_key(|r| r.rev);
        let (page, more) = page(records.into_iter());
        let items = page.iter().map(|r| r.item(keep())).collect();
        seen.rev = match (more, page.last()) {
            (true, Some(last)) => last.rev,
            _ => book.rev,
        };
        items
    }

    fn list(
        &self,
        device: &str,
        peer: Option<&Place>,
        before: Option<&str>,
    ) -> Result<(Vec<Item>, bool), Failure> {
        // 现在只和这台电脑互传。
        if matches!(peer, Some(Place::Device { .. })) {
            return Ok((Vec::new(), false));
        }
        let book = self.book();
        let shelf = book.shelves.get(device).map_or(&[][..], Vec::as_slice);
        let end = match before {
            None => shelf.len(),
            Some(id) => (shelf.iter().position(|r| r.id == id)).ok_or_else(unknown)?,
        };
        let (page, more) = page(shelf[..end].iter().rev().filter(|r| !r.preparing));
        Ok((page.iter().map(|r| r.item(keep())).collect(), more))
    }

    fn offer(&self, device: &str, parcel: Parcel) -> Result<Item, Failure> {
        let Parcel {
            id,
            to,
            goods,
            reply_to,
            as_file,
        } = parcel;
        if to != Place::Computer {
            let what = "forwarding to another device is not supported yet";
            return Err(Failure::new(Code::NotPossible, what));
        }
        let goods = match goods {
            Goods::File { name, size, sha256 } => Goods::File {
                name: name::clean(&name),
                size,
                sha256,
            },
            text => text,
        };
        let known = |record: &Record| match record.incoming
            && record.goods == goods
            && record.reply_to == reply_to
            && record.as_file == as_file
        {
            true => Ok(record.item(keep())),
            false => Err(Failure::new(Code::BadRequest, "the item id is taken")),
        };
        {
            let book = self.book();
            if let Some(record) = book.find(device, &id) {
                return known(record);
            }
            if book.unfinished(device) >= PENDING {
                return Err(Failure::new(Code::NotPossible, "too many items waiting"));
            }
        }
        let mut record = Record::new(id.clone(), true, self.now(), goods.clone());
        record.reply_to = reply_to.clone();
        record.as_file = as_file;
        match goods {
            Goods::Text(_) => record.leg = Leg::Done,
            Goods::File { size, .. } => match self.make_room(size) {
                Ok(Landing { folder, part }) => {
                    (record.folder, record.part) = (Some(folder), part);
                }
                Err(lost) => record.leg = Leg::Failed(lost),
            },
        }
        let item = {
            let mut book = self.book();
            // 重连以后又发了一次，和原来的同时到。
            if let Some(first) = book.find(device, &id) {
                let first = known(first);
                drop(book);
                self.discard(record.folder.map(|folder| super::Leftover {
                    folder,
                    part: record.part,
                    slot: None,
                }));
                return first;
            }
            book.add(device, record)
                .ok_or_else(|| Failure::new(Code::NotPossible, "too many items"))?
                .item(keep())
        };
        if self.save(device).is_err() {
            self.remove(device, &id);
            return Err(Failure::new(Code::Failed, "could not save the item"));
        }
        self.nudge();
        Ok(item)
    }

    fn cancel(&self, device: &str, item: &str) -> Result<Item, Failure> {
        self.cancel_item(device, item);
        let book = self.book();
        let record = book.find(device, item).filter(|r| !r.preparing);
        Ok(record.ok_or_else(unknown)?.item(keep()))
    }

    fn finish(&self, device: &str, item: &str, lost: Option<Lost>) -> Result<Item, Failure> {
        {
            let book = self.book();
            let record = book.find(device, item).filter(|r| !r.preparing);
            if record.ok_or_else(unknown)?.incoming {
                let what = "not an item for this device";
                return Err(Failure::new(Code::NotPossible, what));
            }
        }
        let leg = match lost {
            None => Leg::Done,
            // 对不上多半是送的时候原文件被改了。
            Some(Lost::Mismatch) if !self.is_same(device, item) => Leg::Failed(Lost::Changed),
            Some(lost) => Leg::Failed(lost),
        };
        self.settle(device, item, leg).ok_or_else(unknown)
    }

    fn put(
        &self,
        device: &str,
        item: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Box<dyn Incoming>, Failure> {
        self.receive(device, item, stop)
    }

    fn get(&self, device: &str, item: &str, at: u64) -> Result<Box<dyn Outgoing>, Failure> {
        self.hand_out(device, item, at)
    }
}

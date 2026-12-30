//! 每个记录只保留一个校验过的快照索引和最近的变更。正文仍由 Agent 提供。
//! 写盘线程合并短时间内的更新，退出时写完最后一批。
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::{
    Conversation, Mirror,
    resume::{Growth, Recent},
};
use crate::{Storage, hub::lock};

const EVENTS: usize = 256;
const SLOTS: usize = 4096;
const RECORDS: usize = 16;
const BYTES: usize = 2 * 1024 * 1024;
const MAX_REV: u64 = (1 << 53) - 1;
type Rows = VecDeque<(String, Arc<Row>)>;

enum Row {
    Saved(String),
    Pending(Checkpoint),
}

impl Row {
    fn encode(&self, key: &str) -> std::borrow::Cow<'_, str> {
        match self {
            Self::Saved(data) => data.as_str().into(),
            Self::Pending(snapshot) => snapshot.encode(key).into(),
        }
    }
}

struct Checkpoint {
    chain: Arc<str>,
    initial: u64,
    previous: VecDeque<u64>,
    slots: Vec<(u64, u64)>,
    resume: Recent,
    fingerprints: Vec<[u8; 32]>,
}

pub(crate) struct Journal {
    rows: Arc<Mutex<Rows>>,
    wake: Option<mpsc::SyncSender<()>>,
    worker: Option<JoinHandle<()>>,
}

impl Journal {
    pub(crate) fn new(storage: Arc<dyn Storage>) -> Self {
        let mut rows = Rows::new();
        if let Some(data) = storage.load_journal().filter(|s| s.len() <= BYTES) {
            for line in data.lines().take(RECORDS) {
                if let Some((key, row)) = line.split_once(' ') {
                    rows.push_back((key.to_owned(), Arc::new(Row::Saved(row.to_owned()))));
                }
            }
        }
        let rows = Arc::new(Mutex::new(rows));
        let pending = rows.clone();
        let (wake, rx) = mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("session-journal".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    std::thread::sleep(Duration::from_millis(250));
                    let _ = rx.try_recv();
                    let snapshot = lock(&pending).clone();
                    let mut data = String::new();
                    for (key, row) in snapshot {
                        let row = row.encode(&key);
                        if data.len() + key.len() + row.len() + 2 <= BYTES {
                            let _ = writeln!(data, "{key} {row}");
                        }
                    }
                    storage.save_journal(&data);
                }
            })
            .ok();
        Self {
            rows,
            wake: Some(wake),
            worker,
        }
    }

    pub(crate) fn restore(&self, record: &str, mirror: &mut Mirror, now: &dyn Conversation) {
        if now.len() > SLOTS || mirror.history.is_none() {
            return;
        }
        let key = digest(record);
        let row = lock(&self.rows)
            .iter()
            .find(|(k, _)| k == &key)
            .map(|(_, r)| r.clone());
        mirror.fingerprint(now, 0);
        if let Some(row) = row {
            let _ = mirror.recover(&key, &row.encode(&key));
        }
    }

    pub(crate) fn record(
        &self,
        record: &str,
        mirror: &mut Mirror,
        now: &dyn Conversation,
        before: u64,
    ) {
        if now.len() > SLOTS || now.is_empty() {
            return;
        }
        // 新会话可能先收到正文再分配记录 ID。保留已发出的 gen，
        // 从绑定时的完整状态开始记录，重排后也以新状态为基准。
        if mirror.history.is_none() {
            mirror.track_versions();
            mirror.fingerprint(now, 0);
        } else {
            mirror.fingerprint(now, before);
        }
        let key = digest(record);
        let row = mirror.checkpoint();
        let mut rows = lock(&self.rows);
        rows.retain(|(k, _)| k != &key);
        rows.push_front((key, Arc::new(Row::Pending(row))));
        rows.truncate(RECORDS);
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        self.wake.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text))
}

impl Mirror {
    pub(crate) fn version(&self) -> u64 {
        self.rev
    }

    fn fingerprint(&mut self, now: &dyn Conversation, before: u64) {
        for (_, &at) in self.by_rev.range(before + 1..) {
            let mut item = self.item(at);
            item.rev = 0;
            let entry = now.entry(at);
            let mut hash = Sha256::new();
            hash.update(item.json());
            let mut field = |text: &str| {
                hash.update((text.len() as u64).to_le_bytes());
                hash.update(text);
            };
            field(&entry.text);
            if let Some(tool) = entry.tool {
                field(&tool.title);
                field(&tool.result);
                field(&tool.detail);
            }
            let history = self.history.as_mut().unwrap();
            history.fingerprints.resize(now.len(), [0; 32]);
            history.fingerprints[at] = hash.finalize().into();
        }
    }

    fn checksum(key: &str, body: &str, fingerprints: &[[u8; 32]]) -> String {
        let mut hash = Sha256::new();
        hash.update(key);
        hash.update(body);
        for fp in fingerprints {
            hash.update(fp);
        }
        format!("{:x}", hash.finalize())
    }

    fn checkpoint(&mut self) -> Checkpoint {
        let history = self.history.as_mut().unwrap();
        if history.previous.len() == EVENTS {
            history.previous.pop_front();
        }
        if self.rev != history.initial {
            history.previous.push_back(self.rev);
        }
        Checkpoint {
            chain: self.chain.clone(),
            initial: history.initial,
            previous: history.previous.clone(),
            slots: self.slots.iter().map(|s| (s.rev, s.rewritten)).collect(),
            resume: self.resume.clone(),
            fingerprints: history.fingerprints.clone(),
        }
    }
}

impl Checkpoint {
    fn encode(&self, key: &str) -> String {
        let mut body = format!("v1 {} {} {}", self.chain, self.initial, self.previous.len());
        for rev in &self.previous {
            let _ = write!(body, " {rev}");
        }
        for (rev, rewritten) in &self.slots {
            let _ = write!(body, " {rev} {rewritten}");
        }
        for g in &self.resume.0 {
            let _ = write!(
                body,
                " {} {} {} {} {}",
                g.at, g.base, g.next, g.text, g.detail
            );
        }
        format!(
            "{} {body}",
            Mirror::checksum(key, &body, &self.fingerprints)
        )
    }
}

impl Mirror {
    // 全部验证后才替换当前的快照。新进程跳过一段版本号，防止崩溃前已发出、
    // 但未落盘的游标被当成本次启动产生的版本。
    fn recover(&mut self, key: &str, row: &str) -> Option<()> {
        let (checksum, body) = row.split_once(' ')?;
        if Self::checksum(key, body, &self.history.as_ref()?.fingerprints) != checksum {
            return None;
        }
        let mut fields = body.split_ascii_whitespace();
        if fields.next()? != "v1" {
            return None;
        }
        let chain = fields.next()?;
        let mut numbers = fields.map(str::parse::<u64>);
        let initial = numbers.next()?.ok()?;
        let count = usize::try_from(numbers.next()?.ok()?).ok()?;
        if count > EVENTS || initial == 0 || initial > MAX_REV {
            return None;
        }
        let mut previous = VecDeque::new();
        let mut rev = initial;
        for _ in 0..count {
            let next = numbers.next()?.ok()?;
            if next <= rev || next > MAX_REV {
                return None;
            }
            rev = next;
            previous.push_back(rev);
        }
        let mut slots = Vec::new();
        let mut by_rev = BTreeMap::new();
        for at in 0..self.slots.len() {
            let last = numbers.next()?.ok()?;
            let rewritten = numbers.next()?.ok()?;
            if rewritten == 0 || rewritten > last || last > rev || by_rev.insert(last, at).is_some()
            {
                return None;
            }
            slots.push((last, rewritten));
        }
        if by_rev.last_key_value()?.0 != &rev {
            return None;
        }
        let mut recent = Recent::default();
        while let Some(index) = numbers.next() {
            let at = usize::try_from(index.ok()?).ok()?;
            let base = numbers.next()?.ok()?;
            let next = numbers.next()?.ok()?;
            let text = usize::try_from(numbers.next()?.ok()?).ok()?;
            let detail = usize::try_from(numbers.next()?.ok()?).ok()?;
            let (last, rewritten) = *slots.get(at)?;
            if base < rewritten {
                continue;
            }
            let shown = &self.slots[at].shown;
            if base >= next
                || next > last
                || recent.0.len() >= EVENTS
                || !shown.text.text.is_char_boundary(text)
                || !shown
                    .detail()
                    .map_or("", |d| d.text.as_str())
                    .is_char_boundary(detail)
            {
                return None;
            }
            recent.0.push_back(Growth {
                at,
                base,
                next,
                text,
                detail,
            });
        }
        let history = self.history.as_mut()?;
        let live = rev + 1 + history.live % (1 << 36);
        if live >= MAX_REV - (1 << 32) {
            return None;
        }
        history.live = live;
        history.previous = previous;
        history.initial = initial;
        self.first_rev = Some(initial);
        self.rev = rev;
        self.chain = chain.into();
        self.resume = recent;
        self.by_rev = by_rev;
        for (slot, (last, rewritten)) in self.slots.iter_mut().zip(slots) {
            slot.rev = last;
            slot.rewritten = rewritten;
        }
        Some(())
    }
}

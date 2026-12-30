//! 只在第一次载入有记录的历史时计算一次。版本戳和进程有关，不进入摘要。
use sha2::{Digest, Sha256};

use super::{Conversation, Mirror};

pub(super) struct History {
    pub(super) initial: u64,
    pub(super) live: u64,
    pub(super) previous: std::collections::VecDeque<u64>,
    pub(super) fingerprints: Vec<[u8; 32]>,
}

impl History {
    pub(super) fn accepts(&self, rev: u64) -> bool {
        rev == self.initial || rev >= self.live || self.previous.contains(&rev)
    }
}

impl Mirror {
    pub(super) fn next_rev(&self) -> u64 {
        self.history
            .as_ref()
            .map_or(self.rev + 1, |h| (self.rev + 1).max(h.live))
    }

    pub(crate) fn remember(&mut self, record: &str, now: &dyn Conversation) {
        if now.is_empty() {
            return;
        }
        let mut hash = Sha256::new();
        let mut field = |s: &str| {
            hash.update((s.len() as u64).to_le_bytes());
            hash.update(s.as_bytes());
        };
        field(record);
        for i in 0..now.len() {
            // 包括条目编号、图片、操作和显示字段。截断外的内容也会影响取全文。
            field(&self.item(i).json());
            let entry = now.entry(i);
            field(&entry.text);
            if let Some(tool) = entry.tool {
                field(&tool.title);
                field(&tool.result);
                field(&tool.detail);
            }
        }
        self.track_versions();
        self.chain = format!("h1-{:x}", hash.finalize()).into();
    }

    pub(super) fn track_versions(&mut self) {
        // 从相同历史开始的两个副本可能各自追加不同内容。实时版本起点取自原有的
        // epoch 和副本编号，给后续递增留出空间，保持在 JSON 精确整数范围内。
        let digest = Sha256::digest(self.chain.as_bytes());
        let start = u64::from_le_bytes(digest[..8].try_into().unwrap()) >> 12;
        self.history = Some(History {
            previous: Default::default(),
            fingerprints: Vec::new(),
            initial: self.rev,
            live: self.rev + 1 + start,
        });
    }
}

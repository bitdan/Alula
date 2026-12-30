//! 一条收发记录，和它在磁盘上的写法。每台设备一个文件，删设备时整个删掉。

use std::path::{Path, PathBuf};
use std::time::Instant;

use alula_remote::{Goods, Item, Leg, Lost, Place};
use winc_config::Json;

/// 和一台设备之间的一条收发记录。
#[derive(Debug, Clone)]
pub struct Record {
    /// 编号，发送方定的。
    pub id: String,
    /// 是设备发来的，不是发给它的。
    pub incoming: bool,
    /// 同一设备的入库顺序，加入 Book 时分配，状态变化不改。
    pub seq: u64,
    /// 电脑首次记录时的 UTC Unix 毫秒。
    pub at: u64,
    /// 文字，或者文件的名字和大小。收到的文件名已经整理过；重名加了编号的看 [`Record::path`]。
    pub goods: Goods,
    /// Quoted message in this conversation.
    pub reply_to: Option<String>,
    /// Suppress inline media.
    pub as_file: bool,
    /// 传到哪一步了。
    pub leg: Leg,
    /// 接收方已经有多少字节。
    pub have: u64,
    /// 收到的：收完以后在哪里。发出的：原文件在哪里。
    pub path: Option<PathBuf>,
    /// 发出的文件还在算 SHA-256，设备还看不到。没算完就结束了的一直是真。
    pub preparing: bool,

    /// 最近一次有动静，Unix 毫秒；从它起算等多久。
    pub(super) touched: u64,
    /// 发出的文件当时的修改时间，Unix 毫秒。
    pub(super) modified: u64,
    /// 没收完的放在哪个接收文件夹：以后改了设置，这一个还是放在原来的地方。
    pub(super) folder: Option<PathBuf>,
    /// 没收完的文件的名字，由这里定。
    pub(super) part: String,
    /// 正在换成正式的名字，这时不能取消。
    pub(super) landing: bool,
    /// 第几版，见 `alula_remote::Seen`。
    pub(super) rev: u64,
    /// 正在传它的是哪一个连接：后来的换掉先来的。
    pub(super) hold: u64,
    /// 上次把进度告诉大家的时刻。
    pub(super) told: Option<Instant>,
}

impl Record {
    pub(super) fn new(id: String, incoming: bool, at: u64, goods: Goods) -> Self {
        Self {
            id,
            incoming,
            seq: 0,
            at,
            goods,
            reply_to: None,
            as_file: false,
            leg: Leg::Waiting,
            have: 0,
            path: None,
            preparing: false,
            touched: at,
            modified: 0,
            folder: None,
            part: String::new(),
            landing: false,
            rev: 0,
            hold: 0,
            told: None,
        }
    }

    /// 测试用：摆一条现成的，`path` 是收好的文件或原文件在哪里。
    #[cfg(any(test, feature = "test-support"))]
    pub fn staged(
        id: &str,
        incoming: bool,
        at: u64,
        goods: Goods,
        (leg, have, path): (Leg, u64, Option<PathBuf>),
    ) -> Self {
        let record = Self::new(id.to_owned(), incoming, at, goods);
        Self {
            leg,
            have,
            path,
            ..record
        }
    }

    /// 文件的字节数，文字是 0。
    pub fn size(&self) -> u64 {
        match self.goods {
            Goods::File { size, .. } => size,
            Goods::Text(_) => 0,
        }
    }

    /// 文字的字节数，文件是 0。
    pub(super) fn text_len(&self) -> usize {
        match &self.goods {
            Goods::Text(text) => text.len(),
            Goods::File { .. } => 0,
        }
    }

    /// 给这台设备看的样子。`keep` 是没有动静时等多少毫秒。
    pub(super) fn item(&self, keep: u64) -> Item {
        let (from, to) = match self.incoming {
            true => (Place::Me, Place::Computer),
            false => (Place::Computer, Place::Me),
        };
        Item {
            id: self.id.clone(),
            from,
            to,
            seq: Some(self.seq),
            at: self.at,
            goods: self.goods.clone(),
            reply_to: self.reply_to.clone(),
            as_file: self.as_file,
            leg: self.leg,
            have: self.have,
            until: (!self.leg.is_over()).then(|| self.touched.saturating_add(keep)),
        }
    }

    fn json(&self) -> Json {
        let text = |text: &str| Json::String(text.to_owned());
        // 毫秒和不超过 2 GB 的大小都能准确表示。
        let number = |n: u64| Json::Number(n as f64);
        let path = |path: &Path| Json::String(path.to_string_lossy().into_owned());
        let mut out = vec![
            ("id", text(&self.id)),
            ("incoming", Json::Bool(self.incoming)),
            ("seq", number(self.seq)),
            ("at", number(self.at)),
            ("state", text(self.leg.name())),
            ("touched", number(self.touched)),
        ];
        if self.as_file {
            out.push(("asFile", Json::Bool(true)));
        }
        out.extend(self.reply_to.as_deref().map(|id| ("replyTo", text(id))));
        match &self.goods {
            Goods::Text(said) => out.push(("text", text(said))),
            Goods::File { name, size, sha256 } => out.extend([
                ("name", text(name)),
                ("size", number(*size)),
                ("sha256", text(sha256)),
                ("have", number(self.have)),
                ("modified", number(self.modified)),
                ("preparing", Json::Bool(self.preparing)),
            ]),
        }
        if let Leg::Failed(why) = self.leg {
            out.push(("why", text(why.name())));
        }
        out.extend(self.path.as_deref().map(|at| ("path", path(at))));
        // 结束以后没有用了。
        if !self.leg.is_over()
            && let Some(folder) = &self.folder
        {
            out.extend([("folder", path(folder)), ("part", text(&self.part))]);
        }
        Json::object(out)
    }

    fn read(json: &Json) -> Option<Self> {
        let text = |key| Some(json.get(key)?.as_str()?.to_owned());
        let number = |key| Some(json.get(key)?.as_number()? as u64);
        let flag = |key| json.get(key).and_then(Json::as_bool).unwrap_or_default();
        let goods = match text("text") {
            Some(said) => Goods::Text(said),
            None => Goods::File {
                name: text("name")?,
                size: number("size")?,
                sha256: text("sha256")?,
            },
        };
        let leg = match &*text("state")? {
            "done" => Leg::Done,
            "cancelled" => Leg::Cancelled,
            "expired" => Leg::Expired,
            "failed" => Leg::Failed(Lost::parse(&text("why")?)),
            _ => Leg::Waiting,
        };
        Some(Self {
            reply_to: text("replyTo"),
            as_file: flag("asFile"),
            leg,
            have: number("have").unwrap_or_default(),
            path: text("path").map(PathBuf::from),
            preparing: flag("preparing"),
            touched: number("touched")?,
            modified: number("modified").unwrap_or_default(),
            folder: text("folder").map(PathBuf::from),
            part: (text("part").unwrap_or_default()),
            ..Self::new(text("id")?, flag("incoming"), number("at")?, goods)
        })
    }
}

/// JSON 数字可以精确表示的最大安全整数。
pub(super) const MAX_SEQ: u64 = (1 << 53) - 1;

/// 一台设备的全部记录。
pub(super) fn write(records: &[Record]) -> String {
    let records = records.iter().map(Record::json).collect();
    Json::object([
        ("version", Json::Number(1.0)),
        ("items", Json::Array(records)),
    ])
    .compact()
}

/// 读回 [`write`] 写的；看不懂时为 `None`。
pub(super) fn read(text: &str) -> Option<Vec<Record>> {
    let json = Json::parse(text)?;
    let mut last = 0;
    let mut records = Vec::new();
    for item in json.get("items")?.as_array()? {
        let mut record = Record::read(item)?;
        // 旧版按入库顺序存数组。遇到缺失、损坏或倒退的序号时延续该顺序。
        let seq = item.get("seq").and_then(Json::as_number);
        record.seq = match seq {
            Some(n) if n.fract() == 0.0 && n <= MAX_SEQ as f64 && n as u64 > last => n as u64,
            _ => last + 1,
        };
        if record.seq > MAX_SEQ {
            return None;
        }
        last = record.seq;
        records.push(record);
    }
    Some(records)
}

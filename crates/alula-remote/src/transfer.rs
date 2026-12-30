//! 设备互传：和 Agent 对话分开的文字和文件（约定第 12 节）。
//!
//! 这里只有格式和连接，不碰磁盘：东西存在哪里、收不收、记录怎么留，由调用方实现 [`Courier`]，用
//! [`crate::Options::courier`] 交来。文件内容走单独的连接，见 [`crate::carry`]。
//!
//! [`Courier`] 不经过界面线程，调用时不占着服务的锁。要读写磁盘的，在文件的连接或专门的一个线程上调用：盘很忙、网络盘
//! 连不上时，对话的连接不会跟着停住。

mod parse;

use std::fmt::Debug;

pub(crate) use parse::parse;

use crate::limits::{TRANSFER_BYTES, TRANSFER_TEXT, TRANSFER_WINDOW};
use crate::message::{Code, Failure};
use crate::write::Object;

/// 一样东西从哪里来、到哪里去。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// 看这条记录的设备自己；只在电脑发出的记录里有。
    Me,
    /// 这台电脑。
    Computer,
    /// 另一台配过对的设备。
    Device {
        /// [`crate::Device::id`]，设备送来的没核对过。
        id: String,
        /// 名字；设备送来的请求里不看。
        name: String,
    },
}

impl Place {
    fn json(&self) -> String {
        let out = Object::new();
        match self {
            Place::Me => out.text("kind", "me"),
            Place::Computer => out.text("kind", "computer"),
            Place::Device { id, name } => (out.text("kind", "device"))
                .text("device", id)
                .text("name", name),
        }
        .done()
    }
}

/// 传的是什么。
#[derive(Clone, PartialEq, Eq)]
pub enum Goods {
    /// 一段文字。
    Text(String),
    /// 一个文件。
    File {
        /// 文件名。设备送来的**没核对过**，可能带着路径。
        name: String,
        /// 字节数。
        size: u64,
        /// 内容的 SHA-256，64 个小写的十六进制字符。
        sha256: String,
    },
}

/// 内容和文件名是用户的，`Debug` 不显示。
impl Debug for Goods {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Goods::Text(_) => f.write_str("Text(..)"),
            Goods::File { size, .. } => write!(f, "File({size})"),
        }
    }
}

/// 没传成的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// 接收方的磁盘剩余不足。
    NoSpace,
    /// 接收方的文件夹不能用。
    NoFolder,
    /// 接收方写不进去。
    Unwritable,
    /// 超过单个文件的上限。
    TooLarge,
    /// 发送方的原文件没了、变了，或者读不了。
    Changed,
    /// 收到的内容和说好的 SHA-256 对不上。
    Mismatch,
    /// 别的。
    Other,
}

impl Lost {
    /// 全部原因。
    pub const ALL: [Lost; 7] = [
        Lost::NoSpace,
        Lost::NoFolder,
        Lost::Unwritable,
        Lost::TooLarge,
        Lost::Changed,
        Lost::Mismatch,
        Lost::Other,
    ];

    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Lost::NoSpace => "no_space",
            Lost::NoFolder => "no_folder",
            Lost::Unwritable => "unwritable",
            Lost::TooLarge => "too_large",
            Lost::Changed => "changed",
            Lost::Mismatch => "mismatch",
            Lost::Other => "other",
        }
    }

    /// 名字对应的原因；不认识的是 [`Lost::Other`]。
    pub fn parse(name: &str) -> Self {
        (Self::ALL.into_iter().find(|one| one.name() == name)).unwrap_or(Lost::Other)
    }
}

/// 传到哪一步了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leg {
    /// 等着传，或者传到一半断开了。
    Waiting,
    /// 正在传。
    Moving,
    /// 送到了，核对过。
    Done,
    /// 有一方取消了。
    Cancelled,
    /// 等得太久，不传了。
    Expired,
    /// 没传成。
    Failed(Lost),
}

impl Leg {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Leg::Waiting => "waiting",
            Leg::Moving => "moving",
            Leg::Done => "done",
            Leg::Cancelled => "cancelled",
            Leg::Expired => "expired",
            Leg::Failed(_) => "failed",
        }
    }

    /// 已经结束，不会再变。
    pub fn is_over(self) -> bool {
        !matches!(self, Leg::Waiting | Leg::Moving)
    }
}

/// 一条收发记录，写成某一台设备看到的样子。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// 编号，发送方定的。
    pub id: String,
    /// 从哪里来。
    pub from: Place,
    /// 到哪里去。
    pub to: Place,
    /// 同一设备两个方向共用的入库顺序，旧版没有。
    pub seq: Option<u64>,
    /// 电脑首次记录时的 UTC Unix 毫秒。
    pub at: u64,
    /// 内容。
    pub goods: Goods,
    /// Original item in this device conversation.
    pub reply_to: Option<String>,
    /// Keep media as an ordinary file.
    pub as_file: bool,
    /// 传到哪一步了。
    pub leg: Leg,
    /// 接收方已经有文件开头的多少字节。
    pub have: u64,
    /// 没传完时，最晚等到什么时候，Unix 毫秒。
    pub until: Option<u64>,
}

impl Item {
    pub(crate) fn json(&self) -> String {
        let out = Object::new()
            .text("item", &self.id)
            .raw("from", &self.from.json())
            .raw("to", &self.to.json())
            .number("at", self.at)
            .maybe_number("seq", self.seq);
        let out = crate::write::if_so(out, "asFile", self.as_file)
            .maybe_text("replyTo", self.reply_to.as_deref());
        let out = match &self.goods {
            Goods::Text(text) => out.text("text", text),
            Goods::File { name, size, sha256 } => (out.text("name", name))
                .number("size", *size)
                .text("sha256", sha256)
                .number("have", self.have),
        };
        let out = out.text("state", self.leg.name());
        match self.leg {
            Leg::Failed(why) => out.text("why", why.name()),
            _ => out,
        }
        .maybe_number("until", self.until)
        .done()
    }
}

/// 设备要发的一样东西。编号、大小和 SHA-256 的写法核对过，其余没有。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parcel {
    /// 编号，设备定的。
    pub id: String,
    /// 发到哪里：[`Place::Computer`] 或 [`Place::Device`]。
    pub to: Place,
    /// 内容。
    pub goods: Goods,
    /// Original item in this device conversation.
    pub reply_to: Option<String>,
    /// Keep media as an ordinary file.
    pub as_file: bool,
}

/// 一个连接已经知道到哪里了，见 [`Courier::changes`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seen {
    /// 送到了第几版。
    pub rev: u64,
    /// 打招呼时是第几版：在它以前就结束了的不用说。
    pub start: u64,
}

/// 正在从设备收一个文件。丢弃时是断开了，已经收下的留着。
pub trait Incoming: Send {
    /// 已经有开头的多少字节。
    fn have(&self) -> u64;

    /// 接着写下 `bytes`。这一趟结束时返回那条记录：收完核对过了、没收成、被取消，或者同一个文件已经在另一个
    /// 连接上接着传。空的也要能处理：可能本来就收完了，只差核对。
    fn take(&mut self, bytes: &[u8]) -> Option<Item>;

    /// 同上，只看有没有在别处结束。
    fn over(&mut self) -> Option<Item>;
}

/// 正在给设备送一个文件。丢弃时是断开了。
pub trait Outgoing: Send {
    /// 读接下来的一段，返回读了多少，没有了是 0。
    ///
    /// # Errors
    ///
    /// 不用再送时返回那条记录。
    fn read(&mut self, bytes: &mut [u8]) -> Result<usize, Box<Item>>;

    /// 设备说它有开头的多少字节了。
    fn acked(&mut self, have: u64);

    /// 见 [`Incoming::over`]。
    fn over(&mut self) -> Option<Item>;
}

/// 有变化时叫醒各连接的办法。不要占着自己的锁调用。
pub type Nudge = Box<dyn Fn() + Send + Sync>;

/// 互传的规则和存放，由调用方实现。`device` 都是 [`crate::Device::id`]，已经核对过配过对。
///
/// 会同时在几个连接的线程上调用，可以读写磁盘。记录变了就调用 [`Courier::begin`] 给的 `nudge`，各连接随后用
/// [`Courier::changes`] 来取。
pub trait Courier: Send + Sync + Debug {
    /// 服务要启动了，端口已经占到。`devices` 是现在配着对的，别的设备的记录和没收完的都清掉。
    fn begin(&self, devices: &[String], nudge: Nudge);

    /// 服务停了，各连接都断开了。以后不能再写记录：接着可能又启动一份，读的是同一批文件。
    fn end(&self);

    /// 设备撤销了：没传完的不传了，它的记录和没收完的文件都清掉。没有它的记录时什么也不做。
    fn forget(&self, device: &str);

    /// 设备打了招呼，`able` 是它会不会互传。返回从哪里开始告诉它。在对话的连接上调用，不要读写磁盘。
    fn hello(&self, device: &str, able: bool) -> Seen;

    /// 设备打过招呼了：看一遍等着发给它的，原文件没了、变了或等得太久的不发了。可能慢，不在对话的连接上调用。
    fn check(&self, device: &str);

    /// `seen` 以后变了的记录，先变的在前，一次给一部分，把 `seen` 移过去；没有了是空的。打招呼以前的只给没结束的。
    /// 在对话的连接上调用，不要读写磁盘。
    fn changes(&self, device: &str, seen: &mut Seen) -> Vec<Item>;

    /// 收发记录，新的在前；`before` 是从哪一条往前。第二项是前面还有没有。
    ///
    /// # Errors
    ///
    /// 没有 `before` 这一条时返回 [`Code::NotFound`]。
    fn list(
        &self,
        device: &str,
        peer: Option<&Place>,
        before: Option<&str>,
    ) -> Result<(Vec<Item>, bool), Failure>;

    /// 设备要发一样东西。同一个编号再来一次时返回现在的记录，不收两遍。收不了的也记下，记录里写着原因。
    ///
    /// # Errors
    ///
    /// 编号给别的东西用过、等着传的太多、不能发到那里，或者没能存下时返回错误。
    fn offer(&self, device: &str, parcel: Parcel) -> Result<Item, Failure>;

    /// 设备取消了一条，收的和发的都行。已经结束的不变。
    ///
    /// # Errors
    ///
    /// 没有这一条时返回 [`Code::NotFound`]。
    fn cancel(&self, device: &str, item: &str) -> Result<Item, Failure>;

    /// 发给设备的一条，它收好、核对过了；`lost` 是它没收成的原因。已经结束的不变。
    ///
    /// # Errors
    ///
    /// 没有这一条时返回 [`Code::NotFound`]，不是发给它的返回 [`Code::NotPossible`]。
    fn finish(&self, device: &str, item: &str, lost: Option<Lost>) -> Result<Item, Failure>;

    /// 开始收，或者接着收设备发来的一个文件。同一个文件原来的连接不再算数。可能要重读已经收下的部分，其间 `stop` 为真就
    /// 放弃。
    ///
    /// # Errors
    ///
    /// 没有这个文件、已经结束或者打不开时返回错误。
    fn put(
        &self,
        device: &str,
        item: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<Box<dyn Incoming>, Failure>;

    /// 从第 `at` 个字节起，把一个文件送给设备。
    ///
    /// # Errors
    ///
    /// 同 [`Courier::put`]；`at` 超过文件的大小时返回 [`Code::BadRequest`]。
    fn get(&self, device: &str, item: &str, at: u64) -> Result<Box<dyn Outgoing>, Failure>;
}

/// `transfer.` 开头的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ask {
    List {
        peer: Option<Place>,
        before: Option<String>,
    },
    Offer(Parcel),
    Cancel {
        item: String,
    },
    Finish {
        item: String,
        lost: Option<Lost>,
    },
    /// 只能在文件的连接上。
    Put {
        item: String,
    },
    /// 只能在文件的连接上。
    Get {
        item: String,
        at: u64,
    },
}

/// 随机的编号，32 个小写的十六进制字符。
///
/// # Errors
///
/// 系统随机源不可用时返回错误。
pub fn random_id() -> std::io::Result<String> {
    Ok(data_encoding::HEXLOWER.encode(&crate::noise::random::<16>()?))
}

/// `hello` 里的 `transfer`。
pub(crate) fn greeting() -> String {
    Object::new()
        .number("bytes", TRANSFER_BYTES)
        .number("text", TRANSFER_TEXT as u64)
        .number("window", TRANSFER_WINDOW)
        .done()
}

/// `transfers` 事件的内容。
pub(crate) fn news(items: &[Item]) -> String {
    let items = items.iter().map(Item::json);
    Object::new().list("items", items).done()
}

/// 做一件不用文件连接的事，返回答复的内容。
pub(crate) fn answer(courier: &dyn Courier, device: &str, ask: Ask) -> Result<String, Failure> {
    let item = match ask {
        Ask::List { peer, before } => {
            let (items, more) = courier.list(device, peer.as_ref(), before.as_deref())?;
            return Ok(listed(&items, more));
        }
        Ask::Offer(parcel) => courier.offer(device, parcel)?,
        Ask::Cancel { item } => courier.cancel(device, &item)?,
        Ask::Finish { item, lost } => courier.finish(device, &item, lost)?,
        Ask::Put { .. } | Ask::Get { .. } => {
            return Err(Failure::new(Code::BadRequest, "use a file connection"));
        }
    };
    Ok(Object::new().raw("item", &item.json()).done())
}

/// `transfer.list` 的答复。
pub(crate) fn listed(items: &[Item], more: bool) -> String {
    let items = items.iter().map(Item::json);
    Object::new().list("items", items).flag("more", more).done()
}

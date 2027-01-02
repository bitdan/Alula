//! 手机远程：手机和平板查看、操作这台电脑上的 Agent 会话。
//!
//! 服务和约定在 `alula-remote`。整个进程只有一个服务，不跟某个窗口走：状态（[`Phone`]）在
//! [`AgentHub`](crate::hub::AgentHub) 上，会话和约定之间的翻译在 `chat::phone`，启动、送状态和处理请求在 `service`。界面只读 [`Phone`]，
//! 要做的事用 [`PhoneAction`] 交过来。

pub mod address;
mod archive;
mod awake;
pub(crate) mod files;
mod finish;
mod folders;
mod homes;
mod images;
mod manage;
mod service;
mod shelf;
pub mod store;
pub mod transfer;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use alula_remote::{Access, Device, Failure, PairingLink, Reply, RequestKey, Server};

use winc_i18n::t;

pub use finish::TreeStep;

use address::watch::Watch;
use address::{LocalAddress, NoAddress};

/// 服务没能启动的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// 端口被占用。
    PortInUse,
    /// 系统不让用这个端口。
    PortDenied,
    /// 存着的私钥或设备列表坏了，或者解不开。
    Damaged,
    /// 别的，附上系统给的原因。
    Other(String),
}

impl Problem {
    /// 出了什么事，能怎么办。
    pub fn text(&self, port: u16) -> String {
        let port = port.to_string();
        match self {
            Problem::PortInUse => t!("agent-phone-port-in-use", port = port),
            Problem::PortDenied => t!("agent-phone-port-denied", port = port),
            Problem::Damaged => t!("agent-phone-damaged").to_owned(),
            Problem::Other(error) => t!("agent-phone-failed", error = error.as_str()),
        }
    }
}

/// 服务现在怎样。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Status {
    /// 关着。
    #[default]
    Off,
    /// 开着。
    On,
    /// 没能启动。
    Failed(Problem),
}

/// 「连接新设备」进行到哪里。
#[derive(Debug, Clone, Default)]
pub enum Pairing {
    /// 没有在配对。
    #[default]
    Idle,
    /// 二维码亮着。
    Waiting(Box<Offer>),
    /// 配上了，设备的名字。
    Paired(String),
    /// 过期，或者输错太多次。
    Expired,
    /// 没有手机能连的地址。
    NoAddress(NoAddress),
    /// 没能生成一次性密码。
    Failed,
}

/// 一次配对给出的东西。链接里有一次性密码，`Debug` 不显示。
#[derive(Clone)]
pub struct Offer {
    /// 手机扫到的链接。
    pub link: PairingLink,
    /// 链接画成的二维码。
    pub code: qrcodegen::QrCode,
    /// 链接里的地址，写成「主机:端口」。
    pub addresses: Vec<String>,
    /// 什么时候过期。
    pub until: Instant,
    /// 开始时已经有几台设备：多了就是配上了。
    pub known: usize,
}

impl std::fmt::Debug for Offer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Offer(..)")
    }
}

/// 窗口里点了、交给应用一层做的事。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhoneAction {
    /// 显示二维码，配上以后给这个权限；已经亮着时换一个。
    Pair(Access),
    /// 卡片打开了：数一数各台设备开的全自动。
    Look,
    /// 不配了，一次性密码作废。
    StopPairing,
    /// 改设备的权限。
    Access(String, Access),
    /// 撤销设备。
    Revoke(String),
    /// 再启动一次。
    Retry,
    /// 删掉存着的私钥和设备列表，再启动。
    Reset,
}

/// 要答复的请求，和在后台读到的。
type Listed = (RequestKey, Result<Reply, Failure>);

/// 上次送给服务的一段会话。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shown {
    /// 告诉过它的最近一次有动静的时刻。
    pub touched: u64,
    pub done: Option<(Instant, bool)>,
    /// 见 `Session::talk_stamp`。
    pub talk: (usize, u64),
}

/// 手机远程的状态，各窗口共用。
#[derive(Debug)]
pub struct Phone {
    /// 服务现在怎样。
    pub status: Status,
    /// 已配对的设备。
    pub devices: Vec<Device>,
    /// 各台设备开到全自动的会话有几段；卡片开着时才数。
    pub raised: HashMap<String, usize>,
    /// 「连接新设备」进行到哪里。
    pub pairing: Pairing,
    /// 运行中的服务。
    pub server: Option<Arc<Server>>,
    /// 设备互传的记录，服务开着时有。
    pub transfers: Option<transfer::Transfers>,
    /// 手机上次主动查询 Codex 额度的时间。
    pub(crate) quota_read: Option<Instant>,
    /// 上次看它们等没等太久的时刻。
    pub(crate) swept: Option<Instant>,
    /// 界面上次重画时它们是第几版。
    pub(crate) transfers_seen: u64,
    /// 按哪个端口启动的，失败的也记着：同样的条件下不反复重试。
    pub tried: Option<u16>,
    /// 旧的服务还在后台停止，停好以前新的占不到端口。
    pub stopping: Option<Arc<AtomicBool>>,
    /// 已经叫过界面线程、它还没来取。
    pub woken: Arc<AtomicBool>,
    /// 上次送状态的时刻。
    pub(crate) published: Option<Instant>,
    pub(crate) probed: Option<Instant>,
    /// 攒着没送的最晚什么时候送。
    pub due: Option<Instant>,
    /// 上次送给服务的各段会话。
    pub(crate) shown: HashMap<u64, Shown>,
    /// 最近一次在 Alula 的窗口里操作键盘或鼠标。
    pub touched: Option<Instant>,
    /// 告诉过设备有人在用这台电脑。
    pub present: bool,
    /// 有会话没做完时不让电脑休眠；服务停止时随整个状态一起丢弃。
    pub awake: Option<awake::Awake>,
    /// 没有打开、只有记录的会话。
    pub(crate) shelf: shelf::Shelf,
    /// 会话的记录，看收藏和未读。
    pub(crate) records: manage::Records,
    /// 正在后台读取的归档预览。
    preview: Option<archive::Pending>,
    /// 手机上列着的、要查 PR 的会话。
    pub(crate) watched: Vec<crate::pulls::check::Watched>,
    /// 设备在等着永久删除做完的会话。
    pub(crate) deleting: Vec<(shelf::RecordKey, RequestKey)>,
    /// 会话的目录属于哪个项目。
    pub(crate) homes: homes::Homes,
    /// 看着本机的地址，变了告诉各设备；没开服务或只听回环地址时没有。
    pub(crate) watch: Option<Watch>,
    /// 本机的地址，或者为什么没有；还没读到，或只听回环地址时没有。
    pub addresses: Option<Result<Vec<LocalAddress>, NoAddress>>,
    /// 后台读好、还没答复的文件夹、改动和文件。
    pub(crate) listed: Arc<Mutex<Vec<Listed>>>,
    /// 准备好、等手机上确认的，见 [`finish`]。
    pub(crate) finish: finish::Shared,
    /// 把时刻换成 Unix 毫秒的基准；固定一个，同一时刻每次换算的结果才一样。
    pub(crate) base: (Instant, u64),
    /// 测试用：开着，只听回环地址，存在这个目录里。
    #[cfg(any(test, feature = "test-support"))]
    pub test: Option<std::path::PathBuf>,
}

impl Default for Phone {
    fn default() -> Self {
        let millis = alula_remote::utc::millis(SystemTime::now());
        Self {
            status: Status::default(),
            devices: Vec::new(),
            raised: HashMap::new(),
            pairing: Pairing::default(),
            server: None,
            transfers: None,
            quota_read: None,
            swept: None,
            transfers_seen: 0,
            tried: None,
            stopping: None,
            woken: Arc::default(),
            published: None,
            probed: None,
            due: None,
            shown: HashMap::new(),
            touched: None,
            present: false,
            awake: None,
            shelf: shelf::Shelf::default(),
            records: manage::Records::default(),
            preview: None,
            watched: Vec::new(),
            deleting: Vec::new(),
            homes: homes::Homes::default(),
            watch: None,
            addresses: None,
            listed: Arc::default(),
            finish: Arc::default(),
            base: (Instant::now(), millis),
            #[cfg(any(test, feature = "test-support"))]
            test: None,
        }
    }
}

/// 测试用：等 Agent 回退的会话。
#[cfg(test)]
pub(crate) fn reverting_for_test(hub: &crate::hub::AgentHub) -> Vec<String> {
    let desk = finish::lock(&hub.phone.finish);
    (desk.reverting.iter()).map(|(_, id)| id.clone()).collect()
}

impl Phone {
    /// `at` 是哪个 Unix 毫秒。
    fn millis(base: (Instant, u64), at: Instant) -> u64 {
        let millis = |d: std::time::Duration| u64::try_from(d.as_millis()).unwrap_or(0);
        match at.checked_duration_since(base.0) {
            Some(after) => base.1.saturating_add(millis(after)),
            None => (base.1).saturating_sub(millis(base.0.saturating_duration_since(at))),
        }
    }

    /// 连着几台设备。
    pub fn online(&self) -> usize {
        self.devices.iter().filter(|d| d.online).count()
    }
}

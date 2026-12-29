//! 约定（`protocol/README.md`）里的数字和上限。两边不一致时以约定为准。

use std::time::Duration;

/// 默认端口。
pub const DEFAULT_PORT: u16 = 27866;
/// WebSocket 的路径。
pub(crate) const PATH: &str = "/v1";

/// 从连上到收到第一条能解密的消息，最多这么久。
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// 没配对的连接最多留这么久。
pub(crate) const UNPAIRED_TIMEOUT: Duration = Duration::from_secs(60);
/// 这么久没收到任何消息就断开。
pub(crate) const IDLE_TIMEOUT: Duration = Duration::from_secs(45);
/// App 说自己在后台时，这么久没收到任何消息才断开：手机睡着时发不了心跳。
pub(crate) const BACKGROUND_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// 说完 `bye` 以后最多再等这么久，对方不关就直接断开。
pub(crate) const CLOSE_TIMEOUT: Duration = Duration::from_secs(1);
/// 支持批处理的控制连接从第一次会话变化起等这么久，后续变化不延长窗口。
pub(crate) const BATCH_INTERVAL: Duration = Duration::from_millis(40);
/// 旧连接的会话事件和互传进度各自至少隔这么久，中间的变化合并。
pub(crate) const EVENT_INTERVAL: Duration = Duration::from_millis(80);

/// 还没打过招呼的连接，全部加起来最多这么多。
pub(crate) const MAX_WAITING: usize = 32;
/// 还没打过招呼的连接，每个来源地址最多这么多：App 会同时去连电脑的几个地址（最多 8 个）。
pub(crate) const MAX_WAITING_PER_IP: usize = 8;
/// 最多配对这么多台设备。
pub(crate) const MAX_DEVICES: usize = 32;

/// 一条 Noise 消息最长这么多字节，含校验。
pub(crate) const NOISE_MESSAGE: usize = 65535;
/// 校验的字节数。
pub(crate) const NOISE_TAG: usize = 16;
/// 一段最多装这么多字节的 JSON：去掉校验和一个字节的标志。
pub(crate) const SEGMENT_BODY: usize = NOISE_MESSAGE - NOISE_TAG - 1;
/// App 发来的一条 JSON 最多这么多字节。
pub(crate) const APP_MESSAGE: usize = 1024 * 1024;
/// 电脑发出的一条 JSON 最多这么多字节。
pub(crate) const COMPUTER_MESSAGE: usize = 4 * 1024 * 1024;
/// 没配对的连接发来的一条 JSON 最多这么多字节。
pub(crate) const UNPAIRED_MESSAGE: usize = 4 * 1024;

/// 一次性密码的字节数。
pub(crate) const SECRET_LEN: usize = 16;
/// 一次性密码多久过期。
pub(crate) const PAIRING_TTL: Duration = Duration::from_secs(5 * 60);
/// 一次性密码连续输错这么多次作废。
pub(crate) const PAIRING_TRIES: u32 = 5;
/// 配对链接、`hello` 和 `addresses` 事件里最多放这么多个地址。
pub(crate) const MAX_ADDRESSES: usize = 8;

/// 按设备记着的请求结果：至少最近这么多条。
pub(crate) const HISTORY_MIN: usize = 200;
/// 按设备记着的请求结果：至少记这么久。
pub(crate) const HISTORY_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// 按设备记着的请求结果：再多就丢最早的，不管多久。
pub(crate) const HISTORY_MAX: usize = 10_000;
/// 一个连接上等着答复的请求最多这么多，再多就先不读新的。
pub(crate) const MAX_IN_FLIGHT: usize = 32;
/// 请求编号最长这么多字节。
pub(crate) const ID_LEN: usize = 128;
/// 设备还连着或反复重连时，最近在线的时间最多隔这么久存一次盘。
pub(crate) const SEEN_INTERVAL: Duration = Duration::from_secs(10 * 60);
/// 设备名最多这么多个字符。
pub(crate) const NAME_CHARS: usize = 64;
/// 每台设备最多记着这么多段静音的会话。
pub(crate) const MAX_MUTED: usize = 500;

/// 一次最多送这么多条目。
pub(crate) const ENTRIES_PER_MESSAGE: usize = 50;
/// 一条消息里的条目、一次 `sessions` 事件里的会话，加起来到这么多字节就不再加。
pub(crate) const MESSAGE_BUDGET: usize = 1024 * 1024;
/// `hello` 的答复里会话加起来到这么多字节以后，其余的先不带卡片和排队的消息。
pub(crate) const HELLO_BUDGET: usize = 2 * 1024 * 1024;
/// 条目的 `text` 最多这么多字节。
pub(crate) const ENTRY_TEXT: usize = 64 * 1024;
/// 条目的 `tool.detail` 最多这么多字节。
pub(crate) const ENTRY_DETAIL: usize = 16 * 1024;
/// 条目的 `tool.title`、`tool.result`，会话的 `title`，最多这么多字节。
pub(crate) const LINE: usize = 4 * 1024;
/// `entry.get` 的全文，写成 JSON 以后最多这么多字节。
pub(crate) const FULL_TEXT: usize = 2 * 1024 * 1024;
/// 一段会话的卡片写成 JSON 以后加起来最多这么多字节，再多的只能在电脑上答。
pub(crate) const CARDS: usize = 1024 * 1024;
/// 卡片里每个文件的差异最多这么多字节。
pub(crate) const CARD_DIFF: usize = 16 * 1024;
/// 列表里的一行进展最多这么多字节。
pub(crate) const BRIEF_TEXT: usize = 512;
/// 一家 Agent 最多列出这么多种额度。
pub(crate) const QUOTAS: usize = 16;
/// 排队的消息最多列出这么多条。
pub(crate) const QUEUE_ITEMS: usize = 50;
/// 排队的消息每条最多这么多字节。
pub(crate) const QUEUE_TEXT: usize = 4 * 1024;

/// 一条消息最多带这么多张图片；每台设备还没发出的也最多留这么多张。
pub(crate) const IMAGE_COUNT: usize = 6;
/// 一张图片最多这么多字节。三家 Agent 都收得下：Claude 限制 base64 以后 5 MB。
pub(crate) const IMAGE_BYTES: usize = 2 * 1024 * 1024;
/// 图片的长和宽最多这么多像素。
pub(crate) const IMAGE_EDGE: u16 = 8192;
/// `image.put` 的一块最多这么多字节。
pub(crate) const IMAGE_CHUNK: usize = 256 * 1024;
/// 传来的图片这么久没有动静就丢掉。
pub(crate) const IMAGE_AGE: Duration = Duration::from_secs(10 * 60);

/// 一个文件的内容或差异最多送这么多字节。写成 JSON 最多变成 6 倍，仍放得进一条消息。
pub const FILE_TEXT: usize = 256 * 1024;
/// `progress` 事件里的每个列表最多这么多项。
pub(crate) const PROGRESS_ITEMS: usize = 100;
/// `progress` 事件里的每段文字、PR 的标题最多这么多字节。
pub(crate) const PROGRESS_TEXT: usize = 1024;
/// 后台任务的输出最多送末尾这么多字节。
pub(crate) const TASK_OUTPUT: usize = 16 * 1024;
/// 后台任务的命令全文最多这么多字节。
pub(crate) const COMMAND_TEXT: usize = 16 * 1024;
/// 一次最多列出这么多个 PR。
pub(crate) const PULLS: usize = 50;
/// 一次最多列出这么多项检查。
pub(crate) const CHECKS: usize = 200;
/// 一次最多列出这么多条评审意见。
pub(crate) const OPINIONS: usize = 200;
/// 一条评审意见最多这么多字节。
pub(crate) const OPINION_TEXT: usize = 8 * 1024;
/// 一次最多列出这么多个 Issue。
pub(crate) const ISSUES: usize = 50;
/// 没做成时附上的说明最多这么多字节。
pub(crate) const DETAIL: usize = 4 * 1024;
/// 设备送来的 PR 的标题、目标分支和网址，Issue 的编号或链接、仓库、搜索的字和分支名，最长这么多字节。
pub(crate) const PULL_LINE: usize = 1024;
/// 设备送来的 PR 的说明最长这么多字节。
pub(crate) const PULL_BODY: usize = 64 * 1024;
/// 设备送来的文件路径最长这么多字节。
pub(crate) const PATH_LEN: usize = 4 * 1024;

/// 互传的文件的内容走这个路径上的连接。
pub(crate) const FILES_PATH: &str = "/v1/files";
/// 互传的一个文件最多这么多字节。
pub const TRANSFER_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// 互传的一段文字最多这么多字节。写成 JSON 最多变成 6 倍，仍放得进一条消息。
pub const TRANSFER_TEXT: usize = 64 * 1024;
/// 发出去、对方还没说收到的文件内容最多这么多字节。延迟 100 毫秒时约合每秒 80 MB。
pub(crate) const TRANSFER_WINDOW: u64 = 8 * 1024 * 1024;
/// 收文件时至少每收这么多字节说一次。
pub(crate) const TRANSFER_ACK: u64 = 512 * 1024;
/// 文件的连接上，一条 JSON 最多这么多字节。
pub(crate) const FILES_MESSAGE: usize = 4 * 1024;
/// 每台设备最多同时有这么多条文件的连接，再来新的，最早的让位。互传的和取图的分开数。
pub(crate) const FILES_CONNECTIONS: usize = 2;

/// 取图的连接上，还没轮到的请求最多这么多个。
pub(crate) const MEDIA_ASKS: usize = 64;

/// 没有设备打开着的会话，最多留着这么多段的副本，重连时才能只补变过的。
pub(crate) const IDLE_MIRRORS: usize = 16;

//! 远程控制：手机和平板（`mobile-android/`、`mobile-ios/`）查看 Agent 会话、答审批、继续提问。
//!
//! 通信约定在 `protocol/README.md`，示例消息在 `protocol/examples/`，和 App 的测试共用。
//!
//! 调用方（界面线程）只和 [`Server`] 打交道：
//!
//! 1. 实现 [`Storage`]，用 [`Server::start`] 启动。
//! 2. 会话列表变了时调用 [`Server::set_sessions`]，对话变了时调用 [`Server::update`]，都只要说
//!    「现在是什么样」；差别、截断和合并发送由这里算。
//! 3. 被唤醒时用 [`Server::try_recv`] 取完请求，在自己的线程上处理，再用 [`Server::reply`] 或
//!    [`Server::show`] 答复。连接的线程不碰会话。
//! 4. 设备管理用 [`Server::begin_pairing`]、[`Server::devices`]、[`Server::set_access`] 和
//!    [`Server::revoke`]。
//!
//! 和 `alula-agent` 一样不用异步运行时：一个线程接受连接，每个连接一个线程。

#[cfg(all(test, feature = "quic-probe"))]
mod quic;

mod batch;
mod brief;
mod carry;
mod codec;
mod conn;
pub mod desktop;
mod device;
mod files;
mod finish;
mod hub;
mod images;
mod issues;
mod limits;
mod manage;
mod media;
mod message;
mod mirror;
mod noise;
mod options;
mod pairing;
mod pending;
mod progress;
mod receipts;
pub mod schedule;
mod server;
mod session;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
mod transfer;
pub mod utc;
mod via;
mod wire;
mod write;

pub use brief::{Brief, Quota, QuotaWindow};
pub use device::{Access, Device, Storage};
pub use files::{ChangedFile, Changes, FileDiff, FileText, Unseen};
pub use finish::{
    CheckState, Finish, Finished, Halt, HandOver, Opinion, PullCheck, PullDetail, PullOrder,
    PullReady, TreeCheck, Verdict, Why,
};
pub use hub::{Call, Reason, Reply, Request, RequestKey, Sent};
pub use issues::{IssueList, IssueRow, IssueView, StartIssue};
pub use limits::{DEFAULT_PORT, FILE_TEXT, TRANSFER_BYTES, TRANSFER_TEXT};
mod archive_preview;
pub use archive_preview::ArchivePreview;
pub use manage::{Archive, Archived, Can, Manage};
pub use media::{EntryImage, Gallery, MediaSize, Missing, Shot};
pub use message::{Answer, Choice, Code, Decision, Failure};
pub use mirror::{Conversation, Entry, EntryKind, Format, Tool, ToolState};
pub use options::{Agent, Effort, Folders, Model, ModelOptions, Project, Start, StartOptions};
pub use pairing::PairingLink;
pub use progress::{
    Helper, Progress, Pull, PullInfo, PullState, PullSummary, Span, Step, StepState, Task,
    TaskOutput, TaskState,
};
pub use server::{Options, Server};
pub use session::{
    Card, CardFile, CardKind, Change, Fork, Mode, Permission, Question, QuestionOption, Queued,
    Remember, Session, State,
};
pub use transfer::{
    Courier, Goods, Incoming, Item, Leg, Lost, Nudge, Outgoing, Parcel, Place, Seen, random_id,
};
/// [`Storage::load_key`] 返回的私钥用它清零。
pub use via::Via;
pub use zeroize::Zeroizing;

pub use wire::PROTOCOL;

#[cfg(test)]
mod tests;

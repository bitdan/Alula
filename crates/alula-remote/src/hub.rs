//! 各线程共用的状态：会话、设备、去重记录、等调用方处理的请求。
//!
//! 占着锁时只读写内存；写 socket、写文件、把对话写成 JSON 和叫醒调用方都在放开锁以后，慢的连接
//! 挡不住别的连接和界面线程。

mod scheduling;

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use mio::Waker;

use crate::brief::{Quota, quotas_json};
use crate::device::{Access, Device, Paired, Storage, clean_name, encode_key, write_devices};
use crate::files::{Changes as ChangedFiles, FileDiff, FileText};
use crate::finish::{Finish, Finished};
use crate::images::Images;
use crate::issues::{IssueList, IssueView};
use crate::limits::*;
use crate::manage::{Archive, Can, Manage};
use crate::media::{Gallery, MediaAsk, Missing, Shot};
use crate::message::{Answer, Code, Failure, Op, Since, event, failure, success};
use crate::mirror::{Batch, Conversation, Cursor, Mirror, entry_at};
use crate::noise::{Identity, PublicKey, random};
use crate::options::{Folders, ModelOptions, Start, StartOptions};
use crate::pairing::{Pairing, PairingLink};
use crate::progress::{Progress, Pull, TaskOutput, pulls_json};
use crate::session::{Fork, Published, Session};
use crate::transfer::{self, Ask, Courier};
use crate::via::Via;
use crate::write::{Object, quote_into};

/// 电脑主动断开的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Alula 要退出了。
    Quit,
    /// 用户关掉了远程控制。
    Disabled,
    /// 这台设备被撤销了。
    Revoked,
    /// 同一台设备有了新连接。
    Replaced,
}

impl Reason {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Reason::Quit => "quit",
            Reason::Disabled => "disabled",
            Reason::Revoked => "revoked",
            Reason::Replaced => "replaced",
        }
    }
}

/// 要调用方做的事。会话都是存在的，卡片的答复已经和卡片核对过，设备的权限也够。
#[derive(Clone, PartialEq, Eq)]
pub enum Call {
    /// 有设备要看这段对话：用 [`crate::Server::show`] 交回它现在的样子。
    Load {
        /// 会话编号。
        session: String,
    },
    /// 发一条消息。答复 [`Reply::Sent`]。
    Send {
        /// 会话编号。
        session: String,
        /// 消息。
        text: String,
        /// 正在回答时：为真是追加到这一轮，为假是排队。
        now: bool,
        /// 原样填进由它产生的排队项或条目的 `sent`。
        sent: String,
        /// 随消息发的图片，已经用 [`Storage::save_image`] 存成文件。答复失败时由服务删掉。
        images: Vec<PathBuf>,
    },
    /// 停止回答。
    Stop {
        /// 会话编号。
        session: String,
    },
    /// 放行停着的队列（[`Session::held`]）里最前面的一条，后面的仍停着。没有停着的消息时答复 [`Code::NotPossible`]：以处理时
    /// 的样子为准，可能刚在电脑上或别的设备上放行过。
    SendNext {
        /// 会话编号。
        session: String,
    },
    /// 答复卡片。处理前要再看一眼卡片还在不在：可能刚在电脑上或别的设备上答过，那时答复
    /// [`Code::AlreadyHandled`]。
    Answer {
        /// 会话编号。
        session: String,
        /// 卡片编号。
        card: String,
        /// 答复。
        answer: Answer,
    },
    /// 切换权限模式。答复 [`Reply::Mode`]。
    SetMode {
        /// 会话编号。
        session: String,
        /// [`crate::Mode::id`]。
        mode: String,
    },
    /// 能换成哪些模型。答复 [`Reply::Options`]。
    Options {
        /// 会话编号。
        session: String,
    },
    /// 换模型或思考强度，至少有一个。
    SetModel {
        /// 会话编号。
        session: String,
        /// [`crate::Model::id`]，没核对过。
        model: Option<String>,
        /// [`crate::Effort::id`]，没核对过。
        effort: Option<String>,
    },
    /// 新建对话时能选什么。答复 [`Reply::StartOptions`]。
    StartOptions,
    /// 目录里有哪些子目录，用来选在哪里新建对话。答复 [`Reply::Folders`]。
    Folders {
        /// 哪个目录，没核对过；`None` 是最上面一层。
        path: Option<String>,
    },
    /// 项目里开着的 Issue。答复 [`Reply::Issues`]，连有哪些仓库都不知道时是 [`Finished::Halt`]。
    Issues {
        /// [`crate::Project::path`]，没核对过。
        project: String,
        /// 哪个仓库，没核对过：只能是项目自己的。没说时是自己的那个。
        repo: Option<String>,
        /// 要搜的字，空的是全部。
        search: String,
    },
    /// 一个 Issue 的内容。答复 [`Reply::Issue`] 或 [`Finished::Halt`]。
    Issue {
        /// 同上。
        project: String,
        /// 同上。
        repo: Option<String>,
        /// 编号、`#编号` 或链接，没核对过。
        issue: String,
    },
    /// 会话改了哪些文件。答复 [`Reply::Changes`]。
    Changes {
        /// 会话编号。
        session: String,
    },
    /// 会话改过的一个文件的差异。答复 [`Reply::Diff`]；不在改动里时是 [`Code::NotFound`]。
    Diff {
        /// 会话编号。
        session: String,
        /// [`crate::ChangedFile::path`]，**没核对过**。
        path: String,
    },
    /// 会话目录里一个文件的内容。答复 [`Reply::File`]；不在目录里、不存在时都是 [`Code::NotFound`]。
    File {
        /// 会话编号。
        session: String,
        /// 哪个文件，**没核对过**：可能指到目录外面，也可能是设备或别的电脑。
        path: String,
    },
    /// 一个后台任务的命令和输出。答复 [`Reply::Output`]；任务不在了时是 [`Code::NotFound`]。
    Output {
        /// 会话编号。
        session: String,
        /// [`crate::Task::id`]，没核对过。
        task: String,
        /// 设备手里的是哪一份，原样填进 [`TaskOutput::known`]。
        mark: Option<String>,
    },
    /// 停止一个后台任务，不影响正在进行的回答。已经结束时是 [`Code::AlreadyHandled`]。
    StopTask {
        /// 会话编号。
        session: String,
        /// [`crate::Task::id`]，没核对过。
        task: String,
    },
    /// 会话开过的 PR。答复 [`Reply::Pulls`]。
    Pulls {
        /// 会话编号。
        session: String,
    },
    /// 收尾：开 PR、看检查结果、回退、移除工作树。各样答复什么见 [`Finish`]。
    Finish {
        /// 会话编号。
        session: String,
        /// 做什么。
        what: Finish,
    },
    /// 新建对话并发出第一条消息。答复 [`Reply::Started`]；带着 Issue 没开始时可能是 [`Finished::Halt`]。
    ///
    /// 里面的都没核对过，**权限也是**：结果是全自动时要看设备有没有 [`Access::FullAuto`]。
    Start {
        /// 要什么样的对话。
        start: Start,
        /// 原样填进由第一条消息产生的条目的 `sent`。
        sent: String,
        /// 随第一条消息发的图片，已经存成文件；答复失败时由服务删掉。
        images: Vec<PathBuf>,
    },
    /// 带着历史换到另一家 Agent，另开一段。答复 [`Reply::Started`]。
    Carry {
        /// 会话编号。
        session: String,
        /// 换到哪家，已经核对过在 [`Session::carry`] 里。
        agent: String,
    },
    /// 分叉，另开一段。答复 [`Reply::Started`]；停不到那里时是 [`Code::NotPossible`]。
    Fork {
        /// 会话编号。
        session: String,
        /// 从第几个条目的末尾，核对过还在；`None` 是整段。
        at: Option<usize>,
    },
    /// 收藏、改名、归档这些，[`Session::can`] 里有的才会来。
    ///
    /// 归档和删除以后会话不在列表里了；删不成时答复 [`Code::Failed`]，会话要再列出来。
    Manage {
        /// 会话编号。
        session: String,
        /// 做什么。
        what: Manage,
    },
    /// 各 Agent 剩下多少额度。答复 [`Reply::Quota`]。
    Quota,
    /// Query or update the desktop application.
    Desktop(crate::desktop::Action),
    /// Manage scheduled tasks on the host.
    Schedule(Box<crate::schedule::Command>),
    /// 只读预览，答复 [`Reply::ArchivePreview`]。
    PreviewArchived {
        /// [`crate::Archived::record`]，没核对过。
        record: String,
    },
    /// 有哪些已经归档的会话。答复 [`Reply::Archive`]。
    Archived,
    /// 取消归档。答复 [`Reply::Started`]，是它在列表里的编号。
    Restore {
        /// [`crate::Archived::record`]，没核对过。
        record: String,
    },
    /// 删除一段已经归档的会话。
    DeleteArchived {
        /// [`crate::Archived::record`]，没核对过。
        record: String,
        /// 连 Agent 自己存的一起永久删除，没核对过能不能。
        forever: bool,
    },
    /// 用户在设备上看过这段会话了。
    Seen {
        /// 会话编号。
        session: String,
    },
}

/// 消息和答复是对话内容，`Debug` 不显示。
impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = match self {
            Call::Load { .. } => "Load",
            Call::Send { .. } => "Send",
            Call::Stop { .. } => "Stop",
            Call::SendNext { .. } => "SendNext",
            Call::Answer { .. } => "Answer",
            Call::SetMode { .. } => "SetMode",
            Call::Options { .. } => "Options",
            Call::SetModel { .. } => "SetModel",
            Call::StartOptions => "StartOptions",
            Call::Folders { .. } => "Folders",
            Call::Issues { .. } => "Issues",
            Call::Issue { .. } => "Issue",
            Call::Changes { .. } => "Changes",
            Call::Diff { .. } => "Diff",
            Call::File { .. } => "File",
            Call::Output { .. } => "Output",
            Call::StopTask { .. } => "StopTask",
            Call::Pulls { .. } => "Pulls",
            Call::Finish { what, .. } => {
                return write!(f, "Finish({what:?}, {:?})", self.session());
            }
            Call::Start { .. } => "Start",
            Call::Carry { .. } => "Carry",
            Call::Fork { .. } => "Fork",
            Call::Manage { .. } => "Manage",
            Call::Desktop(_) => "Desktop",
            Call::Schedule(_) => "Schedule",
            Call::Quota => "Quota",
            Call::PreviewArchived { .. } => "PreviewArchived",
            Call::Archived => "Archived",
            Call::Restore { .. } => "Restore",
            Call::DeleteArchived { .. } => "DeleteArchived",
            Call::Seen { .. } => "Seen",
        };
        f.debug_struct(name)
            .field("session", &self.session())
            .finish_non_exhaustive()
    }
}

impl Call {
    /// 随消息发的图片。
    fn images(&self) -> &[PathBuf] {
        match self {
            Call::Send { images, .. } | Call::Start { images, .. } => images,
            _ => &[],
        }
    }

    /// 是哪段会话的；新建对话的不属于哪一段。
    pub fn session(&self) -> Option<&str> {
        match self {
            Call::Load { session }
            | Call::Send { session, .. }
            | Call::Stop { session }
            | Call::SendNext { session }
            | Call::Answer { session, .. }
            | Call::SetMode { session, .. }
            | Call::Options { session }
            | Call::Changes { session }
            | Call::Diff { session, .. }
            | Call::File { session, .. }
            | Call::Output { session, .. }
            | Call::StopTask { session, .. }
            | Call::Pulls { session }
            | Call::Finish { session, .. }
            | Call::SetModel { session, .. }
            | Call::Carry { session, .. }
            | Call::Fork { session, .. }
            | Call::Manage { session, .. }
            | Call::Seen { session } => Some(session),
            Call::Desktop(_)
            | Call::Schedule(_)
            | Call::Quota
            | Call::StartOptions
            | Call::Folders { .. }
            | Call::Start { .. } => None,
            Call::Issues { .. } | Call::Issue { .. } => None,
            Call::PreviewArchived { .. } => None,
            Call::Archived | Call::Restore { .. } | Call::DeleteArchived { .. } => None,
        }
    }
}

/// 消息实际是怎么发的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    /// 马上发了。
    Sent,
    /// 排队了。
    Queued,
    /// 排进了队伍，但队伍停着，要放行才会发。
    Held,
    /// 追加到这一轮了。
    Steered,
}

/// 做成了的答复。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// 做好了，没有别的要说。
    Done,
    /// 消息发出去了。
    Sent(Sent),
    /// 现在的权限模式。
    Mode(String),
    /// 能换成哪些模型。
    Options(ModelOptions),
    /// 新建对话时能选什么。
    StartOptions(StartOptions),
    /// 目录里的子目录。
    Folders(Folders),
    /// 开着的 Issue。
    Issues(Box<IssueList>),
    /// 一个 Issue 的内容。
    Issue(Box<IssueView>),
    /// 改过的文件。
    Changes(ChangedFiles),
    /// 一个文件的差异。
    Diff(FileDiff),
    /// 一个文件的内容。
    File(FileText),
    /// 一个后台任务的输出。
    Output(TaskOutput),
    /// 开过的 PR，最新的在前。
    Pulls(Vec<Pull>),
    /// 收尾的结果。
    Finish(Finished),
    /// 各 Agent 剩下的额度。
    Quota(Vec<Quota>),
    /// Desktop update status.
    Desktop(crate::desktop::Status),
    /// Current scheduled tasks.
    Schedule(crate::schedule::Snapshot),
    /// 已经归档的会话。
    Archive(Archive),
    /// 只读预览。
    ArchivePreview(crate::ArchivePreview),
    /// 新的那段会话的编号。答复以前先用 [`crate::Server::set_sessions`] 送出它，设备才能马上打开。
    Started(String),
}

impl Reply {
    fn json(&self) -> String {
        let out = Object::new();
        match self {
            Reply::Done => out,
            Reply::Sent(Sent::Sent) => out.text("as", "sent"),
            Reply::Sent(Sent::Queued) => out.text("as", "queued"),
            Reply::Sent(Sent::Held) => out.text("as", "held"),
            Reply::Sent(Sent::Steered) => out.text("as", "steered"),
            Reply::Mode(mode) => out.text("mode", mode),
            Reply::Options(options) => return options.json(),
            Reply::StartOptions(options) => return options.json(),
            Reply::Folders(folders) => return folders.json(),
            Reply::Issues(issues) => return issues.json(),
            Reply::Issue(issue) => return issue.json(),
            Reply::Changes(changes) => return changes.json(),
            Reply::Diff(diff) => return diff.json(),
            Reply::File(file) => return file.json(),
            Reply::Output(output) => return output.json(),
            Reply::Pulls(pulls) => return pulls_json(pulls),
            Reply::Finish(finished) => return finished.json(),
            Reply::Desktop(s) => out
                .text("current", &s.current)
                .text("target", &s.target)
                .text("state", s.state)
                .text("progress", &s.progress.to_string())
                .text("notes", &s.notes),
            Reply::Schedule(snapshot) => return snapshot.json(),
            Reply::Quota(quotas) => return quotas_json(quotas),
            Reply::ArchivePreview(preview) => return preview.json(),
            Reply::Archive(archive) => return archive.json(),
            Reply::Started(session) => out.text("session", session),
        }
        .done()
    }
}

/// 一个请求的标识，答复时交回；不能复制，所以只能答复一次。
#[derive(Debug, PartialEq, Eq)]
pub struct RequestKey(pub(crate) u64);

/// 等调用方处理的请求。
#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    /// 答复时交回。每个请求都要答复，做不了也要，否则设备会一直等。
    pub key: RequestKey,
    /// 哪台设备发的，[`Device::id`]。
    pub device: String,
    /// 要做的事。
    pub call: Call,
}

/// 发给一个连接线程的。
pub(crate) enum Note {
    /// 一条写好的 JSON：请求的答复。
    Reply(String),
    /// 会话的副本是最新的了，可以答复这个编号的 `session.open`；或者没能打开。
    Loaded(String, Result<(), Failure>),
    /// 一条写好的事件，只发给打过招呼的。
    Event(String),
    /// 断开。
    Bye(Reason),
}

/// 找到一个连接线程的办法。
pub(crate) struct Line {
    waker: Waker,
    notes: Mutex<Vec<Note>>,
    latest: Mutex<crate::pending::Latest>,
    /// 会话或打开着的对话有变化，还没取。
    dirty: crate::pending::Pending,
    /// 互传的记录有变化，还没取。
    moved: AtomicBool,
}

impl Line {
    pub(crate) fn new(waker: Waker) -> Self {
        Self {
            waker,
            notes: Mutex::new(Vec::new()),
            latest: Mutex::default(),
            dirty: crate::pending::Pending::default(),
            moved: AtomicBool::new(false),
        }
    }

    pub(crate) fn wake(&self) {
        let _ = self.waker.wake();
    }

    pub(crate) fn send(&self, note: Note) {
        lock(&self.notes).push(note);
        self.wake();
    }

    fn update_latest(&self, update: impl FnOnce(&mut crate::pending::Latest)) {
        if crate::pending::Latest::replace(&self.latest, update) {
            self.wake();
        }
    }

    pub(crate) fn take_latest(&self) -> crate::pending::Latest {
        std::mem::take(&mut *lock(&self.latest))
    }

    /// 要断开了。
    pub(crate) fn is_leaving(&self) -> bool {
        (lock(&self.notes).iter()).any(|note| matches!(note, Note::Bye(_)))
    }

    pub(crate) fn notes(&self) -> Vec<Note> {
        std::mem::take(&mut *lock(&self.notes))
    }

    /// 有变化。连接还没取走上一次的就不再叫醒它：流式回答时界面线程不必每次都做系统调用。
    pub(crate) fn mark(&self) {
        self.mark_change(false);
    }

    fn mark_change(&self, urgent: bool) {
        if self.dirty.mark(urgent) {
            self.wake();
        }
    }

    pub(crate) fn is_marked(&self) -> bool {
        self.dirty.marked()
    }

    pub(crate) fn is_urgent(&self) -> bool {
        self.dirty.urgent()
    }

    /// 互传的记录有变化，其余同 [`Line::mark`]。
    pub(crate) fn mark_moved(&self) {
        if !self.moved.swap(true, Ordering::SeqCst) {
            self.wake();
        }
    }

    pub(crate) fn is_moved(&self) -> bool {
        self.moved.load(Ordering::SeqCst)
    }

    /// 要去取了：以后的变化会重新标上。返回原来有没有。
    pub(crate) fn take_moved(&self) -> bool {
        self.moved.swap(false, Ordering::SeqCst)
    }

    fn unmark(&self) {
        self.dirty.clear();
    }
}

/// 时间上的限制，测试里换成短的。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Timing {
    pub(crate) handshake: Duration,
    pub(crate) unpaired: Duration,
    pub(crate) idle: Duration,
    pub(crate) background: Duration,
    pub(crate) close: Duration,
    pub(crate) interval: Duration,
    pub(crate) batch_interval: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            handshake: HANDSHAKE_TIMEOUT,
            unpaired: UNPAIRED_TIMEOUT,
            idle: IDLE_TIMEOUT,
            background: BACKGROUND_TIMEOUT,
            close: CLOSE_TIMEOUT,
            interval: EVENT_INTERVAL,
            batch_interval: BATCH_INTERVAL,
        }
    }
}

struct Peer {
    ip: IpAddr,
    line: Arc<Line>,
    /// 证明过自己有这把私钥。
    key: Option<PublicKey>,
    /// 打过招呼了。
    greeted: bool,
    /// 是文件的连接，配过对，不用打招呼。
    carrying: Option<Cargo>,
    /// 经过哪里，打招呼时才知道。
    via: Option<Via>,
}

/// 文件的连接用来做什么。两种分开数，取图不会让正在传的文件断开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cargo {
    /// 互传的文件。
    Files,
    /// 对话里的图片。
    Media,
}

/// 一个改变状态的请求的结果。
enum Outcome {
    /// 还在做，做完告诉这些连接。
    Pending(Vec<u64>),
    /// 答复过的 JSON。
    Done(Arc<str>),
}

/// 一台设备最近的请求。
#[derive(Default)]
struct History {
    results: HashMap<String, Outcome>,
    order: VecDeque<(Instant, String)>,
}

impl History {
    fn start(&mut self, id: &str, conn: u64) {
        (self.results).insert(id.to_owned(), Outcome::Pending(vec![conn]));
    }

    /// 只按完成顺序淘汰结果。耗时较长的请求仍可去重，也不会挡住后面的清理。
    fn finish(&mut self, id: &str, reply: &str, now: Instant) -> Option<Vec<u64>> {
        let outcome = self.results.get_mut(id)?;
        let Outcome::Pending(waiting) = outcome else {
            return None;
        };
        let waiting = std::mem::take(waiting);
        *outcome = Outcome::Done(reply.into());
        self.order.push_back((now, id.to_owned()));
        while self.order.len() > HISTORY_MIN {
            let Some((at, id)) = self.order.front() else {
                break;
            };
            let old = now.saturating_duration_since(*at) >= HISTORY_AGE;
            if !old && self.order.len() <= HISTORY_MAX {
                break;
            }
            self.results.remove(id);
            self.order.pop_front();
        }
        Some(waiting)
    }
}

/// 交给调用方、还没答复的请求。
struct Pending {
    id: String,
    call: Call,
    device: PublicKey,
    want: Want,
}

/// 答复给谁。
enum Want {
    /// 改变状态的请求：答复给记录里等着的连接。
    Recorded,
    /// 只是问一下，不记结果。
    Once(u64),
    /// 打开会话。
    Open(u64),
    /// 取全文：`gen` 和条目编号。
    Entry(u64, String, String),
}

struct Queued {
    key: u64,
    /// 至少要有的权限；交给调用方以前再看一次。
    need: Access,
}

#[derive(Default)]
struct State {
    /// 有人正在用电脑上的 Alula。
    present: bool,
    /// 电脑现在的地址；还不知道，或者没有可说的时是空的。
    addresses: Vec<String>,
    sessions: BTreeMap<String, Published>,
    version: u64,
    mirrors: HashMap<String, Mirror>,
    /// 没有设备打开着的副本，最早关掉的在前面。
    idle: VecDeque<String>,
    /// 打开着各段会话的连接；同一个连接可以出现多次。
    watching: HashMap<String, Vec<u64>>,
    /// 有连接打开着的会话的进度，和它是第几版。
    progress: HashMap<String, (u64, Progress)>,
    chains: u64,
    devices: Vec<Paired>,
    /// 各设备最近在线的时间，上次存盘时是多少。
    seen_saved: HashMap<PublicKey, u64>,
    history: HashMap<PublicKey, History>,
    receipts: crate::receipts::Receipts,
    /// 传来还没随消息发出的图片。
    images: HashMap<PublicKey, Images>,
    peers: HashMap<u64, Peer>,
    pairing: Option<Pairing>,
    burst: usize,
    preparing: Vec<PublicKey>,
    queue: VecDeque<Queued>,
    pending: HashMap<u64, Pending>,
    next: u64,
}

impl State {
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn access(&self, key: &PublicKey) -> Option<Access> {
        self.devices
            .iter()
            .find(|d| d.key == *key)
            .map(|d| d.access)
    }

    fn send(&self, conn: u64, note: Note) {
        if let Some(peer) = self.peers.get(&conn) {
            peer.line.send(note);
        }
    }

    fn mark_all(&self, urgent: bool) {
        for peer in self.peers.values().filter(|p| p.greeted) {
            peer.line.mark_change(urgent);
        }
    }

    fn mark_watching(&self, session: &str) {
        for conn in self.watching.get(session).into_iter().flatten() {
            if let Some(peer) = self.peers.get(conn) {
                peer.line.mark();
            }
        }
    }

    /// 记下结果，告诉等着的连接。
    fn finish(&mut self, device: &PublicKey, id: &str, reply: String) {
        // 设备撤销以后记录就没了，也没有谁在等。
        if let Some(history) = self.history.get_mut(device)
            && let Some(waiting) = history.finish(id, &reply, Instant::now())
        {
            for conn in waiting {
                self.send(conn, Note::Reply(reply.clone()));
            }
        }
    }

    /// 没有执行：不记结果，同一个编号以后可以再试。
    fn abandon(&mut self, pending: Pending, why: &Failure) {
        let reply = failure(&pending.id, why);
        match pending.want {
            Want::Open(conn) => self.send(conn, Note::Loaded(pending.id, Err(why.clone()))),
            Want::Once(conn) | Want::Entry(conn, ..) => self.send(conn, Note::Reply(reply)),
            Want::Recorded => {
                if let Some(history) = self.history.get_mut(&pending.device)
                    && let Some(Outcome::Pending(waiting)) = history.results.remove(&pending.id)
                {
                    for conn in waiting {
                        self.send(conn, Note::Reply(reply.clone()));
                    }
                }
            }
        }
    }

    fn is_muted(&self, device: &PublicKey, session: &Published) -> bool {
        (self.devices.iter())
            .any(|d| d.key == *device && d.muted.iter().any(|m| m == session.mute_key()))
    }
}

/// 处理一个请求的结果。
pub(crate) enum Handled {
    /// 现在就能答复的 JSON。
    Reply(String),
    /// 以后由 [`Note`] 答复。
    Wait,
}

/// 一个连接要送出的变化。
#[derive(Default)]
pub(crate) struct Changes {
    /// 写好的 `sessions` 事件的内容。
    pub(crate) sessions: Option<String>,
    /// 写好的各个 `progress` 事件的内容。
    pub(crate) progress: Vec<String>,
    /// 各段对话的变化。
    pub(crate) entries: Vec<(String, Batch)>,
}

/// 还没答复的 `session.open`。
#[derive(Debug)]
pub(crate) struct Opening {
    pub(crate) session: String,
    pub(crate) since: Option<Since>,
    /// 也要进度。
    pub(crate) progress: bool,
    /// 等的时候没有关上。
    pub(crate) listen: bool,
}

/// 一个连接看到的会话列表和打开着的对话。
#[derive(Default)]
pub(crate) struct View {
    /// 送出过的会话和当时的版本、静音。
    known: HashMap<String, (u64, bool)>,
    /// 打开着的对话。
    pub(crate) open: BTreeMap<String, Cursor>,
    /// 也要进度的，和送到了第几版；还没送过的是 0。
    progress: BTreeMap<String, u64>,
}

/// 互传里要读写磁盘的事，在专门的线程上一件一件做。
enum Errand {
    /// 对话的连接上来的请求。
    Ask {
        conn: u64,
        key: PublicKey,
        id: String,
        ask: Ask,
    },
    /// 设备打过招呼了，见 [`Courier::check`]。
    Check(String),
}

/// 各线程共用的。
pub(crate) struct Hub {
    state: Mutex<State>,
    /// 改设备列表并存下来的过程，一次只有一个；先占它再占 `state`。
    saving: Mutex<()>,
    journal: crate::mirror::journal::Journal,
    storage: Arc<dyn Storage>,
    wake: Box<dyn Fn() + Send + Sync>,
    /// 设备互传由谁来做。调用它时不占着 `state`。
    pub(crate) courier: Option<Arc<dyn Courier>>,
    /// 对话里的图片由谁来给。
    pub(crate) gallery: Option<Arc<dyn Gallery>>,
    errands: OnceLock<Sender<Errand>>,
    pub(crate) identity: Identity,
    pub(crate) epoch: String,
    /// `hello` 里电脑的名字、版本和系统，写好的 JSON。
    computer: String,
    too_large_text: String,
    pub(crate) timing: Timing,
    stop: Mutex<Option<Reason>>,
    /// 各连接一共停下来等过几次。
    #[cfg(test)]
    pub(crate) waits: std::sync::atomic::AtomicU64,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 现在的 Unix 毫秒。
fn unix_now() -> u64 {
    crate::utc::millis(SystemTime::now())
}

fn not_paired() -> Failure {
    Failure::new(Code::NotPaired, "unknown device")
}

fn needs(access: Access) -> Failure {
    let what = format!("{} access required", access.name());
    Failure::new(Code::Forbidden, what)
}

/// `hello` 里的 `images`。
fn image_limits() -> String {
    Object::new()
        .number("count", IMAGE_COUNT as u64)
        .number("bytes", IMAGE_BYTES as u64)
        .done()
}

/// 加上 `addresses`；没有地址时不写这一项。
fn with_addresses(out: Object, addresses: &[String]) -> Object {
    if addresses.is_empty() {
        return out;
    }
    let quoted = addresses.iter().map(|address| {
        let mut text = String::new();
        quote_into(&mut text, address);
        text
    });
    out.list("addresses", quoted.collect::<Vec<_>>())
}

/// 会话现在能不能做这件收尾的事。
fn can_finish(session: &Session, what: &Finish) -> Result<(), Failure> {
    match what.needs() {
        Some(need) if !session.can.contains(&need) => {
            Err(Failure::new(Code::NotPossible, "not possible now"))
        }
        _ => Ok(()),
    }
}

fn no_session() -> Failure {
    Failure::new(Code::NotFound, "no such session")
}

fn no_entry() -> Failure {
    Failure::new(Code::NotFound, "no such entry, open the session again")
}

/// 要做的事、至少要有的权限和随消息发的图片。
type Command = (Call, Access, Vec<Vec<u8>>);

impl Hub {
    pub(crate) fn new(
        storage: Arc<dyn Storage>,
        wake: Box<dyn Fn() + Send + Sync>,
        options: &crate::Options,
        timing: Timing,
    ) -> io::Result<Self> {
        let identity = match storage.load_key()? {
            Some(key) => Identity::from_private(&key)?,
            None => {
                let identity = Identity::generate()?;
                storage.save_key(identity.private())?;
                identity
            }
        };
        let devices = match storage.load_devices()? {
            Some(text) => crate::device::read_devices(&text)?,
            None => Vec::new(),
        };
        let epoch = data_encoding::HEXLOWER.encode(&random::<8>()?);
        let computer = Object::new()
            .text("name", &options.name)
            .text("version", &options.version)
            .text("platform", std::env::consts::OS)
            .done();
        Ok(Self {
            state: Mutex::new(State {
                seen_saved: (devices.iter())
                    .filter_map(|d| Some((d.key, d.seen?)))
                    .collect(),
                receipts: crate::receipts::Receipts::read(
                    storage.load_receipts()?.as_deref(),
                    &devices,
                )?,
                devices,
                ..State::default()
            }),
            journal: crate::mirror::journal::Journal::new(storage.clone()),
            saving: Mutex::new(()),
            storage,
            wake,
            courier: options.courier.clone(),
            gallery: options.gallery.clone(),
            errands: OnceLock::new(),
            identity,
            epoch,
            computer,
            too_large_text: options.too_large_text.clone(),
            timing,
            stop: Mutex::new(None),
            #[cfg(test)]
            waits: Default::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    // ---- 停止和连接 ----

    pub(crate) fn stopping(&self) -> Option<Reason> {
        *lock(&self.stop)
    }

    /// 让全部连接说完 `bye` 就断开，以后的新连接也不接。
    pub(crate) fn stop(&self, reason: Reason) {
        *lock(&self.stop) = Some(reason);
        for peer in self.state().peers.values() {
            peer.line.send(Note::Bye(reason));
        }
    }

    /// 登记一个新连接；连接太多或正在停止时返回 `None`。
    pub(crate) fn join(&self, ip: IpAddr, line: Arc<Line>) -> Option<u64> {
        let mut state = self.state();
        // 占着 `state` 再看：停止时先记下原因再通知各连接，不会漏掉刚登记的。
        if self.stopping().is_some() {
            return None;
        }
        let waiting = state
            .peers
            .values()
            .filter(|p| !p.greeted && p.carrying.is_none());
        let (all, same) = waiting.fold((0, 0), |(all, same), p| {
            (all + 1, same + usize::from(p.ip == ip))
        });
        if all >= MAX_WAITING || same >= MAX_WAITING_PER_IP {
            return None;
        }
        let conn = state.number();
        state.peers.insert(
            conn,
            Peer {
                ip,
                line,
                key: None,
                greeted: false,
                carrying: None,
                via: None,
            },
        );
        Some(conn)
    }

    /// 连接断开了。
    pub(crate) fn leave(&self, conn: u64) {
        let gone = {
            let mut state = self.state();
            let sessions: Vec<String> = (state.watching.iter())
                .filter(|(_, conns)| conns.contains(&conn))
                .map(|(session, _)| session.clone())
                .collect();
            for session in sessions {
                while state.unwatch(&session, conn) {}
            }
            (state.peers.remove(&conn)).filter(|peer| peer.greeted)
        };
        if let Some(peer) = gone {
            if let Some(key) = peer.key {
                self.saw(&key);
            }
            (self.wake)();
        }
    }

    /// 对方证明了自己有这把私钥。返回它配过对没有。
    pub(crate) fn identify(&self, conn: u64, key: PublicKey) -> bool {
        let mut state = self.state();
        if let Some(peer) = state.peers.get_mut(&conn) {
            peer.key = Some(key);
        }
        state.access(&key).is_some()
    }

    /// 同 [`Hub::identify`]，用在文件的连接上。同一台设备的这种连接太多时，最早的让位：手机断线重连时，旧的可能还没发现。
    pub(crate) fn carry(&self, conn: u64, key: PublicKey, cargo: Cargo) -> bool {
        if !self.identify(conn, key) {
            return false;
        }
        let mut state = self.state();
        if let Some(peer) = state.peers.get_mut(&conn) {
            peer.carrying = Some(cargo);
        }
        let mut same: Vec<u64> = (state.peers.iter())
            .filter(|(_, p)| p.carrying == Some(cargo) && p.key == Some(key))
            .map(|(&conn, _)| conn)
            .collect();
        same.sort_unstable();
        let most = same.len().saturating_sub(FILES_CONNECTIONS);
        for &old in &same[..most] {
            state.send(old, Note::Bye(Reason::Replaced));
        }
        true
    }

    // ---- 互传 ----

    /// 端口占到了，互传可以开始。
    pub(crate) fn begin_transfers(self: &Arc<Self>) -> io::Result<()> {
        let Some(courier) = &self.courier else {
            return Ok(());
        };
        let (errands, inbox) = channel();
        let hub = Arc::downgrade(self);
        // 服务没了，`errands` 跟着没了，线程就结束。
        std::thread::Builder::new()
            .name("remote-transfer".to_owned())
            .spawn(move || {
                for errand in inbox {
                    match hub.upgrade() {
                        Some(hub) if hub.stopping().is_none() => hub.run_errand(errand),
                        _ => return,
                    }
                }
            })?;
        let _ = self.errands.set(errands);
        let devices: Vec<String> = {
            let state = self.state();
            (state.devices.iter()).map(|d| encode_key(&d.key)).collect()
        };
        // 互传那一边的寿命可能更长。
        let hub = Arc::downgrade(self);
        courier.begin(
            &devices,
            Box::new(move || {
                let Some(hub) = hub.upgrade() else { return };
                for peer in hub.state().peers.values() {
                    if peer.greeted || peer.carrying.is_some() {
                        peer.line.mark_moved();
                    }
                }
                (hub.wake)();
            }),
        );
        Ok(())
    }

    fn run_errand(&self, errand: Errand) {
        match errand {
            Errand::Ask { conn, key, id, ask } => {
                if let Some(reply) = self.transfer(&key, &id, ask) {
                    self.state().send(conn, Note::Reply(reply));
                }
            }
            Errand::Check(device) => {
                if let Some(courier) = &self.courier {
                    courier.check(&device);
                }
            }
        }
    }

    /// 对话的连接上来的互传请求，以后由 [`Note::Reply`] 答复；不支持互传时现在就答复。
    pub(crate) fn ask_transfer(
        &self,
        conn: u64,
        key: PublicKey,
        id: String,
        ask: Ask,
    ) -> Option<Handled> {
        let Some(errands) = self.errands.get() else {
            return self.transfer(&key, &id, ask).map(Handled::Reply);
        };
        let _ = errands.send(Errand::Ask { conn, key, id, ask });
        Some(Handled::Wait)
    }

    pub(crate) fn check_transfers(&self, device: String) {
        if let Some(errands) = self.errands.get() {
            let _ = errands.send(Errand::Check(device));
        }
    }

    /// 做一件互传的事，可能要等磁盘，返回答复；设备已经撤销时返回 `None`。
    fn transfer(&self, key: &PublicKey, id: &str, ask: Ask) -> Option<String> {
        let Some(courier) = &self.courier else {
            let why = Failure::new(Code::UnknownOp, "transfers are not available");
            return Some(failure(id, &why));
        };
        let device = encode_key(key);
        let result = transfer::answer(&**courier, &device, ask);
        self.still_paired(key, &device).then(|| match result {
            Ok(data) => success(id, &data),
            Err(why) => failure(id, &why),
        })
    }

    /// 打开设备要的一张图片：只能是它看得到的条目里列着的。要读磁盘，在取图的连接上调用。
    pub(crate) fn picture(
        &self,
        key: &PublicKey,
        ask: &MediaAsk,
    ) -> Result<Result<Shot, Missing>, Failure> {
        let Some(gallery) = &self.gallery else {
            return Err(Failure::new(Code::UnknownOp, "images are not available"));
        };
        let listed = {
            let state = self.state();
            if state.access(key).is_none() {
                return Err(not_paired());
            }
            let mirror = (state.mirrors.get(&ask.session))
                .filter(|_| state.sessions.contains_key(&ask.session));
            mirror.is_some_and(|m| m.shows(&ask.chain, &ask.entry, &ask.image))
        };
        match listed {
            true => Ok(gallery.open(&ask.image, ask.size)),
            false => Err(no_entry()),
        }
    }

    /// 设备还配着对。刚才做事的时候撤销了的话，可能又留下了东西，再清一次。
    pub(crate) fn still_paired(&self, key: &PublicKey, device: &str) -> bool {
        let paired = self.is_paired(key);
        if let (false, Some(courier)) = (paired, &self.courier) {
            courier.forget(device);
        }
        paired
    }

    pub(crate) fn is_paired(&self, key: &PublicKey) -> bool {
        self.state().access(key).is_some()
    }

    // ---- 配对和设备 ----

    pub(crate) fn begin_pairing(
        &self,
        addresses: &[String],
        access: Access,
    ) -> io::Result<PairingLink> {
        let _saving = lock(&self.saving);
        let pairing = Pairing::new(random()?, access, Instant::now());
        let link = pairing.link(&self.identity.public, addresses);
        self.state().pairing = Some(pairing);
        Ok(link)
    }

    pub(crate) fn cancel_pairing(&self) {
        let _saving = lock(&self.saving);
        self.state().pairing = None;
    }

    pub(crate) fn pairing(&self) -> Option<Duration> {
        self.state().pairing.as_ref()?.remaining(Instant::now())
    }

    /// 配对。做成了返回给它的权限。
    pub(crate) fn pair(
        &self,
        key: &PublicKey,
        secret: Option<&[u8; SECRET_LEN]>,
        name: &str,
        platform: &str,
    ) -> Result<Access, Failure> {
        let _saving = lock(&self.saving);
        let (access, devices) = {
            let mut state = self.state();
            // 上次配上了但没收到答复：再说一次就行，不用掉新的密码。
            if let Some(access) = state.access(key) {
                return Ok(access);
            }
            let full = state.devices.len() >= MAX_DEVICES;
            let access = state.pairing.as_mut().and_then(|pairing| {
                (pairing.check(secret, Instant::now())).then_some(pairing.access)
            });
            let Some(access) = access else {
                drop(state);
                // 输错可能让密码作废，界面要跟着变。
                (self.wake)();
                return Err(Failure::new(Code::PairFailed, "pairing secret rejected"));
            };
            if full {
                return Err(Failure::new(Code::Failed, "too many devices"));
            }
            let mut devices = state.devices.clone();
            let name = clean_name(name);
            devices.push(Paired {
                key: *key,
                name: if name.is_empty() {
                    clean_name(platform)
                } else {
                    name
                },
                platform: clean_name(platform),
                access,
                paired: unix_now(),
                seen: None,
                muted: VecDeque::new(),
            });
            (access, devices)
        };
        // 先存下再算数。没存下时密码还能用。
        if self.storage.save_devices(&write_devices(&devices)).is_err() {
            return Err(Failure::new(Code::Failed, "could not save the device"));
        }
        {
            let mut state = self.state();
            state.devices = devices;
            state.pairing = None;
        }
        (self.wake)();
        Ok(access)
    }

    pub(crate) fn devices(&self) -> Vec<Device> {
        let state = self.state();
        (state.devices.iter())
            .map(|device| {
                let mut peers = state.peers.values();
                let peer = peers.find(|p| p.greeted && p.key == Some(device.key));
                Device {
                    id: encode_key(&device.key),
                    name: device.name.clone(),
                    platform: device.platform.clone(),
                    access: device.access,
                    paired: device.paired,
                    online: peer.is_some(),
                    via: peer.and_then(|p| p.via),
                    seen: device.seen,
                }
            })
            .collect()
    }

    /// 把现在的设备列表存下来。调用时占着 `saving`。
    fn save(&self) -> io::Result<()> {
        let devices = write_devices(&self.state().devices);
        self.storage.save_devices(&devices)
    }

    /// 设备 `key` 刚才在线。不是每次都存盘：手机会反复断开重连。
    fn saw(&self, key: &PublicKey) {
        let now = unix_now();
        let due = {
            let mut state = self.state();
            let Some(device) = state.devices.iter_mut().find(|d| d.key == *key) else {
                return;
            };
            device.seen = Some(crate::device::later_seen(device.seen, now));
            let last = state.seen_saved.get(key).copied().unwrap_or(0);
            now.abs_diff(last) >= SEEN_INTERVAL.as_millis() as u64
        };
        if due {
            self.save_seen();
        }
    }

    /// 最近在线的时间有没存盘的就存下。没存下也不要紧：只是显示的时间旧一些，下次再存。
    pub(crate) fn save_seen(&self) {
        let _saving = lock(&self.saving);
        let seen: HashMap<PublicKey, u64> = {
            let state = self.state();
            let seen = state.devices.iter().filter_map(|d| Some((d.key, d.seen?)));
            seen.collect()
        };
        if self.state().seen_saved != seen && self.save().is_ok() {
            self.state().seen_saved = seen;
        }
    }

    pub(crate) fn set_access(&self, device: &str, access: Access) -> io::Result<()> {
        let _saving = lock(&self.saving);
        {
            let mut state = self.state();
            let found = (state.devices.iter_mut()).find(|d| encode_key(&d.key) == device);
            let Some(found) = found.filter(|d| d.access != access) else {
                return Ok(());
            };
            found.access = access;
            let key = found.key;
            let data = Object::new().text("access", access.name()).done();
            for peer in state.peers.values().filter(|p| p.key == Some(key)) {
                peer.line.send(Note::Event(event("access", &data)));
            }
        }
        self.save()
    }

    pub(crate) fn revoke(&self, device: &str) -> io::Result<()> {
        let _saving = lock(&self.saving);
        {
            let mut state = self.state();
            let found = (state.devices.iter()).position(|d| encode_key(&d.key) == device);
            let Some(found) = found else {
                return Ok(());
            };
            let key = state.devices.remove(found).key;
            state.history.remove(&key);
            state.receipts.forget(&key);
            state.images.remove(&key);
            for peer in state.peers.values().filter(|p| p.key == Some(key)) {
                peer.line.send(Note::Bye(Reason::Revoked));
            }
        }
        if let Some(courier) = &self.courier {
            courier.forget(device);
        }
        self.save()?;
        let receipts = self.state().receipts.write();
        self.storage.save_receipts(&receipts)
    }

    fn save_receipts(&self) -> io::Result<()> {
        let _saving = lock(&self.saving);
        let receipts = self.state().receipts.write();
        self.storage.save_receipts(&receipts)
    }

    // ---- 调用方送来的 ----

    pub(crate) fn set_present(&self, present: bool) {
        let mut state = self.state();
        if std::mem::replace(&mut state.present, present) == present {
            return;
        }
        let data = Object::new().flag("present", present).done();
        for peer in state.peers.values().filter(|p| p.greeted) {
            peer.line
                .update_latest(|latest| latest.present = Some(event("present", &data)));
        }
    }

    pub(crate) fn set_addresses(&self, mut addresses: Vec<String>) {
        addresses.truncate(MAX_ADDRESSES);
        let mut state = self.state();
        if addresses.is_empty() || state.addresses == addresses {
            return;
        }
        let data = with_addresses(Object::new(), &addresses).done();
        state.addresses = addresses;
        for peer in state.peers.values().filter(|p| p.greeted) {
            peer.line
                .update_latest(|latest| latest.addresses = Some(event("addresses", &data)));
        }
    }

    pub(crate) fn set_sessions(&self, sessions: Vec<Session>) {
        let mut state = self.state();
        let state = &mut *state;
        let mut old = std::mem::take(&mut state.sessions);
        let mut urgent = false;
        let mut changed = false;
        for session in sessions {
            let published = match old.remove(&session.id) {
                Some(known) if known.session == session => known,
                known => {
                    changed = true;
                    urgent |= match &known {
                        Some(previous) => previous.session.cards != session.cards,
                        None => !session.cards.is_empty(),
                    };
                    // 有了记录以后，静音改记到记录上。
                    if let (Some(known), Some(record)) = (&known, &session.record)
                        && known.session.record.is_none()
                    {
                        for device in &mut state.devices {
                            if device.mute(&session.id, false) {
                                device.mute(record, true);
                            }
                        }
                    }
                    state.version += 1;
                    Published::new(session, state.version, &self.too_large_text)
                }
            };
            let id = published.session.id.clone();
            state.sessions.insert(id, published);
        }
        for gone in old.keys() {
            changed = true;
            state.mirrors.remove(gone);
            state.progress.remove(gone);
            state.idle.retain(|id| id != gone);
        }
        if changed {
            state.mark_all(urgent || old.values().any(|s| !s.session.cards.is_empty()));
        }
    }

    pub(crate) fn update(&self, session: &str, now: &dyn Conversation) {
        let mut state = self.state();
        // 没有设备在看，或第一次还没交过来：打开时会再要。
        if state.watching.contains_key(session)
            && state.mirrors.contains_key(session)
            && self.sync(&mut state, session, now)
        {
            state.mark_watching(session);
        }
    }

    pub(crate) fn is_watched(&self, session: &str) -> bool {
        self.state().watching.contains_key(session)
    }

    pub(crate) fn set_progress(&self, session: &str, now: Progress) {
        let mut state = self.state();
        let state = &mut *state;
        if !state.watching.contains_key(session) || !state.sessions.contains_key(session) {
            return;
        }
        let known = state.progress.get(session);
        if known.is_some_and(|(_, known)| *known == now) {
            return;
        }
        state.version += 1;
        (state.progress).insert(session.to_owned(), (state.version, now));
        state.mark_watching(session);
    }

    fn sync(&self, state: &mut State, session: &str, now: &dyn Conversation) -> bool {
        let epoch = &self.epoch;
        let chains = &mut state.chains;
        let mut next = || {
            *chains += 1;
            format!("{epoch}-{chains}")
        };
        let mirror = match state.mirrors.entry(session.to_owned()) {
            std::collections::hash_map::Entry::Occupied(found) => found.into_mut(),
            std::collections::hash_map::Entry::Vacant(free) => {
                let record = state
                    .sessions
                    .get(session)
                    .and_then(|p| p.session.record.as_deref());
                let mut mirror = Mirror::new(next());
                let changed = mirror.sync(now, next);
                if let Some(record) = record.filter(|_| changed) {
                    mirror.remember(record, now);
                    self.journal.restore(record, &mut mirror, now);
                }
                free.insert(mirror);
                return changed;
            }
        };
        let before = mirror.version();
        let changed = mirror.sync(now, next);
        if changed
            && let Some(record) = state
                .sessions
                .get(session)
                .and_then(|p| p.session.record.as_deref())
        {
            self.journal.record(record, mirror, now, before);
        }
        changed
    }

    pub(crate) fn show(&self, key: RequestKey, now: &dyn Conversation) {
        let mut state = self.state();
        let Some(pending) = state.pending.remove(&key.0) else {
            return;
        };
        let session = pending.call.session().unwrap_or_default().to_owned();
        if !state.sessions.contains_key(&session) {
            return state.abandon(pending, &no_session());
        }
        // 没有谁在看时也对一遍：取全文要用现在的版本。
        if self.sync(&mut state, &session, now) {
            state.mark_watching(&session);
        }
        match &pending.want {
            Want::Open(conn) => state.send(*conn, Note::Loaded(pending.id, Ok(()))),
            Want::Entry(conn, chain, entry) => {
                let mirror = state.mirrors.get(&session);
                let full = mirror.and_then(|mirror| {
                    let at = mirror.find(chain, entry)?;
                    Some(mirror.full(at, &now.entry(at)))
                });
                let reply = match full {
                    Some(full) => success(&pending.id, &Object::new().raw("entry", &full).done()),
                    None => failure(&pending.id, &no_entry()),
                };
                state.send(*conn, Note::Reply(reply));
            }
            Want::Recorded | Want::Once(_) => {
                let why = Failure::new(Code::Failed, "wrong kind of reply");
                state.abandon(pending, &why);
            }
        }
        // 等的时候设备断开了，没有谁在看。
        state.rest(&session);
    }

    pub(crate) fn reply(&self, key: RequestKey, result: Result<Reply, Failure>) {
        let mut state = self.state();
        let Some(pending) = state.pending.remove(&key.0) else {
            return;
        };
        if let (Want::Once(conn), Ok(reply)) = (&pending.want, &result) {
            let reply = success(&pending.id, &reply.json());
            return state.send(*conn, Note::Reply(reply));
        }
        let Want::Recorded = pending.want else {
            // 打开会话只能用 `show` 答复；这里是会话不在了之类。
            let why = result
                .err()
                .unwrap_or_else(|| Failure::new(Code::Failed, "conversation was not given"));
            return state.abandon(pending, &why);
        };
        if matches!(pending.call, Call::Send { .. }) {
            let status = match &result {
                Ok(Reply::Sent(Sent::Sent)) => "sent",
                Ok(Reply::Sent(Sent::Queued)) => "queued",
                Ok(Reply::Sent(Sent::Held)) => "held",
                Ok(Reply::Sent(Sent::Steered)) => "steered",
                Ok(_) => "done",
                Err(why) => why.code.name(),
            };
            state.receipts.finish(&pending.device, &pending.id, status);
            drop(state);
            // A failed update leaves the durable pending marker. Never tell the
            // phone to retry an operation that has already been executed.
            let _ = self.save_receipts();
            state = self.state();
        }
        let unused = result.is_err();
        let reply = match result {
            Ok(reply) => success(&pending.id, &reply.json()),
            Err(why) => failure(&pending.id, &why),
        };
        state.finish(&pending.device, &pending.id, reply);
        drop(state);
        if unused {
            self.drop_images(pending.call.images());
        }
    }

    pub(crate) fn next_request(&self) -> Option<Request> {
        let mut unused = Vec::new();
        let next = self.next_allowed(&mut unused);
        self.drop_images(&unused);
        next
    }

    /// 下一个还能做的请求；做不了的那些带着的图片放进 `unused`。
    fn next_allowed(&self, unused: &mut Vec<PathBuf>) -> Option<Request> {
        let mut state = self.state();
        while let Some(Queued { key, need }) = state.dequeue() {
            let Some(pending) = state.pending.get(&key) else {
                continue;
            };
            // 排队的时候可能改了权限或撤销了设备。
            let refused = match state.access(&pending.device) {
                Some(access) if access >= need => None,
                Some(_) => Some(Failure::new(Code::Forbidden, "access was lowered")),
                None => Some(not_paired()),
            };
            match refused {
                None => {
                    return Some(Request {
                        key: RequestKey(key),
                        device: encode_key(&pending.device),
                        call: pending.call.clone(),
                    });
                }
                Some(why) => {
                    if let Some(pending) = state.pending.remove(&key) {
                        unused.extend_from_slice(pending.call.images());
                        let message = matches!(pending.call, Call::Send { .. });
                        if message {
                            state.receipts.remove(&pending.device, &pending.id);
                        }
                        state.abandon(pending, &why);
                        if message {
                            drop(state);
                            let _ = self.save_receipts();
                            state = self.state();
                        }
                    }
                }
            }
        }
        None
    }

    // ---- 连接线程用的 ----

    /// 打招呼：返回答复的内容，同一台设备的旧连接让位。设备没配对时返回 `None`。
    ///
    /// `address` 是它自己说的、连的是哪个地址，没核对过。
    pub(crate) fn hello(
        &self,
        conn: u64,
        key: &PublicKey,
        address: Option<&str>,
        capabilities: crate::codec::Capabilities,
        view: &mut View,
    ) -> Option<String> {
        let data = {
            let mut state = self.state();
            let access = state.access(key)?;
            for (&other, peer) in &mut state.peers {
                if other != conn && peer.greeted && peer.key == Some(*key) {
                    peer.greeted = false;
                    peer.line.send(Note::Bye(Reason::Replaced));
                }
            }
            if let Some(peer) = state.peers.get_mut(&conn) {
                peer.greeted = true;
                peer.via = Via::guess(address, peer.ip);
            }
            view.known.clear();
            let mut size = 0;
            let mut sessions = Vec::with_capacity(state.sessions.len());
            for (id, session) in &state.sessions {
                let muted = state.is_muted(key, session);
                let mut json = session.json(muted, true);
                let mut version = session.version;
                size += json.len();
                if size > HELLO_BUDGET {
                    // 列表要全，放不下的先不带卡片，紧接着的事件里补上。
                    size -= json.len();
                    json = session.json(muted, false);
                    version = 0;
                    if let Some(peer) = state.peers.get(&conn) {
                        peer.line.mark();
                    }
                }
                view.known.insert(id.clone(), (version, muted));
                sessions.push(json);
            }
            let greeting = Object::new()
                .number("protocol", u64::from(crate::PROTOCOL))
                .raw("capabilities", &capabilities.json())
                .text("epoch", &self.epoch)
                .text("access", access.name())
                .raw("computer", &self.computer);
            with_addresses(state.receipts.greet(key, greeting), &state.addresses)
                .flag("present", state.present)
                .raw("images", &image_limits())
                .flag("archive", true)
                .flag("files", true)
                .flag("progress", true)
                .flag("finish", true)
                .maybe_raw(
                    "transfer",
                    self.courier.as_ref().map(|_| transfer::greeting()),
                )
                .list("sessions", sessions)
                .done()
        };
        self.saw(key);
        (self.wake)();
        Some(data)
    }

    /// 处理打过招呼以后的请求。设备已经撤销时返回 `None`。
    pub(crate) fn handle(
        &self,
        conn: u64,
        key: &PublicKey,
        id: &str,
        op: Op,
        view: &mut View,
    ) -> Option<Handled> {
        let mut state = self.state();
        let access = state.access(key)?;
        let now = Instant::now();
        state.images.retain(|_, images| images.keep_fresh(now));
        let done = |data: &str| Some(Handled::Reply(success(id, data)));
        let refuse = |why: &Failure| Some(Handled::Reply(failure(id, why)));
        let call = match op {
            // 这几样在连接线程里处理。
            Op::Pair { .. } | Op::Hello { .. } | Op::Ping { .. } => return done("{}"),
            Op::Close { session } => {
                view.progress.remove(&session);
                if view.open.remove(&session).is_some() {
                    state.unwatch(&session, conn);
                }
                return done("{}");
            }
            Op::Before {
                session,
                chain,
                before,
            } => {
                let page = (state.mirrors.get(&session)).and_then(|m| m.before(&chain, &before));
                let Some(page) = page else {
                    return refuse(&no_entry());
                };
                drop(state);
                if let Some(cursor) = view.open.get_mut(&session) {
                    cursor.forget(&page);
                }
                return done(&page.json());
            }
            Op::Open { session, .. } => {
                if !state.sessions.contains_key(&session) {
                    return refuse(&no_session());
                }
                (Call::Load { session }, Want::Open(conn), Access::Read)
            }
            Op::Image(chunk) => {
                if access < Access::Operate {
                    return refuse(&needs(Access::Operate));
                }
                return match state.images.entry(*key).or_default().put(chunk, now) {
                    Ok(have) => done(&Object::new().number("have", have).done()),
                    Err(why) => refuse(&why),
                };
            }
            Op::Options { session } => {
                if !state.sessions.contains_key(&session) {
                    return refuse(&no_session());
                }
                (Call::Options { session }, Want::Once(conn), Access::Read)
            }
            Op::Changes { session } => {
                if !state.sessions.contains_key(&session) {
                    return refuse(&no_session());
                }
                (Call::Changes { session }, Want::Once(conn), Access::Read)
            }
            Op::Diff { session, path } => {
                if !state.sessions.contains_key(&session) {
                    return refuse(&no_session());
                }
                let call = Call::Diff { session, path };
                (call, Want::Once(conn), Access::Read)
            }
            Op::File { session, path } => {
                if access < Access::Operate {
                    return refuse(&needs(Access::Operate));
                }
                if !state.sessions.contains_key(&session) {
                    return refuse(&no_session());
                }
                let call = Call::File { session, path };
                (call, Want::Once(conn), Access::Operate)
            }
            Op::Output {
                session,
                task,
                mark,
            } => {
                if !state.sessions.contains_key(&session) {
                    return refuse(&no_session());
                }
                let call = Call::Output {
                    session,
                    task,
                    mark,
                };
                (call, Want::Once(conn), Access::Read)
            }
            Op::Pulls { session } => {
                if !state.sessions.contains_key(&session) {
                    return refuse(&no_session());
                }
                (Call::Pulls { session }, Want::Once(conn), Access::Read)
            }
            Op::Finish { session, what } if !what.changes() => {
                let need = what.access();
                if access < need {
                    return refuse(&needs(need));
                }
                let Some(published) = state.sessions.get(&session) else {
                    return refuse(&no_session());
                };
                if let Err(why) = can_finish(&published.session, &what) {
                    return refuse(&why);
                }
                (Call::Finish { session, what }, Want::Once(conn), need)
            }
            Op::StartOptions => {
                if access < Access::Operate {
                    return refuse(&needs(Access::Operate));
                }
                (Call::StartOptions, Want::Once(conn), Access::Operate)
            }
            Op::Folders { path } => {
                if access < Access::Operate {
                    return refuse(&needs(Access::Operate));
                }
                (Call::Folders { path }, Want::Once(conn), Access::Operate)
            }
            Op::Issues {
                project,
                repo,
                search,
            } => {
                if access < Access::Operate {
                    return refuse(&needs(Access::Operate));
                }
                let call = Call::Issues {
                    project,
                    repo,
                    search,
                };
                (call, Want::Once(conn), Access::Operate)
            }
            Op::Issue {
                project,
                repo,
                issue,
            } => {
                if access < Access::Operate {
                    return refuse(&needs(Access::Operate));
                }
                let call = Call::Issue {
                    project,
                    repo,
                    issue,
                };
                (call, Want::Once(conn), Access::Operate)
            }
            Op::Desktop(action) => {
                let required = if action.installs() {
                    Access::FullAuto
                } else {
                    Access::Read
                };
                if access < required {
                    return refuse(&needs(required));
                }
                (Call::Desktop(action), Want::Once(conn), required)
            }
            Op::Schedule(command) => {
                if access < Access::Operate {
                    return refuse(&needs(Access::Operate));
                }
                (Call::Schedule(command), Want::Once(conn), Access::Operate)
            }
            Op::Quota => (Call::Quota, Want::Once(conn), Access::Read),
            Op::PreviewArchived { record } => (
                Call::PreviewArchived { record },
                Want::Once(conn),
                Access::Read,
            ),
            Op::Archived => (Call::Archived, Want::Once(conn), Access::Read),
            Op::Entry {
                session,
                chain,
                entry,
            } => {
                let found = (state.mirrors.get(&session)).and_then(|m| m.find(&chain, &entry));
                if found.is_none() {
                    return refuse(&no_entry());
                }
                let want = Want::Entry(conn, chain, entry);
                (Call::Load { session }, want, Access::Read)
            }
            op => {
                if let Some(known) = state.recall(key, id, conn) {
                    return Some(known);
                }
                if matches!(op, Op::Send { .. })
                    && let Some(reply) = state.receipts.recall(key, id)
                {
                    return Some(Handled::Reply(reply));
                }
                match self.command(&mut state, key, id, conn, access, op) {
                    Ok(Some((mut call, need, taken))) => {
                        if let Call::Send { images, .. } | Call::Start { images, .. } = &mut call
                            && !taken.is_empty()
                        {
                            // 写文件要放开锁。编号已经记下，这时重发的会等结果。
                            let saved;
                            (state, saved) =
                                self.with_slot(state, key, || self.save_images(&taken));
                            match saved {
                                Ok(files) => *images = files,
                                Err(why) => {
                                    state.finish(key, id, failure(id, &why));
                                    return Some(Handled::Wait);
                                }
                            }
                        }
                        if matches!(call, Call::Send { .. }) {
                            if !state.devices.iter().any(|d| d.key == *key) {
                                drop(state);
                                self.drop_images(call.images());
                                return Some(Handled::Wait);
                            }
                            state.receipts.start(*key, id);
                            let saved;
                            (state, saved) = self.with_slot(state, key, || self.save_receipts());
                            if saved.is_err() {
                                state.receipts.remove(key, id);
                                let why =
                                    Failure::new(Code::Failed, "could not save message receipt");
                                state.finish(key, id, failure(id, &why));
                                drop(state);
                                self.drop_images(call.images());
                                return Some(Handled::Wait);
                            }
                        }
                        (call, Want::Recorded, need)
                    }
                    Ok(None) => {
                        drop(state);
                        self.save_mutes();
                        return Some(Handled::Wait);
                    }
                    Err(why) => return refuse(&why),
                }
            }
        };
        let (call, want, need) = call;
        if !matches!(want, Want::Recorded) {
            if let Err(why) = state.admit(key, &call) {
                return refuse(&why);
            }
            if let (Want::Open(_), Call::Load { session }) = (&want, &call) {
                state.watch(session, conn);
            }
        }
        let number = state.number();
        let pending = Pending {
            id: id.to_owned(),
            call,
            device: *key,
            want,
        };
        state.pending.insert(number, pending);
        state.queue.push_back(Queued { key: number, need });
        drop(state);
        (self.wake)();
        Some(Handled::Wait)
    }

    /// 核对改变状态的请求，记下编号。返回要做的事、至少要有的权限和随消息发的图片；已经在这里做完的
    /// （静音）返回 `None`。
    fn command(
        &self,
        state: &mut State,
        key: &PublicKey,
        id: &str,
        conn: u64,
        access: Access,
        op: Op,
    ) -> Result<Option<Command>, Failure> {
        let mut wanted = Vec::new();
        let (call, need) = match op {
            Op::Send {
                session,
                text,
                now,
                images,
            } => {
                wanted = images;
                let sent = id.to_owned();
                let call = Call::Send {
                    session,
                    text,
                    now,
                    sent,
                    images: Vec::new(),
                };
                (call, Access::Operate)
            }
            Op::Stop { session } => (Call::Stop { session }, Access::Operate),
            Op::StopTask { session, task } => (Call::StopTask { session, task }, Access::Operate),
            Op::SendNext { session } => (Call::SendNext { session }, Access::Operate),
            Op::Seen { session } => (Call::Seen { session }, Access::Read),
            Op::Answer {
                session,
                card,
                answer,
            } => {
                let call = Call::Answer {
                    session,
                    card,
                    answer,
                };
                (call, Access::Operate)
            }
            Op::SetMode { session, mode } => {
                let now = state.sessions.get(&session).map(|s| &s.session);
                let to = now.and_then(|s| s.modes.iter().find(|m| m.id == mode));
                let full_auto = to.is_some_and(|m| m.full_auto);
                let need = match full_auto {
                    true => Access::FullAuto,
                    false => Access::Operate,
                };
                (Call::SetMode { session, mode }, need)
            }
            Op::SetModel {
                session,
                model,
                effort,
            } => {
                let call = Call::SetModel {
                    session,
                    model,
                    effort,
                };
                (call, Access::Operate)
            }
            Op::Start { start, images } => {
                wanted = images;
                let call = Call::Start {
                    start: *start,
                    sent: id.to_owned(),
                    images: Vec::new(),
                };
                (call, Access::Operate)
            }
            Op::Carry { session, agent } => (Call::Carry { session, agent }, Access::Operate),
            Op::Manage { session, what } => (Call::Manage { session, what }, Access::Operate),
            Op::Restore { record } => (Call::Restore { record }, Access::Operate),
            Op::DeleteArchived { record, forever } => {
                (Call::DeleteArchived { record, forever }, Access::Operate)
            }
            Op::Fork { session, at: None } => (Call::Fork { session, at: None }, Access::Operate),
            Op::Fork {
                session,
                at: Some((chain, entry)),
            } => {
                if access < Access::Operate {
                    return Err(needs(Access::Operate));
                }
                let mirror = state.mirrors.get(&session);
                let at = (mirror.and_then(|m| m.find(&chain, &entry)))
                    .and_then(|_| entry_at(&entry))
                    .ok_or_else(no_entry)?;
                let at = Some(at);
                (Call::Fork { session, at }, Access::Operate)
            }
            Op::Finish { session, what } => {
                let need = what.access();
                (Call::Finish { session, what }, need)
            }
            Op::Revert {
                session,
                chain,
                entry,
            } => {
                if access < Access::Operate {
                    return Err(needs(Access::Operate));
                }
                let mirror = state.mirrors.get(&session);
                let at = (mirror.and_then(|m| m.find(&chain, &entry)))
                    .and_then(|_| entry_at(&entry))
                    .ok_or_else(no_entry)?;
                let what = Finish::Revert { at };
                (Call::Finish { session, what }, Access::Operate)
            }
            Op::Mute { session, muted } => {
                let published = state.sessions.get(&session).ok_or_else(no_session)?;
                let name = published.mute_key().to_owned();
                if let Some(device) = state.devices.iter_mut().find(|d| d.key == *key) {
                    device.mute(&name, muted);
                }
                let history = state.history.entry(*key).or_default();
                history.start(id, conn);
                state.finish(key, id, success(id, "{}"));
                if let Some(peer) = state.peers.get(&conn) {
                    peer.line.mark();
                }
                return Ok(None);
            }
            _ => return Err(Failure::new(Code::UnknownOp, "unknown op")),
        };
        // 先看权限：权限不够的设备试不出别的。
        if access < need {
            return Err(needs(need));
        }
        if let Some(session) = call.session() {
            let published = state.sessions.get(session).ok_or_else(no_session)?;
            match &call {
                Call::Answer { card, answer, .. } => published.accepts(card, answer)?,
                Call::SetMode { mode, .. }
                    if !published.session.modes.iter().any(|m| m.id == *mode) =>
                {
                    return Err(Failure::new(Code::BadRequest, "unknown mode"));
                }
                Call::Carry { agent, .. } if !published.session.carry.contains(agent) => {
                    let what = "cannot continue with that agent now";
                    return Err(Failure::new(Code::NotPossible, what));
                }
                Call::Manage { what, .. } if !published.session.can.contains(&what.needs()) => {
                    return Err(Failure::new(Code::NotPossible, "not possible now"));
                }
                Call::Finish { what, .. } => can_finish(&published.session, what)?,
                Call::Fork { at, .. }
                    if match at {
                        Some(_) => published.session.fork == Fork::No,
                        None => !published.session.can.contains(&Can::ForkAll),
                    } =>
                {
                    return Err(Failure::new(Code::NotPossible, "cannot fork this session"));
                }
                _ => {}
            }
        }
        state.admit(key, &call)?;
        let images = match wanted.is_empty() {
            true => Vec::new(),
            false => state.images.entry(*key).or_default().take(&wanted)?,
        };
        let history = state.history.entry(*key).or_default();
        history.start(id, conn);
        Ok(Some((call, need, images)))
    }

    /// 存下随消息发的图片；有一张没存下就都不要。
    fn save_images(&self, images: &[Vec<u8>]) -> Result<Vec<PathBuf>, Failure> {
        let mut files = Vec::with_capacity(images.len());
        for image in images {
            match self.storage.save_image(image) {
                Ok(file) => files.push(file),
                Err(_) => {
                    self.drop_images(&files);
                    return Err(Failure::new(Code::Failed, "could not save the images"));
                }
            }
        }
        Ok(files)
    }

    fn drop_images(&self, files: &[PathBuf]) {
        for file in files {
            self.storage.drop_image(file);
        }
    }

    /// 存下静音。存不下只是重启以后要再设一次，不算失败。
    fn save_mutes(&self) {
        let _saving = lock(&self.saving);
        let _ = self.save();
    }

    /// 副本交来了：答复 `session.open`，从此有变化就送。`listen` 为假时只答复，等的时候已经关上了。
    pub(crate) fn open(
        &self,
        conn: u64,
        key: &PublicKey,
        id: &str,
        Opening {
            session,
            since,
            progress,
            listen,
        }: Opening,
        view: &mut View,
    ) -> Option<String> {
        let mut state = self.state();
        state.access(key)?;
        let Some(mirror) = state.mirrors.get(&session) else {
            state.unwatch(&session, conn);
            return Some(failure(id, &no_session()));
        };
        let (batch, cursor) = mirror.open(since.as_ref());
        // 打开时记了一次；原来就开着的，两次合成一次。
        if !listen || view.open.insert(session.clone(), cursor).is_some() {
            state.unwatch(&session, conn);
        }
        view.progress.remove(&session);
        if listen && progress {
            view.progress.insert(session, 0);
            // 别的设备也开着时已经有了，不会再有变化来叫醒这个连接。
            if let Some(peer) = state.peers.get(&conn) {
                peer.line.mark();
            }
        }
        drop(state);
        Some(success(id, &batch.opened()))
    }

    /// 打开会话没成。
    pub(crate) fn open_failed(&self, conn: u64, session: &str) {
        self.state().unwatch(session, conn);
    }

    /// 取走要送的变化。设备已经撤销时返回 `None`。
    pub(crate) fn changes(
        &self,
        conn: u64,
        key: &PublicKey,
        line: &Line,
        view: &mut View,
    ) -> Option<Changes> {
        let mut state = self.state();
        state.access(key)?;
        // 占着锁清掉：之后的变化会重新标上。
        line.unmark();
        let mut changes = Changes::default();
        let (mut changed, mut size) = (Vec::new(), 0);
        for (id, session) in &state.sessions {
            let now = (session.version, state.is_muted(key, session));
            if view.known.get(id) == Some(&now) {
                continue;
            }
            if size >= MESSAGE_BUDGET {
                // 其余的下一次送。
                line.mark();
                break;
            }
            let json = session.json(now.1, true);
            size += json.len();
            changed.push(json);
            view.known.insert(id.clone(), now);
        }
        let gone: Vec<String> = (view.known.keys())
            .filter(|id| !state.sessions.contains_key(*id))
            .cloned()
            .collect();
        for id in &gone {
            view.known.remove(id);
        }
        if !changed.is_empty() || !gone.is_empty() {
            let data = Object::new()
                .list("changed", changed)
                .texts("removed", gone.iter().map(String::as_str))
                .done();
            changes.sessions = Some(data);
        }
        view.open.retain(|session, cursor| {
            if !state.sessions.contains_key(session) {
                state.unwatch(session, conn);
                return false;
            }
            let batch = (state.mirrors.get(session)).and_then(|m| m.since(cursor));
            if let Some(batch) = batch {
                changes.entries.push((session.clone(), batch));
            }
            true
        });
        view.progress.retain(|session, sent| {
            if !view.open.contains_key(session) {
                return false;
            }
            if let Some((version, now)) = state.progress.get(session)
                && version != sent
            {
                *sent = *version;
                changes.progress.push(now.json(session));
            }
            true
        });
        Some(changes)
    }
}

impl State {
    /// 同一个编号做过或正在做时，返回该怎么答复。
    fn recall(&mut self, key: &PublicKey, id: &str, conn: u64) -> Option<Handled> {
        let peers = &self.peers;
        match self.history.get_mut(key)?.results.get_mut(id)? {
            Outcome::Done(reply) => Some(Handled::Reply(reply.to_string())),
            Outcome::Pending(waiting) => {
                // 同一个连接重发时也要答两次：App 可能在等两个答复。
                waiting.retain(|c| peers.contains_key(c));
                waiting.push(conn);
                Some(Handled::Wait)
            }
        }
    }

    fn watch(&mut self, session: &str, conn: u64) {
        let conns = self.watching.entry(session.to_owned()).or_default();
        conns.push(conn);
        self.idle.retain(|id| id != session);
    }

    /// 少看一次，返回原来在不在看。没有连接在看的副本留最近几份。
    fn unwatch(&mut self, session: &str, conn: u64) -> bool {
        let Some(conns) = self.watching.get_mut(session) else {
            return false;
        };
        let Some(at) = conns.iter().position(|&c| c == conn) else {
            return false;
        };
        conns.swap_remove(at);
        if conns.is_empty() {
            self.watching.remove(session);
            // 没有谁在看时不再更新，留着会过时。
            self.progress.remove(session);
            self.rest(session);
        }
        true
    }

    /// 没有连接在看的副本排进队，超过上限时丢掉最早的。
    fn rest(&mut self, session: &str) {
        let watched = self.watching.contains_key(session);
        if watched || !self.mirrors.contains_key(session) {
            return;
        }
        self.idle.retain(|id| id != session);
        self.idle.push_back(session.to_owned());
        while self.idle.len() > IDLE_MIRRORS {
            if let Some(oldest) = self.idle.pop_front() {
                self.mirrors.remove(&oldest);
            }
        }
    }
}

#[cfg(test)]
mod history_tests {
    use super::*;

    #[test]
    fn a_pending_request_does_not_block_eviction_or_lose_its_waiters() {
        let mut history = History::default();
        let now = Instant::now();
        history.start("slow", 1);
        for n in 0..=HISTORY_MAX {
            let id = n.to_string();
            history.start(&id, 2);
            assert_eq!(history.finish(&id, "ok", now), Some(vec![2]));
        }
        assert_eq!(history.results.len(), HISTORY_MAX + 1);
        assert!(!history.results.contains_key("0"));
        assert_eq!(
            history.finish("slow", "ok", now + HISTORY_AGE),
            Some(vec![1])
        );
        assert_eq!(history.results.len(), HISTORY_MIN);
        assert!(matches!(
            history.results.get("slow"),
            Some(Outcome::Done(_))
        ));
    }
}

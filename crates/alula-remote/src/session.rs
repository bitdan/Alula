//! 会话和卡片（约定第 7 节）：调用方给的样子，和写成 JSON 的样子。

use crate::brief::Brief;
use crate::limits::{CARD_DIFF, CARDS, LINE, QUEUE_ITEMS, QUEUE_TEXT};
use crate::manage::Can;
use crate::message::{Answer, Code, Decision, Failure};
use crate::options::Project;
use crate::progress::PullSummary;
use crate::write::{Object, clip, clip_line};

/// 会话在做什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// 等用户答复卡片。
    Asking,
    /// 出错停下了。
    Failed,
    /// 正在准备工作树。
    Preparing,
    /// 正在回答。
    Running,
    /// 答完了，还没看。
    Done,
    /// 空闲。
    Idle,
}

impl State {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            State::Asking => "asking",
            State::Failed => "failed",
            State::Preparing => "preparing",
            State::Running => "running",
            State::Done => "done",
            State::Idle => "idle",
        }
    }
}

/// 一种权限模式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    /// 切换时用的编号。
    pub id: String,
    /// 显示的名字，已经是界面语言。
    pub name: String,
    /// 是全自动：什么都不问。标错会让权限不够的设备打开全自动。
    pub full_auto: bool,
}

/// 一条排队的消息。
#[derive(Clone, PartialEq, Eq)]
pub struct Queued {
    /// 消息。
    pub text: String,
    /// 从 App 发来的，是 [`crate::Call::Send`] 里的 `sent`。
    pub sent: Option<String>,
    /// 带着几张图片。
    pub images: usize,
}

/// 一段会话现在的样子，不含对话内容（见 [`crate::Conversation`]）。
#[derive(Clone, PartialEq, Eq)]
pub struct Session {
    /// 编号，这次运行里不重复使用。
    pub id: String,
    /// 会话记录的编号，跨启动不变；还没有记录时为 `None`。
    pub record: Option<String>,
    /// 标题。
    pub title: String,
    /// `claude`、`codex` 或 `antigravity`。
    pub agent: String,
    /// 文件夹的名字。
    pub folder: String,
    /// 属于哪个项目，用来分组；同一个仓库里的都一样。
    pub project: Option<Project>,
    /// 工作树任务的分支。
    pub branch: Option<String>,
    /// 在做什么。
    pub state: State,
    /// 列表里的一行进展；没有可说的时为 `None`。
    pub brief: Option<Brief>,
    /// 这一轮的开始时间，Unix 毫秒；只在运行中有。
    pub since: Option<u64>,
    /// 最近一次有动静的时间，Unix 毫秒。
    pub touched: u64,
    /// 本轮结果的时间，其他活动不会改变它。
    pub result_at: Option<u64>,
    /// 答完时人在电脑前。
    pub quiet_done: bool,
    /// 现在的权限模式，[`Mode::id`]。
    pub mode: String,
    /// 现在是全自动。
    pub full_auto: bool,
    /// 能切换到的权限模式。
    pub modes: Vec<Mode>,
    /// 现在的模型，显示用的名字；还不知道时为空。
    pub model: String,
    /// 现在的思考强度，显示用的名字；不能选或不知道时为空。
    pub effort: String,
    /// 现在能带着历史换到哪几家 Agent 继续。
    pub carry: Vec<String>,
    /// 能在途中追加。
    pub steer: bool,
    /// 能从哪几轮的末尾分叉，见 [`crate::Call::Fork`]。
    pub fork: Fork,
    /// 现在能做的别的事。
    pub can: Vec<Can>,
    /// 收藏了。
    pub pinned: bool,
    /// 用户标为未读。
    pub unread: bool,
    /// 有后台任务在跑，归档和删除会结束它们。
    pub background: bool,
    /// 开过的 PR；没开过时为 `None`。
    pub pulls: Option<PullSummary>,
    /// 排队的消息。
    pub queue: Vec<Queued>,
    /// `queue` 里的消息停着，要用户一条一条放行（见 [`crate::Call::SendNext`]）才会发；没有排队的消息时为假。
    pub held: bool,
    /// 等着答复的卡片。
    pub cards: Vec<Card>,
}

/// 能从哪几轮的末尾分叉。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fork {
    /// 不能。
    No,
    /// 只能从最后一轮。
    Last,
    /// 任意一轮。
    Any,
}

impl Fork {
    fn name(self) -> Option<&'static str> {
        match self {
            Fork::No => None,
            Fork::Last => Some("fork_last"),
            Fork::Any => Some("fork"),
        }
    }
}

/// 等用户答复的一张卡片。
#[derive(Clone, PartialEq, Eq)]
pub struct Card {
    /// 编号，这次运行里不重复使用；内容换了就要换编号，否则设备答的可能是没看到的内容。
    pub id: String,
    /// 内容。
    pub what: CardKind,
    /// 有哪些按钮，按显示顺序；提问没有。
    pub decisions: Vec<Decision>,
    /// 「允许并记住」记多久。
    pub remember: Option<Remember>,
}

/// 允许时记住多久。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remember {
    /// 这次会话。
    Session,
    /// 以后都允许。
    Always,
}

/// 卡片的内容。
#[derive(Clone, PartialEq, Eq)]
pub enum CardKind {
    /// 运行命令。
    Command {
        /// 命令行。
        command: String,
        /// 在哪个文件夹运行。
        folder: String,
        /// 原因。
        reason: String,
    },
    /// 改文件。
    Files {
        /// 原因。
        reason: String,
        /// 要改的文件。
        files: Vec<CardFile>,
    },
    /// 额外的权限。
    Permissions {
        /// 原因。
        reason: String,
        /// 要的全部权限。
        permissions: Vec<Permission>,
    },
    /// 用别的工具。
    Tool {
        /// 工具名。
        name: String,
        /// 参数的说明。
        detail: String,
    },
    /// 交给另一个 Agent 的任务。
    Delegation {
        /// 标题。
        title: String,
        /// 完整说明。
        text: String,
        /// 工作目录。
        folder: String,
        /// 在工作树中执行。
        worktree: bool,
        /// 权限模式。
        mode: String,
    },
    /// 在新工作树里运行项目的准备命令。
    Setup {
        /// 命令全文。
        command: String,
        /// 在哪个目录运行，相对新工作树的根目录。
        folder: String,
        /// 命令来自哪个仓库。
        repo: String,
        /// 额外的环境变量，每项写成「键=值」。
        env: Vec<String>,
    },
    /// 计划。
    Plan {
        /// 正文。
        text: String,
    },
    /// 提问。
    Question {
        /// 各个问题。
        questions: Vec<Question>,
    },
    /// 只能在电脑上答的。
    Computer {
        /// 说明。
        text: String,
    },
}

/// 卡片上要改的一个文件。
#[derive(Clone, PartialEq, Eq)]
pub struct CardFile {
    /// 路径。
    pub path: String,
    /// 怎么改。
    pub change: Change,
    /// 统一格式的差异，不用截断。
    pub diff: String,
}

/// 文件怎么改。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// 新建。
    Add,
    /// 修改。
    Update,
    /// 删除。
    Delete,
}

impl Change {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Change::Add => "add",
            Change::Update => "update",
            Change::Delete => "delete",
        }
    }
}

/// 要的一项权限。
#[derive(Clone, PartialEq, Eq)]
pub enum Permission {
    /// 访问网络。
    Network,
    /// 读取路径。
    Read(String),
    /// 写入路径。
    Write(String),
}

/// 一个问题。
#[derive(Clone, PartialEq, Eq)]
pub struct Question {
    /// 短标题。
    pub header: String,
    /// 问题。
    pub question: String,
    /// 可选的答案；没有时只能自己写。
    pub options: Vec<QuestionOption>,
    /// 可以选好几个。
    pub multi: bool,
    /// 可以自己写答案。
    pub other: bool,
}

/// 问题的一个可选答案。
#[derive(Clone, PartialEq, Eq)]
pub struct QuestionOption {
    /// 答案。
    pub label: String,
    /// 说明。
    pub description: String,
}

/// `Debug` 只显示种类：里面是对话内容。
macro_rules! hide {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    )*};
}
hide!(
    Queued,
    CardKind,
    CardFile,
    Permission,
    Question,
    QuestionOption
);

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("id", &self.id)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Card {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Card")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl CardKind {
    /// 约定里的名字。
    pub fn name(&self) -> &'static str {
        match self {
            CardKind::Command { .. } => "command",
            CardKind::Files { .. } => "files",
            CardKind::Permissions { .. } => "permissions",
            CardKind::Tool { .. } => "tool",
            CardKind::Delegation { .. } => "delegation",
            CardKind::Setup { .. } => "setup",
            CardKind::Plan { .. } => "plan",
            CardKind::Question { .. } => "question",
            CardKind::Computer { .. } => "computer",
        }
    }

    fn write(&self, out: Object) -> Object {
        match self {
            CardKind::Command {
                command,
                folder,
                reason,
            } => out
                .text("command", command)
                .text("folder", folder)
                .text("reason", reason),
            CardKind::Files { reason, files } => out
                .text("reason", reason)
                .list("files", files.iter().map(CardFile::json)),
            CardKind::Permissions {
                reason,
                permissions,
            } => out
                .text("reason", reason)
                .list("permissions", permissions.iter().map(Permission::json)),
            CardKind::Tool { name, detail } => out.text("name", name).text("detail", detail),
            CardKind::Delegation {
                title,
                text,
                folder,
                worktree,
                mode,
            } => out
                .text("title", title)
                .text("text", text)
                .text("folder", folder)
                .flag("worktree", *worktree)
                .text("mode", mode),
            CardKind::Setup {
                command,
                folder,
                repo,
                env,
            } => out
                .text("command", command)
                .text("folder", folder)
                .text("repo", repo)
                .texts("env", env.iter().map(String::as_str)),
            CardKind::Plan { text } | CardKind::Computer { text } => out.text("text", text),
            CardKind::Question { questions } => {
                out.list("questions", questions.iter().map(Question::json))
            }
        }
    }
}

impl CardFile {
    fn json(&self) -> String {
        let diff = clip(&self.diff, CARD_DIFF);
        Object::new()
            .text("path", &self.path)
            .text("change", self.change.name())
            .text("diff", diff)
            .maybe_number(
                "cut",
                (diff.len() < self.diff.len()).then_some(self.diff.len() as u64),
            )
            .done()
    }
}

impl Permission {
    fn json(&self) -> String {
        let (kind, path) = match self {
            Permission::Network => ("network", None),
            Permission::Read(path) => ("read", Some(path.as_str())),
            Permission::Write(path) => ("write", Some(path.as_str())),
        };
        Object::new()
            .text("kind", kind)
            .maybe_text("path", path)
            .done()
    }
}

impl Question {
    fn json(&self) -> String {
        let options = self.options.iter().map(|option| {
            Object::new()
                .text("label", &option.label)
                .text("description", &option.description)
                .done()
        });
        Object::new()
            .text("header", &self.header)
            .text("question", &self.question)
            .list("options", options)
            .flag("multi", self.multi)
            .flag("other", self.other)
            .done()
    }

    /// 回答合不合这个问题。
    fn accepts(&self, choice: &crate::message::Choice) -> bool {
        let picked = &choice.options;
        let mut seen = std::collections::BTreeSet::new();
        let valid = (picked.iter()).all(|&at| at < self.options.len() && seen.insert(at));
        let wrote = !choice.text.trim().is_empty();
        valid
            && (self.multi || picked.len() + usize::from(wrote) <= 1)
            && (!wrote || self.other || self.options.is_empty())
            && (wrote || !picked.is_empty())
    }
}

impl Card {
    fn json(&self) -> String {
        let out = Object::new()
            .text("id", &self.id)
            .text("kind", self.what.name());
        let out = self.what.write(out);
        let out = match self.what {
            CardKind::Question { .. } | CardKind::Computer { .. } => out,
            _ => out.texts("decisions", self.decisions.iter().map(|d| d.name())),
        };
        out.maybe_text(
            "remember",
            self.remember.map(|remember| match remember {
                Remember::Session => "session",
                Remember::Always => "always",
            }),
        )
        .done()
    }

    /// 放不下时送出的样子。
    fn on_computer(&self, text: &str) -> String {
        Object::new()
            .text("id", &self.id)
            .text("kind", "computer")
            .text("text", text)
            .done()
    }

    /// 答复和这张卡片对不对得上。
    fn accepts(&self, answer: &Answer) -> Result<(), Failure> {
        let fits = match (&self.what, answer) {
            (CardKind::Computer { .. }, _) => return Err(on_computer()),
            (CardKind::Question { .. }, Answer::Skip) => true,
            (CardKind::Question { questions }, Answer::Choices(choices)) => {
                questions.len() == choices.len()
                    && questions.iter().zip(choices).all(|(q, c)| q.accepts(c))
            }
            (CardKind::Question { .. }, Answer::Decide { .. }) => false,
            (what, Answer::Decide { decision, feedback }) => {
                let revising = matches!(what, CardKind::Plan { .. }) && *decision == Decision::Deny;
                self.decisions.contains(decision) && (feedback.is_none() || revising)
            }
            _ => false,
        };
        match fits {
            true => Ok(()),
            false => Err(Failure::new(
                Code::BadRequest,
                "answer does not fit the card",
            )),
        }
    }
}

fn on_computer() -> Failure {
    Failure::new(Code::NeedsComputer, "card can only be answered there")
}

/// 一段会话，连同写好的 JSON：几台设备都要时只写一次。
pub(crate) struct Published {
    pub(crate) session: Session,
    /// 改过几次，用来判断哪台设备要更新。
    pub(crate) version: u64,
    /// 除了排队的消息、卡片和静音以外的，没有写完。
    head: String,
    queue: Vec<String>,
    cards: Vec<String>,
    /// 太大、只能在电脑上答的卡片。
    too_large: Vec<String>,
}

impl Published {
    /// `too_large_text` 是放不下的卡片上显示的说明。
    pub(crate) fn new(session: Session, version: u64, too_large_text: &str) -> Self {
        let head = Object::new()
            .text("id", &session.id)
            .maybe_text("record", session.record.as_deref())
            .text("title", &clip_line(&session.title, LINE))
            .text("agent", &session.agent)
            .text("folder", &session.folder)
            .maybe_raw("project", session.project.as_ref().map(Project::json))
            .maybe_text("branch", session.branch.as_deref())
            .text("state", session.state.name())
            .maybe_raw("brief", session.brief.as_ref().map(Brief::json))
            .maybe_number("since", session.since)
            .number("touched", session.touched)
            .maybe_number("result_at", session.result_at)
            .maybe_raw("quiet_done", session.quiet_done.then(|| "true".to_owned()))
            .text("mode", &session.mode)
            .flag("full_auto", session.full_auto)
            .list("modes", session.modes.iter().map(Mode::json))
            .text("model", &session.model)
            .text("effort", &session.effort)
            .texts("carry", session.carry.iter().map(String::as_str))
            .texts(
                "can",
                [session.steer.then_some("steer"), session.fork.name()]
                    .into_iter()
                    .flatten()
                    .chain(session.can.iter().map(|can| can.name())),
            )
            .flag("pinned", session.pinned)
            .flag("unread", session.unread)
            .maybe_raw("background", session.background.then(|| "true".to_owned()))
            .maybe_raw("pulls", session.pulls.map(PullSummary::json))
            .unfinished();
        let queue = (session.queue.iter().take(QUEUE_ITEMS))
            .map(|queued| {
                let text = clip(&queued.text, QUEUE_TEXT);
                let cut = (text.len() < queued.text.len()).then_some(queued.text.len() as u64);
                Object::new()
                    .text("text", text)
                    .maybe_text("sent", queued.sent.as_deref())
                    .maybe_number(
                        "images",
                        (queued.images > 0).then_some(queued.images as u64),
                    )
                    .maybe_number("cut", cut)
                    .done()
            })
            .collect();
        let mut left = CARDS;
        let mut too_large = Vec::new();
        let cards = (session.cards.iter())
            .map(|card| {
                let json = card.json();
                match left.checked_sub(json.len()) {
                    Some(rest) => {
                        left = rest;
                        json
                    }
                    None => {
                        too_large.push(card.id.clone());
                        card.on_computer(too_large_text)
                    }
                }
            })
            .collect();
        Self {
            session,
            version,
            head,
            queue,
            cards,
            too_large,
        }
    }

    /// 写成 JSON。`whole` 为假时不带排队的消息和卡片。
    pub(crate) fn json(&self, muted: bool, whole: bool) -> String {
        let most = if whole { usize::MAX } else { 0 };
        Object::resume(self.head.clone())
            .list("queue", self.queue.iter().take(most))
            .flag("held", self.session.held)
            .list("cards", self.cards.iter().take(most))
            .flag("muted", muted)
            .done()
    }

    /// 静音时记哪个名字：有记录的记记录，重启以后还认得。
    pub(crate) fn mute_key(&self) -> &str {
        (self.session.record.as_deref()).unwrap_or(&self.session.id)
    }

    /// 现在能不能这样答这张卡片。
    pub(crate) fn accepts(&self, card: &str, answer: &Answer) -> Result<(), Failure> {
        if self.too_large.iter().any(|id| id == card) {
            return Err(on_computer());
        }
        match self.session.cards.iter().find(|c| c.id == card) {
            Some(card) => card.accepts(answer),
            None => Err(Failure::new(Code::AlreadyHandled, "card is gone")),
        }
    }
}

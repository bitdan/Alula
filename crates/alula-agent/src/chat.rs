//! 和 Agent 对话：启动 Agent 的进程，在它的标准输入输出上按行收发 JSON，把对话的进展整理成
//! 统一的 [`Event`] 交给界面。界面不必知道是哪个 Agent。
//!
//! 每个 Agent 一种协议（[`Protocol`]），都是官方给编辑器、SDK 用的接口：
//!
//! - Codex：`codex app-server`（JSON-RPC），见 [`crate::codex`]；
//! - Claude Code：`claude -p` 的流式 JSON 输入输出，权限请求走标准输入输出（和官方 Agent SDK 一样），
//!   见 [`crate::claude`]。
//!
//! 续上历史会话用 [`Chat::start`]，从已有历史另开会话用 [`Chat::fork`]。
//!
//! 和 [`crate::Server`] 一样不用异步运行时：一个线程读标准输出，一个线程收集标准错误；有新事件时
//! 调用启动时给的唤醒函数，界面线程用 [`Chat::try_recv`] 取走。

use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use winc_config::Json;

mod access;
mod background;
mod subagent;
pub use subagent::AgentDetail;
mod capabilities;
pub mod context;
mod cut;
mod tokens;
pub use crate::acp::{Choice, FULL_AUTO, SessionOptions};
pub use access::{Access, carried_mode};
#[cfg(test)]
pub(crate) use background::live;
pub use background::{Background, BackgroundEnd, BackgroundKind};
pub use capabilities::Capability;
pub use context::ContextUsage;
pub use cut::{Cut, TurnEnd};
pub(crate) use tokens::CodexTurn;
pub use tokens::TurnUsage;

/// 只在发给 Claude 的消息末尾附上，不属于用户输入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeadNote {
    /// 用户已要求把实现交给 Codex。
    Enabled,
    /// 用户关闭了指挥开关。
    Disabled,
}

/// 能对话的 Agent。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Backend {
    /// Claude Code。
    Claude,
    /// Codex。
    Codex,
    /// Antigravity CLI。
    Antigravity,
}

impl Backend {
    /// 全部 Agent，按界面上的顺序。
    pub const ALL: [Backend; 3] = [Backend::Claude, Backend::Codex, Backend::Antigravity];

    /// 界面上的名字。
    pub fn name(self) -> &'static str {
        match self {
            Backend::Claude => "Claude",
            Backend::Codex => "Codex",
            Backend::Antigravity => "Antigravity",
        }
    }

    /// 命令行程序的名字。
    pub fn program(self) -> &'static str {
        match self {
            Backend::Claude => "claude",
            Backend::Codex => "codex",
            Backend::Antigravity => "agy",
        }
    }

    /// 程序的参数。
    pub(crate) fn args(self) -> &'static [&'static str] {
        match self {
            Backend::Claude => crate::claude::ARGS,
            Backend::Codex => &["app-server"],
            Backend::Antigravity => &["acp"],
        }
    }

    /// 能选的权限模式，从最谨慎到最放开。不选时用 Agent 自己的设置。
    ///
    /// - Claude：`default`（要用工具时审批）、`plan`（只规划不动手）、`acceptEdits`（改文件不用
    ///   审批）、`bypassPermissions`（全部不用审批）；
    /// - Codex：`read-only`（只读沙箱）、`auto`（可以写工作区，越界时审批）、`full-access`（不设
    ///   沙箱，不审批）。
    pub fn modes(self) -> &'static [&'static str] {
        match self {
            Backend::Claude => &["default", "plan", "acceptEdits", "bypassPermissions"],
            Backend::Codex => &["plan", "read-only", "auto", "full-access"],
            Backend::Antigravity => &[],
        }
    }

    pub(crate) fn protocol(self) -> Box<dyn Protocol> {
        match self {
            Backend::Claude => Box::<crate::claude::Session>::default(),
            Backend::Codex => Box::<crate::codex::Session>::default(),
            Backend::Antigravity => Box::<crate::acp::Session>::default(),
        }
    }
}

/// 会话的设置；`None` 的项用 Agent 自己的设置。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// 权限模式，见 [`Backend::modes`]。
    pub mode: Option<String>,
    /// 模型，[`ModelInfo::id`]。
    pub model: Option<String>,
    /// 思考强度，[`ModelInfo::efforts`] 中的一个。
    pub effort: Option<String>,
}

/// Agent 能用的一个模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    /// 选它时发给 Agent 的名字。
    pub id: String,
    /// 显示的名字。
    pub name: String,
    /// 一句说明。
    pub description: String,
    /// 支持的思考强度，从低到高；不支持选时为空。
    pub efforts: Vec<String>,
    /// 默认的思考强度。
    pub default_effort: Option<String>,
    /// 是 Agent 默认用的模型。
    pub is_default: bool,
}

/// 一次提问的一段输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// 文字。
    Text(String),
    /// 本机的图片文件。
    Image(PathBuf),
    /// Codex 的 Skill（[`crate::commands::SlashCommand::skill`]）；Claude 收到时写成 `/名字`。
    Skill {
        /// 名字。
        name: String,
        /// Skill 文件的路径。
        path: String,
    },
}

/// 一个文件的改动。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// 文件路径。
    pub path: String,
    /// `add`、`delete` 或 `update`。
    pub kind: String,
    /// 统一格式的差异。
    pub diff: String,
    /// 改之前的内容：新建的文件为空；Agent 没说时为 `None`（可以用 [`unpatch`] 从现在的内容
    /// 倒推）。
    pub original: Option<String>,
    /// Agent 提供的写入全文。用它验证新建或整文件写入，不能从显示用的差异猜测。
    pub written: Option<String>,
}

/// 应用提供的工具。
#[derive(Debug, Clone, PartialEq)]
pub struct HostTool {
    /// 不带服务器前缀的名字。
    pub name: String,
    /// 工具说明。
    pub description: String,
    /// 参数的 JSON Schema。
    pub schema: Json,
}

/// 等待本端答复的审批。
#[derive(Debug, Clone, PartialEq)]
pub struct Approval {
    /// 请求的编号，原样答复。
    pub id: Json,
    /// 要审批的内容。
    pub what: ApprovalKind,
    /// 能不能「记住」这次的允许，记多久。
    pub remember: Remember,
    /// 仅列出服务端允许且界面支持的答复，依次显示。
    pub decisions: Vec<Decision>,
}

/// 允许时能记住多久。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Remember {
    /// 不能记住：每次都问。
    #[default]
    No,
    /// 这次会话里都允许（Codex 的 `acceptForSession`）。
    Session,
    /// 以后都允许：按 Agent 给的建议加允许规则（Claude 的 `permission_suggestions`，记在项目的
    /// `.claude/settings.local.json` 等处）。
    Always,
}

/// 对审批的答复。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// 允许这一次。
    Allow,
    /// 允许并记住，见 [`Remember`]。
    AllowAndRemember,
    /// 拒绝。
    Deny,
    /// 取消整轮，区别于仅拒绝这一个操作。
    Cancel,
}

/// 审批卡片必须完整展示的额外权限。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Permission {
    /// 访问网络。
    Network,
    /// 读取路径。
    Read(String),
    /// 写入路径。
    Write(String),
}

/// 审批的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalKind {
    /// 交给 Codex 的任务或返工。
    Delegation {
        /// 任务标题。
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
    /// 仅在本轮授予所列权限。
    Permissions {
        /// 请求的全部权限。
        permissions: Vec<Permission>,
        /// 请求原因。
        reason: Option<String>,
    },
    /// 运行命令。
    Command {
        /// 命令行；服务端没给时为空。
        command: String,
        /// 原因（例如要联网）。
        reason: Option<String>,
    },
    /// 修改文件。
    Files {
        /// 原因（例如要写工作区以外）。
        reason: Option<String>,
        /// 要做的改动（取自此前开始的同一项）。
        changes: Vec<FileChange>,
    },
    /// 用别的工具（例如 Claude 的网页抓取、MCP 工具）。
    Tool {
        /// 工具名。
        name: String,
        /// 参数的简短说明。
        detail: String,
    },
    /// 在新工作树里运行项目的准备命令，然后才启动 Agent。由核心来问，不是 Agent 问的。
    Setup {
        /// 命令全文。
        command: String,
        /// 在哪个目录运行，相对新工作树的根目录。
        folder: String,
        /// 命令来自哪个仓库。
        repo: String,
        /// 额外的环境变量，每项是（键，值）。
        env: Vec<(String, String)>,
    },
    /// 按计划开始做：计划的正文是前面的 [`Event::Proposal`]。拒绝时可以带上修改意见，
    /// 见 [`Chat::refuse`]。
    Plan,
}

/// Agent 问用户的一组问题（Claude 的 `AskUserQuestion`、Codex 的 `item/tool/requestUserInput`），
/// 用 [`Chat::answer`] 答复。
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    /// 请求的编号，原样答复。
    pub id: Json,
    /// 各个问题。
    pub items: Vec<QuestionItem>,
}

/// 一个问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionItem {
    /// 短标题（例如「颜色」）。
    pub header: String,
    /// 问题。
    pub question: String,
    /// 可选的答案；没有时只能自己写。
    pub options: Vec<QuestionOption>,
    /// 可以选好几个。
    pub multi: bool,
    /// 可以不选，自己写答案。
    pub other: bool,
    /// 答复时用的键：Codex 是问题的编号，Claude 是问题本身。
    pub key: String,
}

/// 问题的一个可选答案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionOption {
    /// 答案。
    pub label: String,
    /// 说明。
    pub description: String,
}

/// 能按条目编号跟踪进度的工具。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolAction {
    /// 执行的命令行。
    Command(String),
    /// 调用 MCP 服务器提供的工具。
    Mcp {
        /// 服务器名。
        server: String,
        /// 工具名。
        tool: String,
    },
    /// 搜索词或打开的网址。
    WebSearch(String),
    /// Viewed image path.
    ImageView(String),
    /// Generated image, with the saved path when available.
    ImageGeneration(String),
    /// Prompt added by a hook.
    HookPrompt,
    /// Dynamically registered tool name.
    Dynamic(String),
    /// Requested sleep duration in milliseconds.
    Sleep(u64),
}

/// 工具完成时的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutcome {
    /// 命令退出码，其他工具为 `None`。
    pub exit: Option<i64>,
    /// 结束状态，例如 `completed`、`failed`、`declined`。
    pub status: String,
    /// 最终输出，可能为空或截短。
    pub output: String,
}

/// 用量额度快用完或用完了。文字由界面按语言拼。
#[derive(Debug, Clone, PartialEq)]
pub struct RateLimit {
    /// 哪一种额度：`five_hour`、`seven_day`（可能带模型名后缀），或 Agent 给的其他名字。
    pub window: String,
    /// 已用的比例，0 到 1。
    pub used: Option<f64>,
    /// 什么时候重置（Unix 秒）。
    pub resets: Option<u64>,
    /// 已经用完，请求被拒绝。
    pub rejected: bool,
}

/// 对话的进展。
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// 下条用户消息的候选文字，只给当前窗口，不属于对话记录。
    Suggestion(String),
    /// 应用确认后执行，用 [`Chat::answer_tool`] 答复。
    HostToolCall {
        /// 控制请求编号。
        id: Json,
        /// 不带服务器前缀的名字。
        name: String,
        /// 调用参数。
        arguments: Json,
    },
    /// Declined an MCP input request the visible question card cannot represent.
    ElicitationUnsupported,
    /// Context compaction started (false) or finished (true).
    Compaction(bool),
    /// Review mode boundary and server-provided target or findings.
    Review {
        /// True when the review has finished.
        done: bool,
        /// Target or findings.
        text: String,
    },
    /// 输入框 `/` 补全用的命令列表，见 [`crate::commands`]。
    Commands(Vec<crate::commands::SlashCommand>),
    /// A one-line server notice.
    Hint(String),
    /// Actual model selected for this turn.
    ModelRerouted(String),
    /// MCP server name and startup error.
    McpStartupFailed(String),
    /// 会话已建立，可以提问；`model` 是 Agent 选用的模型。
    Ready {
        /// 模型名。
        model: String,
    },
    /// 会话的编号：之后用 [`Chat::start`] 的 `resume` 续上它。
    Session(String),
    /// 能选的模型。
    Models(Vec<ModelInfo>),
    /// Agent 支不支持「规划」模式。它没说清时不发，照旧当作支持。
    PlanMode(bool),
    /// Agent 现在的权限模式。
    Mode(String),
    /// 没有选权限模式时，Agent 按自己的配置实际有多宽。Agent 没说清时不发。
    ConfiguredAccess(Access),
    /// Agent 现在的思考强度。
    Effort(String),
    /// 开始回答。
    TurnStarted,
    /// 进程仍在但会话建立失败。调用方应释放这个连接，再重试或新建。
    OpenFailed(String),
    /// Codex 未配置 Windows 沙箱，无法建立只读追问会话。
    WindowsSandboxNotConfigured,
    /// 服务端明确拒绝了这条输入，交给界面保存，避免自动重发。
    InputRejected {
        /// 送出的完整输入，含附件。
        input: Vec<Input>,
        /// 拒绝原因。
        error: String,
    },
    /// 规划模式生成的正文。最终稿替换同一条目的流式草稿。
    Proposal {
        /// 条目编号。
        id: String,
        /// 增量或最终稿全文。
        text: String,
        /// 是否为最终稿。
        done: bool,
    },
    /// 回答的一段文字。
    Text(String),
    /// 思考过程的一段文字；开始思考时先来一个空的（Agent 不给思考的内容时只有这一个）。
    Thinking(String),
    /// 这一段思考结束。
    ThinkingDone,
    /// Agent 问用户问题，见 [`Question`]。
    Question(Question),
    /// 普通聊天框不适合保密输入，已跳过整组问题。
    SecretSkipped,
    /// 无法确认全部权限或没有可用的答复，未授予权限。
    ApprovalUnsupported,
    /// 请求已由服务端结束，移除对应的审批或问题。
    Resolved(Json),
    /// 一条回答说完了。
    MessageDone,
    /// 一项工具开始或结束。结束时也带上工具信息，便于补上没收到开始通知的项。
    ToolActivity {
        /// 条目编号，同名命令也各有一个。
        id: String,
        /// 运行的工具。
        action: ToolAction,
        /// 运行中为 `None`。
        outcome: Option<ToolOutcome>,
    },
    /// 正在运行的命令发来的又一段输出。
    CommandDelta {
        /// 命令条目编号。
        id: String,
        /// 这一段输出。
        delta: String,
    },
    /// 只在结束时报告的命令（Claude）。
    CommandDone {
        /// 命令行。
        command: String,
        /// 退出码。
        exit: Option<i64>,
        /// 状态。
        status: String,
        /// 输出（可能截短）。
        output: String,
    },
    /// 改了文件。
    Files(Vec<FileChange>),
    /// 用完了一个别的工具（读文件、搜索……）：一句说明和是否成功。
    Step {
        /// 说明，例如「Read src/main.rs」。
        text: String,
        /// 是否成功。
        ok: bool,
        /// 工具的输出（可能截短）。
        output: String,
    },
    /// 需要本端审批，用 [`Chat::approve`] 答复。
    Approval(Approval),
    /// 这一轮用掉的 token，在 [`Event::TurnDone`] 之前来；Agent 没给时没有。
    TurnUsage(TurnUsage),
    /// 这一轮结束：状态（`completed`、`interrupted`、`failed`）和出错时的说明。
    TurnDone {
        /// 状态。
        status: String,
        /// 出错的说明。
        error: Option<String>,
    },
    /// 紧跟在后面的那个出错事件（重试、出错、一轮失败、会话建立失败）的原因；认不出时没有。
    Cause(crate::failure::Cause),
    /// 出错了，Agent 正在自动重试（例如「Reconnecting... 2/5」和原因）。
    Retrying(String),
    /// 出错（不会自动重试的）。
    Error(String),
    /// Agent 的进程退出了；带标准错误的最后一行。
    Exited(Option<String>),
    /// Agent 的计划（待办清单）：每次给出完整的一份。
    Plan(Vec<PlanStep>),
    /// 子代理开始或结束：`done` 为 `None` 时还在跑，否则是否成功。
    SubAgent {
        /// 编号，开始和结束对得上。
        id: String,
        /// 交给它的事。
        title: String,
        /// 结束时是否成功。
        done: Option<bool>,
    },
    /// 子代理的执行记录，编号同 `SubAgent`。
    SubAgentDetail(String, AgentDetail),
    /// 后台任务的进展。
    Background(Background),
    /// 这个目录下的历史会话，新的在前；见 [`crate::sessions`]。
    Sessions(Vec<SessionInfo>),
    /// 会话已永久删除，见 [`crate::sessions::delete`]。
    SessionDeleted,
    /// 刚发出的那个提问开始的一轮的编号，[`Chat::revert`] 和 [`Chat::fork`] 用它。
    TurnId(String),
    /// 这一轮最后一条回答的编号（[`TurnEnd::id`]），在 [`Event::TurnDone`] 之前来。
    AnswerId(String),
    /// 这个会话能回退，见 [`Chat::revert`]；在 [`Event::Ready`] 之后来。
    CanRevert,
    /// 回退好了：这一轮和它以后的对话没有了。
    Reverted(String),
    /// 回退没成，附原因；对话没有变。
    RevertFailed(String),
    /// 续上的会话里已有的消息，见 [`Chat::start`] 的 `resume`。
    History(Vec<Past>),
    /// 权限模式变了：用户刚选的，或 Agent 自己改的（批准计划后离开规划模式）。
    /// 区别于 [`Event::Mode`]，那是启动时 Agent 自己的设置，不代表用户的选择。
    ModeChanged(String),
    /// 额度提醒。
    RateLimit(RateLimit),
    /// 各种额度现在用了多少（每次请求后 Agent 报来的完整一份），给状态栏；不是提醒。
    Quota(Vec<RateLimit>),
    /// 会话实际提供的选项和能力。
    SessionOptions(Box<SessionOptions>),
    /// 需要在外部完成身份验证。若提问被拒绝，保留输入供重试。
    AuthenticationRequired(Option<Vec<Input>>),
    /// 还没登录，提问多半会失败；会话照样建立了。区别于 [`Event::AuthenticationRequired`]。
    SignedOut,
    /// 没开着的会话改好了名字或归档，见 [`crate::sessions::change`]。
    SessionChanged,
    /// [`Chat::rename`] 没成，附原因。
    RenameFailed(String),
    /// 服务端提供的会话标题。
    SessionTitle(String),
    /// 握手版本不兼容或不支持加载指定会话。
    IncompatibleSession,
    /// 协议消息超过读取上限。
    MessageTooLarge,
    /// 当前会话的上下文用量。
    Context(Box<ContextUsage>),
}

/// 计划里的一步。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStep {
    /// 要做的事。
    pub text: String,
    /// 进行到哪了。
    pub status: StepStatus,
}

/// 计划里一步的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// 还没做。
    Pending,
    /// 正在做。
    Active,
    /// 做完了。
    Done,
}

impl StepStatus {
    /// Claude（`pending`、`in_progress`、`completed`）和 Codex（`inProgress`）的写法。
    pub(crate) fn parse(text: &str) -> Self {
        match text {
            "in_progress" | "inProgress" => StepStatus::Active,
            "completed" => StepStatus::Done,
            _ => StepStatus::Pending,
        }
    }
}

/// 一个历史会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    /// 续上它时交给 Agent 的编号。
    pub id: String,
    /// 标题：通常是第一个问题。
    pub title: String,
    /// 最后改动的时间（Unix 秒）。
    pub updated: u64,
}

/// 续上的会话里已有的一条消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Past {
    /// 紧跟着的提问开始了一轮，这是它的编号；Agent 没有编号时没有。
    Turn(String),
    /// 前面的一轮到这里结束；什么都不知道时没有。
    Ended(TurnEnd),
    /// 用户的提问。
    User(String),
    /// 紧挨在前面的提问带的图片。
    Pictures(Vec<PastPicture>),
    /// Agent 的回答。
    Assistant(String),
    /// 规划模式的最终稿。只有最后一个成功轮次的计划能继续操作。
    Proposal {
        /// 正文。
        text: String,
        /// 可继续修改或执行。
        actionable: bool,
    },
    /// 运行过的命令、调用过的 MCP 工具等，连同结果。
    Tool {
        /// 做了什么。
        action: ToolAction,
        /// 结果。
        outcome: ToolOutcome,
    },
    /// 用过的别的工具。
    Step {
        /// 一句说明。
        text: String,
        /// 是否成功。
        ok: bool,
        /// 输出。
        output: String,
    },
    /// 改过的文件，只用来显示：不带原文。
    Files(Vec<FileChange>),
    /// 开始或结束（`done`）审查工作区的改动。
    Review {
        /// 结束了。
        done: bool,
    },
}

/// 以前的提问带的一张图片，还没取出来：读文件和解码都留给调用方在后台做。
#[derive(Clone, PartialEq, Eq)]
pub enum PastPicture {
    /// 会话里存着的内容，base64。
    Data(String),
    /// 只记着文件在哪里，可能已经不在了。
    File(PathBuf),
}

/// 内容是用户的，`Debug` 不显示。
impl std::fmt::Debug for PastPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PastPicture::Data(data) => write!(f, "Data({})", data.len()),
            PastPicture::File(_) => f.write_str("File(..)"),
        }
    }
}

/// 一种 Agent 的协议：不碰进程，便于测试。每个方法返回要发给 Agent 的若干行。
pub(crate) trait Protocol: Send {
    /// 启动后马上要发的消息（握手、建立会话）；`resume` 是要续上的会话。
    fn opening(&mut self, cwd: &Path, resume: Option<&str>) -> Vec<String>;

    fn enable_suggestions(&mut self) {}
    fn request_suggestion(&mut self) -> Option<String> {
        None
    }
    fn set_host_tools(&mut self, _tools: Vec<HostTool>) {}
    fn answer_tool(&mut self, _id: &Json, _result: Result<String, String>) -> Option<String> {
        None
    }
    fn clear_tool_calls(&mut self) {}

    /// Claude 通过启动参数分叉，Codex 则要换一个请求。`cut` 见 [`Chat::fork`]。
    fn fork(&mut self, cwd: &Path, source: &str, _cut: Option<&Cut>) -> Vec<String> {
        self.opening(cwd, Some(source))
    }
    /// 代替 [`Protocol::opening`]：建立一个不留记录的会话；做不到的 Agent 照常建立。
    fn opening_one_shot(&mut self, cwd: &Path) -> Vec<String> {
        self.opening(cwd, None)
    }
    /// 只读追问。Claude 通过启动参数限制工具。
    fn opening_read_only(&mut self, cwd: &Path) -> Vec<String> {
        self.opening(cwd, None)
    }
    /// 代替 [`Protocol::opening`]：只握手，列出目录 `cwd` 下的历史会话，不建立会话（见
    /// [`crate::sessions`]）。不经 Agent 进程的（Claude 读文件）返回空。
    fn listing(&mut self, _cwd: &Path) -> Vec<String> {
        Vec::new()
    }

    fn read_quota(&mut self) -> Vec<String> {
        Vec::new()
    }
    /// 代替 [`Protocol::opening`]：只握手，永久删除会话 `id`；没有正式办法的返回空。
    fn deleting(&mut self, _id: &str) -> Vec<String> {
        Vec::new()
    }
    /// 代替 [`Protocol::opening`]：只握手，给会话 `id` 改名或归档；没有正式办法的返回空。
    fn changing(&mut self, _id: &str, _change: &crate::sessions::Change) -> Vec<String> {
        Vec::new()
    }
    /// 去掉 `turn` 和它以后的对话；正在回答、会话不支持时为 `None`。
    fn revert(&mut self, _turn: &str) -> Option<String> {
        None
    }
    /// 给正在用的会话改名；会话还没建立或没有正式办法时为 `None`。
    fn rename(&mut self, _name: &str) -> Option<String> {
        None
    }
    /// 提问。
    fn ask(&mut self, input: Vec<Input>) -> Vec<String>;

    /// 只有 Claude 的协议能附上指挥说明。
    fn ask_with_note(&mut self, input: Vec<Input>, _note: Option<LeadNote>) -> Vec<String> {
        self.ask(input)
    }

    /// 明确追加到当前轮。没有可追加的轮次时不发出。
    fn steer(&mut self, _input: &[Input]) -> Option<String> {
        None
    }
    /// 打断正在进行的一轮。
    fn interrupt(&mut self) -> Vec<String>;
    /// 停止后台任务 `id`；它不在运行或没有办法停止时为 `None`。
    fn stop_background(&mut self, _id: &str) -> Option<String> {
        None
    }
    /// 主动查询上下文用量；由服务端推送的协议无须查询。
    fn request_context_usage(&mut self) -> Option<String> {
        None
    }
    fn compact_context(&mut self) -> Option<String> {
        None
    }
    fn review(&mut self) -> Option<String> {
        None
    }
    /// 答复审批 `id`。
    fn approve(&mut self, id: &Json, decision: Decision) -> Vec<String>;
    /// 拒绝审批 `id`，把 `reason` 告诉 Agent；不能带理由的 Agent 只拒绝。
    fn refuse(&mut self, id: &Json, _reason: &str) -> Vec<String> {
        self.approve(id, Decision::Deny)
    }
    /// 答复问题 `id`：每个问题选的答案（或自己写的）；`None` 是不回答。
    fn answer(&mut self, id: &Json, answers: Option<Vec<Vec<String>>>) -> Vec<String>;
    /// 改设置：Claude 马上生效，Codex 从下一轮起生效。
    fn configure(&mut self, settings: &Settings) -> Vec<String>;
    /// 是否正在回答。
    fn busy(&self) -> bool;
    /// 处理 Agent 送来的一行。
    fn handle(&mut self, line: &str) -> Handled;
}

/// 处理一条消息的结果。
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Handled {
    pub events: Vec<Event>,
    pub send: Vec<String>,
}

/// 运行中的 Agent。释放时关掉它的标准输入，并结束它和它启动的进程。
pub struct Chat {
    backend: Backend,
    /// 只为释放时结束整棵进程树。
    _tree: crate::tree::Tree,
    /// 保留有限的诊断信息，便于进程还没退出时排查超时。
    stderr: Arc<Mutex<crate::launch::ErrorTail>>,
    shared: Arc<Shared>,
    events: Receiver<Event>,
}

impl std::fmt::Debug for Chat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chat")
            .field("backend", &self.backend)
            .finish()
    }
}

struct Shared {
    protocol: Mutex<Box<dyn Protocol>>,
    stdin: Mutex<Option<ChildStdin>>,
}

impl Shared {
    fn send(&self, lines: Vec<String>) -> bool {
        if lines.is_empty() {
            return true;
        }
        let mut stdin = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pipe) = stdin.as_mut() {
            for line in lines {
                if writeln!(pipe, "{line}")
                    .and_then(|()| pipe.flush())
                    .is_err()
                {
                    *stdin = None;
                    return false;
                }
            }
        }
        stdin.is_some()
    }

    fn protocol(&self) -> std::sync::MutexGuard<'_, Box<dyn Protocol>> {
        self.protocol.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// 分叉只在第一次启动时带上，之后续上新编号。
fn chat_args<'a>(
    backend: Backend,
    resume: Option<&'a str>,
    fork: bool,
    cut: Option<&'a Cut>,
) -> Vec<&'a str> {
    let mut args = backend.args().to_vec();
    if let (Backend::Claude, Some(id)) = (backend, resume) {
        args.extend(["--resume", id]);
        if fork {
            args.push("--fork-session");
            if let Some(Cut::After(message)) = cut {
                args.extend(["--resume-session-at", message]);
            }
        }
    }
    args
}

impl Chat {
    /// 在目录 `cwd` 启动 `backend` 并建立会话；`resume` 是要续上的历史会话（[`SessionInfo::id`]），
    /// 续上时先送出 [`Event::History`]。`program` 是设置里指定的程序路径，为 `None` 时在 `PATH`
    /// 里找。有新事件时调用 `wake`。
    ///
    /// # Errors
    ///
    /// 找不到程序（错误里是 [`crate::launch::NotFound`]）或无法启动时返回错误。
    pub fn start(
        backend: Backend,
        cwd: &Path,
        settings: &Settings,
        resume: Option<&str>,
        program: Option<&Path>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::start_with_tools(
            backend,
            cwd,
            settings,
            resume,
            program,
            Vec::new(),
            None,
            false,
            wake,
        )
    }

    /// 同 [`Chat::start`]，另提供一组由应用确认和执行的工具。
    ///
    /// # Errors
    ///
    /// 同 [`Chat::start`]；工具非空而 Agent 不支持时返回 [`io::ErrorKind::Unsupported`]。
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_tools(
        backend: Backend,
        cwd: &Path,
        settings: &Settings,
        resume: Option<&str>,
        program: Option<&Path>,
        tools: Vec<HostTool>,
        add_dir: Option<&Path>,
        suggestions: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        if !tools.is_empty() && !backend.supports(Capability::HostTools) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut args = chat_args(backend, resume, false, None);
        crate::claude::add_host_args(&mut args, &tools, add_dir.and_then(Path::to_str));
        let open = |protocol: &mut dyn Protocol| {
            if suggestions {
                protocol.enable_suggestions();
            }
            protocol.set_host_tools(tools);
            protocol.opening(cwd, resume)
        };
        let past = resume.map(|id| (id, None));
        Self::spawn(backend, cwd, settings, past, &args, program, open, wake)
    }

    /// 读取原会话的历史，在新的会话编号下继续。`cut` 是只带走一部分历史，
    /// 要这个 Agent 支持（[`Cut::fits`]）。
    ///
    /// # Errors
    ///
    /// 无法启动程序、不支持 `cut` 时返回错误；Agent 不支持分叉时报 [`Event::IncompatibleSession`]。
    pub fn fork(
        backend: Backend,
        cwd: &Path,
        settings: &Settings,
        source: &str,
        cut: Option<&Cut>,
        program: Option<&Path>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        if cut.is_some_and(|cut| !cut.fits(backend)) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let args = chat_args(backend, Some(source), true, cut);
        let open = |protocol: &mut dyn Protocol| protocol.fork(cwd, source, cut);
        Self::spawn(
            backend,
            cwd,
            settings,
            Some((source, cut)),
            &args,
            program,
            open,
            wake,
        )
    }

    /// 启动只问一个问题的会话（见 [`crate::oneshot`]），不续上历史会话：
    ///
    /// - Claude 没有任何工具，不留会话记录；
    /// - Codex 用只读沙箱，会话不写进文件；
    /// - Antigravity 没有对应的参数，靠拒绝审批。
    ///
    /// `settings` 中的权限模式不用。其余同 [`Chat::start`]。
    pub(crate) fn start_one_shot(
        backend: Backend,
        cwd: &Path,
        settings: &Settings,
        program: Option<&Path>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let (args, mode) = match backend {
            Backend::Claude => (crate::claude::one_shot_args(), Some("default")),
            Backend::Codex => (backend.args().to_vec(), Some("read-only")),
            Backend::Antigravity => (backend.args().to_vec(), None),
        };
        let settings = Settings {
            mode: mode.map(str::to_owned),
            ..settings.clone()
        };
        let open = |protocol: &mut dyn Protocol| protocol.opening_one_shot(cwd);
        Self::spawn(backend, cwd, &settings, None, &args, program, open, wake)
    }

    /// 在目录 `cwd` 启动不留记录的只读追问。Claude 只给读取和查找工具，Codex 在只读沙箱中运行命令。
    /// Windows 上若 Codex 未配置原生沙箱，会收到 [`Event::WindowsSandboxNotConfigured`]，
    /// 不会建立线程或发送问题。其余同 [`Chat::start`]。
    ///
    /// # Errors
    ///
    /// 同 [`Chat::start`]；`backend` 没有可靠的只读方式时返回 [`io::ErrorKind::Unsupported`]。
    pub fn start_read_only(
        backend: Backend,
        cwd: &Path,
        settings: &Settings,
        program: Option<&Path>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let args = match backend {
            Backend::Claude => crate::claude::read_only_args(),
            Backend::Codex if backend.supports(Capability::ReadOnlySession) => {
                vec![
                    "app-server",
                    "--disable",
                    "apps",
                    "--disable",
                    "plugins",
                    "-c",
                    "web_search=disabled",
                ]
            }
            _ => return Err(io::ErrorKind::Unsupported.into()),
        };
        let open = |protocol: &mut dyn Protocol| protocol.opening_read_only(cwd);
        Self::spawn(backend, cwd, settings, None, &args, program, open, wake)
    }

    #[allow(clippy::too_many_arguments, reason = "只由上面几种启动方式调用")]
    fn spawn(
        backend: Backend,
        cwd: &Path,
        settings: &Settings,
        resume: Option<(&str, Option<&Cut>)>,
        args: &[&str],
        program: Option<&Path>,
        open: impl FnOnce(&mut dyn Protocol) -> Vec<String>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let file = crate::launch::resolve(backend.program(), program)?;
        let mut command = crate::launch::command(&file, args);
        // 从 Claude Code 里启动的 Winc 带着这些变量：`claude` 看到会以为自己嵌在另一个会话里。
        for name in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT"] {
            command.env_remove(name);
        }
        command
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut tree = crate::tree::Tree::spawn(&mut command)?;
        let child = tree.child();
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(io::Error::other(format!("{} 没有管道", backend.program())));
        };
        let shared = Arc::new(Shared {
            protocol: Mutex::new(backend.protocol()),
            stdin: Mutex::new(Some(stdin)),
        });
        let mut opening = open(&mut **shared.protocol());
        opening.extend(shared.protocol().configure(settings));
        shared.send(opening);

        let last_error = Arc::new(Mutex::new(crate::launch::ErrorTail::default()));
        let errors = last_error.clone();
        thread::Builder::new()
            .name(format!("{}-stderr", backend.program()))
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    errors.lock().unwrap_or_else(|e| e.into_inner()).push(&line);
                }
            })?;

        let (tx, events) = mpsc::channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        // Claude 续上的会话：已有的消息从会话文件读出来。
        if let (Backend::Claude, Some((id, cut))) = (backend, resume) {
            let past = crate::claude::history(cwd, id, cut);
            if !past.is_empty() {
                let _ = tx.send(Event::History(past));
            }
        }
        let stderr = last_error.clone();
        let reader = shared.clone();
        let (out, waker) = (tx.clone(), wake.clone());
        thread::Builder::new()
            .name(format!("{}-stdout", backend.program()))
            .spawn(move || read(stdout, backend, &reader, &out, &*waker, &last_error))?;
        Ok(Self {
            backend,
            _tree: tree,
            stderr,
            shared,
            events,
        })
    }

    /// 复制标准错误的末尾。不影响退出事件里的诊断。
    pub fn stderr_tail(&self) -> Option<String> {
        self.stderr
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .take()
    }

    /// 对话的 Agent。
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// 提问。会话还没建立时排队，建立后发出。管道写入失败时返回 false。
    pub fn ask(&self, input: Vec<Input>) -> bool {
        self.ask_with_note(input, None)
    }

    /// 发出问题和可选的指挥说明。写入成功后调用方才记为已送达。
    pub fn ask_with_note(&self, input: Vec<Input>, note: Option<LeadNote>) -> bool {
        let send = self.shared.protocol().ask_with_note(input, note);
        self.shared.send(send)
    }

    /// 请支持按需预测的后端给出刚结束一轮的后续提示，不提交用户消息。
    pub fn request_suggestion(&self) {
        let line = self.shared.protocol().request_suggestion();
        if let Some(line) = line {
            self.shared.send(vec![line]);
        }
    }

    /// 请求最新的上下文用量，结果见 [`Event::Context`]。
    pub fn request_context_usage(&self) {
        let line = self.shared.protocol().request_context_usage();
        if let Some(line) = line {
            self.shared.send(vec![line]);
        }
    }

    /// 去掉 `turn`（见 [`Event::TurnId`]）和它以后的对话，不还原文件。返回是否发出了，结果见
    /// [`Event::Reverted`] 和 [`Event::RevertFailed`]；做完以前算正在回答。
    pub fn revert(&self, turn: &str) -> bool {
        let Some(line) = self.shared.protocol().revert(turn) else {
            return false;
        };
        self.shared.send(vec![line])
    }

    /// 告诉 Agent 会话改名为 `name`（不能是空的），返回是否发出了；没成时来
    /// [`Event::RenameFailed`]。
    pub fn rename(&self, name: &str) -> bool {
        let Some(line) = self.shared.protocol().rename(name) else {
            return false;
        };
        self.shared.send(vec![line])
    }

    /// 压缩上下文，返回是否发出了；正在回答时不发。
    pub fn compact_context(&self) -> bool {
        let Some(line) = self.shared.protocol().compact_context() else {
            return false;
        };
        self.shared.send(vec![line]);
        true
    }

    /// Start an inline review of uncommitted changes on an idle thread.
    pub fn review(&self) -> bool {
        let Some(line) = self.shared.protocol().review() else {
            return false;
        };
        self.shared.send(vec![line]);
        true
    }

    /// 追加到当前轮。返回 false 表示轮次已结束或还未开始，应保留草稿。
    pub fn steer(&self, input: &[Input]) -> bool {
        let Some(line) = self.shared.protocol().steer(input) else {
            return false;
        };
        self.shared.send(vec![line]);
        true
    }

    /// 打断正在进行的一轮。
    pub fn interrupt(&self) {
        let send = self.shared.protocol().interrupt();
        self.shared.send(send);
    }

    /// 答复应用工具调用；编号未知、已答复或已取消时返回 `false`。
    pub fn answer_tool(&self, id: &Json, result: Result<String, String>) -> bool {
        let Some(line) = self.shared.protocol().answer_tool(id, result) else {
            return false;
        };
        self.shared.send(vec![line])
    }

    /// 答复审批。请求已结束或选项不可用时返回 `false`。
    pub fn approve(&self, id: &Json, decision: Decision) -> bool {
        let send = self.shared.protocol().approve(id, decision);
        if send.is_empty() {
            return false;
        }
        self.shared.send(send);
        true
    }

    /// 拒绝审批并说明理由（例如对计划的修改意见）。返回是否发出了。
    pub fn refuse(&self, id: &Json, reason: &str) -> bool {
        let send = self.shared.protocol().refuse(id, reason);
        if send.is_empty() {
            return false;
        }
        self.shared.send(send);
        true
    }

    /// 答复 Agent 的问题 `id`：按问题的顺序，每个问题选的答案（或自己写的）；`None` 是不回答。
    /// 返回是否发出了答复。
    pub fn answer(&self, id: &Json, answers: Option<Vec<Vec<String>>>) -> bool {
        let send = self.shared.protocol().answer(id, answers);
        if send.is_empty() {
            return false;
        }
        self.shared.send(send);
        true
    }

    /// 改设置，见 [`Settings`]。返回是否要告诉 Agent；和已经选的一样时不发。
    pub fn configure(&self, settings: &Settings) -> bool {
        let send = self.shared.protocol().configure(settings);
        let changed = !send.is_empty();
        self.shared.send(send);
        changed
    }

    /// 是否正在回答。
    pub fn busy(&self) -> bool {
        self.shared.protocol().busy()
    }

    /// 取一个事件；没有时为 `None`。
    pub fn try_recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}

impl Drop for Chat {
    fn drop(&mut self) {
        *self.shared.stdin.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn read(
    stdout: std::process::ChildStdout,
    backend: Backend,
    shared: &Shared,
    tx: &Sender<Event>,
    wake: &(dyn Fn() + Send + Sync),
    last_error: &Mutex<crate::launch::ErrorTail>,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let line = if backend == Backend::Antigravity {
            match crate::acp::lines::next(&mut reader) {
                Ok(Some(line)) => line,
                Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
                    let _ = tx.send(Event::MessageTooLarge);
                    break;
                }
                _ => break,
            }
        } else {
            let Some(Ok(line)) = (&mut reader).lines().next() else {
                break;
            };
            line
        };
        let handled = shared.protocol().handle(&line);
        shared.send(handled.send);
        if handled.events.is_empty() {
            continue;
        }
        for event in handled.events {
            if tx.send(event).is_err() {
                return;
            }
        }
        wake();
    }
    shared.protocol().clear_tool_calls();
    let error = last_error.lock().unwrap_or_else(|e| e.into_inner()).take();
    let _ = tx.send(Event::Exited(error));
    wake();
}

/// 工具输出最多留这么多字符。
pub const OUTPUT_LIMIT: usize = 20_000;

/// 截到 [`OUTPUT_LIMIT`] 个字符。
pub(crate) fn clip_output(text: &str) -> String {
    match text.char_indices().nth(OUTPUT_LIMIT) {
        Some((cut, _)) => format!("{}\n…", &text[..cut]),
        None => text.to_owned(),
    }
}

/// 从改过以后的内容 `current` 和统一格式的差异 `diff` 倒推出改之前的内容；差异对不上时为
/// `None`。没有 `@@` 段头的差异也对不上。
pub fn unpatch(current: &str, diff: &str) -> Option<String> {
    let crlf = current.contains("\r\n");
    if crlf
        && current
            .split_inclusive('\n')
            .any(|s| s.ends_with('\n') && !s.ends_with("\r\n"))
    {
        // 不能可靠还原混合换行的文件。
        return None;
    }
    let mut lines: Vec<&str> = current.lines().collect();
    struct Hunk<'a> {
        old_start: usize,
        start: usize,
        counts: (usize, usize),
        old: Vec<&'a str>,
        new: Vec<&'a str>,
    }
    fn range(s: &str) -> Option<(usize, usize)> {
        let (line, count) = s.split_once(',').unwrap_or((s, "1"));
        let line = line.parse::<usize>().ok()?;
        let count = count.parse().ok()?;
        // 空区间的行号表示插入点前一行，其余区间从 1 开始。
        Some((
            if count == 0 {
                line
            } else {
                line.checked_sub(1)?
            },
            count,
        ))
    }
    let mut hunks: Vec<Hunk<'_>> = Vec::new();
    let (mut old_eof, mut new_eof) = (None, None);
    let mut previous = None;
    for line in diff.lines() {
        if let Some(head) = line.strip_prefix("@@ ") {
            let mut parts = head.split_whitespace();
            let (old_start, old) = range(parts.next()?.strip_prefix('-')?)?;
            let (start, new) = range(parts.next()?.strip_prefix('+')?)?;
            if parts.next()? != "@@" {
                return None;
            }
            // 各段之间未改动的行数必须一致。
            let (old_end, end) = match hunks.last() {
                Some(h) => (
                    h.old_start.checked_add(h.old.len())?,
                    h.start.checked_add(h.new.len())?,
                ),
                None => (0, 0),
            };
            if old_start.checked_sub(old_end)? != start.checked_sub(end)? {
                return None;
            }
            hunks.push(Hunk {
                old_start,
                start,
                counts: (old, new),
                old: Vec::new(),
                new: Vec::new(),
            });
            previous = None;
            continue;
        }
        // 只有第一段之前才有文件头，段内的 --- 和 +++ 也是源文件内容。
        let Some(Hunk {
            old,
            new,
            old_start,
            start,
            ..
        }) = hunks.last_mut()
        else {
            continue;
        };
        if line == "\\ No newline at end of file" {
            let side = previous.take()?;
            if side != b'+' {
                old_eof = Some(old_start.checked_add(old.len())?);
            }
            if side != b'-' {
                new_eof = Some(start.checked_add(new.len())?);
            }
            continue;
        }
        let side = *line.as_bytes().first()?;
        previous = Some(side);
        match side {
            b'+' => new.push(&line[1..]),
            b'-' => old.push(&line[1..]),
            b' ' => {
                new.push(&line[1..]);
                old.push(&line[1..]);
            }
            _ => return None,
        }
    }
    if hunks.is_empty() || new_eof.is_some_and(|n| n != lines.len() || current.ends_with('\n')) {
        return None;
    }
    // 从后往前换回去，前面的行号不受影响。
    for Hunk {
        start,
        counts,
        old,
        new,
        ..
    } in hunks.into_iter().rev()
    {
        let end = start.checked_add(new.len())?;
        if counts != (old.len(), new.len()) || lines.get(start..end)? != new {
            return None;
        }
        lines.splice(start..end, old);
    }
    if old_eof.is_some_and(|n| n != lines.len()) {
        return None;
    }
    let eol = if crlf { "\r\n" } else { "\n" };
    let mut original = lines.join(eol);
    if !lines.is_empty()
        && old_eof.is_none()
        && (current.is_empty() || current.ends_with('\n') || new_eof.is_some())
    {
        original.push_str(eol);
    }
    Some(original)
}

#[cfg(test)]
mod tests {
    #[test]
    fn claude_fork_then_resume() {
        use super::{Backend::Claude, chat_args};
        assert!(chat_args(Claude, Some("source"), true, None).ends_with(&[
            "--resume",
            "source",
            "--fork-session"
        ]));
        let cut = super::Cut::After("m".into());
        assert!(
            chat_args(Claude, Some("source"), true, Some(&cut)).ends_with(&[
                "--fork-session",
                "--resume-session-at",
                "m"
            ])
        );
        let args = chat_args(Claude, Some("new"), false, None);
        assert!(args.ends_with(&["--resume", "new"]));
        assert!(!args.contains(&"--fork-session"));
    }

    use super::unpatch;

    #[test]
    fn a_read_only_claude_session_has_no_way_to_write_or_run_commands() {
        let args = crate::claude::read_only_args();
        let tools = args.iter().position(|a| *a == "--tools").unwrap();
        assert_eq!(args[tools + 1], "Read,Grep,Glob");
        assert!(args.contains(&"--strict-mcp-config"));
        assert!(args.contains(&"--no-session-persistence"));
        assert!(!args.iter().any(|a| a.contains("skip-permissions")));
    }

    #[test]
    fn unsupported_read_only_sessions_never_start() {
        fn check(backend: super::Backend) {
            let dir = std::env::temp_dir();
            let settings = super::Settings::default();
            let started = super::Chat::start_read_only(backend, &dir, &settings, None, || {});
            assert_eq!(started.unwrap_err().kind(), std::io::ErrorKind::Unsupported);
        }
        check(super::Backend::Antigravity);
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        check(super::Backend::Codex);
    }

    #[test]
    fn a_one_shot_session_has_no_tools_and_leaves_no_record() {
        let args = crate::claude::one_shot_args();
        let tools = args.iter().position(|a| *a == "--tools").unwrap();
        assert_eq!(args[tools + 1], "");
        assert!(args.contains(&"--no-session-persistence"));
        assert!(!args.iter().any(|a| a.contains("skip-permissions")));

        let mut codex = super::Backend::Codex.protocol();
        let opening = codex.opening_one_shot(std::path::Path::new("x"));
        let start = opening.iter().find(|l| l.contains("thread/start")).unwrap();
        assert!(start.contains(r#""ephemeral":true"#), "{start}");
        let mut codex = super::Backend::Codex.protocol();
        let opening = codex.opening(std::path::Path::new("x"), None);
        assert!(!opening.iter().any(|l| l.contains("ephemeral")));
    }

    #[test]
    fn unpatch_checks_hunk_sizes_and_treats_header_like_code_as_content() {
        assert_eq!(
            unpatch("new", "@@ -1 +1 @@\n---comment\n+new").as_deref(),
            Some("--comment")
        );
        assert_eq!(
            unpatch("++i", "@@ -1 +1 @@\n-i\n+++i").as_deref(),
            Some("i")
        );
        assert!(unpatch("changed", "@@ -1,2 +1 @@\n+changed").is_none());
        assert_eq!(
            unpatch("a\nb\n", "@@ -2 +1,0 @@\n-gone").as_deref(),
            Some("a\ngone\nb\n")
        );
    }

    #[test]
    fn unpatch_keeps_crlf_and_respects_missing_final_newlines() {
        assert_eq!(
            unpatch("x\r\nnew\r\n", "@@ -2 +2 @@\n-old\n+new\n").as_deref(),
            Some("x\r\nold\r\n")
        );
        assert_eq!(
            unpatch("", "@@ -1 +0,0 @@\n-last\n\\ No newline at end of file\n").as_deref(),
            Some("last")
        );
        assert_eq!(
            unpatch(
                "new",
                "@@ -1 +1 @@\n-old\n+new\n\\ No newline at end of file\n"
            )
            .as_deref(),
            Some("old\n")
        );
        assert_eq!(
            unpatch(
                "new\n",
                "@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n"
            )
            .as_deref(),
            Some("old")
        );
    }

    #[test]
    fn unpatch_reverses_hunks() {
        let now = "a\nB\nc\nd\nE\nf";
        let diff =
            "--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n@@ -4,3 +4,3 @@\n d\n-e\n+E\n f";
        assert_eq!(unpatch(now, diff).as_deref(), Some("a\nb\nc\nd\ne\nf"));
        // 加了行、删了行。
        assert_eq!(
            unpatch("x\nnew\ny", "@@ -1,2 +1,3 @@\n x\n+new\n y").as_deref(),
            Some("x\ny")
        );
        assert_eq!(
            unpatch("x\ny", "@@ -1,3 +1,2 @@\n x\n-gone\n y").as_deref(),
            Some("x\ngone\ny")
        );
        // 对不上、没有段头。
        assert_eq!(unpatch("q", "@@ -1 +1 @@\n-a\n+b"), None);
        assert_eq!(unpatch("q", "+b"), None);
    }
}

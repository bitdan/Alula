//! App 发来的请求、答复和错误码（约定第 4、5、10 节）。

use data_encoding::BASE64;
use winc_config::Json;

use crate::device::decode;
use crate::finish::{Finish, HandOver, PullOrder};
use crate::images::Chunk;
use crate::issues::StartIssue;
use crate::limits::{ID_LEN, IMAGE_COUNT, PATH_LEN, PULL_BODY, PULL_LINE, SECRET_LEN};
use crate::manage::Manage;
use crate::options::Start;
use crate::write::Object;

/// 错误码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// 参数不对。
    BadRequest,
    /// 没有这个请求。
    UnknownOp,
    /// 没有共同的协议版本。
    UnsupportedVersion,
    /// 设备没配对或已撤销。
    NotPaired,
    /// 一次性密码不对、过期或用过。
    PairFailed,
    /// 设备的权限不够。
    Forbidden,
    /// 会话或条目不在了。
    NotFound,
    /// 卡片已经处理过。
    AlreadyHandled,
    /// 消息里的图片没有或没传完。
    ImageMissing,
    /// 现在做不了，例如这家 Agent 不能追加。
    NotPossible,
    /// 有后台任务在跑，要先提醒用户它们会停止。
    BackgroundRunning,
    /// 要在电脑上先确认。
    NeedsComputer,
    /// 做了但没成功。
    Failed,
}

impl Code {
    /// 全部错误码。
    pub const ALL: [Code; 13] = [
        Code::BadRequest,
        Code::UnknownOp,
        Code::UnsupportedVersion,
        Code::NotPaired,
        Code::PairFailed,
        Code::Forbidden,
        Code::NotFound,
        Code::AlreadyHandled,
        Code::ImageMissing,
        Code::NotPossible,
        Code::BackgroundRunning,
        Code::NeedsComputer,
        Code::Failed,
    ];

    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Code::BadRequest => "bad_request",
            Code::UnknownOp => "unknown_op",
            Code::UnsupportedVersion => "unsupported_version",
            Code::NotPaired => "not_paired",
            Code::PairFailed => "pair_failed",
            Code::Forbidden => "forbidden",
            Code::NotFound => "not_found",
            Code::AlreadyHandled => "already_handled",
            Code::ImageMissing => "image_missing",
            Code::NotPossible => "not_possible",
            Code::BackgroundRunning => "background_running",
            Code::NeedsComputer => "needs_computer",
            Code::Failed => "failed",
        }
    }
}

/// 没做成：错误码，和给开发者看的英文说明。说明会发给 App，也可能进日志，不要写对话内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// 错误码。
    pub code: Code,
    /// 说明。
    pub message: String,
}

impl Failure {
    /// 一个失败的答复。
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// 对审批和计划的答复。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// 允许这一次。
    Allow,
    /// 允许并记住。
    AllowAndRemember,
    /// 拒绝。
    Deny,
    /// 取消整轮。
    Cancel,
}

impl Decision {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Decision::Allow => "allow",
            Decision::AllowAndRemember => "allow_remember",
            Decision::Deny => "deny",
            Decision::Cancel => "cancel",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [
            Decision::Allow,
            Decision::AllowAndRemember,
            Decision::Deny,
            Decision::Cancel,
        ]
        .into_iter()
        .find(|d| d.name() == name)
    }
}

/// 对一个问题的回答。
#[derive(Clone, PartialEq, Eq)]
pub struct Choice {
    /// 选了第几项，从 0 起，已经核对过在范围内、不重复。
    pub options: Vec<usize>,
    /// 自己写的答案；没写时为空。
    pub text: String,
}

/// 对一张卡片的答复。
#[derive(Clone, PartialEq, Eq)]
pub enum Answer {
    /// 审批或计划。
    Decide {
        /// 选了哪一个，已经核对过是卡片上有的。
        decision: Decision,
        /// 退回计划时写的意见。
        feedback: Option<String>,
    },
    /// 回答提问，和卡片上的问题一一对应。
    Choices(Vec<Choice>),
    /// 跳过提问。
    Skip,
}

/// 内容是用户写的，`Debug` 不显示。
impl std::fmt::Debug for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Choice(..)")
    }
}

/// 内容是用户写的，`Debug` 只显示选了哪个按钮。
impl std::fmt::Debug for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Answer::Decide { decision, .. } => f
                .debug_struct("Decide")
                .field("decision", decision)
                .finish_non_exhaustive(),
            Answer::Choices(_) => f.write_str("Choices(..)"),
            Answer::Skip => f.write_str("Skip"),
        }
    }
}

/// App 手里的副本到哪里了。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Since {
    pub(crate) chain: String,
    pub(crate) rev: u64,
}

/// 解析出来的请求。
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Op {
    Pair {
        /// 格式不对时为 `None`，和不对一样处理。
        secret: Option<[u8; SECRET_LEN]>,
        name: String,
        platform: String,
    },
    Hello {
        protocol: u64,
        capabilities: crate::codec::Capabilities,
        /// App 说它连的是哪个地址，没核对过。
        address: Option<String>,
        /// App 会互传。
        transfer: bool,
    },
    Ping {
        /// App 在后台。
        background: bool,
    },
    Open {
        session: String,
        since: Option<Since>,
        /// 也要计划、子代理和后台任务。
        progress: bool,
    },
    Close {
        session: String,
    },
    Before {
        session: String,
        chain: String,
        before: String,
    },
    Entry {
        session: String,
        chain: String,
        entry: String,
    },
    Send {
        session: String,
        text: String,
        now: bool,
        /// 传来的图片的编号。
        images: Vec<String>,
    },
    Image(Chunk),
    /// 取对话里的图片，只能在单独的连接上，见 [`crate::carry`]。
    Media(crate::media::MediaAsk),
    /// 互传，见 [`crate::transfer`]。
    Transfer(crate::transfer::Ask),
    Stop {
        session: String,
    },
    SendNext {
        session: String,
    },
    Answer {
        session: String,
        card: String,
        answer: Answer,
    },
    SetMode {
        session: String,
        mode: String,
    },
    Options {
        session: String,
    },
    SetModel {
        session: String,
        model: Option<String>,
        effort: Option<String>,
    },
    StartOptions,
    Folders {
        path: Option<String>,
    },
    Issues {
        project: String,
        repo: Option<String>,
        search: String,
    },
    Issue {
        project: String,
        repo: Option<String>,
        issue: String,
    },
    Changes {
        session: String,
    },
    Diff {
        session: String,
        path: String,
    },
    File {
        session: String,
        path: String,
    },
    Output {
        session: String,
        task: String,
        /// 手里的是哪一份。
        mark: Option<String>,
    },
    StopTask {
        session: String,
        task: String,
    },
    Pulls {
        session: String,
    },
    Finish {
        session: String,
        what: Finish,
    },
    /// 退到哪一串的哪一条之前。
    Revert {
        session: String,
        chain: String,
        entry: String,
    },
    /// 图片是传完的编号，还没有取出来。
    Start {
        start: Box<Start>,
        images: Vec<String>,
    },
    Carry {
        session: String,
        agent: String,
    },
    /// 没有 `at` 是整段。
    Fork {
        session: String,
        /// 哪一串的哪一条。
        at: Option<(String, String)>,
    },
    Manage {
        session: String,
        what: Manage,
    },
    Desktop(crate::desktop::Action),
    Schedule(Box<crate::schedule::Command>),
    Quota,
    PreviewArchived {
        record: String,
    },
    Archived,
    Restore {
        record: String,
    },
    DeleteArchived {
        record: String,
        forever: bool,
    },
    Seen {
        session: String,
    },
    Mute {
        session: String,
        muted: bool,
    },
}

/// 收到的一条 JSON。
pub(crate) enum Incoming {
    /// 一个请求；参数不对或不认识时是要回的错误。
    Request(String, Result<Op, Failure>),
    /// 不是请求，或没有编号所以没法答复：忽略。
    Ignored,
    /// 不是 JSON：两边的状态已经对不上，断开。
    Garbage,
}

pub(crate) fn parse(bytes: &[u8]) -> Incoming {
    let Some(json) = std::str::from_utf8(bytes).ok().and_then(Json::parse) else {
        return Incoming::Garbage;
    };
    let text = |key| json.get(key).and_then(Json::as_str);
    let (Some("req"), Some(id)) = (text("t"), text("id")) else {
        return Incoming::Ignored;
    };
    if id.is_empty() || id.len() > ID_LEN {
        return Incoming::Ignored;
    }
    let args = json.get("args").unwrap_or(&Json::Null);
    let op = match text("op") {
        Some(op) => parse_op(op, args),
        None => Err(bad("missing op")),
    };
    Incoming::Request(id.to_owned(), op)
}

pub(crate) fn bad(what: &str) -> Failure {
    Failure::new(Code::BadRequest, what)
}

fn parse_op(op: &str, args: &Json) -> Result<Op, Failure> {
    let text = |key: &str| {
        (args.get(key).and_then(Json::as_str))
            .map(str::to_owned)
            .ok_or_else(|| bad(&format!("missing {key}")))
    };
    let session = || text("session");
    let maybe = |key: &str| match args.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(_) => text(key).map(Some),
    };
    let switch = |key: &str| {
        (args.get(key).and_then(Json::as_bool)).ok_or_else(|| bad(&format!("missing {key}")))
    };
    let manage = |what| {
        let session = session()?;
        Ok(Op::Manage { session, what })
    };
    let path = || match text("path")? {
        path if path.is_empty() || path.len() > PATH_LEN => Err(bad("wrong path")),
        path => Ok(path),
    };
    let finish = |what| {
        let session = session()?;
        Ok(Op::Finish { session, what })
    };
    // 太长的不截断：开出来的就和用户写的不一样了。
    let within = |key: &str, most: usize| match text(key)? {
        long if long.len() > most => Err(bad(&format!("{key} is too long"))),
        text => Ok(text),
    };
    let folder = || within("project", PATH_LEN);
    let repo = || match args.get("repo") {
        None | Some(Json::Null) => Ok(None),
        Some(_) => within("repo", PULL_LINE).map(Some),
    };
    // 只有一半不能当成没有：那样发给 Agent 的就少了 Issue。
    let issue = || match args.get("issue") {
        None | Some(Json::Null) => Ok(None),
        Some(issue) => {
            let text = |key: &str| issue.get(key).and_then(Json::as_str);
            let (Some(mark), Some(branch)) = (text("mark"), text("branch")) else {
                return Err(bad("wrong issue"));
            };
            if branch.len() > PULL_LINE {
                return Err(bad("branch is too long"));
            }
            Ok(Some(StartIssue {
                mark: mark.to_owned(),
                branch: branch.to_owned(),
            }))
        }
    };
    let words = || match text("text")? {
        text if text.trim().is_empty() => Err(bad("empty text")),
        text => Ok(text),
    };
    Ok(match op {
        "pair" => Op::Pair {
            secret: decode(&text("secret")?),
            name: text("name")?,
            platform: text("platform")?,
        },
        "hello" => Op::Hello {
            protocol: whole(args.get("protocol")).ok_or_else(|| bad("missing protocol"))?,
            capabilities: crate::codec::Capabilities::negotiate(args.get("capabilities")),
            address: text("address").ok(),
            transfer: matches!(args.get("transfer"), Some(Json::Bool(true))),
        },
        "media.get" => Op::Media(crate::media::parse(args)?),
        "ping" => Op::Ping {
            background: matches!(args.get("background"), Some(Json::Bool(true))),
        },
        "session.open" => Op::Open {
            session: session()?,
            // 只有一半等于没有。
            since: text("gen")
                .ok()
                .zip(whole(args.get("rev")))
                .map(|(chain, rev)| Since { chain, rev }),
            progress: matches!(args.get("progress"), Some(Json::Bool(true))),
        },
        "session.close" => Op::Close {
            session: session()?,
        },
        "session.before" => Op::Before {
            session: session()?,
            chain: text("gen")?,
            before: text("before")?,
        },
        "entry.get" => Op::Entry {
            session: session()?,
            chain: text("gen")?,
            entry: text("entry")?,
        },
        "message.send" => Op::Send {
            session: session()?,
            text: words()?,
            now: match text("when")?.as_str() {
                "queue" => false,
                "now" => true,
                _ => return Err(bad("unknown when")),
            },
            images: parse_images(args.get("images"))?,
        },
        "image.put" => Op::Image(Chunk {
            image: Some(text("image")?)
                .filter(|id| is_image_id(id))
                .ok_or_else(|| bad("wrong image"))?,
            size: whole(args.get("size")).ok_or_else(|| bad("missing size"))?,
            at: whole(args.get("at")).ok_or_else(|| bad("missing at"))?,
            data: (BASE64.decode(text("data")?.as_bytes())).map_err(|_| bad("wrong data"))?,
        }),
        op if op.starts_with("transfer.") => Op::Transfer(crate::transfer::parse(op, args)?),
        "turn.stop" => Op::Stop {
            session: session()?,
        },
        "queue.next" => Op::SendNext {
            session: session()?,
        },
        "card.answer" => Op::Answer {
            session: session()?,
            card: text("card")?,
            answer: parse_answer(args.get("answer").unwrap_or(&Json::Null))?,
        },
        "mode.set" => Op::SetMode {
            session: session()?,
            mode: text("mode")?,
        },
        "session.options" => Op::Options {
            session: session()?,
        },
        "model.set" => match (maybe("model")?, maybe("effort")?) {
            (None, None) => return Err(bad("missing model")),
            (model, effort) => Op::SetModel {
                session: session()?,
                model,
                effort,
            },
        },
        "start.options" => Op::StartOptions,
        "folder.list" => Op::Folders {
            path: maybe("path")?,
        },
        "issue.list" => Op::Issues {
            project: folder()?,
            repo: repo()?,
            search: match args.get("search") {
                None | Some(Json::Null) => String::new(),
                Some(_) => within("search", PULL_LINE)?,
            },
        },
        "issue.get" => Op::Issue {
            project: folder()?,
            repo: repo()?,
            issue: within("issue", PULL_LINE)?,
        },
        "changes.list" => Op::Changes {
            session: session()?,
        },
        "changes.diff" => Op::Diff {
            session: session()?,
            path: path()?,
        },
        "file.read" => Op::File {
            session: session()?,
            path: path()?,
        },
        "task.output" => Op::Output {
            session: session()?,
            task: text("task")?,
            mark: maybe("mark")?,
        },
        "task.stop" => Op::StopTask {
            session: session()?,
            task: text("task")?,
        },
        "pull.list" => Op::Pulls {
            session: session()?,
        },
        "pull.ready" => finish(Finish::ReadyPull)?,
        "pull.write" => finish(Finish::WritePull {
            mark: text("mark")?,
        })?,
        "pull.create" => finish(Finish::CreatePull {
            mark: text("mark")?,
            order: PullOrder {
                title: within("title", PULL_LINE)?,
                body: within("body", PULL_BODY)?,
                base: within("base", PULL_LINE)?,
                draft: switch("draft")?,
            },
        })?,
        "pull.checks" => finish(Finish::PullDetail {
            url: within("url", PULL_LINE)?,
        })?,
        "pull.hand" => finish(Finish::PrepareHand {
            mark: text("mark")?,
            what: match text("what")?.as_str() {
                "checks" => HandOver::Checks,
                "opinions" => HandOver::Opinions,
                _ => return Err(bad("unknown what")),
            },
        })?,
        "pull.send" => finish(Finish::SendHand {
            hand: text("hand")?,
        })?,
        "session.revert" => Op::Revert {
            session: session()?,
            chain: text("gen")?,
            entry: text("entry")?,
        },
        "tree.check" => finish(Finish::CheckTree)?,
        "tree.remove" => finish(Finish::RemoveTree {
            mark: text("mark")?,
            delete_branch: switch("delete_branch")?,
        })?,
        "session.start" => Op::Start {
            start: Box::new(Start {
                project: text("project")?,
                agent: text("agent")?,
                model: maybe("model")?,
                effort: maybe("effort")?,
                mode: maybe("mode")?,
                text: words()?,
                // 写错了不能当成没有：那样会直接在项目里开始。
                worktree: match args.get("worktree") {
                    None | Some(Json::Null) => false,
                    Some(flag) => flag.as_bool().ok_or_else(|| bad("wrong worktree"))?,
                },
                reuse: args.get("reuse").map(|_| text("reuse")).transpose()?,
                issue: issue()?,
            }),
            images: parse_images(args.get("images"))?,
        },
        "session.carry" => Op::Carry {
            session: session()?,
            agent: text("agent")?,
        },
        "session.fork" => Op::Fork {
            session: session()?,
            // 只有一半不能当成没有：那样会分叉整段。
            at: match (maybe("gen")?, maybe("entry")?) {
                (None, None) => None,
                (Some(chain), Some(entry)) => Some((chain, entry)),
                _ => return Err(bad("gen and entry go together")),
            },
        },
        "session.pin" => manage(Manage::Pin(switch("pinned")?))?,
        "session.unread" => manage(Manage::Unread(switch("unread")?))?,
        "session.rename" => manage(Manage::Rename(text("name")?))?,
        "session.archive" => manage(Manage::Archive {
            warned: switch("warned")?,
        })?,
        "session.delete" => manage(Manage::Delete {
            forever: switch("forever")?,
            warned: switch("warned")?,
        })?,
        "desktop.update" => {
            use crate::desktop::Action;
            let target = within("target", 96)?;
            Op::Desktop(match text("action")?.as_str() {
                "status" if target.is_empty() => Action::Status,
                "check" if target.is_empty() => Action::Check,
                "prepare" if !target.is_empty() => Action::Prepare(target),
                "restart" if !target.is_empty() => Action::Restart(target),
                _ => return Err(bad("invalid desktop update")),
            })
        }
        "schedule.manage" => Op::Schedule(Box::new(crate::schedule::parse(text)?)),
        "quota.get" => Op::Quota,
        "archive.preview" => Op::PreviewArchived {
            record: text("record")?,
        },
        "archive.list" => Op::Archived,
        "archive.restore" => Op::Restore {
            record: text("record")?,
        },
        "archive.delete" => Op::DeleteArchived {
            record: text("record")?,
            forever: switch("forever")?,
        },
        "session.seen" => Op::Seen {
            session: session()?,
        },
        "session.mute" => Op::Mute {
            session: session()?,
            muted: switch("muted")?,
        },
        _ => return Err(Failure::new(Code::UnknownOp, "unknown op")),
    })
}

fn is_image_id(id: &str) -> bool {
    (1..=ID_LEN).contains(&id.len())
}

/// 随消息发出的图片：编号都要对，不重复，不超过上限。
fn parse_images(json: Option<&Json>) -> Result<Vec<String>, Failure> {
    let list = match json {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(json) => json.as_array().ok_or_else(|| bad("wrong images"))?,
    };
    if list.len() > IMAGE_COUNT {
        return Err(bad("too many images"));
    }
    let mut ids: Vec<String> = Vec::with_capacity(list.len());
    for id in list {
        match id.as_str() {
            Some(id) if is_image_id(id) && !ids.iter().any(|known| known == id) => {
                ids.push(id.to_owned());
            }
            _ => return Err(bad("wrong images")),
        }
    }
    Ok(ids)
}

fn parse_answer(json: &Json) -> Result<Answer, Failure> {
    if let Some(decision) = json.get("decision") {
        let decision = decision.as_str().and_then(Decision::parse);
        return Ok(Answer::Decide {
            decision: decision.ok_or_else(|| bad("unknown decision"))?,
            feedback: (json.get("feedback").and_then(Json::as_str))
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned),
        });
    }
    if let Some(answers) = json.get("answers").and_then(Json::as_array) {
        let choice = |answer: &Json| {
            let options = answer.get("options")?.as_array()?.iter();
            Some(Choice {
                options: (options.map(|o| usize::try_from(whole(Some(o))?).ok()))
                    .collect::<Option<_>>()?,
                text: (answer.get("text").and_then(Json::as_str))
                    .unwrap_or_default()
                    .to_owned(),
            })
        };
        let choices = answers.iter().map(choice).collect::<Option<_>>();
        return choices
            .map(Answer::Choices)
            .ok_or_else(|| bad("bad answers"));
    }
    match json.get("skip").and_then(Json::as_bool) {
        Some(true) => Ok(Answer::Skip),
        _ => Err(bad("unknown answer")),
    }
}

/// 能准确表示的非负整数。
pub(crate) fn whole(json: Option<&Json>) -> Option<u64> {
    const EXACT: f64 = 9_007_199_254_740_992.0;
    let number = json?.as_number()?;
    (number.fract() == 0.0 && (0.0..=EXACT).contains(&number)).then_some(number as u64)
}

/// 成功的答复。`data` 已经是 JSON。
pub(crate) fn success(id: &str, data: &str) -> String {
    Object::new()
        .text("t", "res")
        .text("id", id)
        .flag("ok", true)
        .raw("data", data)
        .done()
}

/// 失败的答复。
pub(crate) fn failure(id: &str, failure: &Failure) -> String {
    refuse(id, error(failure))
}

/// 没有共同的版本：带上支持的范围。
pub(crate) fn unsupported(id: &str) -> String {
    let what = Failure::new(Code::UnsupportedVersion, "no common protocol version");
    let version = u64::from(crate::PROTOCOL);
    refuse(
        id,
        error(&what).number("min", version).number("max", version),
    )
}

fn error(failure: &Failure) -> Object {
    Object::new()
        .text("code", failure.code.name())
        .text("message", &failure.message)
}

fn refuse(id: &str, error: Object) -> String {
    Object::new()
        .text("t", "res")
        .text("id", id)
        .flag("ok", false)
        .raw("error", &error.done())
        .done()
}

/// 事件。`data` 已经是 JSON。
pub(crate) fn event(name: &str, data: &str) -> String {
    Object::new()
        .text("t", "event")
        .text("event", name)
        .raw("data", data)
        .done()
}

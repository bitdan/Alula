//! 示例要能被真正的代码读懂、写出来的也和示例一样；固定密钥的 Noise 数据在这里生成。

use std::borrow::Cow;

use data_encoding::HEXLOWER;
use winc_config::Json;

use super::client::text;
use super::replica::{items, number};
use super::{examples, field};
use crate::message::{Incoming, event, failure, parse, success};
use crate::mirror::Mirror;
use crate::noise::{Channel, Identity, PATTERN, PROLOGUE, builder, respond_with};
use crate::progress::pulls_json;
use crate::session::Published;
use crate::write::Object;
use crate::*;

const NOISE: &str = include_str!("../../protocol/examples/noise.json");

fn owned(json: &Json, key: &str) -> String {
    text(json, key).to_owned()
}

fn maybe(json: &Json, key: &str) -> Option<String> {
    json.get(key).and_then(Json::as_str).map(str::to_owned)
}

fn flag(json: &Json, key: &str) -> bool {
    json.get(key).and_then(Json::as_bool).unwrap_or_default()
}

/// 名字对应的值；不认识时返回 `None`。
fn named<T: Copy, const N: usize>(
    json: &Json,
    key: &str,
    all: [T; N],
    name: impl Fn(T) -> &'static str,
) -> Option<T> {
    all.into_iter().find(|&one| name(one) == text(json, key))
}

/// 照 App 的规则读一张卡片；不认识的种类按「请到电脑上处理」。
fn read_card(json: &Json) -> Card {
    let string = |key| owned(json, key);
    let what = match text(json, "kind") {
        "command" => CardKind::Command {
            command: string("command"),
            folder: string("folder"),
            reason: string("reason"),
        },
        "files" => CardKind::Files {
            reason: string("reason"),
            files: (items(json, "files").iter())
                .map(|file| CardFile {
                    path: owned(file, "path"),
                    change: match text(file, "change") {
                        "add" => Change::Add,
                        "delete" => Change::Delete,
                        _ => Change::Update,
                    },
                    diff: owned(file, "diff"),
                })
                .collect(),
        },
        "permissions" => CardKind::Permissions {
            reason: string("reason"),
            permissions: (items(json, "permissions").iter())
                .map(|one| match text(one, "kind") {
                    "read" => Permission::Read(owned(one, "path")),
                    "write" => Permission::Write(owned(one, "path")),
                    _ => Permission::Network,
                })
                .collect(),
        },
        "tool" => CardKind::Tool {
            name: string("name"),
            detail: string("detail"),
        },
        "delegation" => CardKind::Delegation {
            title: string("title"),
            text: string("text"),
            folder: string("folder"),
            worktree: flag(json, "worktree"),
            mode: string("mode"),
        },
        "setup" => CardKind::Setup {
            command: string("command"),
            folder: string("folder"),
            repo: string("repo"),
            env: (items(json, "env").iter())
                .map(|one| one.as_str().unwrap().to_owned())
                .collect(),
        },
        "plan" => CardKind::Plan {
            text: string("text"),
        },
        "question" => CardKind::Question {
            questions: (items(json, "questions").iter())
                .map(|one| Question {
                    header: owned(one, "header"),
                    question: owned(one, "question"),
                    options: (items(one, "options").iter())
                        .map(|option| QuestionOption {
                            label: owned(option, "label"),
                            description: owned(option, "description"),
                        })
                        .collect(),
                    multi: flag(one, "multi"),
                    other: flag(one, "other"),
                })
                .collect(),
        },
        _ => CardKind::Computer {
            text: string("text"),
        },
    };
    Card {
        id: string("id"),
        what,
        decisions: (items(json, "decisions").iter())
            .filter_map(|name| {
                [
                    Decision::Allow,
                    Decision::AllowAndRemember,
                    Decision::Deny,
                    Decision::Cancel,
                ]
                .into_iter()
                .find(|d| Some(d.name()) == name.as_str())
            })
            .collect(),
        remember: match text(json, "remember") {
            "session" => Some(Remember::Session),
            "always" => Some(Remember::Always),
            _ => None,
        },
    }
}

fn read_session(json: &Json) -> Session {
    let states = [
        State::Asking,
        State::Failed,
        State::Preparing,
        State::Running,
        State::Done,
        State::Idle,
    ];
    Session {
        id: owned(json, "id"),
        record: maybe(json, "record"),
        title: owned(json, "title"),
        agent: owned(json, "agent"),
        folder: owned(json, "folder"),
        project: json.get("project").map(read_project),
        branch: maybe(json, "branch"),
        state: named(json, "state", states, State::name).unwrap_or(State::Idle),
        brief: json.get("brief").map(|brief| Brief {
            text: owned(brief, "text"),
            step: number(brief, "step")
                .zip(number(brief, "steps"))
                .map(|(at, all)| (at as usize, all as usize)),
        }),
        since: number(json, "since"),
        result_at: None,
        quiet_done: false,
        touched: number(json, "touched").unwrap(),
        mode: owned(json, "mode"),
        full_auto: flag(json, "full_auto"),
        modes: read_modes(json),
        model: owned(json, "model"),
        effort: owned(json, "effort"),
        carry: (items(json, "carry").iter())
            .filter_map(|agent| agent.as_str().map(str::to_owned))
            .collect(),
        steer: items(json, "can")
            .iter()
            .any(|c| c.as_str() == Some("steer")),
        fork: (items(json, "can").iter())
            .find_map(|c| match c.as_str()? {
                "fork" => Some(Fork::Any),
                "fork_last" => Some(Fork::Last),
                _ => None,
            })
            .unwrap_or(Fork::No),
        can: read_can(json),
        pinned: flag(json, "pinned"),
        unread: flag(json, "unread"),
        background: flag(json, "background"),
        pulls: json.get("pulls").map(|pulls| PullSummary {
            count: number(pulls, "count").unwrap() as usize,
            state: read_pull_state(pulls),
        }),
        queue: (items(json, "queue").iter())
            .map(|queued| Queued {
                text: owned(queued, "text"),
                sent: maybe(queued, "sent"),
                images: number(queued, "images").unwrap_or(0) as usize,
            })
            .collect(),
        held: flag(json, "held"),
        cards: items(json, "cards").iter().map(read_card).collect(),
    }
}

fn read_pull_state(json: &Json) -> Option<PullState> {
    let states = [
        PullState::Open,
        PullState::Draft,
        PullState::Merged,
        PullState::Closed,
    ];
    named(json, "state", states, PullState::name)
}

fn read_pull(pull: &Json) -> Pull {
    Pull {
        number: number(pull, "number").unwrap(),
        repo: owned(pull, "repo"),
        url: owned(pull, "url"),
        info: read_pull_state(pull).map(|state| PullInfo {
            title: owned(pull, "title"),
            state,
            added: number(pull, "added").unwrap(),
            deleted: number(pull, "deleted").unwrap(),
        }),
    }
}

/// 收尾的答复照原样写一遍；不是这几样时为 `None`。
fn read_halt(stop: &Json) -> Option<Halt> {
    Some(Halt {
        why: named(stop, "why", Why::ALL, Why::name)?,
        name: maybe(stop, "name"),
        count: number(stop, "count").unwrap_or_default() as usize,
        pull: stop.get("pull").map(read_pull),
        detail: maybe(stop, "detail"),
    })
}

/// `issue.list` 或 `issue.get` 的答复，照原样写一遍；不是这两样时为 `None`。
fn rewrite_issues(json: &Json) -> Option<String> {
    let texts = |json: &Json, key| {
        let all = items(json, key).iter();
        all.map(|one| one.as_str().unwrap().to_owned()).collect()
    };
    if json.get("ask").is_some() {
        let view = IssueView {
            mark: owned(json, "mark"),
            repo: owned(json, "repo"),
            number: number(json, "number")?,
            url: owned(json, "url"),
            title: owned(json, "title"),
            author: owned(json, "author"),
            open: text(json, "state") == "open",
            text: owned(json, "text"),
            comments: number(json, "comments")?,
            ask: owned(json, "ask"),
            branch: owned(json, "branch"),
        };
        return Some(view.json());
    }
    json.get("repos")?;
    let row = |row: &Json| IssueRow {
        number: number(row, "number").unwrap(),
        title: owned(row, "title"),
        labels: texts(row, "labels"),
        at: number(row, "at").unwrap_or_default(),
    };
    let list = IssueList {
        repos: texts(json, "repos"),
        repo: owned(json, "repo"),
        rows: match json.get("stop") {
            Some(stop) => Err(read_halt(stop)?),
            None => Ok((
                items(json, "issues").iter().map(row).collect(),
                flag(json, "more"),
            )),
        },
    };
    Some(list.json())
}

fn rewrite_finish(json: &Json) -> Option<String> {
    let count = |key| number(json, key).unwrap_or_default() as usize;
    let finished = if let Some(stop) = json.get("stop") {
        Finished::Halt(read_halt(stop)?)
    } else if json.get("commits").is_some() {
        Finished::Ready(PullReady {
            mark: owned(json, "mark"),
            repo: owned(json, "repo"),
            remote: owned(json, "remote"),
            branch: owned(json, "branch"),
            base: owned(json, "base"),
            commits: (items(json, "commits").iter())
                .map(|one| one.as_str().unwrap().to_owned())
                .collect(),
            total: number(json, "total").map(|total| total as usize),
            dirty: count("dirty"),
            title: owned(json, "title"),
            body: owned(json, "body"),
        })
    } else if json.get("checks").is_some() {
        let states = [
            CheckState::Failed,
            CheckState::Running,
            CheckState::Cancelled,
            CheckState::Passed,
            CheckState::Skipped,
        ];
        let verdicts = [Verdict::Approved, Verdict::Changes, Verdict::Comment];
        let mut checks: Vec<_> = (items(json, "checks").iter())
            .map(|one| PullCheck {
                name: owned(one, "name"),
                state: named(one, "state", states, CheckState::name).unwrap(),
                url: maybe(one, "url"),
            })
            .collect();
        // 示例没有写出放不下的那些，补上才数得对。
        if let Some(more) = number(json, "more_checks") {
            let left = PullCheck {
                name: String::new(),
                state: CheckState::Passed,
                url: None,
            };
            checks.resize(crate::limits::CHECKS + more as usize, left);
        }
        Finished::Detail(PullDetail {
            mark: owned(json, "mark"),
            pull: read_pull(json.get("pull").unwrap()),
            checks,
            opinions: (items(json, "opinions").iter())
                .map(|one| Opinion {
                    author: owned(one, "author"),
                    role: owned(one, "role"),
                    verdict: named(one, "verdict", verdicts, Verdict::name),
                    place: maybe(one, "place"),
                    outdated: flag(one, "outdated"),
                    text: owned(one, "text"),
                    asks: flag(one, "asks"),
                    url: maybe(one, "url"),
                })
                .collect(),
            more: count("more"),
            again: number(json, "again").map(std::time::Duration::from_millis),
        })
    } else if json.get("untracked").is_some() {
        Finished::Tree(TreeCheck {
            mark: owned(json, "mark"),
            branch: maybe(json, "branch"),
            changed: count("changed"),
            untracked: count("untracked"),
            unreachable: count("unreachable"),
            ignored: count("ignored"),
            hidden: count("hidden"),
            local_only: count("local_only"),
            merged: flag(json, "merged"),
            background: flag(json, "background"),
            sessions: count("sessions"),
            delete: match flag(json, "delete") {
                true => Ok(()),
                false => Err(owned(json, "kept")),
            },
            trash: flag(json, "trash"),
        })
    } else if let Some(hand) = maybe(json, "hand") {
        let text = owned(json, "text");
        Finished::Hand { hand, text }
    } else if let Some(pull) = json.get("pull") {
        Finished::Pull(read_pull(pull))
    } else if let Some(question) = maybe(json, "question") {
        Finished::Question(question)
    } else {
        let (title, body) = (maybe(json, "title")?, maybe(json, "body")?);
        Finished::Written { title, body }
    };
    Some(finished.json())
}

fn read_task_state(json: &Json) -> TaskState {
    let states = [
        TaskState::Running,
        TaskState::Done,
        TaskState::Failed,
        TaskState::Stopped,
        TaskState::Interrupted,
        TaskState::Unknown,
    ];
    named(json, "state", states, TaskState::name).unwrap()
}

fn read_span(json: &Json) -> Span {
    Span {
        since: number(json, "since").unwrap(),
        took: number(json, "took"),
    }
}

/// `progress` 事件的内容，`task.output` 或 `pull.list` 的答复，照原样写一遍；不是这几样时为 `None`。
fn rewrite_progress(json: &Json) -> Option<String> {
    if json.get("plan").is_some() {
        let steps = [StepState::Done, StepState::Active, StepState::Pending];
        let progress = Progress {
            plan: (items(json, "plan").iter())
                .map(|step| Step {
                    text: owned(step, "text"),
                    state: named(step, "state", steps, StepState::name).unwrap(),
                })
                .collect(),
            agents: (items(json, "agents").iter())
                .map(|one| Helper {
                    title: owned(one, "title"),
                    state: read_task_state(one),
                    span: read_span(one),
                })
                .collect(),
            tasks: (items(json, "tasks").iter())
                .map(|task| Task {
                    id: owned(task, "id"),
                    title: owned(task, "title"),
                    state: read_task_state(task),
                    span: read_span(task),
                    exit: number(task, "exit").map(|code| code as i64),
                    error: maybe(task, "error"),
                    stopping: flag(task, "stopping"),
                    stop_error: maybe(task, "stop_error"),
                })
                .collect(),
        };
        return Some(progress.json(text(json, "session")));
    }
    if json.get("pulls").is_some() {
        let pulls: Vec<Pull> = items(json, "pulls").iter().map(read_pull).collect();
        return Some(pulls_json(&pulls));
    }
    json.get("mark")?;
    let output = |known| TaskOutput {
        task: owned(json, "task"),
        command: owned(json, "command"),
        output: owned(json, "output"),
        cut: flag(json, "cut"),
        unreadable: flag(json, "unreadable"),
        known,
    };
    let written = Json::parse(&output(None).json()).unwrap();
    let mark = owned(&written, "mark");
    // `mark` 是算出来的，`command_cut` 要真的很长才有：换成示例里的再比。
    let mut written = match flag(json, "same") {
        true => Json::parse(&output(Some(mark)).json()).unwrap(),
        false => written,
    };
    if let Json::Object(fields) = &mut written {
        for key in ["mark", "command_cut"] {
            if let Some(shown) = json.get(key) {
                fields.insert(key.to_owned(), shown.clone());
            }
        }
    }
    Some(written.compact())
}

fn read_can(json: &Json) -> Vec<Can> {
    let all = [
        Can::ForkAll,
        Can::Pin,
        Can::Unread,
        Can::Rename,
        Can::Archive,
        Can::Delete,
        Can::DeleteForever,
        Can::OpenPull,
        Can::Revert,
        Can::RemoveTree,
    ];
    (items(json, "can").iter())
        .filter_map(|can| all.into_iter().find(|one| Some(one.name()) == can.as_str()))
        .collect()
}

fn read_quota(json: &Json) -> Quota {
    let window = |json: &Json| QuotaWindow {
        name: owned(json, "name"),
        left: number(json, "left").unwrap() as u8,
        resets: number(json, "resets"),
    };
    Quota {
        agent: owned(json, "agent"),
        windows: items(json, "windows").iter().map(window).collect(),
    }
}

fn read_archive(json: &Json) -> Archive {
    let archived = |json: &Json| Archived {
        summary: maybe(json, "summary"),
        preview: flag(json, "preview"),
        record: owned(json, "record"),
        title: owned(json, "title"),
        agent: owned(json, "agent"),
        folder: owned(json, "folder"),
        project: read_project(json.get("project").unwrap()),
        branch: maybe(json, "branch"),
        touched: number(json, "touched").unwrap(),
        can: read_can(json),
    };
    Archive {
        sessions: items(json, "sessions").iter().map(archived).collect(),
        more: flag(json, "more"),
    }
}

fn read_modes(json: &Json) -> Vec<Mode> {
    (items(json, "modes").iter())
        .map(|mode| Mode {
            id: owned(mode, "id"),
            name: owned(mode, "name"),
            full_auto: flag(mode, "full_auto"),
        })
        .collect()
}

fn read_options(json: &Json) -> ModelOptions {
    let effort = |json: &Json| Effort {
        id: owned(json, "id"),
        name: owned(json, "name"),
    };
    ModelOptions {
        models: (items(json, "models").iter())
            .map(|model| Model {
                id: owned(model, "id"),
                name: owned(model, "name"),
                detail: owned(model, "detail"),
                efforts: items(model, "efforts").iter().map(effort).collect(),
            })
            .collect(),
        model: maybe(json, "model"),
        effort: maybe(json, "effort"),
    }
}

fn read_project(json: &Json) -> Project {
    Project {
        path: owned(json, "path"),
        name: owned(json, "name"),
    }
}

fn read_changed(json: &Json) -> ChangedFile {
    let changes = [Change::Add, Change::Update, Change::Delete];
    let count = |key| number(json, key).map(|n| n as usize);
    ChangedFile {
        path: owned(json, "path"),
        from: maybe(json, "from"),
        change: named(json, "change", changes, Change::name).unwrap(),
        lines: count("added").zip(count("deleted")),
        guess: flag(json, "guess"),
        outside: flag(json, "outside"),
    }
}

/// `changes.list`、`changes.diff` 或 `file.read` 的答复，照原样写一遍；不是这几样时为 `None`。
fn rewrite_files(json: &Json) -> Option<String> {
    let reasons = [Unseen::Binary, Unseen::Large, Unseen::Unknown];
    let text =
        |key| maybe(json, key).ok_or_else(|| named(json, "why", reasons, Unseen::name).unwrap());
    if json.get("files").and_then(Json::as_array).is_some() {
        let changes = Changes {
            base: maybe(json, "base"),
            files: items(json, "files").iter().map(read_changed).collect(),
            more: flag(json, "more"),
        };
        return Some(changes.json());
    }
    json.get("path")?;
    if let Some(size) = number(json, "size") {
        let file = FileText {
            path: owned(json, "path"),
            size,
            text: text("text"),
            preview: maybe(json, "preview"),
            cut: json.get("cut").is_some(),
        };
        return Some(file.json());
    }
    json.get("change")?;
    let diff = FileDiff {
        file: read_changed(json),
        diff: text("diff"),
    };
    Some(diff.json())
}

fn read_folders(json: &Json) -> Folders {
    Folders {
        path: maybe(json, "path"),
        parent: maybe(json, "parent"),
        folders: items(json, "folders").iter().map(read_project).collect(),
        more: flag(json, "more"),
    }
}

fn read_start(json: &Json) -> StartOptions {
    StartOptions {
        projects: items(json, "projects").iter().map(read_project).collect(),
        agents: (items(json, "agents").iter())
            .map(|agent| Agent {
                id: owned(agent, "id"),
                missing: flag(agent, "missing"),
                help: maybe(agent, "help"),
                options: read_options(agent),
                modes: read_modes(agent),
                mode: owned(agent, "mode"),
            })
            .collect(),
        agent: owned(json, "agent"),
        worktree: flag(json, "worktree"),
        reuse: flag(json, "reuse"),
        images: flag(json, "images"),
        issues: flag(json, "issues"),
    }
}

/// 照 App 的规则读一个条目；不认识的种类按说明文字。
fn read_entry(json: &Json) -> Entry<'static> {
    let kinds = [
        EntryKind::User,
        EntryKind::Agent,
        EntryKind::Plan,
        EntryKind::Note,
        EntryKind::Tool,
        EntryKind::Error,
    ];
    let states = [ToolState::Running, ToolState::Ok, ToolState::Failed];
    let formats = [Format::Output, Format::Diff, Format::Thinking];
    Entry {
        kind: named(json, "kind", kinds, EntryKind::name).unwrap_or(EntryKind::Note),
        text: owned(json, "text").into(),
        sent: maybe(json, "sent").map(Cow::Owned),
        tool: json.get("tool").map(|tool| Tool {
            title: owned(tool, "title").into(),
            result: owned(tool, "result").into(),
            state: named(tool, "state", states, ToolState::name).unwrap(),
            detail: owned(tool, "detail").into(),
            format: named(tool, "format", formats, Format::name).unwrap(),
            file: maybe(tool, "file").map(Cow::Owned),
        }),
        took: number(json, "took"),
        tokens: (json.get("tokens"))
            .map(|t| (number(t, "input").unwrap(), number(t, "output").unwrap())),
        ended: number(json, "ended"),
        revert: flag(json, "revert"),
        images: items(json, "images").iter().map(read_image).collect(),
    }
}

fn read_image(json: &Json) -> EntryImage {
    let size = |key| number(json, key).map(|n| n as u32);
    let (width, height) = (size("width"), size("height"));
    match (maybe(json, "image"), read_missing(json)) {
        (Some(id), _) => EntryImage::Here {
            id,
            width: width.unwrap(),
            height: height.unwrap(),
            bytes: number(json, "bytes").unwrap(),
        },
        (None, Some(why)) => EntryImage::Missing(why),
        (None, None) => EntryImage::Coming(width.zip(height)),
    }
}

fn read_missing(json: &Json) -> Option<Missing> {
    named(json, "why", [Missing::Gone, Missing::Broken], Missing::name)
}

/// `media.get` 的答复，照原样写一遍。
fn rewrite_media(json: &Json) -> Option<String> {
    let opened = match (json.get("type"), read_missing(json)) {
        (Some(_), _) => Ok(Shot {
            bytes: number(json, "bytes")?,
            kind: "image/jpeg",
            body: Box::new(std::io::empty()),
        }),
        (None, why) => Err(why?),
    };
    Some(crate::media::answer(&opened))
}

fn read_place(json: &Json) -> Place {
    match text(json, "kind") {
        "me" => Place::Me,
        "computer" => Place::Computer,
        _ => Place::Device {
            id: owned(json, "device"),
            name: owned(json, "name"),
        },
    }
}

fn read_item(json: &Json) -> Item {
    let legs = [
        Leg::Waiting,
        Leg::Moving,
        Leg::Done,
        Leg::Cancelled,
        Leg::Expired,
    ];
    Item {
        reply_to: None,
        as_file: false,
        id: owned(json, "item"),
        from: read_place(json.get("from").unwrap()),
        to: read_place(json.get("to").unwrap()),
        seq: number(json, "seq").unwrap(),
        at: number(json, "at").unwrap(),
        goods: match maybe(json, "text") {
            Some(text) => Goods::Text(text),
            None => Goods::File {
                name: owned(json, "name"),
                size: number(json, "size").unwrap(),
                sha256: owned(json, "sha256"),
            },
        },
        leg: match text(json, "state") {
            "failed" => Leg::Failed(named(json, "why", Lost::ALL, Lost::name).expect("认识的原因")),
            _ => named(json, "state", legs, Leg::name).expect("认识的状态"),
        },
        have: number(json, "have").unwrap_or_default(),
        until: number(json, "until"),
    }
}

/// 互传的答复和事件，照原样写一遍；不是这几样时为 `None`。
fn rewrite_transfers(json: &Json) -> Option<String> {
    if let Some(item @ Json::Object(_)) = json.get("item") {
        let item = read_item(item).json();
        return Some(Object::new().raw("item", &item).done());
    }
    json.get("items")?;
    let all: Vec<Item> = items(json, "items").iter().map(read_item).collect();
    Some(match json.get("more") {
        Some(_) => crate::transfer::listed(&all, flag(json, "more")),
        None => crate::transfer::news(&all),
    })
}

/// 去掉示例里手写的 `cut`：读回来的内容本来就短，写的时候不会再截断。
fn without_cut(json: &Json) -> Json {
    match json {
        Json::Object(map) => Json::Object(
            (map.iter().filter(|(key, _)| *key != "cut"))
                .map(|(key, value)| (key.clone(), without_cut(value)))
                .collect(),
        ),
        Json::Array(items) => Json::Array(items.iter().map(without_cut).collect()),
        other => other.clone(),
    }
}

/// 示例里特意放的、以后的版本才有的。
fn from_the_future(json: &Json) -> bool {
    format!("{json:?}").contains("hologram")
}

#[test]
fn requests_in_the_examples_are_understood() {
    for example in examples() {
        let message = field(&example, "message");
        if text(message, "t") != "req" {
            let ignored = parse(message.compact().as_bytes());
            assert!(matches!(ignored, Incoming::Ignored), "电脑不收答复和事件");
            continue;
        }
        let Incoming::Request(id, op) = parse(message.compact().as_bytes()) else {
            panic!("读不懂：{example:?}");
        };
        assert_eq!(id, text(message, "id"));
        match op {
            Ok(_) => assert_ne!(text(message, "op"), "future.op"),
            Err(why) => {
                assert_eq!(text(message, "op"), "future.op", "{why:?}");
                assert_eq!(why.code, Code::UnknownOp);
            }
        }
    }
}

#[test]
fn unknown_fields_are_ignored_and_broken_requests_are_not_fatal() {
    let request = |json: &str| match parse(json.as_bytes()) {
        Incoming::Request(_, op) => Some(op.map_err(|why| why.code)),
        _ => None,
    };
    let known = r#"{"t":"req","id":"1","op":"ping","new":[1],"args":{"later":{}}}"#;
    assert!(matches!(request(known), Some(Ok(_))));
    for bad in [
        r#"{"t":"req","id":"1"}"#,
        r#"{"t":"req","id":"1","op":"hello","args":{"protocol":1.5}}"#,
        r#"{"t":"req","id":"1","op":"hello","args":{"protocol":-1}}"#,
        r#"{"t":"req","id":"1","op":"hello","args":[]}"#,
        r#"{"t":"req","id":"1","op":"session.open"}"#,
        r#"{"t":"req","id":"1","op":"desktop.update","args":{"action":"restart","target":""}}"#,
        r#"{"t":"req","id":"1","op":"desktop.update","args":{"action":"force","target":"1"}}"#,
        r#"{"t":"req","id":"1","op":"message.send","args":{"session":"s","text":" ","when":"now"}}"#,
        r#"{"t":"req","id":"1","op":"message.send","args":{"session":"s","text":"x","when":"soon"}}"#,
        r#"{"t":"req","id":"1","op":"message.send","args":{"session":"s","text":"x","when":"now","images":"a"}}"#,
        r#"{"t":"req","id":"1","op":"message.send","args":{"session":"s","text":"x","when":"now","images":["a","a"]}}"#,
        r#"{"t":"req","id":"1","op":"message.send","args":{"session":"s","text":"x","when":"now","images":["1","2","3","4","5","6","7"]}}"#,
        r#"{"t":"req","id":"1","op":"image.put","args":{"image":"","size":1,"at":0,"data":""}}"#,
        r#"{"t":"req","id":"1","op":"image.put","args":{"image":"a","size":1,"at":0,"data":"%"}}"#,
        r#"{"t":"req","id":"1","op":"model.set","args":{"session":"s"}}"#,
        r#"{"t":"req","id":"1","op":"model.set","args":{"session":"s","model":1}}"#,
        r#"{"t":"req","id":"1","op":"session.start","args":{"project":"p","agent":"claude","text":" "}}"#,
        r#"{"t":"req","id":"1","op":"session.start","args":{"project":"p","agent":"claude","text":"x","worktree":true,"issue":{"mark":"m"}}}"#,
        r#"{"t":"req","id":"1","op":"session.start","args":{"project":"p","agent":"claude","text":"x","worktree":true,"issue":"m"}}"#,
        r#"{"t":"req","id":"1","op":"issue.list","args":{"project":"p","repo":1}}"#,
        r#"{"t":"req","id":"1","op":"issue.list","args":{"project":"p","search":1}}"#,
        r#"{"t":"req","id":"1","op":"issue.get","args":{"project":"p"}}"#,
        r#"{"t":"req","id":"1","op":"session.fork","args":{"session":"s","gen":"g"}}"#,
        r#"{"t":"req","id":"1","op":"session.fork","args":{"session":"s","entry":"e1"}}"#,
        r#"{"t":"req","id":"1","op":"session.pin","args":{"session":"s"}}"#,
        r#"{"t":"req","id":"1","op":"session.delete","args":{"session":"s"}}"#,
        r#"{"t":"req","id":"1","op":"changes.list","args":{}}"#,
        r#"{"t":"req","id":"1","op":"task.output","args":{"session":"s"}}"#,
        r#"{"t":"req","id":"1","op":"task.output","args":{"session":"s","task":"1","mark":1}}"#,
        r#"{"t":"req","id":"1","op":"task.stop","args":{"session":"s"}}"#,
        r#"{"t":"req","id":"1","op":"changes.diff","args":{"session":"s"}}"#,
        r#"{"t":"req","id":"1","op":"file.read","args":{"session":"s","path":""}}"#,
        r#"{"t":"req","id":"1","op":"session.archive","args":{"session":"s"}}"#,
        r#"{"t":"req","id":"1","op":"session.archive","args":{"session":"s","warned":null}}"#,
        r#"{"t":"req","id":"1","op":"session.delete","args":{"session":"s","forever":false}}"#,
        r#"{"t":"req","id":"1","op":"session.archive","args":{"session":"s","warned":1}}"#,
        r#"{"t":"req","id":"1","op":"pull.create","args":{"session":"s","mark":"m","title":"t","body":"b","base":"main"}}"#,
        r#"{"t":"req","id":"1","op":"pull.hand","args":{"session":"s","mark":"m","what":"secrets"}}"#,
        r#"{"t":"req","id":"1","op":"session.revert","args":{"session":"s","entry":"e1"}}"#,
        r#"{"t":"req","id":"1","op":"tree.remove","args":{"session":"s","mark":"m"}}"#,
        r#"{"t":"req","id":"1","op":"archive.delete","args":{"record":"claude:1","forever":1}}"#,
        r#"{"t":"req","id":"1","op":"transfer.text","args":{"item":"a","text":"x"}}"#,
        r#"{"t":"req","id":"1","op":"transfer.text","args":{"item":"","to":{"kind":"computer"},"text":"x"}}"#,
        r#"{"t":"req","id":"1","op":"transfer.text","args":{"item":"a","to":{"kind":"device"},"text":"x"}}"#,
        r#"{"t":"req","id":"1","op":"transfer.text","args":{"item":"a","to":{"kind":"cloud"},"text":"x"}}"#,
        r#"{"t":"req","id":"1","op":"transfer.offer","args":{"item":"a","to":{"kind":"computer"},"name":"a","size":1,"sha256":"AB"}}"#,
        r#"{"t":"req","id":"1","op":"transfer.offer","args":{"item":"a","to":{"kind":"computer"},"name":"a","size":-1,"sha256":"2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"}}"#,
        r#"{"t":"req","id":"1","op":"transfer.get","args":{"item":"a"}}"#,
        r#"{"t":"req","id":"1","op":"transfer.finish","args":{"item":"a","why":1}}"#,
        r#"{"t":"req","id":"1","op":"transfer.list","args":{"peer":"computer"}}"#,
        r#"{"t":"req","id":"1","op":"media.get","args":{"session":"s","gen":"g","entry":"e1","image":"a"}}"#,
        r#"{"t":"req","id":"1","op":"media.get","args":{"session":"s","gen":"g","entry":"e1","image":"a","size":"huge"}}"#,
        r#"{"t":"req","id":"1","op":"media.get","args":{"session":"s","gen":"g","entry":"e1","image":"","size":"full"}}"#,
    ] {
        assert!(matches!(request(bad), Some(Err(Code::BadRequest))), "{bad}");
    }
    for ignored in ["{}", "[]", "1", r#"{"t":"req","id":"","op":"ping"}"#] {
        assert!(
            matches!(parse(ignored.as_bytes()), Incoming::Ignored),
            "{ignored}"
        );
    }
    let long = format!(r#"{{"t":"req","id":"{}","op":"ping"}}"#, "x".repeat(200));
    assert!(matches!(parse(long.as_bytes()), Incoming::Ignored));
    for garbage in [&b"\xff"[..], b"", b"{", b"{} {}"] {
        assert!(matches!(parse(garbage), Incoming::Garbage));
    }
}

#[test]
fn what_the_computer_writes_looks_like_the_examples() {
    let json = |text: &str| Json::parse(text).unwrap();
    let (mut sessions, mut entries, mut errors) = (0, 0, 0);
    let (mut transfers, mut media) = (0, 0);
    for example in examples() {
        let message = field(&example, "message");
        let data = message.get("data").unwrap_or(&Json::Null);
        let id = text(message, "id");
        // 外层。
        let written = match (text(message, "t"), message.get("error")) {
            ("event", _) => event(text(message, "event"), &data.compact()),
            ("res", None) => success(id, &data.compact()),
            ("res", Some(error)) => {
                errors += 1;
                let name = text(error, "code");
                let code = Code::ALL.into_iter().find(|c| c.name() == name).unwrap();
                failure(id, &Failure::new(code, text(error, "message")))
            }
            _ => continue,
        };
        if text(message.get("error").unwrap_or(&Json::Null), "code") != "unsupported_version" {
            assert_eq!(json(&written), *message);
        }
        // 剩下的额度。
        if (data.get("agents").and_then(Json::as_array))
            .is_some_and(|all| all.iter().any(|one| one.get("windows").is_some()))
        {
            let quotas: Vec<Quota> = items(data, "agents").iter().map(read_quota).collect();
            assert_eq!(json(&crate::brief::quotas_json(&quotas)), *data);
            continue;
        }
        if data.get("more").is_some() && data.get("messages").is_some() {
            let preview = crate::ArchivePreview {
                messages: items(data, "messages")
                    .iter()
                    .map(|m| (text(m, "role") == "user", owned(m, "text")))
                    .collect(),
                more: flag(data, "more"),
            };
            assert_eq!(json(&preview.json()), *data);
            continue;
        }
        // 已归档的，没有会话编号。
        let is_archive = data.get("more").is_some() && data.get("sessions").is_some();
        if is_archive {
            assert_eq!(json(&read_archive(data).json()), *data);
            continue;
        }
        if let Some(written) = rewrite_transfers(data) {
            assert_eq!(json(&written), *data);
            transfers += 1;
            continue;
        }
        if let Some(written) = rewrite_media(data) {
            assert_eq!(json(&written), *data);
            media += 1;
            continue;
        }
        if let Some(limits) = data.get("transfer") {
            assert_eq!(json(&crate::transfer::greeting()), *limits);
        }
        if let Some(written) = rewrite_issues(data) {
            assert_eq!(json(&written), *data);
            continue;
        }
        if let Some(written) = rewrite_finish(data) {
            let mut written = json(&written);
            if data.get("more_checks").is_some()
                && let Json::Object(fields) = &mut written
            {
                fields.insert("checks".to_owned(), field(data, "checks").clone());
            }
            assert_eq!(written, without_cut(data));
            continue;
        }
        if let Some(written) = rewrite_progress(data) {
            assert_eq!(json(&written), *data);
            continue;
        }
        if let Some(written) = rewrite_files(data) {
            // 示例没有那么长，截断的写不出 `cut`。
            assert_eq!(json(&written), *data);
            continue;
        }
        // 会话和卡片。
        for one in items(data, "sessions").iter().chain(items(data, "changed")) {
            let published = Published::new(read_session(one), 1, "");
            let written = json(&published.json(flag(one, "muted"), true));
            if !from_the_future(one) {
                assert_eq!(written, without_cut(one));
                sessions += 1;
            }
        }
        // 新建和换模型的选项。
        if data.get("models").is_some() {
            assert_eq!(json(&read_options(data).json()), *data);
        }
        if data.get("agents").is_some() {
            assert_eq!(json(&read_start(data).json()), *data);
        }
        if data.get("folders").is_some() {
            assert_eq!(json(&read_folders(data).json()), *data);
        }
        // 条目。
        let single = data.get("entry").into_iter();
        for one in items(data, "entries").iter().chain(single) {
            struct One<'a>(Entry<'a>, usize);
            impl Conversation for One<'_> {
                fn len(&self) -> usize {
                    self.1 + 1
                }
                fn stamp(&self, at: usize) -> u64 {
                    at as u64 + 1
                }
                fn entry(&self, _: usize) -> Entry<'_> {
                    self.0.clone()
                }
            }
            let at = number(one, "at").unwrap() as usize;
            let entry = read_entry(one);
            let mut mirror = Mirror::new(String::new());
            mirror.sync(&One(entry.clone(), at), String::new);
            let Json::Object(mut written) = json(&mirror.full(at, &entry)) else {
                panic!("应该是对象");
            };
            // 这里的 `rev` 是临时的。
            written.insert("rev".to_owned(), one.get("rev").unwrap().clone());
            if !from_the_future(one) {
                assert_eq!(Json::Object(written), without_cut(one));
                entries += 1;
            }
        }
    }
    assert!(sessions > 5 && entries > 5 && errors > 5, "示例没读到");
    assert!(transfers > 5 && media == 2, "示例没读到");
}

/// 用固定的密钥握手，再各发一条，写成示例。
fn noise_example() -> String {
    let key = |from: u8| -> [u8; 32] { std::array::from_fn(|n| from + n as u8) };
    let hex = |bytes: &[u8]| HEXLOWER.encode(bytes);
    let app = Identity::from_private(&key(0)).unwrap();
    let computer = Identity::from_private(&key(32)).unwrap();
    let (app_once, computer_once) = (key(64), key(96));

    let mut initiator = (builder().unwrap().local_private_key(app.private()))
        .and_then(|b| b.remote_public_key(&computer.public))
        .and_then(|b| {
            b.fixed_ephemeral_key_for_testing_only(&app_once)
                .build_initiator()
        })
        .unwrap();
    let responder = (builder().unwrap().local_private_key(computer.private()))
        .and_then(|b| {
            b.fixed_ephemeral_key_for_testing_only(&computer_once)
                .build_responder()
        })
        .unwrap();
    let mut first = vec![0; 1024];
    let len = initiator.write_message(&[], &mut first).unwrap();
    first.truncate(len);
    let (second, mut theirs, remote) = respond_with(responder, &first).unwrap();
    assert_eq!(remote, app.public);
    initiator.read_message(&second, &mut [0; 1024]).unwrap();
    let hash = hex(initiator.get_handshake_hash());
    let mut mine = Channel::new(initiator).unwrap();

    // 第三段从汉字的中间开始：要拼完再按 UTF-8 解。
    let hello = r#"{"t":"req","id":"1","op":"hello","args":{"protocol":1,"app":"0.1.0"}}"#;
    let ping = r#"{"t":"req","id":"2","op":"ping","args":{"note":"分段"}}"#;
    let pong = r#"{"t":"res","id":"2","ok":true,"data":{}}"#;
    let event = r#"{"t":"event","event":"access","data":{"access":"operate"}}"#;
    let mut messages = Vec::new();
    for (from, json, most) in [
        ("app", hello, 1000),
        ("app", ping, 25),
        ("computer", pong, 1000),
        ("computer", event, 20),
    ] {
        let (sender, receiver) = match from {
            "app" => (&mut mine, &mut theirs),
            _ => (&mut theirs, &mut mine),
        };
        let (mut segments, mut next, mut whole) = (Vec::new(), Some(0), None);
        while let Some(at) = next {
            let (sealed, more) = sender.seal_some(json.as_bytes(), at, most).unwrap();
            assert_eq!(whole, None);
            whole = receiver.open(&sealed, 4096).unwrap();
            segments.push(hex(&sealed));
            next = more;
        }
        assert_eq!(whole.as_deref(), Some(json.as_bytes()));
        let message = Object::new()
            .text("from", from)
            .text("json", json)
            .texts("segments", segments.iter().map(String::as_str));
        messages.push(message.done());
    }

    let side = |who: &Identity, once: &[u8]| {
        Object::new()
            .text("private", &hex(who.private()))
            .text("public", &hex(&who.public))
            .text("ephemeral_private", &hex(once))
            .done()
    };
    let example = Object::new()
        .text("pattern", PATTERN)
        .text("prologue", std::str::from_utf8(PROLOGUE).unwrap())
        .raw("app", &side(&app, &app_once))
        .raw("computer", &side(&computer, &computer_once))
        .texts(
            "handshake",
            [hex(&first), hex(&second)].iter().map(|s| &**s),
        )
        .text("handshake_hash", &hash)
        .list("messages", messages)
        .done();
    Json::parse(&example).unwrap().write(0) + "\n"
}

/// 改了格式以后，设 `WINC_WRITE_EXAMPLES=1` 运行这个测试，重新生成示例。
#[test]
fn noise_example_is_current() {
    let now = noise_example();
    if std::env::var_os("WINC_WRITE_EXAMPLES").is_some() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/protocol/examples/noise.json");
        std::fs::write(path, now).unwrap();
        return;
    }
    // Windows 上检出时可能换成 CRLF。
    assert_eq!(NOISE.replace("\r\n", "\n"), now);
}

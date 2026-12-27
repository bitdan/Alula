//! 换 Agent 继续：把一个 Agent 的会话写成另一个 Agent 自己的新会话文件，再用它自己的续聊打开。
//!
//! Claude Code 的会话在 `<配置目录>/projects/<工作目录>/<uuid>.jsonl`，每行一条消息，用
//! `parentUuid` 串成一条链；Codex 的在 `<CODEX_HOME>/sessions/YYYY/MM/DD/rollout-<时间>-<uuid>.jsonl`，
//! 第一行 `session_meta`，之后每行一个 `response_item`。
//!
//! 先读成与 Agent 无关的 [`Item`]，再按对方的格式写出新文件，源文件只读。带过去的：双方说的话、
//! 用户贴的图片、shell 命令和它的输出（写成对方自己的命令工具：Claude 的 `Bash`、Codex 的
//! `exec_command`，对方能照常理解）；其他工具的调用和结果写成 Agent 说的一段话（对方没有同名的
//! 工具）。带不过去的：思考过程（Claude 的有签名、Codex 的是加密的，对方都读不了）。
//!
//! 写出的会话不指定模型：对方续上时用它自己的设置。

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use winc_config::Json;

use crate::chat::Backend;

mod file;
mod summary;
pub use file::handoff_file;
pub use summary::summary_request;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// 测试里的 Codex 主目录；没设时照旧读环境。
    static TEST_HOME: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// 测试里把 Claude、Codex 的会话目录指到临时目录（`None` 时恢复按环境找），不碰用户真实的
/// `~/.claude`、`~/.codex`。
#[cfg(any(test, feature = "test-support"))]
pub fn use_homes_for_test(claude: Option<PathBuf>, codex: Option<PathBuf>) {
    crate::lock::use_config_dir_for_test(claude);
    TEST_HOME.with(|d| *d.borrow_mut() = codex);
}

/// 把读回来的历史（[`crate::chat::Past`]）转成 [`Item`]；思考过程不在 `Past` 里，自然不带。
pub fn items_from_past(past: &[crate::chat::Past]) -> Vec<Item> {
    use crate::chat::{Past, ToolAction};
    let mut items = Vec::new();
    for entry in past {
        match entry {
            Past::User(text) => items.push(Item::User {
                text: text.clone(),
                images: Vec::new(),
            }),
            Past::Assistant(text) | Past::Proposal { text, .. } => {
                items.push(Item::Assistant(text.clone()));
            }
            Past::Tool {
                action: ToolAction::Command(command),
                outcome,
            } => items.push(Item::Call(Call {
                name: "Bash".into(),
                shell: command.clone(),
                // 失败的命令也可能报 completed：退出码非 0 同样算出错。
                result: Some((
                    outcome.output.clone(),
                    outcome.status != "completed" || outcome.exit.is_some_and(|code| code != 0),
                )),
                ..Call::default()
            })),
            Past::Tool { action, outcome } => {
                let name = match action {
                    ToolAction::Dynamic(title) => title.clone(),
                    other => format!("{other:?}"),
                };
                items.push(Item::Call(Call {
                    name,
                    result: Some((outcome.output.clone(), outcome.status != "completed")),
                    ..Call::default()
                }));
            }
            Past::Step { text, ok, output } => items.push(Item::Call(Call {
                name: text.clone(),
                result: Some((output.clone(), !ok)),
                ..Call::default()
            })),
            Past::Files(changes) => {
                let said = (changes.iter())
                    .map(|c| format!("[{}] {}", c.kind, c.path))
                    .collect::<Vec<_>>()
                    .join("\n");
                items.push(Item::Assistant(said));
            }
            Past::Turn(_) | Past::Ended(_) | Past::Review { .. } | Past::Pictures(_) => {}
        }
    }
    items
}

/// 会话里的一件事，不属于哪个 Agent 的格式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// 用户说的话和贴的图片（`data:` 地址）。
    User {
        /// 说的话。
        text: String,
        /// 贴的图片（`data:` 地址）。
        images: Vec<String>,
    },
    /// Agent 说的话。
    Assistant(String),
    /// 一次工具调用和它的结果。
    Call(Call),
}

/// 一次工具调用。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Call {
    /// 工具名。
    pub name: String,
    /// 参数（JSON 文本）。
    pub input: String,
    /// 跑的 shell 命令；不是命令工具时为空。
    pub shell: String,
    /// 命令在哪个目录跑；没说时为空。
    pub workdir: String,
    /// 结果和是否出错；没有记下结果时为 `None`。
    pub result: Option<(String, bool)>,
    /// 用来把结果配到调用上的编号。
    id: String,
}

/// 一个工具结果最多带过去这么多字节，多的截掉。
const RESULT_MAX: usize = 64 * 1024;

/// 换好的会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    /// 新会话的编号：交给对方续上。
    pub id: String,
    /// 新会话文件。
    pub path: PathBuf,
    /// 在终端里续上它的命令。
    pub command: String,
}

/// 把 Claude 或 Codex 的会话 `id`（目录 `cwd` 下的）写成另一方的新会话，只读本地文件。
/// Antigravity 的来源要先用 [`crate::sessions::conversation`] 读出对话，再交给 [`write_items`]。
///
/// # Errors
///
/// 读写会话文件失败时。
pub fn carry(from: Backend, id: &str, cwd: &Path, to: Backend) -> Result<Carried, String> {
    if from == to {
        return Err(format!("already a {} session", to.name()));
    }
    write_items(&read(from, id, cwd)?, cwd, to)
}

/// 读出 Claude 或 Codex 的会话 `id`（目录 `cwd` 下的），只读本地文件。Antigravity 的用
/// [`crate::sessions::conversation`]。
///
/// # Errors
///
/// 找不到或读不出会话文件时。
pub fn read(from: Backend, id: &str, cwd: &Path) -> Result<Vec<Item>, String> {
    match from {
        Backend::Antigravity => Err(from.name().into()),
        Backend::Claude => {
            let path = claude_session_path(cwd, id).ok_or("no Claude Code config folder")?;
            claude_items(&path).map_err(|e| e.to_string())
        }
        Backend::Codex => {
            let path = codex_session_path(id).ok_or("the Codex session file was not found")?;
            codex_items(&path).map_err(|e| e.to_string())
        }
    }
}

/// 把已读出的对话写成 `to` 在目录 `cwd` 的新会话。只写新文件，不碰来源。
///
/// # Errors
///
/// 读写会话文件失败时。
pub fn write_items(items: &[Item], cwd: &Path, to: Backend) -> Result<Carried, String> {
    let items = pair(items.to_vec());
    if !items.iter().any(|i| matches!(i, Item::User { .. })) {
        return Err("nothing was asked in this session".into());
    }
    let now = now_ms();
    let carried = match to {
        Backend::Antigravity => return Err(to.name().into()),
        Backend::Claude => {
            let dir = crate::claude::project_dir(cwd).ok_or("no Claude Code config folder")?;
            write_claude(&dir, cwd, &items, now, &newest_claude_version(&dir))
        }
        Backend::Codex => {
            let home = codex_home().ok_or("no Codex home folder")?;
            write_codex(&home, cwd, &items, now)
        }
    }
    .map_err(|e| e.to_string())?;
    Ok(carried)
}

// ---- 读 Claude Code

/// Claude Code 会话 `id` 的文件。
fn claude_session_path(cwd: &Path, id: &str) -> Option<PathBuf> {
    Some(crate::claude::project_dir(cwd)?.join(format!("{id}.jsonl")))
}

/// 读 Claude Code 的会话：沿最后一条消息的 `parentUuid` 往回走，得到当前这条分支（回退或重试
/// 过的旁支不要）；子代理的（`isSidechain`）和元数据行不要。
///
/// # Errors
///
/// 读写会话文件失败时。
pub fn claude_items(path: &Path) -> std::io::Result<Vec<Item>> {
    let mut nodes: std::collections::HashMap<String, (String, Option<Json>)> = Default::default();
    let mut leaf = String::new();
    for line in BufReader::new(std::fs::File::open(path)?).lines() {
        let Some(line) = Json::parse(&line?) else {
            continue;
        };
        let uuid = text(&line, "uuid").to_owned();
        if uuid.is_empty() {
            continue;
        }
        let parent = text(&line, "parentUuid").to_owned();
        let kind = text(&line, "type");
        let said = (kind == "user" || kind == "assistant")
            && line.get("isSidechain").and_then(Json::as_bool) != Some(true);
        if said {
            leaf.clone_from(&uuid);
        }
        nodes.insert(uuid, (parent, said.then_some(line)));
    }
    let mut chain = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut at = leaf;
    while !at.is_empty() && seen.insert(at.clone()) {
        let Some((parent, line)) = nodes.remove(&at) else {
            break;
        };
        if let Some(line) = line {
            chain.push(line);
        }
        at = parent;
    }
    let mut items = Vec::new();
    for line in chain.into_iter().rev() {
        if line.get("isMeta").and_then(Json::as_bool) == Some(true) {
            continue;
        }
        claude_line(&line, &mut items);
    }
    Ok(items)
}

fn claude_line(line: &Json, items: &mut Vec<Item>) {
    let user = text(line, "type") == "user";
    let Some(content) = line.get("message").and_then(|m| m.get("content")) else {
        return;
    };
    if let Some(said) = content.as_str() {
        let said = if user {
            crate::claude::without_lead_note(said)
        } else {
            said
        };
        match user {
            true if !claude_own_words(said) => items.push(Item::User {
                text: said.to_owned(),
                images: Vec::new(),
            }),
            true => {}
            false if !said.trim().is_empty() => items.push(Item::Assistant(said.to_owned())),
            false => {}
        }
        return;
    }
    let Some(blocks) = content.as_array() else {
        return;
    };
    let mut words = Vec::new();
    let mut images = Vec::new();
    let mut rest = Vec::new();
    for block in blocks {
        match text(block, "type") {
            "text" if user => {
                let said = crate::claude::without_lead_note(text(block, "text"));
                if !claude_own_words(said) {
                    words.push(said.to_owned());
                }
            }
            "text" if !text(block, "text").trim().is_empty() => {
                rest.push(Item::Assistant(text(block, "text").to_owned()));
            }
            "image" if user => {
                let source = block.get("source").unwrap_or(&Json::Null);
                if text(source, "type") == "base64" && !text(source, "data").is_empty() {
                    images.push(format!(
                        "data:{};base64,{}",
                        text(source, "media_type"),
                        text(source, "data")
                    ));
                }
            }
            "tool_use" => {
                let input = block.get("input").unwrap_or(&Json::Null);
                let shell = match text(block, "name") {
                    "Bash" | "PowerShell" => text(input, "command").to_owned(),
                    _ => String::new(),
                };
                rest.push(Item::Call(Call {
                    name: text(block, "name").to_owned(),
                    input: input.compact(),
                    shell,
                    id: text(block, "id").to_owned(),
                    ..Call::default()
                }));
            }
            "tool_result" => {
                let error = block.get("is_error").and_then(Json::as_bool) == Some(true);
                rest.push(Item::Call(Call {
                    id: text(block, "tool_use_id").to_owned(),
                    result: Some((result_text(block.get("content")), error)),
                    name: RESULT.into(),
                    ..Call::default()
                }));
            }
            // 思考过程不带：见模块说明。
            _ => {}
        }
    }
    if user && (!words.is_empty() || !images.is_empty()) {
        items.push(Item::User {
            text: words.join("\n\n"),
            images,
        });
    }
    items.extend(rest);
}

/// Claude Code 自己写进用户消息的东西：斜杠命令和它的输出、提醒。
fn claude_own_words(text: &str) -> bool {
    let t = text.trim();
    t.is_empty()
        || [
            "<command-name>",
            "<command-message>",
            "<command-args>",
            "<local-command-",
            "<system-reminder>",
            "Caveat: The messages below were generated",
        ]
        .iter()
        .any(|p| t.starts_with(p))
}

/// 工具结果的文字：字符串，或者一串块里的文字块。
fn result_text(content: Option<&Json>) -> String {
    match content {
        Some(Json::String(s)) => s.clone(),
        Some(Json::Array(parts)) => parts
            .iter()
            .filter(|p| text(p, "type") == "text")
            .map(|p| text(p, "text"))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

// ---- 读 Codex

/// `CODEX_HOME`，没设置时为 `~/.codex`。
fn codex_home() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(dir) = TEST_HOME.with(|d| d.borrow().clone()) {
        return Some(dir);
    }
    if let Some(dir) = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = match cfg!(windows) {
        true => std::env::var_os("USERPROFILE"),
        false => std::env::var_os("HOME"),
    };
    Some(PathBuf::from(home.filter(|h| !h.is_empty())?).join(".codex"))
}

/// Codex 会话 `id` 的文件：`sessions` 下文件名以 `-<id>.jsonl` 结尾的那个。
fn codex_session_path(id: &str) -> Option<PathBuf> {
    let suffix = format!("-{id}.jsonl");
    rollouts(&codex_home()?.join("sessions"))
        .into_iter()
        .find(|p| p.to_string_lossy().ends_with(&suffix))
}

/// `dir` 下所有 rollout 文件，新的（文件名大的）在前。
fn rollouts(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if (path.file_name().map(|n| n.to_string_lossy()))
                .is_some_and(|n| n.starts_with("rollout-") && n.ends_with(".jsonl"))
            {
                out.push(path);
            }
        }
    }
    out.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    out
}

/// 读 Codex 的会话：按顺序取 `response_item`。压缩过的会话从最后一次压缩保留的历史开始。
///
/// # Errors
///
/// 读写会话文件失败时。
pub fn codex_items(path: &Path) -> std::io::Result<Vec<Item>> {
    let mut items = Vec::new();
    for line in BufReader::new(std::fs::File::open(path)?).lines() {
        let Some(line) = Json::parse(&line?) else {
            continue;
        };
        let payload = line.get("payload").unwrap_or(&Json::Null);
        match text(&line, "type") {
            "response_item" => codex_item(payload, &mut items),
            "compacted" => {
                if let Some(kept) = payload.get("replacement_history").and_then(Json::as_array) {
                    items.clear();
                    for item in kept {
                        codex_item(item, &mut items);
                    }
                } else if !text(payload, "message").is_empty() {
                    items.retain(|i| matches!(i, Item::User { .. }));
                    items.push(Item::User {
                        text: text(payload, "message").to_owned(),
                        images: Vec::new(),
                    });
                }
            }
            _ => {}
        }
    }
    Ok(items)
}

fn codex_item(p: &Json, items: &mut Vec<Item>) {
    match text(p, "type") {
        "message" => {
            let mut words = Vec::new();
            let mut images = Vec::new();
            for part in p.get("content").and_then(Json::as_array).unwrap_or(&[]) {
                match text(part, "type") {
                    "input_text" | "output_text" | "text" if !codex_wrap(text(part, "text")) => {
                        words.push(text(part, "text"));
                    }
                    "input_image" if text(part, "image_url").starts_with("data:") => {
                        images.push(text(part, "image_url").to_owned());
                    }
                    _ => {}
                }
            }
            let said = words.join("\n");
            match text(p, "role") {
                "user" if codex_own_words(&said) && images.is_empty() => {}
                "user" => items.push(Item::User {
                    text: if codex_own_words(&said) {
                        String::new()
                    } else {
                        said
                    },
                    images,
                }),
                "assistant" if !said.trim().is_empty() => items.push(Item::Assistant(said)),
                _ => {}
            }
        }
        "function_call" => {
            let arguments = text(p, "arguments");
            let args = Json::parse(arguments).unwrap_or(Json::Null);
            let shell = match text(p, "name") {
                "exec_command" => text(&args, "cmd").to_owned(),
                "shell_command" => text(&args, "command").to_owned(),
                "shell" | "container.exec" => args
                    .get("command")
                    .and_then(Json::as_array)
                    .map(|argv| shell_line(argv.iter().filter_map(Json::as_str)))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            items.push(Item::Call(Call {
                name: text(p, "name").to_owned(),
                input: arguments.to_owned(),
                shell,
                workdir: text(&args, "workdir").to_owned(),
                id: text(p, "call_id").to_owned(),
                result: None,
            }));
        }
        "custom_tool_call" => items.push(Item::Call(Call {
            name: text(p, "name").to_owned(),
            input: text(p, "input").to_owned(),
            id: text(p, "call_id").to_owned(),
            ..Call::default()
        })),
        "local_shell_call" => {
            let action = p.get("action").unwrap_or(&Json::Null);
            let argv: Vec<&str> = (action.get("command").and_then(Json::as_array))
                .unwrap_or(&[])
                .iter()
                .filter_map(Json::as_str)
                .collect();
            items.push(Item::Call(Call {
                name: "shell".into(),
                input: argv.join(" "),
                shell: shell_line(argv.iter().copied()),
                workdir: text(action, "working_directory").to_owned(),
                id: text(p, "call_id").to_owned(),
                result: None,
            }));
        }
        "function_call_output" | "custom_tool_call_output" => {
            let output = match p.get("output") {
                Some(Json::String(s)) => s.clone(),
                Some(Json::Object(_)) => {
                    text(p.get("output").unwrap_or(&Json::Null), "content").to_owned()
                }
                Some(other) => result_text(Some(other)),
                None => String::new(),
            };
            items.push(Item::Call(Call {
                id: text(p, "call_id").to_owned(),
                result: Some((output, false)),
                name: RESULT.into(),
                ..Call::default()
            }));
        }
        // 思考过程不带：见模块说明。
        _ => {}
    }
}

/// Codex 自己写进用户消息的上下文：工作目录、AGENTS.md、技能、打断的说明等，都以它自己的标签开头。
fn codex_own_words(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.starts_with("# AGENTS.md") {
        return true;
    }
    let Some(tag) = t.strip_prefix('<') else {
        return false;
    };
    let tag = tag.split(['>', ' ', '\n']).next().unwrap_or("");
    [
        "environment_context",
        "user_instructions",
        "skill",
        "user_shell_command",
        "turn_aborted",
        "subagent_notification",
        "agent_message_board_notification",
        "in-app-browser-context",
        "external_codex_apps_open_page",
        "permissions",
        "collaboration_mode",
    ]
    .contains(&tag)
}

/// Codex 包在附件图片两边的文字：`<image name=[Image #1]>` 和 `</image>`。
fn codex_wrap(t: &str) -> bool {
    t == "</image>"
        || t == "</audio>"
        || ((t.starts_with("<image name=") || t.starts_with("<audio name="))
            && t.ends_with('>')
            && !t.contains('\n'))
}

/// 命令的 argv 写成一行：`bash -lc <脚本>` 取脚本，否则带空格等的参数加引号。
fn shell_line<'a>(argv: impl Iterator<Item = &'a str>) -> String {
    let argv: Vec<&str> = argv.collect();
    if argv.len() == 3 && matches!(argv[1], "-lc" | "-c") {
        return argv[2].to_owned();
    }
    argv.iter()
        .map(|a| {
            if a.is_empty() || a.contains([' ', '\t', '\n', '\'', '"', '$', '`', '|', '&', ';']) {
                format!("'{}'", a.replace('\'', r"'\''"))
            } else {
                (*a).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- 配对

/// 读的时候结果是单独一项（名字是这个）；配好后放到调用上。
const RESULT: &str = "\u{0}result";

/// 把每个结果放到它的调用上（按编号），结果本身不再单独占一项。
fn pair(items: Vec<Item>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    let mut at = std::collections::HashMap::new();
    for item in items {
        match item {
            Item::Call(call) if call.name == RESULT => {
                if let Some(&i) = at.get(&call.id)
                    && let Some(Item::Call(open)) = out.get_mut(i)
                    && open.result.is_none()
                {
                    open.result = call.result.map(|(s, e)| (cut(s), e));
                }
            }
            Item::Call(call) => {
                if !call.id.is_empty() {
                    at.insert(call.id.clone(), out.len());
                }
                out.push(Item::Call(call));
            }
            other => out.push(other),
        }
    }
    out
}

fn cut(mut s: String) -> String {
    if s.len() > RESULT_MAX {
        let mut end = RESULT_MAX;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
        s.push_str("\n[…]");
    }
    s
}

impl Call {
    /// 只为改文件：编辑工具，或者 Codex 的补丁（直接交给工具或写在命令里）。
    fn edits_files(&self) -> bool {
        matches!(
            self.name.as_str(),
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch"
        ) || self.input.contains("*** Begin Patch")
            || self.shell.contains("*** Begin Patch")
    }

    /// 对方没有这个工具时，写成 Agent 说的一段话。
    fn note(&self) -> String {
        let mut out = format!("[{}]\n", self.name);
        if !self.input.trim().is_empty() {
            out.push_str(&fence(&self.input));
        }
        if let Some((result, error)) = &self.result {
            out.push_str(if *error {
                "\n[error]\n"
            } else {
                "\n[result]\n"
            });
            out.push_str(&fence(result));
        }
        out
    }

    fn output(&self) -> &str {
        self.result
            .as_ref()
            .map_or("[no output was recorded]", |r| r.0.as_str())
    }
}

/// 放进代码块，围栏比文字里最长的反引号串还长。
fn fence(s: &str) -> String {
    let mut f = "```".to_owned();
    while s.contains(&f) {
        f.push('`');
    }
    format!("{f}\n{}\n{f}\n", s.trim_end_matches('\n'))
}

// ---- 写

fn obj<const N: usize>(pairs: [(&str, Json); N]) -> Json {
    Json::object(pairs)
}

fn s(text: impl Into<String>) -> Json {
    Json::String(text.into())
}

/// 写一个新文件：先写临时文件再改名，文件已经在时不覆盖。
fn write_new(path: &Path, lines: &[Json]) -> std::io::Result<()> {
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    if path.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} is there already", path.display()),
        ));
    }
    let tmp = dir.join(format!(
        ".{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    let written = (|| {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        for line in lines {
            file.write_all(line.compact().as_bytes())?;
            file.write_all(b"\n")?;
        }
        file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// 一行一行写 Claude Code 的会话。
struct ClaudeLines {
    id: String,
    cwd: String,
    version: String,
    stamp: Json,
    parent: Json,
    /// 正在写的那条 Agent 消息的编号：同一条回答的几块共用一个。
    message: String,
    lines: Vec<Json>,
}

impl ClaudeLines {
    fn line(&mut self, kind: &str, message: Json, extra: Vec<(&str, Json)>) -> String {
        let uuid = uuid(false);
        let mut l = vec![
            ("parentUuid", self.parent.clone()),
            ("isSidechain", Json::Bool(false)),
            ("type", s(kind)),
            ("message", message),
            ("uuid", s(&uuid)),
            ("timestamp", self.stamp.clone()),
            ("userType", s("external")),
            ("entrypoint", s("cli")),
            ("cwd", s(self.cwd.as_str())),
            ("sessionId", s(self.id.as_str())),
            ("version", s(self.version.as_str())),
        ];
        l.extend(extra);
        self.lines.push(Json::object(l));
        self.parent = s(&uuid);
        uuid
    }

    fn user(&mut self, content: Json, extra: Vec<(&str, Json)>) {
        self.message.clear();
        let message = obj([("role", s("user")), ("content", content)]);
        self.line("user", message, extra);
    }

    fn assistant(&mut self, block: Json, stop: &str) -> String {
        if self.message.is_empty() {
            self.message = format!("msg_{}", hex(12));
        }
        let zero = Json::Number(0.0);
        let message = obj([
            ("id", s(self.message.as_str())),
            ("type", s("message")),
            ("role", s("assistant")),
            ("model", s("<synthetic>")),
            ("content", Json::Array(vec![block])),
            ("stop_reason", s(stop)),
            ("stop_sequence", Json::Null),
            (
                "usage",
                obj([
                    ("input_tokens", zero.clone()),
                    ("output_tokens", zero.clone()),
                    ("cache_creation_input_tokens", zero.clone()),
                    ("cache_read_input_tokens", zero),
                ]),
            ),
        ]);
        self.line("assistant", message, Vec::new())
    }
}

fn text_block(t: &str) -> Json {
    obj([("type", s("text")), ("text", s(t))])
}

/// 写成 Claude Code 在目录 `cwd` 的新会话（放在 `dir` 里）：每行用 `parentUuid` 指向上一行；
/// Agent 的行模型写 `<synthetic>`（Claude Code 自己对「不是模型说的」的写法）。
///
/// # Errors
///
/// 读写会话文件失败时。
pub fn write_claude(
    dir: &Path,
    cwd: &Path,
    items: &[Item],
    now: u64,
    version: &str,
) -> std::io::Result<Carried> {
    let id = uuid(false);
    let path = dir.join(format!("{id}.jsonl"));
    let mut w = ClaudeLines {
        id: id.clone(),
        cwd: cwd.to_string_lossy().into_owned(),
        version: version.to_owned(),
        stamp: s(iso(now)),
        parent: Json::Null,
        message: String::new(),
        lines: Vec::new(),
    };
    for item in items {
        match item {
            Item::User { text, images } => {
                let content = if images.is_empty() {
                    s(text.as_str())
                } else {
                    let mut blocks = Vec::new();
                    if !text.is_empty() {
                        blocks.push(text_block(text));
                    }
                    for (media, data) in images.iter().filter_map(|i| split_data_url(i)) {
                        let source = obj([
                            ("type", s("base64")),
                            ("media_type", s(media)),
                            ("data", s(data)),
                        ]);
                        blocks.push(obj([("type", s("image")), ("source", source)]));
                    }
                    Json::Array(blocks)
                };
                w.user(content, Vec::new());
            }
            Item::Assistant(said) => {
                w.assistant(text_block(said), "end_turn");
            }
            Item::Call(call) if call.shell.is_empty() => {
                w.assistant(text_block(&call.note()), "end_turn");
            }
            Item::Call(call) => {
                let mut command = call.shell.clone();
                if !call.workdir.is_empty() && Path::new(&call.workdir) != cwd {
                    command = format!("cd {} && {command}", quote(&call.workdir));
                }
                let call_id = format!("toolu_{}", hex(12));
                let block = obj([
                    ("type", s("tool_use")),
                    ("id", s(&call_id)),
                    ("name", s("Bash")),
                    ("input", obj([("command", s(command))])),
                ]);
                let by = w.assistant(block, "tool_use");
                let out = call.output();
                let error = call.result.as_ref().is_some_and(|r| r.1);
                let result = obj([
                    ("tool_use_id", s(&call_id)),
                    ("type", s("tool_result")),
                    ("content", s(out)),
                    ("is_error", Json::Bool(error)),
                ]);
                let extra = vec![
                    (
                        "toolUseResult",
                        obj([
                            ("stdout", s(out)),
                            ("stderr", s("")),
                            ("interrupted", Json::Bool(false)),
                            ("isImage", Json::Bool(false)),
                        ]),
                    ),
                    ("sourceToolAssistantUUID", s(by)),
                ];
                w.user(Json::Array(vec![result]), extra);
            }
        }
    }
    write_new(&path, &w.lines)?;
    Ok(Carried {
        command: format!("claude --resume {id}"),
        id,
        path,
    })
}

/// 写成 Codex 在目录 `cwd` 的新会话（放在 `home/sessions/` 下按日期的目录里）。`session_meta`
/// 的服务商和版本照最近一个会话的写，这样 Codex 的会话列表里能找到它；不写 `base_instructions`，
/// Codex 用它自己的。每条提问和回答同时写成 Codex 的事件，续上后的历史从事件里来。
///
/// # Errors
///
/// 读写会话文件失败时。
pub fn write_codex(home: &Path, cwd: &Path, items: &[Item], now: u64) -> std::io::Result<Carried> {
    let id = uuid(true);
    let (date, time) = (date(now), iso(now));
    let (year, rest) = date.split_at(4);
    let (month, day) = (&rest[1..3], &rest[4..6]);
    let file = format!(
        "rollout-{date}T{}-{id}.jsonl",
        time[11..19].replace(':', "-")
    );
    let path = home
        .join("sessions")
        .join(year)
        .join(month)
        .join(day)
        .join(file);
    let (provider, version) = newest_codex_meta(&home.join("sessions"));
    let cwd_text = cwd.to_string_lossy().into_owned();
    let stamp = s(time.as_str());
    let mut lines = vec![obj([
        ("timestamp", stamp.clone()),
        ("type", s("session_meta")),
        (
            "payload",
            obj([
                ("session_id", s(&id)),
                ("id", s(&id)),
                ("timestamp", stamp.clone()),
                ("cwd", s(&cwd_text)),
                ("originator", s("codex_cli_rs")),
                ("cli_version", s(version)),
                ("source", s("cli")),
                ("model_provider", s(provider)),
            ]),
        ),
    ])];
    let add = |kind: &str, payload: Json, lines: &mut Vec<Json>| {
        lines.push(obj([
            ("timestamp", stamp.clone()),
            ("type", s(kind)),
            ("payload", payload),
        ]));
    };
    let say = |said: &str, lines: &mut Vec<Json>| {
        let part = obj([("type", s("output_text")), ("text", s(said))]);
        let message = obj([
            ("type", s("message")),
            ("role", s("assistant")),
            ("content", Json::Array(vec![part])),
        ]);
        add("response_item", message, lines);
        let event = obj([("type", s("agent_message")), ("message", s(said))]);
        add("event_msg", event, lines);
    };
    for item in items {
        match item {
            Item::User { text, images } => {
                let mut content = Vec::new();
                if !text.is_empty() {
                    content.push(obj([("type", s("input_text")), ("text", s(text.as_str()))]));
                }
                let images: Vec<Json> = (images.iter())
                    .filter(|i| split_data_url(i).is_some())
                    .map(|i| s(i.as_str()))
                    .collect();
                for image in &images {
                    content.push(obj([
                        ("type", s("input_image")),
                        ("image_url", image.clone()),
                    ]));
                }
                let message = obj([
                    ("type", s("message")),
                    ("role", s("user")),
                    ("content", Json::Array(content)),
                ]);
                add("response_item", message, &mut lines);
                let event = obj([
                    ("type", s("user_message")),
                    ("message", s(text.as_str())),
                    ("images", Json::Array(images)),
                    ("local_images", Json::Array(Vec::new())),
                    ("text_elements", Json::Array(Vec::new())),
                ]);
                add("event_msg", event, &mut lines);
            }
            Item::Assistant(said) => say(said, &mut lines),
            Item::Call(call) if call.shell.is_empty() => say(&call.note(), &mut lines),
            Item::Call(call) => {
                let call_id = format!("call_{}", hex(12));
                let workdir = match call.workdir.as_str() {
                    "" => cwd_text.as_str(),
                    dir => dir,
                };
                let arguments = obj([("cmd", s(call.shell.as_str())), ("workdir", s(workdir))]);
                let invoke = obj([
                    ("type", s("function_call")),
                    ("name", s("exec_command")),
                    ("arguments", s(arguments.compact())),
                    ("call_id", s(&call_id)),
                ]);
                add("response_item", invoke, &mut lines);
                let output = obj([
                    ("type", s("function_call_output")),
                    ("call_id", s(&call_id)),
                    ("output", s(call.output())),
                ]);
                add("response_item", output, &mut lines);
            }
        }
    }
    write_new(&path, &lines)?;
    Ok(Carried {
        command: format!("codex resume {id}"),
        id,
        path,
    })
}

/// 最近一个 Claude Code 会话写的版本号；没有时用一个够新的。
fn newest_claude_version(dir: &Path) -> String {
    let newest = (std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok))
    .map(|e| e.path())
    .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
    .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    newest
        .and_then(|p| first_field(&p, |l| text(l, "version").to_owned()))
        .unwrap_or_else(|| "2.1.0".into())
}

/// 最近一个 Codex 会话的服务商和版本号。
fn newest_codex_meta(sessions: &Path) -> (String, String) {
    let found = rollouts(sessions).into_iter().take(20).find_map(|p| {
        first_field(&p, |l| {
            let meta = l.get("payload").unwrap_or(&Json::Null);
            match text(l, "type") == "session_meta" {
                true => format!(
                    "{}\n{}",
                    text(meta, "model_provider"),
                    text(meta, "cli_version")
                ),
                false => String::new(),
            }
        })
    });
    match found.as_deref().and_then(|f| f.split_once('\n')) {
        Some((provider, version)) if !provider.is_empty() => (
            provider.to_owned(),
            if version.is_empty() { "0.0.0" } else { version }.to_owned(),
        ),
        _ => ("openai".into(), "0.0.0".into()),
    }
}

/// 文件前 40 行里第一个让 `pick` 给出非空结果的。
fn first_field(path: &Path, pick: impl Fn(&Json) -> String) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .take(40)
        .filter_map(|l| Json::parse(&l))
        .map(|l| pick(&l))
        .find(|v| !v.is_empty())
}

// ---- 小工具

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key).and_then(Json::as_str).unwrap_or("")
}

/// `data:` 地址的媒体类型和 base64 数据。
fn split_data_url(url: &str) -> Option<(&str, &str)> {
    let (head, data) = url.strip_prefix("data:")?.split_once(',')?;
    let media = head.strip_suffix(";base64")?;
    (!media.is_empty()).then_some((media, data))
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `n` 个随机字节的十六进制。
fn hex(n: usize) -> String {
    let mut out = String::new();
    while out.len() < 2 * n {
        out.push_str(&crate::token::new_token().replace('-', ""));
    }
    out.truncate(2 * n);
    out
}

/// 随机 UUID：v4，或者开头是毫秒时间的 v7（Codex 的会话编号用 v7）。
pub(crate) fn uuid(v7: bool) -> String {
    let mut h: Vec<u8> = hex(16).into_bytes();
    if v7 {
        let ms = format!("{:012x}", now_ms() & 0xffff_ffff_ffff);
        h[..12].copy_from_slice(ms.as_bytes());
    }
    h[12] = if v7 { b'7' } else { b'4' };
    h[16] = b"89ab"[(h[16] as usize) % 4];
    let h = String::from_utf8(h).unwrap_or_default();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// 毫秒时间的 UTC 日期 `YYYY-MM-DD`。
fn date(ms: u64) -> String {
    iso(ms)[..10].to_owned()
}

/// 毫秒时间的 UTC 时间 `YYYY-MM-DDTHH:MM:SS.mmmZ`。
fn iso(ms: u64) -> String {
    let secs = ms / 1000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // 公历日期，见 Howard Hinnant 的 days_from_civil 反算。
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        ms % 1000
    )
}

#[cfg(test)]
mod tests;

//! 从 Agent 做的事里认出它开的 PR。
//!
//! 只认开 PR 的命令（`gh pr create`）和 GitHub 的 MCP 工具，而且要成功：对话里提到、查看别人的 PR
//! 不算。三家的事件不一样：Codex 和 Antigravity 的命令是 [`Event::ToolActivity`]，Claude 的是
//! [`Event::CommandDone`]，它的 MCP 工具是 [`Event::Step`]。

use alula_agent::chat::{Event, ToolAction, ToolOutcome};

use super::{PullLink, SITE};

/// GitHub 的 MCP 服务器上开 PR 的工具。
const TOOL: &str = "create_pull_request";

/// `event` 里开成了的 PR。
pub fn opened(event: &Event) -> Vec<PullLink> {
    match event {
        Event::CommandDone {
            command,
            exit,
            status,
            output,
        } if succeeded(*exit, status) => links(output, creations(command)),
        Event::ToolActivity {
            action,
            outcome:
                Some(ToolOutcome {
                    exit,
                    status,
                    output,
                }),
            ..
        } if succeeded(*exit, status) => match action {
            ToolAction::Command(command) => links(output, creations(command)),
            ToolAction::Mcp { tool, .. } => links(output, usize::from(tool == TOOL)),
            _ => Vec::new(),
        },
        // `mcp__<服务器>__create_pull_request` 后面可能跟着说明。
        Event::Step {
            text,
            ok: true,
            output,
        } => {
            let name = text.split_whitespace().next().unwrap_or_default();
            let ours = name.starts_with("mcp__") && name.ends_with(&format!("__{TOOL}"));
            links(output, usize::from(ours))
        }
        _ => Vec::new(),
    }
}

fn succeeded(exit: Option<i64>, status: &str) -> bool {
    status == "completed" && exit.is_none_or(|code| code == 0)
}

/// 命令的输出 `output` 里新开的 PR，最多 `count` 个。
///
/// `gh pr create` 把链接单独写成一行。没有这样的行时（接在别的字后面、JSON 里），整段只提到一个 PR
/// 才算，分不清是哪个的不记。
fn links(output: &str, count: usize) -> Vec<PullLink> {
    if count == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for link in output.lines().filter_map(|l| PullLink::parse(l.trim())) {
        if !lines.contains(&link) {
            lines.push(link);
        }
    }
    if lines.is_empty() {
        let mut all = output.match_indices(SITE).filter_map(|(at, _)| {
            let text = &output[at..];
            let end = text[SITE.len()..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || "-_./".contains(c)))
                .map_or(text.len(), |end| end + SITE.len());
            PullLink::parse(text[..end].trim_end_matches('.'))
        });
        let first = all.next();
        lines.extend(first.filter(|first| all.all(|link| link == *first)));
    }
    lines.truncate(count);
    lines
}

/// 命令行 `command` 里有几处在开 PR。
///
/// 只看写在命令位置上的 `gh`：`echo "gh pr create"`、`grep` 之类只是提到它。不完整地解析各种 shell，
/// 误认的还要输出里有 PR 的链接才会记下。
fn creations(command: &str) -> usize {
    (command.match_indices("gh"))
        .filter(|(at, _)| {
            let Some(before) = program_start(&command[..*at]) else {
                return false;
            };
            let rest = &command[at + 2..];
            let rest = rest.strip_prefix(".exe").unwrap_or(rest);
            // 带空格的路径要加引号：`& "C:\Program Files\GitHub CLI\gh.exe" pr create`。
            let (before, rest) = match rest.strip_prefix(['"', '\'']) {
                Some(rest) => match before.strip_suffix(['"', '\'']) {
                    Some(before) => (before, rest),
                    None => return false,
                },
                None => (before, rest),
            };
            rest.starts_with(char::is_whitespace) && at_command(before) && creates(rest)
        })
        .count()
}

/// 去掉 `gh` 前面的路径，返回再往前的字；`gh` 只是别的词的一部分时为 `None`。
fn program_start(before: &str) -> Option<&str> {
    if before.ends_with(['/', '\\']) {
        // 引号里的路径可以有空格，一直找到引号；没有引号时到空格为止。
        let quoted = before.rfind(['"', '\'']).filter(|at| {
            let path = &before[at + 1..];
            path.starts_with(['/', '~', '.']) || path.get(1..2) == Some(":")
        });
        let start = quoted.or_else(|| before.rfind([' ', '\t', '\r', '\n']));
        return Some(&before[..start.map_or(0, |at| at + 1)]);
    }
    let word = |c: char| c.is_alphanumeric() || "-_.$=:@%".contains(c);
    (!before.ends_with(word)).then_some(before)
}

/// 写在 `before` 后面的词是要运行的程序。
fn at_command(before: &str) -> bool {
    /// 后面还是命令的词。
    const PREFIXES: [&str; 13] = [
        "sudo", "env", "command", "exec", "time", "nohup", "rtk", "then", "do", "else", "if", "!",
        "=",
    ];
    /// 后面的字符串是一整条命令。
    const RUNS: [&str; 6] = ["-c", "-lc", "-command", "-ic", "/c", "/s"];
    let before = before.trim_end_matches([' ', '\t']);
    if before.is_empty() || before.ends_with([';', '&', '|', '(', '{', '`', '\n', '\r', '=']) {
        return true;
    }
    if let Some(outer) = before.strip_suffix(['"', '\'']) {
        let last = outer.split_whitespace().next_back().unwrap_or_default();
        return outer.ends_with([' ', '\t']) && RUNS.contains(&last.to_ascii_lowercase().as_str());
    }
    let last = before.split_whitespace().next_back().unwrap_or_default();
    let assigned = last.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    });
    if assigned {
        let head = before[..before.len() - last.len()].trim_end_matches([' ', '\t']);
        return at_command(head);
    }
    PREFIXES.contains(&last) || RUNS.contains(&last.to_ascii_lowercase().as_str())
}

/// `gh` 后面的参数是在开 PR。
fn creates(args: &str) -> bool {
    let mut words = args.split_whitespace();
    let mut next = || loop {
        match words.next()? {
            // 仓库可以写在前面，值是下一个词。
            "-R" | "--repo" => _ = words.next()?,
            flag if flag.starts_with('-') => {}
            word => return Some(word.trim_end_matches(['"', '\'', ';', ')'])),
        }
    };
    next() == Some("pr") && matches!(next(), Some("create" | "new"))
}

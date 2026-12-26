//! 运行中的工具块始终留在开始时的位置，保留用户的展开状态。

use alula_agent::chat::{OUTPUT_LIMIT, ToolAction, ToolOutcome};
use winc_i18n::t;

use super::{COMMAND_LIMIT, Session, Tool, short_command, tools::clip_lines};

/// 一条正在运行的命令。
#[derive(Debug)]
pub struct LiveCommand {
    /// 它的工具块是对话里第几段。
    pub index: usize,
    // 展示时会去掉行尾的空白、截短行数，不能直接往展示的文本上追加。
    output: String,
    chars: usize,
}

pub(super) fn title(action: &ToolAction) -> String {
    let text = match action {
        ToolAction::Command(command) => return format!("$ {}", short_command(command)),
        ToolAction::Mcp { server, tool } => format!("MCP · {server} / {tool}"),
        ToolAction::ImageView(path) => format!("{} {path}", t!("agent-chat-image-view")),
        ToolAction::ImageGeneration(path) => {
            format!("{} {path}", t!("agent-chat-image-generation"))
        }
        ToolAction::HookPrompt => t!("agent-chat-hook-prompt").to_owned(),
        ToolAction::Dynamic(tool) => super::wording::tool_title(tool)
            .unwrap_or_else(|| format!("{} {tool}", t!("agent-chat-dynamic-tool"))),
        ToolAction::Sleep(ms) => t!("agent-chat-sleep", ms = ms),
        ToolAction::WebSearch(query) => format!("{} {query}", t!("agent-chat-web-search")),
    };
    text.trim_end().chars().take(COMMAND_LIMIT).collect()
}

impl Session {
    pub(super) fn tool_activity(
        &mut self,
        id: String,
        action: ToolAction,
        outcome: Option<ToolOutcome>,
    ) {
        let Some(outcome) = outcome else {
            if !self.live_commands.contains_key(&id) {
                let index = self.entries.len();
                self.push_tool(Tool::running(title(&action)));
                self.live_commands.insert(
                    id,
                    LiveCommand {
                        index,
                        output: String::new(),
                        chars: 0,
                    },
                );
            }
            return;
        };

        let title = title(&action);
        if let Some(live) = self.live_commands.remove(&id)
            && let Some(entry) = self.entries.get_mut(live.index)
            && let Some(tool) = entry.tool.as_mut()
        {
            // 搜索词有时在开始通知里还是空的，最终条目才有。
            if matches!(&action, ToolAction::WebSearch(s) | ToolAction::ImageGeneration(s) if !s.is_empty())
            {
                entry.text.clone_from(&title);
                tool.title = title;
            }
            tool.finish(outcome);
            self.next_revision += 1;
            entry.revision = self.next_revision;
        } else {
            // Claude 和没有开始通知的命令只收到结果。
            let mut tool = Tool::running(title);
            tool.finish(outcome);
            self.push_tool(tool);
        }
    }

    pub(super) fn command_delta(&mut self, id: &str, delta: &str) {
        let Some(live) = self.live_commands.get_mut(id) else {
            return;
        };
        if live.chars > OUTPUT_LIMIT {
            return;
        }
        for ch in delta.chars() {
            live.chars += 1;
            if live.chars > OUTPUT_LIMIT {
                live.output.push_str("\n…");
                break;
            }
            live.output.push(ch);
        }
        if let Some(entry) = self.entries.get_mut(live.index)
            && let Some(tool) = entry.tool.as_mut()
        {
            tool.detail = clip_lines(&live.output);
            self.next_revision += 1;
            entry.revision = self.next_revision;
        }
    }

    /// 命令 `id` 已经收到的输出。
    pub(super) fn command_so_far(&self, id: &str) -> Option<String> {
        self.live_commands.get(id).map(|live| live.output.clone())
    }

    /// 这一轮结束了：留在后台的命令还没完，完了再更新它的工具块。
    pub(super) fn finish_turn_commands(&mut self) {
        self.interrupt_commands(|chat, id| !chat.in_background(id));
    }

    /// 命令 `id` 没有了，也没报完成。
    pub(super) fn lose_command(&mut self, id: &str) {
        self.interrupt_commands(|_, live| live == id);
    }

    /// 中断、进程退出等情况可能缺少结束通知，保留已经收到的输出。
    pub fn finish_commands(&mut self) {
        self.interrupt_commands(|_, _| true);
    }

    /// 编号符合 `which` 的命令标成中断。
    fn interrupt_commands(&mut self, which: impl Fn(&Self, &str) -> bool) {
        let live = std::mem::take(&mut self.live_commands);
        for (id, live) in live {
            if !which(self, &id) {
                self.live_commands.insert(id, live);
                continue;
            }
            if let Some(entry) = self.entries.get_mut(live.index)
                && let Some(tool) = entry.tool.as_mut()
            {
                tool.ok = false;
                tool.result = t!("agent-chat-interrupted").to_owned();
                self.next_revision += 1;
                entry.revision = self.next_revision;
            }
        }
    }
}

impl Tool {
    fn running(title: String) -> Self {
        Self {
            title,
            result: t!("agent-chat-running").to_owned(),
            ok: true,
            detail: String::new(),
            diff: false,
            file: None,
            edits: None,
            open: false,
            thinking: false,
        }
    }

    fn finish(&mut self, outcome: ToolOutcome) {
        let ToolOutcome {
            exit,
            status,
            output,
        } = outcome;
        self.ok = status == "completed" && exit.is_none_or(|code| code == 0);
        self.result = match (status.as_str(), exit) {
            ("declined", _) => t!("agent-chat-declined").to_owned(),
            ("interrupted", _) => t!("agent-chat-interrupted").to_owned(),
            (_, Some(code)) => t!("agent-chat-exit-code", code = code),
            _ if !self.ok => t!("agent-chat-failed").to_owned(),
            _ => String::new(),
        };
        if !output.is_empty() {
            self.detail = clip_lines(&output);
        }
    }
}

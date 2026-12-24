//! 上下文面板的交互。用量随会话走，滚动和展开状态只属于这次打开的面板。

use std::cell::Cell;

use alula_agent::chat::Event;
use alula_agent::chat::context::CategoryName;
use winit::keyboard::{Key, NamedKey};

use super::Session;
use crate::app::App;

#[derive(Debug, Default)]
pub(crate) struct Panel {
    pub scroll: Cell<f32>,
    /// 用分类名标记，刷新后即使少了一组也不会展开错行。
    pub expanded: Vec<CategoryName>,
}

impl App {
    pub(super) fn open_context_panel(&mut self) {
        self.agent.view.context = Panel::default();
        if let Some(chat) = &self.agent.chat.chat {
            chat.request_context_usage();
        }
    }

    pub(super) fn toggle_context_group(&mut self, index: usize) {
        let Some(group) = self
            .agent
            .chat
            .context
            .as_ref()
            .and_then(|u| u.details.get(index))
        else {
            return;
        };
        let expanded = &mut self.agent.view.context.expanded;
        if let Some(at) = expanded.iter().position(|name| *name == group.name) {
            expanded.remove(at);
        } else {
            expanded.push(group.name.clone());
        }
    }

    /// 上下文面板上滚动了 `dy`；鼠标不在开着的面板上时返回假。
    pub(super) fn scroll_context_panel(&mut self, (x, y): (f32, f32), dy: f32) -> bool {
        let over = (self.agent.view.hits.iter())
            .any(|(rect, hit)| *hit == super::ChatHit::MenuBody && rect.contains(x, y));
        if over {
            let scroll = &self.agent.view.context.scroll;
            scroll.set((scroll.get() + dy).max(0.0));
            self.request_redraw();
        }
        over
    }

    /// 「更多」和上下文面板共用。按下时再检查一次，避免绘制之后刚好开始了新一轮。
    pub(super) fn compact_agent_chat(&mut self) {
        let chat = &mut self.agent.chat;
        if chat.can_compact() && chat.chat.as_ref().is_some_and(|s| s.compact_context()) {
            chat.compaction_requested();
            self.close_agent_menu();
        }
    }

    pub(super) fn context_panel_key(&mut self, key: &Key) -> bool {
        let scroll = &self.agent.view.context.scroll;
        match key {
            Key::Named(NamedKey::ArrowUp) => scroll.set((scroll.get() - 24.0).max(0.0)),
            Key::Named(NamedKey::ArrowDown) => scroll.set(scroll.get() + 24.0),
            Key::Named(NamedKey::Escape) => return self.close_agent_menu(),
            // 面板盖住输入框时不发送草稿。
            Key::Named(NamedKey::Enter | NamedKey::Tab) => return true,
            _ => return false,
        }
        self.request_redraw();
        true
    }
}

impl Session {
    /// 现在能压缩上下文。选项随会话而定的 Agent 要说过话，而且会话提供这个命令。
    pub(crate) fn can_compact(&self) -> bool {
        let offered = || {
            !self.no_talk()
                && (self.commands.as_ref()).is_some_and(|(backend, commands)| {
                    *backend == self.backend && commands.iter().any(|c| c.name == "compact")
                })
        };
        !self.side && !self.busy() && (!self.dynamic_options() || offered())
    }

    /// 压缩请求发出去了。Claude、Codex 自己通知开始，Antigravity 只在做完时答复，先告诉用户。
    pub(super) fn compaction_requested(&mut self) {
        self.fault_compacting();
        if self.dynamic_options() {
            self.apply(Event::TurnStarted);
            self.apply(Event::Compaction(false));
        }
    }
}

#[cfg(test)]
mod tests;

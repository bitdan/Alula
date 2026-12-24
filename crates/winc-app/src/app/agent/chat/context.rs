//! 上下文面板的交互。用量随会话走，滚动和展开状态只属于这次打开的面板。

use alula_agent::chat::Event;

use super::Session;

mod ui;

pub(crate) use ui::Panel;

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

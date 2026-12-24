//! 指挥会话的任务卡片和双向跳转。

use super::{Json, Progress, Session, t};

mod ui;

pub(crate) use ui::lead_badge;

/// 对话里只保存插入位置。进度来自执行者，恢复后放在末尾。
pub(crate) struct WorkCard {
    /// 指挥会话内的任务编号。
    pub id: u32,
    /// 插入到这一段之前。
    pub at: usize,
    /// 任务标题。
    pub title: String,
    /// 状态和本轮用时。
    pub state: String,
    /// 执行进度决定颜色。
    pub progress: Progress,
    /// 正等用户答复。
    pub asking: bool,
    /// 正在显示用时的这一轮从何时开始。
    pub since: Option<std::time::Instant>,
    /// 非零的改动和返工数。
    pub counts: String,
    /// 最近动作。
    pub last: String,
    /// 执行会话还可以打开。
    pub open: bool,
    /// 可以停止的会话编号。
    pub stop: Option<u64>,
}

impl Session {
    /// 执行者本轮开始的时刻。
    pub(in crate::app::agent) fn worker_started(&self) -> Option<std::time::Instant> {
        self.links.round.as_ref().map(|r| r.start)
    }

    /// 返工需要再次确认的原因。
    pub(crate) fn rework_reason(&self, id: &Json) -> &'static str {
        if self
            .links
            .calls
            .iter()
            .any(|c| c.id == *id && c.interrupted)
        {
            t!("agent-lead-interrupted")
        } else {
            t!("agent-lead-spent")
        }
    }
}

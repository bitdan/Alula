//! 子代理只回传可读的任务和活动，不转存协议消息。

use super::{Event, Handled, clip_output};

/// 一条可在子代理详情中显示的执行记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentDetail {
    /// 交给子代理的任务。
    Prompt(String),
    /// 工具调用或进度说明。
    Activity(String),
    /// 返回的文字或错误。
    Output(String),
}

impl Handled {
    pub(crate) fn agent_detail(&mut self, id: &str, kind: fn(String) -> AgentDetail, text: &str) {
        let text = text.trim();
        if id.is_empty() || text.is_empty() {
            return;
        }
        let detail = kind(crate::failure::redact(&clip_output(text)));
        self.events
            .push(Event::SubAgentDetail(id.to_owned(), detail));
    }
}

//! 分叉时从哪里截断，和一轮结束时留下的记号。

use super::{Backend, Capability};
use std::time::Duration;

/// 分叉只带走一部分历史。两家的说法不同：Codex 说「到这一轮之前」，Claude 说「到这条消息为止」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cut {
    /// 只要这一轮（见 [`super::Event::TurnId`]）之前的。
    Before(String),
    /// 到这条回答（见 [`TurnEnd::id`]）为止。
    After(String),
}

impl Cut {
    /// `backend` 能不能这样截断。
    pub fn fits(&self, backend: Backend) -> bool {
        backend.supports(match self {
            Self::Before(_) => Capability::ForkAtQuestion,
            Self::After(_) => Capability::ForkAtAnswer,
        })
    }
}

/// 一轮是怎么结束的；Agent 没说的各项为 `None`。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnEnd {
    /// 结束的时刻（Unix 秒）。
    pub at: Option<u64>,
    /// 用了多久。
    pub took: Option<Duration>,
    /// 最后一条回答的编号，[`Cut::After`] 用它。
    pub id: Option<String>,
}

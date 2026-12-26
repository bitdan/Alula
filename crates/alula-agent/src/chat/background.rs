//! 后台任务：Agent 放到后台运行、不等它结束就接着往下做的命令和子代理。
//!
//! 三家的支持情况：
//!
//! - Claude Code 用 `system` 消息上报（`task_started`、`task_notification` 等），见 `claude::background`；
//! - Codex 的命令超过等待时间后留在后台，结束时照常报那条命令完成，见 `codex::background`；
//! - Antigravity 的 ACP 不上报，也没有停止的办法，所以没有。

use std::path::PathBuf;
use std::time::Duration;

/// 后台任务是什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundKind {
    /// 命令。
    Command,
    /// 子代理；它同时用 [`super::Event::SubAgent`] 上报，界面不必再列一次。
    Agent,
    /// 别的，例如监视、工作流。
    Other,
}

/// 后台任务怎么结束的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundEnd {
    /// 成功。
    Done,
    /// 失败。
    Failed,
    /// 被停止了。
    Stopped,
    /// 不在 Agent 的列表里了，结果没有上报。
    Unknown,
}

/// 后台任务的进展。`id` 是 Agent 给的编号，一段会话里不重复。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Background {
    /// 开始在后台运行；结束过的编号再次出现是重新开始。
    Started {
        /// 编号。
        id: String,
        /// 是什么。
        kind: BackgroundKind,
        /// 一句说明，Agent 没给时为空。
        title: String,
        /// 命令全文，不是命令时为空。
        command: String,
        /// 已经运行了多久：命令可能先在前台运行了一阵。
        ran: Duration,
    },
    /// Agent 把它的输出写在这个文件里。
    Output {
        /// 编号。
        id: String,
        /// 文件的绝对路径。
        file: PathBuf,
    },
    /// 结束了。同一个任务可能来两次，后一次补上更多情况。
    Ended {
        /// 编号。
        id: String,
        /// 怎么结束的。
        end: BackgroundEnd,
        /// 退出码。
        exit: Option<i64>,
        /// 出错的说明。
        error: Option<String>,
        /// 用时；Agent 没说时为 `None`。
        took: Option<Duration>,
        /// 输出的末尾；另有输出文件时为 `None`。
        output: Option<String>,
    },
    /// 没能停止，附 Agent 说的原因；任务还在运行。
    StopFailed {
        /// 编号。
        id: String,
        /// 原因。
        error: Option<String>,
    },
}

impl Background {
    /// 只知道结果的 [`Background::Ended`]。
    pub(crate) fn ended(id: &str, end: BackgroundEnd) -> Self {
        Self::Ended {
            id: id.to_owned(),
            end,
            exit: None,
            error: None,
            took: None,
            output: None,
        }
    }
}

impl super::Chat {
    /// 停止后台任务 `id`（[`Background::Started`]），正在回答的这一轮不受影响。返回是否发出了；停下后来
    /// [`Background::Ended`]，没停成来 [`Background::StopFailed`]。
    pub fn stop_background(&self, id: &str) -> bool {
        let Some(line) = self.shared.protocol().stop_background(id) else {
            return false;
        };
        self.shared.send(vec![line])
    }
}

/// 对着真实的程序跑的测试用的。
#[cfg(test)]
pub(crate) mod live {
    use std::time::{Duration, Instant};

    use super::Background;
    use crate::chat::{Chat, Event};

    /// 等到 `done` 成立。
    pub(crate) fn until(mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done() {
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    /// 收事件，直到 `last` 说到了；返回其间后台任务的进展。
    pub(crate) fn updates_until(chat: &Chat, last: impl Fn(&Event) -> bool) -> Vec<Background> {
        let mut seen = Vec::new();
        until(|| {
            let Some(event) = chat.try_recv() else {
                return false;
            };
            let failed = matches!(
                &event,
                Event::Exited(_) | Event::Error(_) | Event::TurnDone { error: Some(_), .. }
            );
            assert!(!failed, "{event:?}");
            let over = last(&event);
            if let Event::Background(update) = event {
                seen.push(update);
            }
            over
        });
        seen
    }
}

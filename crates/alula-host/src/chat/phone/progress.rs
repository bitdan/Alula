//! 会话做到哪一步，在手机上的样子：和状态条（见 [`super::super::status`]）、会话列表里的 PR 说的是同一份。

use std::time::{Duration, Instant};

use alula_agent::chat::StepStatus;
use alula_agent::failure::redact;
use alula_remote as remote;

use crate::chat::Session;
use crate::chat::background::{BackgroundState, BackgroundTask, Source};
use crate::pulls::handoff::{clean, line};
use crate::pulls::{Pull, PullState, overall};

impl Session {
    /// 计划、子代理和后台任务现在的样子。`millis` 把时刻换成 Unix 毫秒。
    pub(crate) fn phone_progress(&self, millis: &dyn Fn(Instant) -> u64) -> remote::Progress {
        let span = |started, took: Option<Duration>| remote::Span {
            since: millis(started),
            took: took.map(|took| u64::try_from(took.as_millis()).unwrap_or(u64::MAX)),
        };
        let task = |task: &BackgroundTask| remote::Task {
            id: task.key.to_string(),
            title: line(&task.title),
            state: match task.state {
                BackgroundState::Running => remote::TaskState::Running,
                BackgroundState::Done => remote::TaskState::Done,
                BackgroundState::Failed => remote::TaskState::Failed,
                BackgroundState::Stopped => remote::TaskState::Stopped,
                BackgroundState::Interrupted => remote::TaskState::Interrupted,
                BackgroundState::Unknown => remote::TaskState::Unknown,
            },
            span: span(task.started, task.took()),
            exit: task.exit,
            error: task.error.as_deref().map(|error| clean(&redact(error))),
            stopping: task.stopping,
            stop_error: task.stop_error.as_deref().map(clean),
        };
        remote::Progress {
            plan: (self.plan.iter())
                .map(|step| remote::Step {
                    text: line(&step.text),
                    state: match step.status {
                        StepStatus::Done => remote::StepState::Done,
                        StepStatus::Active => remote::StepState::Active,
                        StepStatus::Pending => remote::StepState::Pending,
                    },
                })
                .collect(),
            agents: (self.agents.iter())
                .map(|agent| remote::Helper {
                    title: line(&agent.title),
                    state: match agent.done {
                        None => remote::TaskState::Running,
                        Some(true) => remote::TaskState::Done,
                        Some(false) => remote::TaskState::Failed,
                    },
                    span: span(agent.started, agent.took),
                })
                .collect(),
            tasks: (self.background.running())
                .chain(self.background.finished())
                .map(task)
                .collect(),
        }
    }

    /// 约定里编号是 `id` 的后台任务。
    pub(crate) fn phone_task(&self, id: &str) -> Option<&BackgroundTask> {
        let task = self.background.get(id.parse().ok()?)?;
        // 子代理不在后台任务里列出来。
        (self.background.running())
            .chain(self.background.finished())
            .find(|one| one.key == task.key)
    }

    /// 后台任务 `id` 的命令全文，和去哪里读它的输出。
    pub(crate) fn phone_task_source(&self, id: &str) -> Option<(String, Source)> {
        let task = self.phone_task(id)?;
        Some((clean(task.command.trim()), task.source()))
    }
}

fn state_out(state: PullState) -> remote::PullState {
    match state {
        PullState::Open => remote::PullState::Open,
        PullState::Draft => remote::PullState::Draft,
        PullState::Merged => remote::PullState::Merged,
        PullState::Closed => remote::PullState::Closed,
    }
}

/// 会话列表上的图标和数量；没开过时为 `None`。
pub(crate) fn pulls_summary(pulls: &[Pull]) -> Option<remote::PullSummary> {
    (!pulls.is_empty()).then(|| remote::PullSummary {
        count: pulls.len(),
        state: overall(pulls).map(state_out),
    })
}

/// 开过的 PR，最新的在前。标题是别处来的：压成一行，去掉控制字符和改变文字方向的字符。
pub(crate) fn pulls_out(pulls: &[Pull]) -> Vec<remote::Pull> {
    pulls.iter().rev().map(pull_out).collect()
}

/// 一个 PR。
pub(crate) fn pull_out(pull: &Pull) -> remote::Pull {
    remote::Pull {
        number: pull.link.number(),
        repo: pull.link.repo(),
        url: pull.link.url(),
        info: pull.info.as_ref().map(|info| remote::PullInfo {
            title: line(&info.title),
            state: state_out(info.state),
            added: info.added,
            deleted: info.removed,
        }),
    }
}

//! 定时任务。每次到点预先持久化运行记录和下次时刻，再启动一段普通会话。
//! 一个状态目录只有一个调度者。错过的时刻只记一笔，不补跑。
mod worktrees;
mod zone;
pub use zone::zones;
mod calendar;
mod drive;
mod store;
#[cfg(test)]
mod tests;
use crate::Backend;
pub use calendar::{Date, Minute, Repeat, parse_time};
use std::path::PathBuf;
use std::time::Instant;

/// 一项任务的可编辑部分。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// 名称，空时取提示词开头。
    pub name: String,
    /// 第一条消息。
    pub prompt: String,
    /// 本机项目的绝对路径。
    pub project: PathBuf,
    /// 运行的 Agent。
    pub backend: Backend,
    /// 显式权限，不继承平时的全自动设置。
    pub mode: String,
    /// 固定模型，留空使用 Agent 默认值。
    pub model: Option<String>,
    /// 该模型的推理强度。
    pub effort: Option<String>,
    /// 重复方式。
    pub repeat: Repeat,
    /// 本地午夜起的分钟数。
    pub time: u16,
}

impl Plan {
    /// 有固定启动权限可供选择的 Agent 才能无人值守启动。
    pub fn valid(&self) -> bool {
        self.project.is_absolute()
            && !winc_backend::is_remote(&self.project)
            && self.project.to_str().is_some()
            && !self.prompt.trim().is_empty()
            && self.backend.modes().contains(&self.mode.as_str())
            && self
                .model
                .iter()
                .chain(&self.effort)
                .all(|s| !s.trim().is_empty())
            && self.time < 1440
            && !matches!(self.repeat,Repeat::Weekly(n) if !(1..=7).contains(&n))
    }
    /// 显示用的名称。
    pub fn title(&self) -> String {
        if self.name.trim().is_empty() {
            self.prompt
                .trim()
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(48)
                .collect()
        } else {
            self.name.trim().into()
        }
    }
}

/// 一次运行的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 正在执行。
    Running,
    /// 等待审批或回答。
    Asking,
    /// 已完成。
    Done,
    /// 启动或执行失败。
    Failed,
    /// 睡眠等原因错过。
    Missed,
    /// 上次还在执行。
    Busy,
    /// 进程退出或会话消失。
    Interrupted,
}
impl Outcome {
    fn active(self) -> bool {
        matches!(self, Self::Running | Self::Asking)
    }
}

/// 一次运行，关联到原会话。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// 本地计划时刻或手动启动时刻。
    pub at: Minute,
    /// 手动或自动，旧版没有记录来源。
    pub manual: Option<bool>,
    /// 触发时的时区和 UTC 偏移。
    pub zone: Option<String>,
    // 失败时重试原始提示词，成功后的正文由聊天记录保存。
    prompt: Option<String>,
    /// 当前结果。
    pub outcome: Outcome,
    /// 运行时选用的 Agent。
    pub backend: Backend,
    /// 重启后仍可打开的会话编号。
    pub record: Option<String>,
    /// 本进程内的编号，不保存到磁盘。
    pub session: Option<u64>,
}
/// 任务及其长期会话的运行索引。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    /// 任务编号。
    pub id: u64,
    /// 任务设置。
    pub plan: Plan,
    /// 已暂停。
    pub paused: bool,
    /// 下次触发。暂停或单次已过时为空。
    pub next: Option<Minute>,
    /// 仅影响会话列表，不改变调度。
    pub archived: bool,
    /// 新的在前，正文由各次执行的 Agent 会话保存。
    pub runs: Vec<Run>,
    waiting: bool,
    manual: bool,
    retry_prompt: Option<String>,
    last: Option<Minute>,
}

impl Task {
    /// 同一任务内按写入先后从 1 编号。同一分钟手动执行多次也能区分。
    pub fn run(&self, ordinal: usize) -> Option<&Run> {
        self.runs.get(self.runs.len().checked_sub(ordinal)?)
    }

    /// 概览只显示最近十条和仍在等待处理的执行。
    pub fn recent(&self) -> impl Iterator<Item = &Run> {
        self.runs
            .iter()
            .enumerate()
            .filter_map(|(i, run)| (i < 10 || run.outcome.active()).then_some(run))
    }

    fn busy(&self) -> bool {
        self.manual || self.waiting || self.runs.iter().any(|r| r.outcome.active())
    }
    fn advance(&mut self, now: Minute, zone: &zone::Zone, stamp: jiff::Timestamp) -> bool {
        let due = self.next.filter(|at| *at <= now);
        if due.is_none() && !self.manual {
            return false;
        }
        // 睡过了前几天，今天恰好在计划分钟唤醒时仍要运行今天的任务。
        let current =
            due.is_some() && self.plan.time == now.time && self.plan.repeat.matches(now.date);
        let manual = self.manual;
        let waiting = std::mem::take(&mut self.waiting);
        let start = manual || current || waiting;
        self.manual = false;
        if let Some(at) = due {
            if at < now && start && !waiting {
                self.record(at, Outcome::Missed, false, zone.snapshot(at, stamp));
            }
            self.last = Some(if current { now } else { at });
            self.next = self.plan.repeat.next(self.plan.time, now);
        }
        let outcome = if !start {
            Outcome::Missed
        } else if self.busy() {
            Outcome::Busy
        } else {
            Outcome::Running
        };
        let at = if start && !waiting {
            now
        } else {
            due.unwrap_or(now)
        };
        self.record(at, outcome, manual, zone.snapshot(at, stamp));
        outcome == Outcome::Running
    }
    fn record(&mut self, at: Minute, outcome: Outcome, manual: bool, zone: String) {
        self.runs.insert(
            0,
            Run {
                at,
                prompt: (outcome == Outcome::Running).then(|| {
                    self.retry_prompt
                        .take()
                        .unwrap_or_else(|| self.plan.prompt.clone())
                }),
                manual: Some(manual),
                zone: Some(zone),
                outcome,
                backend: self.plan.backend,
                session: None,
                record: None,
            },
        );
    }
}

/// 本进程的任务表，和桌面各窗口共享。
#[derive(Debug, Default)]
pub struct Schedule {
    zone: zone::Zone,
    tasks: Vec<Task>,
    serial: u64,
    store: Option<store::Store>,
    retry: Option<Instant>,
    wake: Option<Instant>,
    dirty: bool,
    write_failed: bool,
}
/// 修改任务失败的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// 任务无效、日期已过或已经删除。
    Invalid,
    /// 正在运行。
    Busy,
    /// 状态目录不可写、由另一进程占用或数据格式不支持。
    Storage,
}
impl Schedule {
    /// 最近一次保存失败，任务列表可能与磁盘不同步。
    pub fn write_failed(&self) -> bool {
        self.write_failed
    }
    /// 是否可编辑。
    pub fn ready(&self) -> bool {
        self.store.is_some()
    }
    /// 有待执行的任务，关闭窗口时可留在托盘。
    pub fn pending(&self) -> bool {
        self.tasks.iter().any(|t| t.next.is_some() || t.manual)
    }
    /// 全部任务。
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }
    fn change(&mut self, edit: impl FnOnce(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        let zone = self.zone.clone();
        let before = self.tasks.clone();
        let serial = self.serial;
        if let Err(e) = edit(self).and_then(|()| self.persist()) {
            self.zone = zone;
            self.tasks = before;
            self.serial = serial;
            return Err(e);
        }
        self.wake = None;
        Ok(())
    }
    /// 新建或修改。改提示词不改变下次触发时间。
    ///
    /// # Errors
    /// 计划无效、任务已删除或无法保存时失败。
    pub fn save(&mut self, id: Option<u64>, plan: Plan, now: Minute) -> Result<(), Error> {
        if !plan.valid() {
            return Err(Error::Invalid);
        }
        self.change(|s| {
            if let Some(id) = id {
                let task = s.find(id)?;
                if task.plan.repeat != plan.repeat || task.plan.time != plan.time {
                    let next = plan
                        .repeat
                        .next(plan.time, task.last.unwrap_or(now).max(now))
                        .ok_or(Error::Invalid)?;
                    task.next = (!task.paused).then_some(next);
                }
                task.waiting = false;
                task.plan = plan;
            } else {
                let next = plan.repeat.next(plan.time, now).ok_or(Error::Invalid)?;
                s.serial = s.serial.checked_add(1).ok_or(Error::Invalid)?;
                s.tasks.push(Task {
                    id: s.serial,
                    plan,
                    next: Some(next),
                    paused: false,
                    archived: false,
                    runs: vec![],
                    waiting: false,
                    manual: false,
                    retry_prompt: None,
                    last: None,
                });
            }
            Ok(())
        })
    }
    fn find(&mut self, id: u64) -> Result<&mut Task, Error> {
        self.tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(Error::Invalid)
    }
    /// 归档或恢复任务会话。保留项目、运行历史和下次触发时间。
    ///
    /// # Errors
    /// 任务不存在或保存失败。
    pub fn archive(&mut self, id: u64, archived: bool) -> Result<(), Error> {
        self.archive_many(&[id], archived)
    }

    /// 一次保存整批归档状态，不改变暂停状态或下次触发时间。
    ///
    /// # Errors
    /// 任一任务不存在或保存失败时整批回滚。
    pub fn archive_many(&mut self, ids: &[u64], archived: bool) -> Result<(), Error> {
        let mut pending: std::collections::HashSet<_> = ids.iter().copied().collect();
        if pending.is_empty() {
            return Ok(());
        }
        self.change(|s| {
            for task in &mut s.tasks {
                if pending.remove(&task.id) {
                    task.archived = archived;
                }
            }
            if !pending.is_empty() {
                return Err(Error::Invalid);
            }
            Ok(())
        })
    }

    /// 暂停或恢复，暂停期间不补跑。
    ///
    /// # Errors
    /// 任务不存在、单次日期已过或无法保存。
    pub fn pause(&mut self, id: u64, paused: bool, now: Minute) -> Result<(), Error> {
        self.change(|s| {
            let t = s.find(id)?;
            if paused != t.paused {
                t.next = if paused {
                    None
                } else {
                    Some(
                        t.plan
                            .repeat
                            .next(t.plan.time, t.last.unwrap_or(now).max(now))
                            .ok_or(Error::Invalid)?,
                    )
                };
                t.waiting = false;
                t.paused = paused;
            }
            Ok(())
        })
    }
    /// 删除计划，保留已经开始的会话。
    ///
    /// # Errors
    /// 任务不存在或无法保存。
    pub fn delete(&mut self, id: u64) -> Result<(), Error> {
        self.change(|s| {
            s.find(id)?;
            s.tasks.retain(|t| t.id != id);
            Ok(())
        })
    }
    /// 手动重试某次失败的提示词，沿用当前项目、权限和模型。
    ///
    /// # Errors
    /// 记录不存在、没有失败或任务正在运行。
    pub fn retry_run(&mut self, id: u64, ordinal: usize) -> Result<(), Error> {
        let task = self.find(id)?;
        let run = task.run(ordinal).ok_or(Error::Invalid)?;
        if !matches!(run.outcome, Outcome::Failed | Outcome::Interrupted) {
            return Err(Error::Invalid);
        }
        if task.busy() {
            return Err(Error::Busy);
        }
        task.retry_prompt = run.prompt.clone();
        task.manual = true;
        self.wake = None;
        Ok(())
    }

    /// 立即运行一次，不会恢复已暂停的计划。
    ///
    /// # Errors
    /// 找不到任务或上次尚未结束。
    pub fn run_now(&mut self, id: u64) -> Result<(), Error> {
        let task = self.find(id)?;
        if task.busy() {
            return Err(Error::Busy);
        }
        task.manual = true;
        self.wake = None;
        Ok(())
    }
}

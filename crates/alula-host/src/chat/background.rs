//! 后台任务：Agent 放到后台运行的命令，列在状态条的「后台任务」里，分「运行中」和「已完成」。
//!
//! 数据都在 [`BackgroundTasks`] 里，跟着会话走，停放时照样更新；界面和手机读同一份。后台的子代理也记在
//! 这里，用来判断还有没有活在跑，但不列出来：它们已经在状态条的「子代理」里。
//!
//! 输出有两种来源：Codex 一段段送来；Claude 写在它说的那个文件里，有人在看时才在后台读末尾，见
//! [`Session::refresh_background`]。

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use alula_agent::chat::{Background, BackgroundEnd, BackgroundKind};
use winc_i18n::t;

use super::Session;
use crate::Waker;

mod output;
use output::Tail;

/// 看着输出时，隔这么久重新读一次文件。
const READ_EVERY: Duration = Duration::from_secs(1);
/// 已完成的最多留这么多条，去掉最早的。
const KEPT: usize = 50;
/// 命令全文最多留这么多字符。
const COMMAND_CHARS: usize = 20_000;

/// 一个后台任务到哪一步了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundState {
    /// 运行中。
    Running,
    /// 成功。
    Done,
    /// 失败。
    Failed,
    /// 用户或 Agent 停止了它。
    Stopped,
    /// Agent 的进程先结束了，它没有跑完。
    Interrupted,
    /// 结束了，Agent 没说结果。
    Unknown,
}

/// 一个后台任务。
#[derive(Debug)]
pub struct BackgroundTask {
    /// 在这段会话里的编号，界面上用它指这一条。
    pub key: u64,
    /// Agent 给的编号。
    id: String,
    /// 是什么。
    pub kind: BackgroundKind,
    /// 标题；Agent 没给时是命令。
    pub title: String,
    /// 命令全文，不是命令时为空。
    pub command: String,
    /// 到哪一步了。
    pub state: BackgroundState,
    /// 退出码。
    pub exit: Option<i64>,
    /// 失败的说明。
    pub error: Option<String>,
    /// 从什么时候开始的。
    pub started: Instant,
    /// 结束时一共用了多久。
    took: Option<Duration>,
    /// 请 Agent 停止了，还没有结果。
    pub stopping: bool,
    /// 没停成的原因，写给用户看。
    pub stop_error: Option<String>,
    /// 整理过、能直接显示的输出末尾。
    pub output: Tail,
    /// Agent 送来的输出的末尾，没整理过。
    raw: String,
    /// `raw` 变了，`output` 还没跟上。
    stale: bool,
    /// Agent 说的输出文件。
    file: Option<PathBuf>,
    /// 正在后台读。
    reading: Option<Receiver<std::io::Result<Tail>>>,
    /// 上一次开始读的时刻。
    read_at: Option<Instant>,
    /// 结束以后读过了，不用再读。
    settled: bool,
    /// 输出文件读不了。
    pub unreadable: bool,
}

impl BackgroundTask {
    /// 一共用了多久；运行中的没有。
    pub(super) fn took(&self) -> Option<Duration> {
        self.took
    }

    /// 现在的输出从哪里来，给手机看的：不动电脑上正在看的那一份。
    pub(super) fn source(&self) -> Source {
        Source {
            raw: self.raw.clone(),
            file: self.file.clone(),
            shown: self.output.clone(),
        }
    }

    /// 用了多久，运行中的算到 `now`。
    pub fn elapsed(&self, now: Instant) -> Duration {
        (self.took).unwrap_or_else(|| now.saturating_duration_since(self.started))
    }

    /// 还在运行。
    pub fn running(&self) -> bool {
        self.state == BackgroundState::Running
    }

    /// 列在「后台任务」里；子代理另有一处。
    fn listed(&self) -> bool {
        self.kind != BackgroundKind::Agent
    }

    /// 结束时的一句说明；运行中和成功的没有。
    pub fn result(&self) -> Option<String> {
        Some(match (self.state, self.exit) {
            (BackgroundState::Running | BackgroundState::Done, _) => return None,
            (BackgroundState::Failed, Some(code)) => t!("agent-chat-exit-code", code = code),
            (BackgroundState::Failed, None) => t!("agent-chat-failed").to_owned(),
            (BackgroundState::Stopped, _) => t!("agent-background-stopped").to_owned(),
            (BackgroundState::Interrupted, _) => t!("agent-chat-interrupted").to_owned(),
            (BackgroundState::Unknown, _) => t!("agent-background-unknown").to_owned(),
        })
    }

    fn end(&mut self, state: BackgroundState, took: Option<Duration>) {
        if self.running() {
            self.took = Some(took.unwrap_or_else(|| self.started.elapsed()));
        }
        self.state = state;
        self.stopping = false;
        self.stop_error = None;
    }

    fn append(&mut self, text: &str) {
        self.raw.push_str(text);
        output::keep_end(&mut self.raw);
        self.stale = true;
    }

    /// 取回读好的，有必要时再读一次。
    fn refresh(&mut self, session: u64, now: Instant, waker: Option<&Waker>) {
        if std::mem::take(&mut self.stale) {
            self.output = Tail::new(&self.raw, false);
        }
        self.take_read();
        let Some(file) = self.file.clone().filter(|_| self.reading.is_none()) else {
            return;
        };
        let due = match self.running() {
            true => (self.read_at).is_none_or(|at| now.saturating_duration_since(at) >= READ_EVERY),
            false => !self.settled,
        };
        if !due {
            return;
        }
        self.settled = !self.running();
        self.read_at = Some(now);
        let (send, read) = mpsc::channel();
        self.reading = Some(read);
        crate::tools::spawn(waker.cloned(), session, move || {
            let _ = send.send(output::read(&file));
        });
        // 没有叫醒的办法时已经就地读完。
        if waker.is_none() {
            self.take_read();
        }
    }

    fn take_read(&mut self) {
        let Some(reading) = &self.reading else { return };
        match reading.try_recv() {
            Ok(Ok(tail)) => {
                self.output = tail;
                self.unreadable = false;
            }
            // 读到过的留着：结束后 Agent 可能删掉了文件。
            Ok(Err(_)) => self.unreadable = self.output.text.is_empty(),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {}
        }
        self.reading = None;
    }
}

/// 一个任务的输出从哪里来，见 [`BackgroundTask::source`]。
pub(crate) struct Source {
    raw: String,
    file: Option<PathBuf>,
    shown: Tail,
}

impl Source {
    /// 整理好的输出末尾，读不了时为 `None`。会读文件，只在后台线程上调用。
    pub(crate) fn read(self) -> Option<Tail> {
        let Some(file) = self.file else {
            return Some(Tail::new(&self.raw, false));
        };
        // 电脑上读到过的还能用：结束后 Agent 可能删掉了文件。
        (output::read(&file).ok()).or_else(|| Some(self.shown).filter(|tail| !tail.text.is_empty()))
    }
}

/// 一段会话的后台任务，先开始的在前。
#[derive(Debug, Default)]
pub struct BackgroundTasks {
    tasks: Vec<BackgroundTask>,
    next: u64,
}

impl BackgroundTasks {
    /// 列出来的，运行中的。
    pub fn running(&self) -> impl Iterator<Item = &BackgroundTask> {
        self.tasks.iter().filter(|t| t.listed() && t.running())
    }

    /// 列出来的，已完成的，刚开始的在前。
    pub fn finished(&self) -> impl Iterator<Item = &BackgroundTask> {
        (self.tasks.iter().rev()).filter(|t| t.listed() && !t.running())
    }

    /// 没有要列出来的。
    pub fn is_empty(&self) -> bool {
        !self.tasks.iter().any(BackgroundTask::listed)
    }

    /// 按编号找。
    pub fn get(&self, key: u64) -> Option<&BackgroundTask> {
        self.tasks.iter().find(|t| t.key == key)
    }

    fn by_id(&mut self, id: &str) -> Option<&mut BackgroundTask> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    fn start(&mut self, mut task: BackgroundTask) {
        // 重新开始的另算一条新的。
        self.tasks.retain(|t| t.id != task.id);
        self.next += 1;
        task.key = self.next;
        self.tasks.push(task);
    }

    /// 已完成的太多时去掉最早的。
    fn trim(&mut self) {
        let mut extra = (self.tasks.iter().filter(|t| !t.running()).count()).saturating_sub(KEPT);
        self.tasks.retain(|t| {
            let drop = extra > 0 && !t.running();
            extra -= usize::from(drop);
            !drop
        });
    }
}

impl Session {
    /// 后台还有活在跑，包括子代理：这时不能因为闲着就结束进程。
    pub fn background_running(&self) -> bool {
        self.background.tasks.iter().any(BackgroundTask::running)
    }

    /// 结束进程会打断什么：没做完的一轮，或者后台任务。
    pub fn has_work(&self) -> bool {
        self.active() || self.background_running()
    }

    /// 命令 `id` 现在在后台运行：这一轮结束时它的工具块不算中断。
    pub(super) fn in_background(&self, id: &str) -> bool {
        (self.background.tasks.iter()).any(|t| t.id == id && t.running())
    }

    /// 后台任务有了进展。
    pub(super) fn background_update(&mut self, update: Background) {
        match update {
            Background::Started {
                id,
                kind,
                title,
                command,
                ran,
            } => {
                let command: String = command.chars().take(COMMAND_CHARS).collect();
                let title = match title.trim() {
                    "" if command.trim().is_empty() => id.clone(),
                    "" => super::short_command(&command),
                    title => super::short_command(title),
                };
                // 转到后台以前已经有的输出。
                let raw = self.command_so_far(&id).unwrap_or_default();
                self.background.start(BackgroundTask {
                    key: 0,
                    id,
                    kind,
                    title,
                    command,
                    state: BackgroundState::Running,
                    exit: None,
                    error: None,
                    started: Instant::now().checked_sub(ran).unwrap_or_else(Instant::now),
                    took: None,
                    stopping: false,
                    stop_error: None,
                    output: Tail::default(),
                    stale: !raw.is_empty(),
                    raw,
                    file: None,
                    reading: None,
                    read_at: None,
                    settled: false,
                    unreadable: false,
                });
            }
            Background::Output { id, file } => {
                if let Some(task) = self.background.by_id(&id) {
                    task.file = Some(file);
                }
            }
            Background::Ended {
                id,
                end,
                exit,
                error,
                took,
                output,
            } => {
                let Some(task) = self.background.by_id(&id) else {
                    return;
                };
                let state = match end {
                    BackgroundEnd::Done => BackgroundState::Done,
                    // Codex 把用户停止的也报成失败。
                    BackgroundEnd::Failed if task.stopping => BackgroundState::Stopped,
                    BackgroundEnd::Failed => BackgroundState::Failed,
                    BackgroundEnd::Stopped => BackgroundState::Stopped,
                    BackgroundEnd::Unknown => BackgroundState::Unknown,
                };
                // 第二次来是补充，说不清结果的不盖掉前面的。
                if task.running() || state != BackgroundState::Unknown {
                    task.end(state, took);
                }
                task.exit = exit.or(task.exit);
                task.error = error.or(task.error.take());
                task.took = took.or(task.took);
                if let Some(output) = output.filter(|_| task.raw.is_empty()) {
                    task.append(&output);
                }
                self.background.trim();
                // 完成的命令先更新了它的工具块；还留着的是没说一声就没有了的。
                self.lose_command(&id);
            }
            Background::StopFailed { id, error } => {
                if let Some(task) = self.background.by_id(&id).filter(|t| t.running()) {
                    task.stopping = false;
                    task.stop_error = Some(stop_failed(error));
                }
            }
        }
    }

    /// 命令 `id` 又有了一段输出。
    pub(super) fn background_delta(&mut self, id: &str, delta: &str) {
        if let Some(task) = self.background.by_id(id) {
            task.append(delta);
        }
    }

    /// 进程没了：还在运行的都没有跑完。
    pub(super) fn interrupt_background(&mut self) {
        for task in self.background.tasks.iter_mut().filter(|t| t.running()) {
            task.end(BackgroundState::Interrupted, None);
        }
        self.background.trim();
    }

    /// 停止 `key` 这一个，正在回答的一轮不受影响。没发出去时记下原因，返回假。
    pub fn stop_background(&mut self, key: u64) -> bool {
        let Some(task) = (self.background.tasks.iter_mut()).find(|t| t.key == key && t.running())
        else {
            return false;
        };
        if task.stopping {
            return true;
        }
        let sent = (self.chat.as_ref()).is_some_and(|chat| chat.stop_background(&task.id));
        task.stopping = sent;
        task.stop_error = (!sent).then(|| stop_failed(None));
        sent
    }

    /// 清空已完成的：只从列表里去掉，不删文件。
    pub fn clear_background(&mut self) {
        self.background.tasks.retain(BackgroundTask::running);
    }

    /// 有人在看 `key` 的输出：取回读好的，到时候了在后台再读一次文件，读好了用 `waker` 叫醒。每次显示
    /// 前调用；不看的不读。
    pub fn refresh_background(&mut self, key: u64, now: Instant, waker: Option<&Waker>) {
        let session = self.id;
        if let Some(task) = self.background.tasks.iter_mut().find(|t| t.key == key) {
            task.refresh(session, now, waker);
        }
    }
}

/// 没停成时写给用户的话。
fn stop_failed(error: Option<String>) -> String {
    match error {
        Some(error) => t!(
            "agent-background-stop-failed-with",
            error = alula_agent::failure::redact(&error)
        ),
        None => t!("agent-background-stop-failed").to_owned(),
    }
}

#[cfg(test)]
mod tests;

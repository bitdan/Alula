//! 工作树任务的准备：后台一步步做，做完一步送来一步（[`Step`]）。
//!
//! 建好工作树以后，主工作树的 `.winc/run.json` 里有 `agent-setup` 时先在新工作树里运行它
//! （`terminal::run::setup`），输出显示成一个工具块。成功了才启动 Agent；失败时停下，用户选「重试」
//! 「跳过」或「移除任务」，问题一直排着。运行中也能跳过：先终止命令，再启动 Agent。
//!
//! 命令来自仓库，没同意过时在发出问题那一刻先问：取消时什么也没发生，问题还在输入框里。会话不要了
//! （窗口关掉以外的情况）时正在运行的命令跟着终止。

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use alula_agent::chat::{Event, ToolAction, ToolOutcome};
use winc_config::RunConfig;
use winc_editor::format::Cancel;
use winc_editor::shell::{BackgroundExit, BackgroundOutput, Shell};
use winc_i18n::t;

use super::super::chat::{EntryKind, Session};
use super::new::Prepared;
use crate::{AgentSettings, Wake, Waker, tools};

/// 准备命令的工具块的编号。
const BLOCK: &str = "agent-setup";

/// 一条准备命令：运行什么、怎么运行。用哪个 shell、怎么拼命令行由实现它的一方决定。
pub trait SetupCommand: std::fmt::Debug + Send + Sync {
    /// 配置里的内容，记下用户同意时用。
    fn config(&self) -> &RunConfig;

    /// 显示用的命令行。
    fn line(&self) -> String;

    /// 在工作树 `dir` 里运行，等它结束。输出边到边交给 `output`；`cancel` 取消时连同子进程一起终止。
    fn run(
        &self,
        tools: &Shell,
        dir: &Path,
        cancel: &Cancel,
        output: Box<dyn Fn(String) + Send + Sync>,
    ) -> BackgroundOutput;
}

/// 会话和后台一起拿着的准备命令。
pub type Setup = Arc<dyn SetupCommand>;

/// 查和记用户同意过哪些准备命令。只有 [`SetupApprovals::approved`] 给出的可以不问就运行。
pub trait SetupApprovals {
    /// `repo` 的准备命令，用户同意过现在的内容时。
    fn approved(&self, repo: &Path) -> Option<Setup>;

    /// `repo` 有准备命令、但用户没同意过现在的内容时返回它和问用户时要写明的内容。
    fn unapproved(&self, repo: &Path) -> Option<(Setup, String)>;

    /// 用户同意运行 `repo` 的准备命令 `config`：记下来，内容不变时不再询问。
    fn approve(&mut self, repo: &Path, config: &RunConfig);
}

/// 后台准备工作树的进展。
#[derive(Debug)]
pub enum Step {
    /// 基准快照记好了：分支名、快照的提交号和工作树的目录。
    Snapshot(String, String, PathBuf),
    /// 工作树建好了，附带要告诉用户的话（复制了几个文件，可能为空）。
    Made(String),
    /// 开始运行准备命令。
    Command(String),
    /// 准备命令的输出。
    Output(String),
    /// 准备命令结束了。
    Done(ToolOutcome),
    /// 没有准备命令，可以启动 Agent 了。
    Ready,
    /// 建工作树失败。
    Failed(String),
}

/// 丢掉时终止正在运行的准备命令。
#[derive(Debug, Default)]
pub(crate) struct Stop(pub(super) Cancel);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// 准备命令现在怎样，面板据此给出按钮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupState {
    /// 正在运行。
    Running,
    /// 失败了，等用户选。
    Stuck,
}

/// 在工作树 `dir` 里运行准备命令，进展交给 `send`。
pub(super) fn run_setup(
    shell: &Shell,
    setup: &Setup,
    dir: &Path,
    cancel: &Cancel,
    send: impl Fn(Step) + Clone + Send + Sync + 'static,
) {
    send(Step::Command(setup.line()));
    let live = send.clone();
    let done = setup.run(
        shell,
        dir,
        cancel,
        Box::new(move |text| live(Step::Output(text))),
    );
    let (exit, status, output) = match done.exit {
        BackgroundExit::Code(code) => (Some(code.into()), "completed", String::new()),
        BackgroundExit::Cancelled => (None, "interrupted", String::new()),
        BackgroundExit::Failed(reason) => (None, "failed", reason),
        BackgroundExit::Signal(_) => (None, "failed", done.failure.unwrap_or_default()),
    };
    send(Step::Done(ToolOutcome {
        exit,
        status: status.into(),
        output,
    }));
}

impl Session {
    /// 准备命令在运行，或者停在它上面。
    pub fn setup_state(&self) -> Option<SetupState> {
        let prep = self.prep.as_ref()?;
        if prep.stopping {
            return None;
        }
        if prep.stuck {
            Some(SetupState::Stuck)
        } else {
            prep.command.as_ref().map(|_| SetupState::Running)
        }
    }

    /// 准备的一步做完了；返回 `None` 时接着看下一步。
    pub(super) fn prep_step(&mut self, step: Step) -> Option<Prepared> {
        let prep = self.prep.as_mut()?;
        if prep.stopping {
            match step {
                Step::Snapshot(branch, base, dir) => self.snapshot_ready(branch, base, dir),
                Step::Command(_) | Step::Made(_) | Step::Output(_) => {}
                Step::Done(_) | Step::Ready | Step::Failed(_) => {
                    let prep = self.prep.take()?;
                    if let (Some(command), Step::Done(outcome)) = (prep.command, step) {
                        self.apply(Event::ToolActivity {
                            id: BLOCK.into(),
                            action: ToolAction::Command(command),
                            outcome: Some(outcome),
                        });
                    }
                    if self.task.as_ref().is_some_and(|t| t.base.is_empty()) {
                        self.clear_unmade_tree();
                        self.persist_worker();
                    }
                    return Some(Prepared::Ready);
                }
            }
            return None;
        }
        match step {
            Step::Snapshot(branch, base, dir) => {
                self.snapshot_ready(branch, base, dir);
                None
            }
            Step::Made(summary) => {
                prep.made = true;
                let dir = self.dir.display().to_string();
                let mut text = t!("agent-task-ready", dir = dir);
                if !summary.is_empty() {
                    text = format!("{text}\n{summary}");
                }
                self.push(EntryKind::Note, text);
                None
            }
            Step::Command(command) => {
                prep.command = Some(command.clone());
                self.apply(Event::ToolActivity {
                    id: BLOCK.into(),
                    action: ToolAction::Command(command),
                    outcome: None,
                });
                None
            }
            Step::Output(delta) => {
                self.apply(Event::CommandDelta {
                    id: BLOCK.into(),
                    delta,
                });
                None
            }
            Step::Done(outcome) => {
                let command = prep.command.take().unwrap_or_default();
                let ok = outcome.status == "completed" && outcome.exit == Some(0);
                let go = ok || prep.skip;
                prep.stuck = !go;
                self.apply(Event::ToolActivity {
                    id: BLOCK.into(),
                    action: ToolAction::Command(command),
                    outcome: Some(outcome),
                });
                if go {
                    return Some(self.start_prepared());
                }
                self.push(EntryKind::Error, t!("agent-task-setup-failed"));
                self.unseen = Some(true);
                self.end_worker("setup command failed; waiting for the user to retry or skip");
                Some(Prepared::Stuck)
            }
            Step::Ready => Some(self.start_prepared()),
            Step::Failed(error) => {
                let prep = self.prep.take()?;
                self.clear_unmade_tree();
                let reason = if error == t!("git-snapshot-invalid") {
                    "a Git repository with at least one commit is required"
                } else if error == t!("git-snapshot-busy") {
                    "a merge, rebase or another Git operation is in progress"
                } else if error == t!("agent-lead-git-version") {
                    "Git 2.40 or later is required"
                } else {
                    &error
                };
                self.end_worker(&format!(
                    "worktree preparation failed: {reason}. You can use here."
                ));
                let message = match self.keep_unsent() {
                    true => t!("agent-task-failed-phone", error = error),
                    false => t!("agent-task-failed", error = error),
                };
                self.push(EntryKind::Error, message);
                self.flow.drop_waiting();
                self.task = None;
                self.saved_title = None;
                self.unseen = Some(true);
                if self.links.worker.is_some() {
                    Some(Prepared::Ready)
                } else {
                    Some(Prepared::Failed(prep.prompt))
                }
            }
        }
    }

    /// 工作树准备好了：启动 Agent，排着的问题发出去。
    fn start_prepared(&mut self) -> Prepared {
        if let Some(prep) = self.prep.take() {
            self.begin_worker();
            if self.launch(prep.wake, prep.program, None).is_ok() {
                self.send_waiting();
            } else if self.worker_running() {
                self.flow.drop_waiting();
                self.end_worker("failed to start");
            }
        }
        Prepared::Ready
    }

    /// 不等准备命令了：在运行的先终止，结束后启动 Agent；已经失败的马上启动。
    pub fn skip_setup(&mut self) {
        match (self.setup_state(), &mut self.prep) {
            (Some(SetupState::Running), Some(prep)) => {
                prep.skip = true;
                prep.stop.0.cancel();
            }
            (Some(SetupState::Stuck), _) => {
                self.unseen = None;
                self.start_prepared();
            }
            _ => {}
        }
    }

    /// 再运行一次失败的准备命令 `setup`；没有停在它上面时为 `None`。
    pub fn retry_setup(&mut self, setup: Setup, waker: Option<Waker>) -> Option<SetupJob> {
        let prep = self.prep.as_mut()?;
        let (sender, steps) = mpsc::channel();
        prep.steps = steps;
        prep.stuck = false;
        prep.stop = Stop::default();
        // 先算开始了，按钮不等后台送来第一步。
        prep.command = Some(setup.line());
        let cancel = prep.stop.0.clone();
        self.begin_worker();
        let dir = self
            .links
            .worker
            .as_ref()
            .and_then(|w| w.tree_root())
            .unwrap_or(&self.dir)
            .to_owned();
        self.unseen = None;
        let wake = match waker {
            Some(waker) => waker.session(self.id),
            None => Box::new(|| {}),
        };
        Some(SetupJob {
            id: self.id,
            setup,
            dir,
            cancel,
            sender,
            wake,
        })
    }
}

/// 要在后台再运行一次的准备命令。
pub struct SetupJob {
    id: u64,
    setup: Setup,
    dir: PathBuf,
    cancel: Cancel,
    sender: mpsc::Sender<Step>,
    wake: Wake,
}

impl SetupJob {
    /// 在后台运行它，进展送给会话；没有 `waker`（测试）时就地做完。
    pub fn spawn(self, settings: &AgentSettings, waker: Option<Waker>) {
        let shell = settings.tools.shell.clone();
        tools::spawn(waker, self.id, move || {
            let send = sending(self.sender, self.wake);
            run_setup(&shell, &self.setup, &self.dir, &self.cancel, send);
        });
    }
}

/// 把进展送到 `sender`，再唤醒主线程。
pub(super) fn sending(
    sender: mpsc::Sender<Step>,
    wake: Wake,
) -> impl Fn(Step) + Clone + Send + Sync + 'static {
    let wake = std::sync::Arc::new(wake);
    move |step| {
        if sender.send(step).is_ok() {
            wake();
        }
    }
}

#[cfg(test)]
mod tests;

//! 工作树任务的准备：后台一步步做，做完一步送来一步（[`Step`]）。
//!
//! 建好工作树以后，主工作树的 `.winc/run.json` 里有 `agent-setup` 时先在新工作树里运行它
//! （`terminal::run::setup`），输出显示成一个工具块。成功了才启动 Agent；失败时停下，用户选「重试」
//! 「跳过」或「移除任务」，问题一直排着。运行中也能跳过：先终止命令，再启动 Agent。
//!
//! 命令来自仓库，没同意过时在发出问题那一刻先问：取消时什么也没发生，问题还在输入框里。会话不要了
//! （窗口关掉以外的情况）时正在运行的命令跟着终止。

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use alula_agent::chat::{Event, ToolAction, ToolOutcome};
use winc_config::RunConfig;
use winc_editor::format::Cancel;
use winc_editor::shell::{BackgroundExit, Shell};
use winc_i18n::t;

use super::super::chat::{EntryKind, Session};
use super::new::{Prepared, wake_session};
use crate::app::agent::AgentEvent;
use crate::app::lifecycle::alert::AlertButton;
use crate::app::terminal::run::AgentSetup;
use crate::app::{App, UserEvent};

/// 准备命令的工具块的编号。
const BLOCK: &str = "agent-setup";

/// 后台准备工作树的进展。
#[derive(Debug)]
pub(crate) enum Step {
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
pub(crate) enum SetupState {
    Running,
    /// 失败了，等用户选。
    Stuck,
}

/// 确认框里对准备命令的回答。
#[derive(Debug, Clone)]
pub(crate) struct SetupAnswer {
    /// 为哪段会话问的。
    id: u64,
    repo: PathBuf,
    config: RunConfig,
    /// 同意运行；否则这次跳过它。
    run: bool,
    /// 是点「重试」时问的，不是发出问题时。
    retry: bool,
}

/// 在工作树 `dir` 里运行准备命令，进展交给 `send`。
pub(super) fn run_setup(
    shell: &Shell,
    setup: &AgentSetup,
    dir: &Path,
    cancel: &Cancel,
    send: impl Fn(Step) + Clone + Send + Sync + 'static,
) {
    send(Step::Command(setup.line()));
    let live = send.clone();
    let done = setup.run(shell, dir, cancel, move |text| live(Step::Output(text)));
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
    pub(crate) fn setup_state(&self) -> Option<SetupState> {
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
    pub(super) fn skip_setup(&mut self) {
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
}

impl App {
    /// `repo` 的准备命令还没同意过时弹出确认框，返回真：回答后由 [`App::agent_setup_answered`]
    /// 接着做。`retry` 是点「重试」时问的。
    pub(in crate::app::agent) fn ask_agent_setup(&mut self, repo: &Path, retry: bool) -> bool {
        // 没有窗口（测试）时没法问，没同意过的不会运行。
        if self.agent.view.skip_setup || self.window.handle.is_none() {
            return false;
        }
        let Some((config, detail)) = self.unapproved_agent_setup(repo) else {
            return false;
        };
        let answer = SetupAnswer {
            id: self.agent.chat.id,
            repo: repo.to_path_buf(),
            config,
            run: true,
            retry,
        };
        let buttons = vec![
            AlertButton::new(t!("terminal-run-confirm-action")),
            AlertButton::new(t!("agent-task-setup-skip")),
            AlertButton::cancel(t!("common-cancel")),
        ];
        let message = t!("agent-task-setup-confirm");
        self.show_alert(message, &detail, buttons, None, move |index, _| {
            (index < 2).then(|| {
                let run = index == 0;
                UserEvent::Agent(AgentEvent::Setup(Box::new(SetupAnswer {
                    run,
                    ..answer.clone()
                })))
            })
        });
        true
    }

    /// 回答了要不要运行准备命令：接着发出问题，或者重试。
    pub(in crate::app) fn agent_setup_answered(&mut self, answer: SetupAnswer) {
        if self.agent.chat.id != answer.id {
            return;
        }
        if answer.run {
            self.approve_agent_setup(&answer.repo, &answer.config);
        }
        self.agent.view.skip_setup = !answer.run;
        if answer.retry {
            self.retry_agent_setup();
        } else {
            self.send_agent_input(false);
        }
        self.agent.view.skip_setup = false;
    }

    fn setup_blocked(&mut self) -> bool {
        if self.agent.chat.links.blocked && self.agent.chat.setup_state() == Some(SetupState::Stuck)
        {
            self.flash(t!("agent-lead-wait"));
            return true;
        }
        false
    }

    /// 再运行一次失败的准备命令，用 `.winc/run.json` 里现在的内容；已经删掉它时直接启动 Agent。
    pub(in crate::app::agent) fn retry_agent_setup(&mut self) {
        if self.setup_blocked() {
            return;
        }
        let chat = &self.agent.chat;
        if chat.setup_state() != Some(SetupState::Stuck) {
            return;
        }
        let Some(repo) = chat.task.as_ref().map(|t| t.repo.clone()) else {
            return;
        };
        if self.ask_agent_setup(&repo, true) {
            return;
        }
        let setup = (!self.agent.view.skip_setup)
            .then(|| self.approved_agent_setup(&repo))
            .flatten();
        let Some(setup) = setup else {
            self.skip_agent_setup();
            return;
        };
        let chat = &mut self.agent.chat;
        let Some(prep) = chat.prep.as_mut() else {
            return;
        };
        let (sender, steps) = mpsc::channel();
        prep.steps = steps;
        prep.stuck = false;
        prep.stop = Stop::default();
        // 先算开始了，按钮不等后台送来第一步。
        prep.command = Some(setup.line());
        let cancel = prep.stop.0.clone();
        chat.begin_worker();
        let dir = chat
            .links
            .worker
            .as_ref()
            .and_then(|w| w.tree_root())
            .unwrap_or(&chat.dir)
            .to_owned();
        let id = chat.id;
        chat.unseen = None;
        self.agent.view.follow = true;
        let wake = match self.link.proxy.clone() {
            Some(proxy) => wake_session(proxy, id),
            None => Box::new(|| {}),
        };
        let send = sending(sender, wake);
        let shell = self.format.formatter.shell().clone();
        self.spawn_blocking_then(UserEvent::Agent(AgentEvent::Session(id)), move || {
            run_setup(&shell, &setup, &dir, &cancel, send);
        });
    }

    /// 不等准备命令，启动 Agent。
    pub(in crate::app::agent) fn skip_agent_setup(&mut self) {
        if self.setup_blocked() {
            return;
        }
        self.agent.chat.skip_setup();
        self.agent.view.follow = true;
        self.request_redraw();
    }

    /// 准备命令失败后选「移除任务」。
    pub(in crate::app::agent) fn remove_stuck_agent_task(&mut self) {
        if let Some(row) = self.agent_task_row() {
            self.remove_agent_task(&row);
        }
    }
}

/// 把进展送到 `sender`，再唤醒主线程。
pub(super) fn sending(
    sender: mpsc::Sender<Step>,
    wake: super::new::Wake,
) -> impl Fn(Step) + Clone + Send + Sync + 'static {
    let wake = std::sync::Arc::new(wake);
    move |step| {
        if sender.send(step).is_ok() {
            wake();
        }
    }
}

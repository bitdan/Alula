//! 准备命令的确认框，和「重试」「跳过」「移除任务」。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use winc_config::RunConfig;
use winc_editor::format::Cancel;
use winc_editor::shell::{BackgroundOutput, Shell};
use winc_i18n::t;

use super::{Setup, SetupApprovals, SetupCommand, SetupState};
use crate::app::agent::AgentEvent;
use crate::app::lifecycle::alert::AlertButton;
use crate::app::terminal::run::AgentSetup;
use crate::app::{App, UserEvent};

impl SetupCommand for AgentSetup {
    fn config(&self) -> &RunConfig {
        &self.config
    }

    fn line(&self) -> String {
        self.line()
    }

    fn run(
        &self,
        tools: &Shell,
        dir: &Path,
        cancel: &Cancel,
        output: Box<dyn Fn(String) + Send + Sync>,
    ) -> BackgroundOutput {
        self.run(tools, dir, cancel, output)
    }
}

/// 同意的记录和终端里的运行配置共用，见 `terminal::run::setup`。
impl SetupApprovals for App {
    fn approved(&self, repo: &Path) -> Option<Setup> {
        Some(Arc::new(self.approved_agent_setup(repo)?))
    }

    fn unapproved(&self, repo: &Path) -> Option<(Setup, String)> {
        let (config, detail) = self.unapproved_agent_setup(repo)?;
        let shell = self.config.terminal_shell.clone();
        Some((Arc::new(AgentSetup { config, shell }), detail))
    }

    fn approve(&mut self, repo: &Path, config: &RunConfig) {
        self.approve_agent_setup(repo, config);
    }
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
            .then(|| self.approved(&repo))
            .flatten();
        let Some(setup) = setup else {
            self.skip_agent_setup();
            return;
        };
        let waker = self.agent_waker();
        let chat = &mut self.agent.chat;
        let Some(job) = chat.retry_setup(setup, waker) else {
            return;
        };
        let id = chat.id;
        self.agent.view.follow = true;
        let shell = self.format.formatter.shell().clone();
        self.spawn_blocking_then(UserEvent::Agent(AgentEvent::Session(id)), move || {
            job.run(&shell);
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

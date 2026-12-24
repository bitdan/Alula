//! 借 Agent 面板里选的 Agent 问一个问题（见 `alula_agent::oneshot`），例如生成提交信息。

use std::path::PathBuf;
use std::time::Duration;

use alula_agent::chat::{Backend, Settings};
use alula_agent::oneshot::{self, Failure};
use winc_i18n::t;

use crate::app::App;

/// 一次提问用的 Agent：面板里选的那个，连同它的模型、思考强度和程序路径。
pub(in crate::app) struct OneShot {
    backend: Backend,
    settings: Settings,
    program: Option<PathBuf>,
}

/// 没有得到回答。
#[derive(Debug)]
pub(super) enum AskError {
    Cancelled,
    /// 这个 Agent 在这台电脑上保证不了只读。
    NotReadOnly,
    /// 其他原因，要提示的话。
    Failed(String),
}

impl OneShot {
    pub(super) fn new(backend: Backend, settings: Settings, program: Option<PathBuf>) -> Self {
        Self {
            backend,
            settings,
            program,
        }
    }

    /// 问 `prompt`，返回回答；失败时返回要提示的原因。阻塞，在后台线程调用。
    pub(in crate::app) fn ask(
        &self,
        prompt: String,
        timeout: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<String, String> {
        let dir = self.empty_dir()?;
        oneshot::ask(
            self.backend,
            &dir,
            &self.settings,
            self.program.as_deref(),
            prompt,
            timeout,
            cancelled,
        )
        .map_err(|failure| self.explain(failure))
    }

    /// 同 [`Self::ask`]，但保证改不了文件，见 [`oneshot::ask_read_only`]。
    pub(super) fn ask_read_only(
        &self,
        prompt: String,
        timeout: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<String, AskError> {
        let dir = self.empty_dir().map_err(AskError::Failed)?;
        oneshot::ask_read_only(
            self.backend,
            &dir,
            &self.settings,
            self.program.as_deref(),
            prompt,
            timeout,
            cancelled,
        )
        .map_err(|failure| match failure {
            Failure::Cancelled => AskError::Cancelled,
            Failure::NotReadOnly => AskError::NotReadOnly,
            failure => AskError::Failed(self.explain(failure)),
        })
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：空目录在本机的用户目录里"
    )]
    fn empty_dir(&self) -> Result<PathBuf, String> {
        let agent = self.backend.name();
        // 在自己的空目录里启动：不读项目里的 Agent 配置，远端仓库也能用。不放在公共的临时目录，
        // 免得别的用户在那里预先放上配置。
        let dir = winc_config::state_path()
            .and_then(|state| Some(state.parent()?.join("agent-oneshot")))
            .ok_or_else(|| t!("agent-oneshot-empty", agent = agent))?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir)
    }

    fn explain(&self, failure: Failure) -> String {
        let agent = self.backend.name();
        match failure {
            Failure::Start(e) => start_error(self.backend, &e),
            Failure::Timeout(None) => t!("agent-oneshot-timeout", agent = agent),
            Failure::Timeout(Some(error)) | Failure::Failed(error) if !error.is_empty() => error,
            Failure::SignIn => t!("agent-oneshot-sign-in", agent = agent),
            Failure::Cancelled
            | Failure::Empty
            | Failure::NotReadOnly
            | Failure::Timeout(_)
            | Failure::Failed(_) => t!("agent-oneshot-empty", agent = agent),
        }
    }
}

impl App {
    /// 面板里选的 Agent；Agent 模块关着时为 `None`。
    pub(in crate::app) fn agent_one_shot(&mut self) -> Option<OneShot> {
        if self.config.agent_enabled != Some(true) {
            return None;
        }
        // 还没打开过面板时也用上次选的。
        self.load_agent_saved();
        let chat = &self.agent.chat;
        Some(OneShot {
            backend: chat.backend,
            settings: chat.settings(),
            program: self.agent_program(chat.backend),
        })
    }
}

/// 无法启动 `backend` 时要提示的话。
pub(super) fn start_error(backend: Backend, error: &std::io::Error) -> String {
    match alula_agent::launch::not_found(error) {
        Some(missing) => match &missing.custom {
            Some(path) => t!(
                "agent-chat-path-missing",
                agent = backend.name(),
                path = path.display().to_string(),
                key = format!("agent.{}Path", backend.key())
            ),
            None => t!(
                "agent-chat-not-found",
                agent = backend.name(),
                program = missing.program.clone(),
                key = format!("agent.{}Path", backend.key())
            ),
        },
        None => t!(
            "agent-chat-start-failed",
            agent = backend.name(),
            error = error.to_string()
        ),
    }
}

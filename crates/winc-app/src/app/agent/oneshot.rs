//! 借 Agent 面板里选的 Agent 问一个问题（见 `winc_agent::oneshot`），例如生成提交信息。

use std::path::PathBuf;
use std::time::Duration;

use winc_agent::chat::{Backend, Settings};
use winc_agent::oneshot::{self, Failure};
use winc_i18n::t;

use crate::app::App;

/// 一次提问用的 Agent：面板里选的那个，连同它的模型、思考强度和程序路径。
pub(in crate::app) struct OneShot {
    backend: Backend,
    settings: Settings,
    program: Option<PathBuf>,
}

impl OneShot {
    /// 问 `prompt`，返回回答；失败时返回要提示的原因。阻塞，在后台线程调用。
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：空目录在本机的用户目录里"
    )]
    pub(in crate::app) fn ask(
        &self,
        prompt: String,
        timeout: Duration,
        cancelled: impl Fn() -> bool,
    ) -> Result<String, String> {
        let agent = self.backend.name();
        // 在自己的空目录里启动：不读项目里的 Agent 配置，远端仓库也能用。不放在公共的临时目录，
        // 免得别的用户在那里预先放上配置。
        let dir = winc_config::state_path()
            .and_then(|state| Some(state.parent()?.join("agent-oneshot")))
            .ok_or_else(|| t!("agent-oneshot-empty", agent = agent))?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        oneshot::ask(
            self.backend,
            &dir,
            &self.settings,
            self.program.as_deref(),
            prompt,
            timeout,
            cancelled,
        )
        .map_err(|failure| match failure {
            Failure::Start(e) => start_error(self.backend, &e),
            Failure::Timeout(None) => t!("agent-oneshot-timeout", agent = agent),
            Failure::Timeout(Some(error)) | Failure::Failed(error) if !error.is_empty() => error,
            Failure::SignIn => t!("agent-oneshot-sign-in", agent = agent),
            Failure::Cancelled | Failure::Empty | Failure::Timeout(_) | Failure::Failed(_) => {
                t!("agent-oneshot-empty", agent = agent)
            }
        })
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
    match winc_agent::launch::not_found(error) {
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

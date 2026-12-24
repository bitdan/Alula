//! 启动 Agent 要用的设置，不含窗口。
//!
//! 停放的会话、手机和后台同步用应用一层持有的那一份，配置变了时更新（见 `crate::winc::agents`）；
//! 窗口自己的会话按窗口的配置当场取一份（[`App::agent_settings`]）。

use std::path::PathBuf;

use alula_agent::chat::Backend;
use winc_config::{AgentConfig, Config};

use super::wake::Waker;
use crate::app::App;

/// 启动 Agent 要用的设置。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AgentSettings {
    /// Agent 模块开着。
    pub enabled: bool,
    /// 指定的各 Agent 的程序。
    programs: Vec<(Backend, PathBuf)>,
    /// 手机远程的端口；手机远程关着时为 `None`。
    phone: Option<u16>,
    /// 放新工作树的目录，没设置时用默认的位置。
    pub worktree_root: Option<String>,
    /// `worktree_root` 里的 `~` 指的用户目录。
    pub home: Option<PathBuf>,
}

impl AgentSettings {
    /// 从配置里取；`home` 不在配置里，另外给。
    pub(crate) fn new(config: &Config, home: Option<PathBuf>) -> Self {
        let agent = &config.agent;
        Self {
            enabled: config.agent_enabled == Some(true),
            programs: (Backend::ALL.iter())
                .filter_map(|&backend| Some((backend, program(agent, backend)?)))
                .collect(),
            phone: (agent.phone == Some(true))
                .then(|| agent.phone_port.unwrap_or(alula_remote::DEFAULT_PORT)),
            worktree_root: config.git_worktree_root.clone(),
            home,
        }
    }

    /// 指定的 `backend` 的程序；没指定时为 `None`（在 PATH 里找）。
    pub(crate) fn program(&self, backend: Backend) -> Option<PathBuf> {
        let found = self.programs.iter().find(|(b, _)| *b == backend);
        found.map(|(_, program)| program.clone())
    }

    /// 手机远程应该开在哪个端口上；Agent 或手机远程关着时为 `None`。
    pub(crate) fn phone_port(&self) -> Option<u16> {
        self.phone.filter(|_| self.enabled)
    }

    /// 测试用：`backend` 用程序 `program`。
    #[cfg(test)]
    pub(crate) fn with_program(backend: Backend, program: PathBuf) -> Self {
        Self {
            programs: vec![(backend, program)],
            ..Self::default()
        }
    }
}

/// 配置里指定的 `backend` 的程序；没写或只有空白时为 `None`。
pub(super) fn program(config: &AgentConfig, backend: Backend) -> Option<PathBuf> {
    let program = match backend {
        Backend::Claude => &config.claude_path,
        Backend::Codex => &config.codex_path,
        Backend::Antigravity => &config.antigravity_path,
    };
    (program.as_deref().map(str::trim))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

impl App {
    /// 本窗口的会话用的设置。
    pub(crate) fn agent_settings(&self) -> AgentSettings {
        AgentSettings::new(&self.config, self.git.home.clone())
    }

    /// 把 `home` 换成本窗口的仓库所在系统的用户目录；每个事件后都调用，没变时不分配内存。
    pub(crate) fn copy_git_home(&self, home: &mut Option<PathBuf>) {
        if *home != self.git.home {
            home.clone_from(&self.git.home);
        }
    }

    /// 本窗口的会话叫醒主线程的办法；没有事件循环（测试中）时为 `None`。
    pub(in crate::app::agent) fn agent_waker(&self) -> Option<Waker> {
        self.link.proxy.clone().map(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_come_from_the_config_alone() {
        let mut config = Config::default();
        assert_eq!(AgentSettings::new(&config, None), AgentSettings::default());

        config.agent.codex_path = Some("  /opt/codex ".into());
        config.agent.claude_path = Some("  ".into());
        config.agent.phone = Some(true);
        config.git_worktree_root = Some("~/trees".into());
        let settings = AgentSettings::new(&config, Some("/home/me".into()));
        assert_eq!(settings.program(Backend::Codex), Some("/opt/codex".into()));
        assert_eq!(settings.program(Backend::Claude), None, "只有空白");
        assert_eq!(settings.worktree_root.as_deref(), Some("~/trees"));
        assert_eq!(settings.home, Some("/home/me".into()));
        assert_eq!(settings.phone_port(), None, "Agent 关着");

        config.agent_enabled = Some(true);
        let port = |config: &Config| AgentSettings::new(config, None).phone_port();
        assert_eq!(port(&config), Some(alula_remote::DEFAULT_PORT));
        config.agent.phone_port = Some(4000);
        assert_eq!(port(&config), Some(4000));
        config.agent.phone = None;
        assert_eq!(port(&config), None);
    }
}

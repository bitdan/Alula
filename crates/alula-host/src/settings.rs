//! 启动 Agent 要用的设置，不含窗口。
//!
//! 停放的会话、手机和后台同步用应用一层持有的那一份，配置变了时更新（见 `winc_app::winc::agents`）；
//! 窗口自己的会话按窗口的配置当场取一份（`App::agent_settings`，见 [`ui`]）。

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use alula_agent::chat::Backend;
use winc_config::{AgentConfig, Config};

use crate::Tools;

/// 启动 Agent 要用的设置。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentSettings {
    /// Agent 模块开着。
    pub enabled: bool,
    /// 桌面对话允许原生后续建议。
    pub suggestions: bool,
    /// 指定的各 Agent 的程序。
    programs: Vec<(Backend, PathBuf)>,
    /// 手机远程的端口；手机远程关着时为 `None`。
    phone: Option<u16>,
    /// 用户填写的这台电脑的 Tailscale 地址，写进配对二维码。
    pub phone_tailscale: Option<IpAddr>,
    /// 互传收到的文件放在哪里；没设过时为 `None`，用 [`crate::phone::transfer::folder`] 说的默认位置。
    pub transfer_folder: Option<PathBuf>,
    /// 对话里的图片保留多少天，0 是一直保留。
    pub image_days: u16,
    /// 手机远程只听本机的回环地址。不在配置里，由外壳给。
    pub phone_loopback: bool,
    /// 放新工作树的目录，没设置时用默认的位置。
    pub worktree_root: Option<String>,
    /// `worktree_root` 里的 `~` 指的用户目录。
    pub home: Option<PathBuf>,
    /// 在后台运行 `git` 和准备命令要用的。
    pub tools: Tools,
}

impl AgentSettings {
    /// 从配置里取；`home`、shell 的环境和信任过的仓库不在配置里，由外壳另外给。
    pub fn new(config: &Config, home: Option<PathBuf>) -> Self {
        let agent = &config.agent;
        Self {
            suggestions: agent.suggestions == Some(true),
            enabled: config.agent_enabled == Some(true),
            programs: (Backend::ALL.iter())
                .filter_map(|&backend| Some((backend, program(agent, backend)?)))
                .collect(),
            phone: (agent.phone == Some(true))
                .then(|| agent.phone_port.unwrap_or(alula_remote::DEFAULT_PORT)),
            phone_tailscale: (agent.phone_tailscale.as_deref())
                .and_then(AgentConfig::tailscale_address),
            transfer_folder: (agent.transfer_folder.as_deref().map(str::trim))
                .filter(|folder| !folder.is_empty())
                .map(PathBuf::from),
            image_days: agent.image_days.unwrap_or(crate::media::KEEP_DAYS),
            phone_loopback: false,
            worktree_root: config.git_worktree_root.clone(),
            home,
            tools: Tools::new(config),
        }
    }

    /// 配置改成了 `config`：不在配置里的照旧。
    pub fn reconfigure(&mut self, config: &Config) {
        let old = std::mem::take(self);
        *self = Self::new(config, old.home);
        self.phone_loopback = old.phone_loopback;
        self.tools.shell = old.tools.shell;
        self.tools.trusted = old.tools.trusted;
    }

    /// 指定的 `backend` 的程序；没指定时为 `None`（在 PATH 里找）。
    pub fn program(&self, backend: Backend) -> Option<PathBuf> {
        let found = self.programs.iter().find(|(b, _)| *b == backend);
        found.map(|(_, program)| program.clone())
    }

    /// 手机远程应该开在哪个端口上；Agent 或手机远程关着时为 `None`。
    pub fn phone_port(&self) -> Option<u16> {
        self.phone.filter(|_| self.enabled)
    }

    /// 测试用：`backend` 用程序 `program`。
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_program(backend: Backend, program: PathBuf) -> Self {
        Self {
            programs: vec![(backend, program)],
            ..Self::default()
        }
    }
}

/// `backend` 的程序在哪里：`custom` 是指定的，没指定时在 `PATH` 里找；找不到时为 `None`。
pub fn agent_command(backend: Backend, custom: Option<&Path>) -> Option<PathBuf> {
    alula_agent::launch::resolve(backend.program(), custom).ok()
}

/// 配置里指定的 `backend` 的程序；没写或只有空白时为 `None`。
pub fn program(config: &AgentConfig, backend: Backend) -> Option<PathBuf> {
    let program = match backend {
        Backend::Claude => &config.claude_path,
        Backend::Codex => &config.codex_path,
        Backend::Antigravity => &config.antigravity_path,
    };
    (program.as_deref().map(str::trim))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

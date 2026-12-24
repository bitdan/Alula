//! 三家 Agent 装没装、登录没有，没有的话要在这台机器上做什么。
//!
//! 只运行各家自己的检查命令，看退出码；它们的输出直接丢掉，凭据和账号不读取、不显示。

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use alula_host::{Backend, agent_command, program};
use winc_config::Config;
use winc_i18n::t;

use crate::print;

/// 检查命令最多等这么久，它可能要联网。
const PATIENCE: Duration = Duration::from_secs(20);

/// 逐家说明。
pub fn status(config: &Config) {
    for backend in Backend::ALL {
        let name = backend.name();
        let custom = program(&config.agent, backend);
        let Some(found) = agent_command(backend, custom.as_deref()) else {
            print(&t!(
                "host-agent-missing",
                agent = name,
                how = install(backend)
            ));
            continue;
        };
        let path = found.display().to_string();
        let login = alula_host::login_command(backend, custom.as_deref());
        print(&match signed_in(&found, backend) {
            Some(true) => t!("host-agent-ready", agent = name, path = path),
            Some(false) => t!(
                "host-agent-signed-out",
                agent = name,
                path = path,
                command = login
            ),
            None => t!(
                "host-agent-unknown",
                agent = name,
                path = path,
                command = login
            ),
        });
    }
    let file = crate::systemd::env_file().unwrap_or_default();
    print(&t!("host-agent-gateway", file = file.display().to_string()));
}

/// 怎么安装。
fn install(backend: Backend) -> String {
    match backend {
        Backend::Claude => "npm install -g @anthropic-ai/claude-code".to_owned(),
        Backend::Codex => "npm install -g @openai/codex".to_owned(),
        Backend::Antigravity => t!("host-agent-install-antigravity").to_owned(),
    }
}

/// 登录没有；这家没有检查的命令，或者没能运行时为 `None`。
fn signed_in(program: &Path, backend: Backend) -> Option<bool> {
    let args: &[&str] = match backend {
        Backend::Claude => &["auth", "status"],
        Backend::Codex => &["login", "status"],
        Backend::Antigravity => return None,
    };
    let mut child = (Command::new(program).args(args))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let since = Instant::now();
    loop {
        if let Some(status) = child.try_wait().ok()? {
            return Some(status.success());
        }
        if since.elapsed() > PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

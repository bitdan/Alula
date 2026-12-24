//! 装成 systemd 的用户服务：`alula-host service install`、`uninstall`，和 `status` 里的那一部分。
//!
//! 只写当前用户自己的单元文件，用 `systemctl --user` 管理，不需要也不要求 root。开机时没登录也要运行的话，
//! 用户要自己打开 linger，这里只说明命令。

#![cfg_attr(
    not(target_os = "linux"),
    allow(dead_code, reason = "只有 Linux 上有 systemd")
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use winc_i18n::t;

use crate::{log, print, signals};

/// 单元的名字。
const UNIT: &str = "alula-host.service";

/// 从终端带给服务的环境变量，都不是秘密。
const KEPT: [&str; 8] = [
    "PATH",
    "LANG",
    "LC_ALL",
    "XDG_CONFIG_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
];

/// 单元文件的内容：运行 `program`，环境里带上 `vars`，另外读 `extra` 文件里的（可以没有）。
fn unit(program: &Path, vars: &[(&str, String)], extra: &Path) -> String {
    let vars: String = (vars.iter())
        .map(|(name, value)| format!("Environment={}\n", quote(&format!("{name}={value}"))))
        .collect();
    // 停止时只告诉服务自己：它先通知设备，再结束各个 Agent；都一起收到信号的话 Agent 会先死掉。
    // 数据目录被桌面版占着时会退出，隔半分钟再试。
    format!(
        "\
[Unit]
Description=Alula agent service
StartLimitIntervalSec=0

[Service]
Type=exec
ExecStart={program} run
{vars}EnvironmentFile=-{extra}
Restart=on-failure
RestartSec=30
KillMode=mixed
TimeoutStopSec=30

[Install]
WantedBy=default.target
",
        program = quote(&program.to_string_lossy()).replace('$', "$$"),
        extra = extra.to_string_lossy().replace('%', "%%"),
    )
}

/// 单元文件里带引号的写法；`%` 是 systemd 的占位符。
fn quote(text: &str) -> String {
    let text = text.replace('\\', r"\\").replace('"', "\\\"");
    format!("\"{}\"", text.replace('%', "%%"))
}

/// 用户自己的配置目录。
fn config_home() -> Result<PathBuf, String> {
    (std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .filter(|dir| dir.is_absolute())
        .or_else(|| Some(crate::home()?.join(".config")))
        .ok_or_else(|| t!("host-no-home").to_owned())
}

fn unit_path() -> Result<PathBuf, String> {
    Ok(config_home()?.join("systemd").join("user").join(UNIT))
}

/// 用网关等要的环境变量放在这个文件里，由用户自己写。
pub fn env_file() -> Option<PathBuf> {
    Some(winc_config::config_path()?.with_file_name("host.env"))
}

fn systemctl(args: &[&str]) -> std::io::Result<Output> {
    (Command::new("systemctl").arg("--user").args(args))
        .stdin(Stdio::null())
        .output()
}

/// 运行 `systemctl --user`，没成时返回它说的原因。
fn control(args: &[&str]) -> Result<(), String> {
    let done = systemctl(args).map_err(|e| t!("host-systemd-missing", error = e.to_string()))?;
    if done.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&done.stderr).trim().to_owned();
    Err(t!("host-systemd-failed", error = why))
}

/// `systemctl --user` 答的一个词，例如 `active`；问不到时为空。
fn asked(args: &[&str]) -> String {
    let answer = systemctl(args).map(|done| done.stdout).unwrap_or_default();
    String::from_utf8_lossy(&answer).trim().to_owned()
}

/// 只有 Linux 上能装，而且不能是 root。
fn allowed() -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err(t!("host-unsupported").to_owned());
    }
    if signals::is_root() {
        return Err(t!("host-service-root").to_owned());
    }
    Ok(())
}

/// 写单元文件，设成自动启动，现在就启动。已经在运行的不重启。
///
/// # Errors
///
/// 写不了文件，或者 systemd 不接受时返回原因。
pub fn install() -> Result<(), String> {
    allowed()?;
    let failed = |e: std::io::Error| t!("host-service-write-failed", error = e.to_string());
    let program = std::env::current_exe().map_err(failed)?;
    let path = unit_path()?;
    let extra = env_file().ok_or_else(|| t!("host-no-home").to_owned())?;
    // systemd 给用户服务的 PATH 里常常没有 `~/.local/bin`、nvm 这些，找不到 Agent：用装的时候终端里的。
    // 目录也要和终端里的一样，不然命令找不到服务。只带这几个，免得把终端里的密钥写进文件。
    let vars: Vec<(&str, String)> = KEPT
        .into_iter()
        .filter_map(|name| Some((name, std::env::var(name).ok().filter(|v| !v.is_empty())?)))
        .collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(failed)?;
    }
    let running = asked(&["is-active", UNIT]) == "active";
    winc_config::files::write_atomic(&path, &unit(&program, &vars, &extra)).map_err(failed)?;
    control(&["daemon-reload"])?;
    control(&["enable", "--now", UNIT])?;
    print(&t!(
        "host-service-installed",
        path = path.display().to_string()
    ));
    if running {
        print(&t!("host-service-restart", command = RESTART));
    }
    if !lingers() {
        print(&t!("host-service-linger", command = linger_command()));
    }
    Ok(())
}

/// 停止服务，去掉单元文件。设置、设备和会话记录都留着。
///
/// # Errors
///
/// 停不了或删不掉时返回原因。
pub fn uninstall() -> Result<(), String> {
    allowed()?;
    let path = unit_path()?;
    if !path.exists() {
        print(t!("host-service-absent"));
        return Ok(());
    }
    control(&["disable", "--now", UNIT])?;
    std::fs::remove_file(&path)
        .map_err(|e| t!("host-service-write-failed", error = e.to_string()))?;
    control(&["daemon-reload"])?;
    print(t!("host-service-removed"));
    Ok(())
}

/// 重启服务的命令，由用户自己运行。
pub const RESTART: &str = "systemctl --user restart alula-host";

/// 说明装没装、在不在运行、开机会不会启动。
pub fn status() {
    if !cfg!(target_os = "linux") {
        return;
    }
    if !unit_path().is_ok_and(|path| path.exists()) {
        return print(t!("host-service-absent"));
    }
    let known = |word: String| match word.is_empty() {
        true => "unknown".to_owned(),
        false => word,
    };
    print(&t!(
        "host-service-state",
        active = known(asked(&["is-active", UNIT])),
        enabled = known(asked(&["is-enabled", UNIT]))
    ));
    if !lingers() {
        print(&t!("host-service-linger", command = linger_command()));
    }
}

/// 没登录时用户服务也会运行。问不到时当作没有，多提醒一次不要紧。
fn lingers() -> bool {
    let user = signals::user().to_string();
    let args = ["show-user", &user, "--property=Linger", "--value"];
    let answer = Command::new("loginctl").args(args).output();
    answer.is_ok_and(|done| String::from_utf8_lossy(&done.stdout).trim() == "yes")
}

fn linger_command() -> String {
    match std::env::var("USER") {
        Ok(user) if !user.is_empty() => format!("sudo loginctl enable-linger {user}"),
        _ => "sudo loginctl enable-linger".to_owned(),
    }
}

/// 以 root 运行时提醒。
pub fn warn_root() {
    if signals::is_root() {
        log(t!("host-as-root"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_stops_politely_and_quotes_what_it_runs() {
        let vars = [("PATH", "/usr/bin:/home/a b/100%/bin".to_owned())];
        let text = unit(
            Path::new("/home/a b/$x/alula-host"),
            &vars,
            Path::new("/home/a b/.config/alula/host.env"),
        );
        for line in [
            r#"ExecStart="/home/a b/$$x/alula-host" run"#,
            r#"Environment="PATH=/usr/bin:/home/a b/100%%/bin""#,
            "EnvironmentFile=-/home/a b/.config/alula/host.env",
            "KillMode=mixed",
            "TimeoutStopSec=30",
            "Restart=on-failure",
            "WantedBy=default.target",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}\n{text}");
        }
        assert!(!text.contains("User="), "用户服务不换用户");
        assert_eq!(quote("a\"b\\c"), r#""a\"b\\c""#);
    }
}

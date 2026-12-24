//! `alula-host`：没有界面的后台服务，让手机操作这台机器上的 Agent。
//!
//! 会话、手机服务和安全规则都在核心 [`alula_host`] 里，这里只有主循环（[`service`]）、命令行
//! （[`cli`]）、命令和服务之间的通道（[`control`]）、退出的信号（[`signals`]）、准备命令的批准记录
//! （[`setup`]）、装成系统服务（[`systemd`]）和各家 Agent 的检查（[`agents`]）。不加载字体，不连显示服务。

// 测试只访问本机。
#![cfg_attr(test, allow(clippy::disallowed_methods))]

mod agents;
mod cli;
mod control;
mod service;
mod setup;
mod signals;
mod systemd;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;

use alula_host::AgentSettings;
use alula_host::data::Claim;
use winc_config::{Config, Json, State};
use winc_i18n::{Locale, LocaleChoice, t};

use cli::{Ask, Command};
use control::{Listener, Unreachable};
use service::{Message, Service};
use setup::Approvals;

/// 写一行日志。不要写密钥、配对链接和对话内容。
fn log(text: &str) {
    let _ = writeln!(std::io::stderr().lock(), "alula-host: {text}");
}

fn main() -> ExitCode {
    winc_i18n::set_locale(Locale::terminal());
    let args = std::env::args_os().skip(1);
    let done = match cli::parse(args.map(|arg| arg.to_string_lossy().into_owned())) {
        Ok(Command::Help) => {
            print(t!("host-usage"));
            Ok(())
        }
        Ok(Command::Version) => {
            print(&format!(
                "alula-host {}",
                winc_version::product::BUILD_VERSION
            ));
            Ok(())
        }
        Ok(Command::Run { port, loopback }) => run(port, loopback),
        Ok(Command::Install) => systemd::install(),
        Ok(Command::Uninstall) => systemd::uninstall(),
        Ok(Command::Status) => status(),
        Ok(Command::Ask(ask)) => tell(&ask),
        Err(what) => {
            if !what.is_empty() {
                log(&t!("host-bad-arguments", what = what));
            }
            eprintln!("{}", t!("host-usage"));
            return ExitCode::from(2);
        }
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            log(&why);
            ExitCode::FAILURE
        }
    }
}

/// 写到标准输出；对方不收了也不要紧。
fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}").and_then(|()| out.flush());
}

/// 状态文件，和它所在的目录。
fn state() -> Result<(PathBuf, PathBuf), String> {
    let file = winc_config::state_path().ok_or_else(|| t!("host-no-home").to_owned())?;
    let dir = file.parent().ok_or_else(|| t!("host-no-home").to_owned())?;
    Ok((file.clone(), dir.to_path_buf()))
}

/// 用户目录。
fn home() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    (std::env::var_os(key).filter(|home| !home.is_empty())).map(PathBuf::from)
}

/// 建状态目录：不存在时只给本人看。
fn create(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

// ---- 服务 ----

fn run(port: Option<u16>, loopback: bool) -> Result<(), String> {
    systemd::warn_root();
    let (file, dir) = state()?;
    let shown = dir.display().to_string();
    // 占着目录直到退出，先于读取里面的任何东西。
    let _claim = (create(&dir).and_then(|()| Claim::alone(&dir)))
        .map_err(|e| {
            t!(
                "host-data-failed",
                dir = shown.as_str(),
                error = e.to_string()
            )
        })?
        .ok_or_else(|| t!("host-data-busy", dir = shown.as_str()))?;
    alula_host::use_user_data();

    let (mut config, problems) = Config::load();
    if let Some(language) = &config.language {
        winc_i18n::set_locale(LocaleChoice::resolve(language));
    }
    for problem in &problems {
        log(&t!("host-config-problem", problem = problem.to_string()));
    }
    // 运行它就是要用这两样，不看设置里的开关。
    config.agent_enabled = Some(true);
    config.agent.phone = Some(true);
    config.agent.phone_port = port.or(config.agent.phone_port);
    winc_editor::proxy::configure(&config);

    let state = State::load_from(&file);
    let mut settings = AgentSettings::new(&config, home());
    settings.phone_loopback = loopback;
    // 没有记录的仓库按不信任处理。
    settings.tools.trusted = state.trusted_repos().to_vec();
    let approvals = Approvals::new(state, file, config.terminal_shell.as_deref());

    let (sender, messages) = mpsc::channel();
    let quit = sender.clone();
    signals::on_quit(move || _ = quit.send(Message::Quit)).map_err(|e| e.to_string())?;
    let control = sender.clone();
    let service = Service::start(settings, approvals, (sender, messages))?;
    if loopback {
        log(t!("host-loopback"));
    }
    // 听不了时已经配对的设备照样能用。
    let listener = Listener::start(&dir, move |id, said| {
        let _ = control.send(Message::Control(id, said));
    });
    if let Err(error) = &listener {
        log(&t!("host-control-failed", error = error.to_string()));
    }
    service.run();
    Ok(())
}

// ---- 交给运行中的服务 ----

/// 服务装没装、在不在运行，各家 Agent 能不能用。
fn status() -> Result<(), String> {
    systemd::status();
    if let Err(why) = tell(&Ask::Status) {
        print(&why);
    }
    print("");
    agents::status(&Config::load().0);
    Ok(())
}

fn tell(ask: &Ask) -> Result<(), String> {
    let mut failed = None;
    let reached = control::ask(&state()?.1, ask, |answer| match show(answer) {
        Ok(()) => {}
        Err(why) => failed = Some(why),
    });
    match (reached, failed) {
        (_, Some(why)) => Err(why),
        (Ok(()), None) => Ok(()),
        (Err(Unreachable::NotRunning), _) => Err(t!("host-not-running").to_owned()),
        (Err(Unreachable::Unsupported), _) => Err(t!("host-unsupported").to_owned()),
        (Err(Unreachable::Failed(error)), _) => {
            Err(t!("host-unreachable", error = error.to_string()))
        }
    }
}

/// 显示服务的一行答复。
///
/// # Errors
///
/// 没做成时返回服务给的原因。
fn show(answer: &Json) -> Result<(), String> {
    let part = |key: &str| answer.get(key).and_then(Json::as_str);
    let list = |key: &str| answer.get(key).and_then(Json::as_array);
    if let Some(why) = part("error") {
        return Err(why.to_owned());
    }
    if let (Some(code), Some(link)) = (part("code"), part("link")) {
        print(&code_out(code, std::io::stdout().is_terminal()));
        print(t!("host-pair-scan"));
        print(&format!("\n{link}\n"));
        let addresses = list("addresses").unwrap_or_default();
        let addresses: Vec<&str> = addresses.iter().filter_map(Json::as_str).collect();
        print(&t!("host-pair-addresses", addresses = addresses.join(" ")));
    }
    if let Some(name) = part("paired") {
        print(&t!("host-paired", name = name));
    }
    if let Some(version) = part("version") {
        let number = |key: &str| (answer.get(key).and_then(Json::as_number)).unwrap_or_default();
        print(&t!(
            "host-status-running",
            version = version,
            port = number("port").to_string(),
            paired = number("paired").to_string(),
            online = number("online").to_string()
        ));
        let mine = winc_version::product::BUILD_VERSION;
        if version != mine {
            let command = systemd::RESTART;
            print(&t!("host-status-old", version = mine, command = command));
        }
    }
    if let (Some(name), Some(access)) = (part("changed"), part("access")) {
        print(&t!("host-access-changed", name = name, access = access));
    }
    if let Some(name) = part("revoked") {
        print(&t!("host-revoked", name = name));
    }
    match list("devices") {
        Some([]) => print(t!("host-no-devices")),
        Some(devices) => devices.iter().for_each(|device| print(&row(device))),
        None => {}
    }
    Ok(())
}

/// 一台设备一行：编号的开头、名字、系统、权限、在不在线。
fn row(device: &Json) -> String {
    let part = |key: &str| (device.get(key).and_then(Json::as_str)).unwrap_or_default();
    let id: String = part("id").chars().take(10).collect();
    let online = match device.get("online").and_then(Json::as_bool) {
        Some(true) => t!("host-device-online"),
        _ => t!("host-device-offline"),
    };
    let (name, platform, access) = (part("name"), part("platform"), part("access"));
    format!("{id}  {name}  {platform}  {access}  {online}")
}

/// 二维码；在终端里固定用白底黑字，深色和浅色的主题都扫得出来。
fn code_out(code: &str, terminal: bool) -> String {
    match terminal {
        true => (code.lines())
            .map(|line| format!("\x1b[30;107m{line}\x1b[0m\n"))
            .collect(),
        false => code.to_owned(),
    }
}

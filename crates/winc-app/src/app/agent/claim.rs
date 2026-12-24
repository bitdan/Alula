//! 不和后台服务（`alula-host`）同时用一份数据，见 [`alula_host::data`]。

use std::io::IsTerminal;
use std::path::Path;
use std::sync::OnceLock;

use alula_host::data::Claim;
use winc_i18n::t;

/// 占着状态目录，直到进程结束。
static CLAIM: OnceLock<Claim> = OnceLock::new();

/// 占着状态文件 `state` 所在的目录；后台服务在用时说明原因并退出。
///
/// 锁不了（例如文件系统不支持）时照常启动，和以前一样。没有状态文件（测量）时什么也不做。
pub(crate) fn or_exit(state: Option<&Path>) {
    let Some(dir) = state.and_then(Path::parent) else {
        return;
    };
    match Claim::shared(dir) {
        Ok(Some(claim)) => _ = CLAIM.set(claim),
        Ok(None) => {
            let text = t!("host-desktop-busy");
            eprintln!("winc: {text}");
            // 从图标启动时没有终端可看。
            if !std::io::stderr().is_terminal() {
                show(text);
            }
            std::process::exit(1);
        }
        Err(_) => {}
    }
}

#[cfg(windows)]
fn show(text: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title(winc_version::product::NAME)
        .set_description(text)
        .show();
}

/// 窗口还没有建，用系统自带的命令；没有这个命令时只有终端里的说明。
#[cfg(not(windows))]
fn show(text: &str) {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("osascript");
        for line in ["on run argv", "display alert (item 1 of argv)", "end run"] {
            command.args(["-e", line]);
        }
        command
    } else {
        let mut command = std::process::Command::new("notify-send");
        command.arg(winc_version::product::NAME);
        command
    };
    let _ = command.arg(text).status();
}

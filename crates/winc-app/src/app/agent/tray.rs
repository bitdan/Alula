//! 关掉最后一个窗口后留在托盘：Agent 接着干活，手机也还连得上。只在 Windows 上有。
//!
//! 走的是 macOS 上「关窗口不退出」的那条路：标签和目录都关掉，未保存的内容写入备份或逐个询问，
//! 会话停放起来（见 [`super::hub`]），窗口隐藏。不同的是这里记下关掉的是什么（[`Left`]），从托盘
//! 打开时照样打开；从托盘退出时也按它记现场，下次启动和直接退出一样。
//!
//! 只在有东西要接着跑时才留下（[`App::stays_in_tray`]），否则和以前一样关窗口就退出。菜单里的
//! 退出、重新启动和安装更新直接走退出流程，不经过这里。图标的增减由 `crate::winc` 办理。

use std::path::PathBuf;

use winc_config::{Session, Tab};
use winc_i18n::t;

use crate::app::App;
use crate::winc::WindowProxy;

/// 在托盘图标上做的事。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code, reason = "只有 Windows 上有托盘"))]
pub enum TrayAction {
    /// 重新打开窗口。
    Open,
    /// 退出整个应用。
    Quit,
}

/// 关掉最后一个窗口时，窗口里开着什么。
#[derive(Debug)]
pub(crate) enum Left {
    /// 目录或项目文件。
    Folder(PathBuf),
    /// 没有打开目录时的标签。
    Tabs(Box<Session>),
}

/// 托盘图标的状态，各窗口共用。
#[derive(Debug, Default)]
pub(crate) struct Tray {
    /// 图标；有窗口开着时没有。
    icon: Option<Icon>,
    /// 图标放不上去：之后关掉最后一个窗口照旧退出。
    failed: bool,
    /// 这次运行里已经说过一次「还在运行」。
    told: bool,
    /// 测试用：代替系统的托盘；为 `None` 时和没有托盘的平台一样。
    #[cfg(test)]
    pub(crate) test: Option<TestTray>,
}

/// 测试用的托盘。
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct TestTray {
    /// 图标放不上去。
    pub(crate) broken: bool,
}

impl Tray {
    /// 这个平台上有能用的托盘。
    pub(crate) fn usable(&self) -> bool {
        #[cfg(test)]
        return self.test.is_some() && !self.failed;
        #[cfg(not(test))]
        return cfg!(windows) && !self.failed;
    }

    pub(crate) fn shown(&self) -> bool {
        self.icon.is_some()
    }

    /// 放上图标；放不上时返回假，以后也不再试。
    pub(crate) fn show(&mut self, proxy: Option<WindowProxy>) -> bool {
        #[cfg(test)]
        let icon = (self.test.as_ref())
            .filter(|test| !test.broken)
            .and_then(|_| Icon::new(proxy));
        #[cfg(not(test))]
        let icon = Icon::new(proxy);
        self.icon = icon;
        self.failed = self.icon.is_none();
        !self.failed
    }

    pub(crate) fn hide(&mut self) {
        self.icon = None;
    }

    /// 有图标时在它旁边弹出通知。
    pub(crate) fn notify(&mut self, text: &str) {
        if let Some(icon) = &mut self.icon {
            icon.notify(text);
        }
    }

    /// 第一次留在托盘时说一声，免得用户以为已经退出。`left` 为真时另有一条「还有几个 Agent 在
    /// 跑」，不重复说。
    pub(crate) fn introduce(&mut self, left: bool) {
        if !std::mem::replace(&mut self.told, true) && !left {
            self.notify(t!("agent-tray-running"));
        }
    }

    /// 测试用：弹出过的通知。
    #[cfg(test)]
    pub(crate) fn said(&self) -> &[String] {
        self.icon.as_ref().map_or(&[], |icon| &icon.said)
    }
}

/// 系统的托盘图标。
#[cfg(all(windows, not(test)))]
#[derive(Debug)]
struct Icon(crate::windows::TrayIcon);

#[cfg(all(windows, not(test)))]
impl Icon {
    fn new(proxy: Option<WindowProxy>) -> Option<Self> {
        let act = move |action| {
            if let Some(proxy) = &proxy {
                let event = super::AgentEvent::Tray(action);
                let _ = proxy.send_event(crate::app::UserEvent::Agent(event));
            }
        };
        let tip = winc_version::product::NAME;
        crate::windows::TrayIcon::new(tip, t!("agent-tray-open"), t!("cmd-quit"), Box::new(act))
            .map(Self)
    }

    fn notify(&mut self, text: &str) {
        self.0.notify(winc_version::product::NAME, text);
    }
}

/// 没有托盘的平台上放不上去；测试中只记下通知。
#[cfg(any(test, not(windows)))]
#[derive(Debug)]
struct Icon {
    said: Vec<String>,
}

#[cfg(any(test, not(windows)))]
impl Icon {
    fn new(_proxy: Option<WindowProxy>) -> Option<Self> {
        cfg!(test).then(|| Self { said: Vec::new() })
    }

    fn notify(&mut self, text: &str) {
        self.said.push(text.to_owned());
    }
}

impl App {
    /// 现在关掉最后一个窗口的话，应用是否留在托盘：开关没关，而且有 Agent 没做完，或者开着手机
    /// 远程。临时打开（`--wait`、`-`）和测量时没有状态文件，总是退出。
    pub(in crate::app) fn stays_in_tray(&self) -> bool {
        let agent = &self.config.agent;
        let hub = self.link.shared.agents.borrow();
        agent.tray != Some(false)
            && self.config.agent_enabled == Some(true)
            && self.store.state_path.is_some()
            && hub.tray.usable()
            && (agent.phone == Some(true) || hub.schedule.pending() || hub.active() > 0)
    }

    /// 系统要求关闭窗口。用户关的（Alt+F4、任务栏）和点关闭按钮一样；安装程序等别的程序要求的，
    /// 关的又是最后一个窗口时，意思是退出，不留在托盘。
    pub(in crate::app) fn close_requested(&mut self) {
        #[cfg(windows)]
        let by_user = crate::windows::take_closed_by_user();
        #[cfg(not(windows))]
        let by_user = true;
        self.close_requested_by(by_user);
    }

    fn close_requested_by(&mut self, by_user: bool) {
        let last = !self.is_settings_window() && !self.link.shared.others();
        if !by_user && last && self.stays_in_tray() {
            self.ask_quit();
        } else {
            self.request_close_window();
        }
    }

    /// 窗口要关了：留在托盘的话，记下开着什么。在关掉标签之前调用。
    pub(super) fn note_left(&mut self) {
        if self.link.shared.others() || !self.link.shared.agents.borrow().tray.usable() {
            return;
        }
        self.agent.left = match self.session_key() {
            Some(folder) => Some(Left::Folder(folder)),
            None => (self.standalone_session(true)).map(|tabs| Left::Tabs(Box::new(tabs))),
        };
    }

    /// 留在托盘时，关掉的窗口里开着的目录。
    pub(in crate::app) fn left_folder(&self) -> Option<PathBuf> {
        match &self.agent.left {
            Some(Left::Folder(folder)) => Some(folder.clone()),
            _ => None,
        }
    }

    /// 留在托盘时，关掉的窗口里没有目录的标签。
    pub(in crate::app) fn left_tabs(&self) -> Option<Session> {
        match &self.agent.left {
            Some(Left::Tabs(session)) => Some(session.as_ref().clone()),
            _ => None,
        }
    }

    /// 从托盘回来：照关掉时的样子打开，再切到前台。
    pub(crate) fn return_from_tray(&mut self) {
        match self.agent.left.take() {
            Some(Left::Folder(folder)) => self.open_folder_now(&folder),
            Some(Left::Tabs(session)) => {
                let files: Vec<_> = (session.tabs.iter())
                    .map(|tab| match tab {
                        Tab::File(path) => Some(path),
                        Tab::Untitled(_) => None,
                    })
                    .collect();
                files.iter().flatten().for_each(|path| self.open_path(path));
                // 最后再打开一次当时的那个，切到它。
                if let Some(path) = session.active.and_then(|at| *files.get(at)?) {
                    self.open_path(path);
                }
            }
            None => self.show_startup_view(),
        }
        self.raise();
    }
}

#[cfg(test)]
mod tests;

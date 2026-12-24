//! 窗口自己的会话用的设置和叫醒主线程的办法。

use std::path::PathBuf;

use super::{AgentSettings, Waker};
use crate::app::App;
use crate::app::agent::tasks::WindowId;
use crate::winc::WindowProxy;

// 两边各写了一份，不能不一样。
const _: () = assert!(super::PHONE_PORT == alula_remote::DEFAULT_PORT);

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

    /// 本窗口在会话列表里的编号。
    pub(in crate::app::agent) fn agent_window(&self) -> Option<WindowId> {
        self.link.key.map(Into::into)
    }

    /// 本窗口的会话叫醒主线程的办法；没有事件循环（测试中）时为 `None`。
    pub(in crate::app::agent) fn agent_waker(&self) -> Option<Waker> {
        self.link.proxy.clone().map(WindowProxy::agent_waker)
    }
}

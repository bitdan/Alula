//! 窗口自己的会话用的设置和叫醒主线程的办法。

use super::{AgentSettings, Waker};
use crate::app::App;
use crate::app::agent::tasks::WindowId;
use crate::winc::WindowProxy;

// 两边各写了一份，不能不一样。
const _: () = assert!(super::PHONE_PORT == alula_remote::DEFAULT_PORT);

impl App {
    /// 本窗口的会话用的设置。
    pub(crate) fn agent_settings(&self) -> AgentSettings {
        let mut settings = AgentSettings::new(&self.config, None);
        settings.tools.shell = self.format.formatter.shell().clone();
        self.copy_agent_settings(&mut settings);
        settings
    }

    /// 把 `settings` 里不在配置里、会跟着窗口变的换成本窗口的：仓库所在系统的用户目录，和用户信任过
    /// 的仓库。每个事件后都调用，没变时不分配内存。
    pub(crate) fn copy_agent_settings(&self, settings: &mut AgentSettings) {
        if settings.home != self.git.home {
            settings.home.clone_from(&self.git.home);
        }
        let trusted = self.state.trusted_repos();
        if settings.tools.trusted != trusted {
            settings.tools.trusted = trusted.to_vec();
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

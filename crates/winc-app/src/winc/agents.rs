//! 桌面这个外壳怎么推着 Agent 的核心走（见 `alula_host::host`）：把事件和收尾交给它，告诉用户后台的
//! 进展。核心要窗口帮忙的事在 [`shell`]。

#[cfg(not(target_os = "macos"))]
mod desktop_update;
mod presence;
mod shell;
mod tray;

use std::time::Instant;

use alula_host::host::{Event, Host, Shell};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;

use super::{Recipient, Winc, WindowKey, WindowProxy};
use crate::app::agent::hub::NoticeKind;
use crate::app::agent::phone::{Pairing, PhoneAction};
use crate::app::agent::tasks::WindowId;
use crate::app::agent::{AgentEvent, AgentSettings, Waker};
use crate::app::{App, UserEvent};

impl WindowProxy {
    /// 会话有事件时用它叫醒主线程。
    pub(crate) fn agent_waker(self) -> Waker {
        let proxy = std::sync::Mutex::new(self);
        Waker::new(move |id| {
            if let Ok(proxy) = proxy.lock() {
                let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Host(Event::Session(id))));
            }
        })
    }
}

impl From<WindowKey> for WindowId {
    fn from(key: WindowKey) -> Self {
        Self(key.0)
    }
}

impl From<WindowId> for WindowKey {
    fn from(id: WindowId) -> Self {
        Self(id.0)
    }
}

impl Winc {
    // ---- 启动设置 ----

    /// 加入窗口 `app`：它正在看的会话搬到共用的状态里。第一个窗口还要取它的设置；之后的窗口和它的配置
    /// 一样，改了时见 [`Winc::adopt_agent_settings`]。
    pub(super) fn join_agents(&mut self, app: &mut App) {
        app.agent.chat.join(&self.shared);
        if self.windows.is_empty() {
            self.agent_settings = app.agent_settings();
        }
    }

    /// 某个窗口改了设置，`config` 是改后的配置。
    pub(super) fn adopt_agent_settings(&mut self, config: &winc_config::Config) {
        self.agent_settings.reconfigure(config);
    }

    /// 用户目录和信任过的仓库不是设置，跟着第一个窗口走；没有窗口时当作都没设置。
    fn refresh_agent_settings(&mut self) {
        match self.windows.first() {
            Some(slot) => slot.app.copy_agent_settings(&mut self.agent_settings),
            None => self.agent_settings = AgentSettings::default(),
        }
    }

    // ---- 会话 ----

    /// 分派 Agent 的事件：核心的交给核心，其余交给收件的窗口 `to`；那个窗口已经关掉时丢弃。
    pub(super) fn agent_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        to: Recipient,
        event: AgentEvent,
    ) {
        match event {
            AgentEvent::Tray(action) => self.tray_action(action),
            AgentEvent::Host(event) => Host::new(self).event(event),
            event => {
                if let Some(app) = self.recipient(to) {
                    app.user_event(event_loop, UserEvent::Agent(event));
                }
            }
        }
    }

    /// 处理完一个事件后：先让设置和托盘图标跟上窗口，再由核心收尾；最后把没有人在看的二维码作废。
    pub(super) fn settle_agents(&mut self) {
        self.refresh_agent_settings();
        self.settle_tray();
        Host::new(self).settle();
        // 显示二维码的卡片或窗口关掉了：一次性密码跟着作废。
        let pairing = matches!(
            self.shared.agents.borrow().phone.pairing,
            Pairing::Waiting(_)
        );
        if pairing && !self.shows_devices() {
            Host::new(self).phone_action(PhoneAction::StopPairing);
        }
    }

    #[cfg(test)]
    pub(crate) fn simulate_presence(&self, present: Option<bool>) {
        presence::SIMULATED.set(present);
    }

    /// 记下最近一次操作键盘或鼠标的时刻，用来判断人在不在电脑前。
    pub(crate) fn note_presence(&mut self, event: &WindowEvent) {
        if matches!(
            event,
            WindowEvent::Focused(true)
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::Ime(_)
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::Touch(_)
        ) {
            self.shared.agents.borrow_mut().phone.touched = Some(Instant::now());
        }
    }

    /// 在最近用过的编辑窗口里提示；都关着时由托盘图标提示，没有图标（macOS）时不提示。
    fn tell_agent_notice(&mut self, kind: NoticeKind, text: String) {
        match (self.recent_editor_key(true)).and_then(|key| self.by_key(key)) {
            Some(app) => app.notify(kind.into(), text),
            None => self.shared.agents.borrow_mut().tray.notify(&text),
        }
    }
}

#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod tests;

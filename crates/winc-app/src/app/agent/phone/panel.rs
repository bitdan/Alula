//! 「手机远程」卡片：连接新设备的二维码，已配对的设备。绘制在 `crate::view::agent_phone`。
//!
//! 从设置的「连接新设备」「管理」和状态栏打开，盖在窗口上，是模态的。这里只记卡片自己的状态；服务的
//! 状态从 [`super::Phone`] 读，要做的事交给应用一层。

use cpui_render::Rect;
use winc_i18n::t;
use winc_layout::{AgentSetting, Setting};
use winit::keyboard::{Key, NamedKey};

use alula_remote::Access;

use super::address::NoAddress;
use super::{Pairing, PhoneAction, Problem, Status};
use crate::app::App;
use crate::app::agent::AgentEvent;
use crate::app::agent::tasks::TaskAction;
use crate::app::{StatusItem, UserEvent};

/// 卡片上能点的地方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PhoneHit {
    Close,
    /// 打开开关。
    TurnOn,
    Retry,
    Reset,
    /// 到设置里改端口。
    Port,
    /// 显示二维码，或换一个。
    Pair,
    Copy,
    /// 配上以后给的权限。
    PairAccess(Access),
    /// 改第几台设备的权限。
    DeviceAccess(usize, Access),
    Revoke(usize),
}

/// 开着的卡片。
#[derive(Debug, Default)]
pub(crate) struct Panel {
    /// 上一帧画出的能点的地方。
    pub hits: Vec<(Rect, PhoneHit)>,
    /// 上一帧卡片的位置。
    pub card: Rect,
    /// 正文滚动了多少，和最多能滚动多少。
    pub scroll: f32,
    pub most: f32,
    /// 配上以后给的权限。
    pub access: Access,
    /// 链接已经复制。
    pub copied: bool,
}

/// 各档权限的名字，按从小到大。
pub(crate) const LEVELS: [Access; 3] = [Access::Read, Access::Operate, Access::FullAuto];

pub(crate) fn access_label(access: Access) -> &'static str {
    match access {
        Access::Read => t!("agent-phone-access-read"),
        Access::Operate => t!("agent-phone-access-operate"),
        Access::FullAuto => t!("agent-phone-access-full"),
    }
}

pub(crate) fn access_detail(access: Access) -> &'static str {
    match access {
        Access::Read => t!("agent-phone-access-read-detail"),
        Access::Operate => t!("agent-phone-access-operate-detail"),
        Access::FullAuto => t!("agent-phone-access-full-detail"),
    }
}

impl Problem {
    /// 出了什么事，能怎么办。
    pub(crate) fn text(&self, port: u16) -> String {
        let port = port.to_string();
        match self {
            Problem::PortInUse => t!("agent-phone-port-in-use", port = port),
            Problem::PortDenied => t!("agent-phone-port-denied", port = port),
            Problem::Damaged => t!("agent-phone-damaged").to_owned(),
            Problem::Other(error) => t!("agent-phone-failed", error = error.as_str()),
        }
    }
}

impl NoAddress {
    pub(crate) fn text(self) -> &'static str {
        match self {
            NoAddress::Offline => t!("agent-phone-no-network"),
            NoAddress::OnlyVirtual => t!("agent-phone-only-virtual"),
            NoAddress::OnlyPublic => t!("agent-phone-only-public"),
        }
    }
}

impl App {
    pub(crate) fn phone_panel_open(&self) -> bool {
        self.overlays.phone.is_some()
    }

    /// 打开卡片；`pair` 时马上显示二维码。
    pub(crate) fn open_phone_panel(&mut self, pair: bool) {
        // 扫码配上的是自己的设备，和坐在电脑前一样什么都能做；要限制时在配对前改。
        let access = Access::FullAuto;
        self.overlays.phone = Some(Panel {
            access,
            ..Panel::default()
        });
        self.ask_phone(match pair {
            true => PhoneAction::Pair(access),
            false => PhoneAction::Look,
        });
        self.request_redraw();
    }

    /// 二维码亮着。
    fn phone_pairing(&self) -> bool {
        let hub = self.link.shared.agents.borrow();
        matches!(hub.phone.pairing, Pairing::Waiting(_))
    }

    /// 关掉卡片，二维码跟着作废。
    fn close_phone_panel(&mut self) {
        self.overlays.phone = None;
        self.ask_phone(PhoneAction::StopPairing);
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    /// 交给应用一层去做，处理完这个事件就做。
    pub(in crate::app::agent) fn ask_phone(&mut self, action: PhoneAction) {
        let mut hub = self.link.shared.agents.borrow_mut();
        hub.push_action(TaskAction::Phone(action));
    }

    /// 在卡片打开时按下鼠标，返回是否处理了：卡片是模态的，点外面就关掉；二维码亮着时不关，
    /// 免得碰一下窗口就作废。
    pub(in crate::app) fn click_phone_panel(&mut self, left: bool, x: f32, y: f32) -> bool {
        let Some(panel) = &self.overlays.phone else {
            return false;
        };
        if !left {
            return true;
        }
        let hit = (panel.hits.iter())
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone());
        match hit {
            Some(hit) => self.press_phone(hit),
            None if !panel.card.contains(x, y) && !self.phone_pairing() => self.close_phone_panel(),
            None => {}
        }
        true
    }

    /// 卡片打开时的按键，返回是否处理了。
    pub(in crate::app) fn phone_panel_key(&mut self, key: &Key) -> bool {
        if self.overlays.phone.is_none() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => self.close_phone_panel(),
            Key::Named(NamedKey::ArrowDown) => _ = self.wheel_phone_panel(40.0),
            Key::Named(NamedKey::ArrowUp) => _ = self.wheel_phone_panel(-40.0),
            _ => {}
        }
        true
    }

    /// 在卡片上滚动，返回是否处理了。
    pub(in crate::app) fn wheel_phone_panel(&mut self, dy: f32) -> bool {
        let Some(panel) = &mut self.overlays.phone else {
            return false;
        };
        panel.scroll = (panel.scroll + dy).clamp(0.0, panel.most);
        self.request_redraw();
        true
    }

    /// 鼠标在卡片上移动，返回是否处理了：按钮的悬停样式在绘制时看鼠标的位置。
    pub(in crate::app) fn hover_phone_panel(&mut self) -> bool {
        let open = self.overlays.phone.is_some();
        if open {
            self.request_redraw();
        }
        open
    }

    fn press_phone(&mut self, hit: PhoneHit) {
        let device = |app: &App, at: usize| {
            let hub = app.link.shared.agents.borrow();
            hub.phone.devices.get(at).cloned()
        };
        match hit {
            PhoneHit::Close => return self.close_phone_panel(),
            PhoneHit::TurnOn => self.settings_set_phone(true),
            PhoneHit::Retry => self.ask_phone(PhoneAction::Retry),
            PhoneHit::Port => {
                self.close_phone_panel();
                self.show_setting(Setting::Agent(AgentSetting::PhonePort));
                return;
            }
            PhoneHit::Reset => {
                self.show_confirm(
                    t!("agent-phone-reset-confirm"),
                    t!("agent-phone-reset-detail"),
                    t!("agent-phone-reset"),
                    |ok| confirmed(ok, PhoneAction::Reset),
                );
            }
            PhoneHit::Pair => {
                let Some(panel) = &mut self.overlays.phone else {
                    return;
                };
                panel.copied = false;
                let access = panel.access;
                self.ask_phone(PhoneAction::Pair(access));
            }
            PhoneHit::PairAccess(access) => {
                let Some(panel) = &mut self.overlays.phone else {
                    return;
                };
                if panel.access == access {
                    return;
                }
                (panel.access, panel.copied) = (access, false);
                // 权限跟着一次性密码走：换了就要换一个二维码。
                let waiting = matches!(
                    self.link.shared.agents.borrow().phone.pairing,
                    Pairing::Waiting(_)
                );
                if waiting {
                    self.ask_phone(PhoneAction::Pair(access));
                }
            }
            PhoneHit::Copy => self.copy_phone_link(),
            PhoneHit::DeviceAccess(at, access) => {
                if let Some(device) = device(self, at).filter(|d| d.access != access) {
                    self.ask_phone(PhoneAction::Access(device.id, access));
                }
            }
            PhoneHit::Revoke(at) => {
                let Some(device) = device(self, at) else {
                    return;
                };
                let title = t!("agent-phone-revoke-confirm", name = device.name.as_str());
                self.show_confirm(
                    &title,
                    t!("agent-phone-revoke-detail"),
                    t!("agent-phone-revoke"),
                    move |ok| confirmed(ok, PhoneAction::Revoke(device.id.clone())),
                );
            }
        }
        self.request_redraw();
    }

    fn copy_phone_link(&mut self) {
        let link = match &self.link.shared.agents.borrow().phone.pairing {
            Pairing::Waiting(offer) => offer.link.as_str().to_owned(),
            _ => return,
        };
        let copied = self.clipboard.set_text(link, false);
        if let Some(panel) = &mut self.overlays.phone {
            panel.copied = copied;
        }
    }

    /// 状态栏上手机远程的文字；关着时不显示。
    pub(crate) fn phone_status(&self) -> Option<(String, StatusItem)> {
        let hub = self.link.shared.agents.borrow();
        let text = match (&hub.phone.status, hub.phone.online()) {
            (Status::Off, _) => return None,
            (Status::Failed(_), _) => t!("agent-phone-status-failed").to_owned(),
            (Status::On, 0) => t!("agent-phone-status-on").to_owned(),
            (Status::On, count) => t!("agent-phone-status-online", count = count),
        };
        Some((text, StatusItem::Agent))
    }

    /// 状态栏上手机远程的悬停提示：连着哪几台，或者出了什么事。
    pub(crate) fn phone_status_tip(&self) -> String {
        let hub = self.link.shared.agents.borrow();
        let phone = &hub.phone;
        if let Status::Failed(problem) = &phone.status {
            return problem.text(phone.tried.unwrap_or_default());
        }
        let online: Vec<&str> = (phone.devices.iter())
            .filter(|device| device.online)
            .map(|device| device.name.as_str())
            .collect();
        match online.is_empty() {
            true => t!("agent-phone-tip-on").to_owned(),
            false => t!("agent-phone-tip-online", names = online.join("、")),
        }
    }
}

/// 确认框的回答：同意时交给窗口，由它转给应用一层。
fn confirmed(ok: bool, action: PhoneAction) -> Option<UserEvent> {
    ok.then(|| UserEvent::Agent(AgentEvent::PhoneConfirmed(action)))
}

#[cfg(test)]
mod tests;

//! Agent 面板里显示什么：正在看的会话、和一台设备的聊天（见 [`super::transfer`]），或者总览（见
//! [`super::overview`]）。左边列表里点了什么就显示什么；会话在后台不受影响。
//!
//! 后两种都是盖在会话上的：`agent.transfer`、`agent.overview` 有一个开着，会话就不算显示着，它的输入框和
//! 按钮都不响应。绘制由 `crate::view::agent_pane` 分派。

use cpui_render::Rect;
use winit::event::{KeyEvent, MouseScrollDelta};
use winit::keyboard::{Key, NamedKey};

use super::AgentFocus;
use crate::app::{App, AuxTab, Focus};

impl App {
    /// Agent 面板正在显示，不管里面是什么。
    pub(crate) fn agent_panel_shown(&self) -> bool {
        let view = &self.agent.view;
        view.open && view.in_panel && (self.terminal).dock_visible(self.aux_tab_dock(AuxTab::Agent))
    }

    /// 面板里是会话；面板可能没开着。
    pub(crate) fn agent_talking(&self) -> bool {
        self.agent.transfer.is_none() && self.agent.overview.is_none()
    }

    /// 面板里是和 `device` 的聊天；面板可能没开着。
    pub(crate) fn device_chat_with(&self, device: &str) -> bool {
        self.agent.overview.is_none()
            && (self.agent.transfer.as_ref()).is_some_and(|p| p.device.as_deref() == Some(device))
    }

    /// 面板回到会话，没发给设备的字留着。
    pub(in crate::app::agent) fn show_talk(&mut self) {
        if self.agent_talking() {
            return;
        }
        self.keep_transfer_draft();
        (self.agent.transfer, self.agent.overview) = (None, None);
        self.ime.field_preedit.clear();
        self.settle_pane_focus();
        self.request_redraw();
    }

    /// 焦点还在面板里别的内容上时，换到现在显示的这一种上。
    pub(in crate::app::agent) fn settle_pane_focus(&mut self) {
        if matches!(self.focus, Focus::Agent(focus) if focus.in_chat()) {
            self.focus_agent_input();
        }
    }

    /// 焦点放进面板：会话或设备的输入框，总览没有输入框，只接按键。
    pub(in crate::app) fn focus_agent_input(&mut self) {
        let focus = if self.agent.overview.is_some() {
            AgentFocus::Overview
        } else if self.agent.transfer.is_some() {
            AgentFocus::Transfer
        } else {
            AgentFocus::Input
        };
        self.set_focus(Focus::Agent(focus));
    }

    /// 显示着的面板里不是会话，(`x`, `y`) 在它上面。
    fn on_agent_pane(&self, x: f32, y: f32) -> bool {
        !self.agent_talking() && self.agent_panel_shown() && self.agent.view.area.contains(x, y)
    }

    /// 在设备聊天或总览上按下，返回是否处理了。
    pub(in crate::app::agent) fn click_agent_pane(&mut self, x: f32, y: f32) -> bool {
        if !self.on_agent_pane(x, y) {
            return false;
        }
        match self.agent.overview.is_some() {
            true => self.click_overview(x, y),
            false => self.click_transfer(x, y),
        }
        self.request_redraw();
        true
    }

    /// 滚轮在设备聊天或总览上，返回是否处理了。
    pub(in crate::app::agent) fn wheel_agent_pane(
        &mut self,
        (x, y): (f32, f32),
        delta: MouseScrollDelta,
    ) -> bool {
        if !self.on_agent_pane(x, y) {
            return false;
        }
        let dy = match delta {
            MouseScrollDelta::LineDelta(_, lines) => -lines * 3.0 * 20.0,
            MouseScrollDelta::PixelDelta(p) => {
                let scale = (self.frame.renderer.as_ref()).map_or(1.0, |r| r.scale());
                -(p.y as f32) / scale
            }
        };
        match &mut self.agent.overview {
            Some(panel) => panel.scroll = (panel.scroll + dy).clamp(0.0, panel.most),
            None => self.wheel_transfer((x, y), dy),
        }
        self.request_redraw();
        true
    }

    /// 鼠标移动：按钮的悬停样式在绘制时看鼠标的位置，在设备聊天、总览和侧栏的列表上移动时重画。
    pub(in crate::app::agent) fn hover_agent_pane(&mut self, from: (f32, f32)) {
        let to = self.mouse_position();
        let list = |(x, y): (f32, f32)| {
            self.agent_tasks_shown() && self.agent.tasks.area.is_some_and(|a| a.contains(x, y))
        };
        if [from, to]
            .into_iter()
            .any(|at| self.on_agent_pane(at.0, at.1) || list(at))
        {
            self.request_redraw();
        }
    }

    /// 总览开着、焦点在面板里时的按键：`Esc` 回到会话，上下键滚动。
    pub(in crate::app::agent) fn on_key_overview(&mut self, event: &KeyEvent) {
        let step = match &event.logical_key {
            Key::Named(NamedKey::Escape) => return self.close_overview(),
            Key::Named(NamedKey::ArrowDown) => 40.0,
            Key::Named(NamedKey::ArrowUp) => -40.0,
            Key::Named(NamedKey::PageDown) => 300.0,
            Key::Named(NamedKey::PageUp) => -300.0,
            _ => return,
        };
        if let Some(panel) = &mut self.agent.overview {
            panel.scroll = (panel.scroll + step).clamp(0.0, panel.most);
        }
        self.request_redraw();
    }

    /// 面板打开着，换成了 `agent.transfer` 或 `agent.overview`：让它露出来。
    pub(in crate::app::agent) fn reveal_agent_pane(&mut self) {
        self.agent.view.open = true;
        self.show_aux_tab(AuxTab::Agent);
    }
}

/// `hits` 里 (`x`, `y`) 点到的一处。
pub(in crate::app::agent) fn hit_at<T: Clone>(hits: &[(Rect, T)], x: f32, y: f32) -> Option<T> {
    (hits.iter())
        .find(|(rect, _)| rect.contains(x, y))
        .map(|(_, hit)| hit.clone())
}

//! 「后台任务」列表的点击、滚动和展开；数据在 `alula_host::chat::background`，画在
//! `crate::view::agent_chat::background`。

use std::time::Instant;

use cpui_render::Rect;

use super::super::ChatHit;
use crate::app::App;

/// 列表上能点的地方，任务用 `BackgroundTask::key` 指。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackgroundHit {
    /// 展开或收起一个任务。
    Toggle(u64),
    /// 停止一个任务。
    Stop(u64),
    /// 清空已完成的。
    Clear,
}

/// 列表的显示状态。
#[derive(Debug, Default)]
pub(crate) struct BackgroundView {
    /// 展开着的任务。
    pub open: Option<u64>,
    /// 列表滚动了多少，和上限（上一帧）。
    pub scroll: f32,
    pub max: f32,
    /// 输出从末尾往回翻了几行，和上限（上一帧）；0 是跟着最新的。
    pub back: f32,
    pub back_max: f32,
    /// 上一帧列表和输出的位置，没画时为 `None`。
    pub card: Option<Rect>,
    pub output: Option<Rect>,
}

impl App {
    pub(in crate::app::agent::chat) fn press_agent_background(&mut self, hit: BackgroundHit) {
        let view = &mut self.agent.view.background;
        match hit {
            BackgroundHit::Toggle(key) => {
                view.open = (view.open != Some(key)).then_some(key);
                view.back = 0.0;
            }
            // 没停成的原因写在那一条下面。
            BackgroundHit::Stop(key) => {
                self.agent.chat.get_mut().stop_background(key);
            }
            BackgroundHit::Clear => {
                self.agent.chat.get_mut().clear_background();
                if self.agent.chat.get().background.is_empty() {
                    self.agent.view.strip = None;
                }
            }
        }
    }

    /// 在列表上滚动了 `dy`：在输出上时翻输出，翻到头了再滚列表。鼠标不在列表上时返回假。
    pub(in crate::app::agent::chat) fn scroll_agent_background(
        &mut self,
        (x, y): (f32, f32),
        dy: f32,
    ) -> bool {
        let view = &mut self.agent.view.background;
        if !view.card.is_some_and(|card| card.contains(x, y)) {
            return false;
        }
        let over = view.output.is_some_and(|output| output.contains(x, y));
        let back = (view.back - dy / crate::view::agent_chat::SMALL_LINE).clamp(0.0, view.back_max);
        if over && back != view.back {
            view.back = back;
        } else {
            view.scroll = (view.scroll + dy).clamp(0.0, view.max);
        }
        self.request_redraw();
        true
    }

    /// 画列表之前：展开着的任务取回新读到的输出；有在运行的就过一会儿再画。
    pub(crate) fn prepare_agent_background(&mut self) {
        if let Some(key) = self.agent.view.background.open {
            let waker = self.agent_waker();
            let mut chat = self.agent.chat.get_mut();
            chat.refresh_background(key, Instant::now(), waker.as_ref());
        }
        if self.agent.chat.get().background.running().next().is_some() {
            self.watch_working();
        }
    }

    /// 列表上的按钮的提示。
    pub(in crate::app::agent::chat) fn agent_background_tip(hit: ChatHit) -> Option<&'static str> {
        match hit {
            ChatHit::Background(BackgroundHit::Stop(_)) => {
                Some(winc_i18n::t!("agent-background-tip-stop"))
            }
            ChatHit::Background(BackgroundHit::Clear) => {
                Some(winc_i18n::t!("agent-background-tip-clear"))
            }
            _ => None,
        }
    }
}

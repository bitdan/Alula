//! 侧栏左边的竖向图标栏（Activity Bar）：设置 `ui.activityBar`，默认关闭。
//!
//! 只在排布上动手：[`App::apply_activity_bar`] 在算好窗口布局后把侧栏卡片左边划给图标栏，
//! 侧栏里的内容都按 `layout.sidebar` 排，跟着右移；[`App::activity_tabs`] 给出竖排的切换按钮，
//! 悬停、点击沿用顶上三段切换的处理（见 `App::sidebar_tabs`）。几何在
//! `winc_layout::workspace::activity`，绘制在 `crate::view::workspace::activity`。

use crate::app::App;
use cpui_render::Rect;
use winc_layout::{SidebarView, activity_bar, activity_tabs, split_activity};

impl App {
    /// 是否显示竖向图标栏。
    pub(crate) fn activity_bar_on(&self) -> bool {
        self.config.ui_activity_bar == Some(true)
    }

    /// 算好窗口布局后：开着图标栏时把侧栏卡片左边划给它，侧栏的第二行和文件树跟着右移。
    pub(in crate::app) fn apply_activity_bar(&mut self) {
        if !self.activity_bar_on() {
            return;
        }
        let l = &mut self.layout;
        let (_, rest) = split_activity(l.sidebar);
        let shift = rest.x - l.sidebar.x;
        l.sidebar = rest;
        for part in [&mut l.sidebar_header, &mut l.tree] {
            part.x += shift;
            part.w = (part.w - shift).max(0.0);
        }
    }

    /// 图标栏的位置；没开时为 `None`。侧栏收起时它在窗口外。
    pub(crate) fn activity_bar_rect(&self) -> Option<Rect> {
        self.activity_bar_on()
            .then(|| activity_bar(self.layout.sidebar))
    }

    /// 图标栏里各视图按钮的位置；没开时为 `None`。
    pub(crate) fn activity_tabs(&self) -> Option<Vec<(Rect, SidebarView)>> {
        let bar = self.activity_bar_rect()?;
        Some(activity_tabs(bar, &self.sidebar_views()))
    }

    /// 终端、Git 面板的开关是否画在图标栏底部（而不是状态栏右端）：图标栏开着、整条都在窗口
    /// 里时。侧栏收起或正在收起时回到状态栏，随时都点得到。
    pub(crate) fn activity_tools_shown(&self) -> bool {
        self.activity_bar_rect().is_some_and(|bar| bar.x >= 0.0)
    }
}

#[cfg(test)]
mod tests {
    use winc_keymap::Action;

    use crate::app::snapshot::{blank_app, paint};
    use crate::app::{BarButtonId, Hover};

    /// 开着图标栏时终端的开关在图标栏底部，悬停和点击与状态栏上的相同；关掉图标栏后回到状态栏。
    #[test]
    fn the_terminal_toggle_works_in_the_activity_bar_and_in_the_status_bar() {
        let mut app = blank_app(false);
        app.config.terminal_enabled = Some(true);
        app.panels.sidebar.visible = true;
        app.settle_animations();
        let id = BarButtonId::Builtin(Action::ToggleTerminalPanel);
        for on in [true, false] {
            app.config.ui_activity_bar = Some(on);
            app.relayout();
            paint(&mut app);
            let rect = app.bar_button_rect(id).unwrap();
            let area = app.activity_bar_rect().unwrap_or(app.layout.status);
            let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            assert!(area.contains(x, y), "{on}");
            app.on_mouse_move(x, y);
            assert_eq!(app.pointer.hover, Hover::BarButton(id), "{on}");
        }
    }
}

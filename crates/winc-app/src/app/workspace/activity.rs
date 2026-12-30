//! 侧栏左边的竖向图标栏（Activity Bar）：设置 `ui.activityBar`，默认关闭。
//!
//! 图标栏一直在窗口左边，侧栏收起后也在：点图标打开对应的视图，再点当前视图的图标收起侧栏。
//!
//! 只在排布上动手：[`App::apply_activity_bar`] 在算好窗口布局后把侧栏卡片左边划给图标栏，
//! 侧栏里的内容都按 `layout.sidebar` 排，跟着右移；[`App::activity_tabs`] 给出竖排的切换按钮，
//! 悬停、点击沿用顶上三段切换的处理（见 `App::sidebar_tabs`）。几何在
//! `winc_layout::workspace::activity`，绘制在 `crate::view::workspace::activity`。

use crate::app::App;
use cpui_render::Rect;
use winc_layout::{SidebarView, activity_bar, activity_tabs, split_activity};
use winc_theme::ISLAND_GAP;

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
        l.keep_activity_bar();
    }

    /// 侧栏卡片看得见的部分：开着图标栏时，收起、展开途中滑到图标栏下面的一段不算。
    pub(crate) fn sidebar_card(&self) -> Rect {
        let sidebar = self.layout.sidebar;
        let Some(bar) = self.activity_bar_rect() else {
            return sidebar;
        };
        let left = sidebar.x.max(bar.right() + ISLAND_GAP);
        let width = (sidebar.right() - left).max(0.0);
        Rect::new(left, sidebar.y, width, sidebar.h)
    }

    /// 图标栏的位置；没开时为 `None`。
    pub(crate) fn activity_bar_rect(&self) -> Option<Rect> {
        self.activity_bar_on()
            .then(|| activity_bar(self.layout.sidebar))
    }

    /// 图标栏里各视图按钮的位置；没开时为 `None`。
    pub(crate) fn activity_tabs(&self) -> Option<Vec<(Rect, SidebarView)>> {
        let bar = self.activity_bar_rect()?;
        Some(activity_tabs(bar, &self.sidebar_views()))
    }

    /// 终端、Git 面板的开关是否画在图标栏底部（而不是状态栏右端）。最大化的 Git 面板盖住图标栏时
    /// 回到状态栏，随时都点得到。
    pub(crate) fn activity_tools_shown(&self) -> bool {
        self.activity_bar_on() && !self.activity_bar_covered()
    }

    /// 图标栏被最大化的 Git 面板盖着。
    fn activity_bar_covered(&self) -> bool {
        self.git.panel.full && self.git_panel_shown()
    }

    /// (`x`, `y`) 在图标栏的视图切换上。点击和悬停与侧栏顶部的切换一起处理；底部的终端、Git 面板
    /// 开关记在状态栏的命中里，不算在内。
    pub(in crate::app) fn on_activity_tabs(&self, x: f32, y: f32) -> bool {
        !self.activity_bar_covered()
            && (self.activity_tabs().iter().flatten()).any(|(rect, _)| rect.contains(x, y))
    }

    /// 点击了图标栏里 `view` 的图标：侧栏正开着这个视图时收起侧栏并返回真，否则由调用方打开它。
    pub(in crate::app) fn close_activity_view(&mut self, view: SidebarView) -> bool {
        let sidebar = &self.panels.sidebar;
        let current = self.activity_bar_on() && sidebar.visible && sidebar.view == view;
        if current {
            self.toggle_sidebar();
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use winc_keymap::Action;

    use winc_layout::Layout;
    use winit::event::MouseButton;

    use super::*;
    use crate::app::snapshot::{blank_app, paint, shoot_if_asked};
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

    fn middle(rect: Rect) -> (f32, f32) {
        (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    }

    fn click(app: &mut App, view: SidebarView) {
        let tabs = app.activity_tabs().unwrap();
        let (x, y) = middle(tabs.iter().find(|tab| tab.1 == view).unwrap().0);
        app.on_mouse_move(x, y);
        assert_eq!(app.pointer.hover, Hover::ViewTab(view), "悬停提示跟着图标");
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        app.settle_animations();
        app.relayout();
        paint(app);
    }

    /// 侧栏收起后图标栏还在：点图标打开对应的视图，再点一次收起，编辑区跟着让位。
    #[test]
    fn the_bar_stays_when_the_sidebar_is_hidden_and_its_icons_toggle_the_views() {
        let mut app = blank_app(false);
        app.config.ui_activity_bar = Some(true);
        app.config.terminal_enabled = Some(true);
        app.panels.sidebar.visible = false;
        app.settle_animations();
        app.relayout();
        paint(&mut app);
        shoot_if_asked(&mut app, "activity-bar-collapsed");
        let bar = app.activity_bar_rect().unwrap();
        let collapsed = app.layout.editor;
        assert!(bar.x >= 0.0 && collapsed.x >= bar.right());
        let id = BarButtonId::Builtin(Action::ToggleTerminalPanel);
        let (x, y) = middle(app.bar_button_rect(id).unwrap());
        assert!(bar.contains(x, y), "终端的开关也还在图标栏上");

        click(&mut app, SidebarView::Search);
        assert!(app.sidebar_open() && app.panels.sidebar.view == SidebarView::Search);
        assert_eq!(app.activity_bar_rect(), Some(bar));
        assert!(app.layout.editor.x > collapsed.x);
        shoot_if_asked(&mut app, "activity-bar-open");
        // 点别的视图只是换过去。
        click(&mut app, SidebarView::Files);
        assert!(app.sidebar_open() && app.panels.sidebar.view == SidebarView::Files);
        click(&mut app, SidebarView::Files);
        assert!(!app.sidebar_open());
        assert_eq!(app.layout.editor, collapsed);
        assert_eq!(app.focus, crate::app::Focus::Editor);
    }

    /// 收起途中侧栏从图标栏右边滑出去，看得见的部分不盖到图标栏上。
    #[test]
    fn the_sidebar_slides_out_beside_the_bar() {
        let mut app = blank_app(false);
        app.config.ui_activity_bar = Some(true);
        for shown in [1.0, 0.6, 0.2, 0.0] {
            app.layout = Layout::compute(
                1000.0,
                700.0,
                250.0,
                shown,
                (0.0, 0.0),
                40.0,
                24.0,
                (0.0, 0),
            );
            app.apply_activity_bar();
            let (bar, card) = (app.activity_bar_rect().unwrap(), app.sidebar_card());
            assert_eq!(card.w > 0.0, shown >= 0.6, "{shown}");
            assert!(card.x >= bar.right() + ISLAND_GAP);
            assert!(card.w == 0.0 || card.right() <= app.layout.editor.x);
        }
    }

    /// 没开图标栏时，再点当前视图仍然不收起侧栏，收起后编辑区铺到窗口左边。
    #[test]
    fn nothing_changes_without_the_bar() {
        let mut app = blank_app(false);
        app.panels.sidebar.visible = true;
        app.settle_animations();
        app.relayout();
        paint(&mut app);
        assert_eq!(app.sidebar_card(), app.layout.sidebar);
        let (x, y) = middle(app.sidebar_tabs().next().unwrap().0);
        app.on_mouse_move(x, y);
        app.on_mouse_down(MouseButton::Left);
        app.on_mouse_up(MouseButton::Left);
        assert!(app.sidebar_open());
        app.panels.sidebar.visible = false;
        app.settle_animations();
        app.relayout();
        assert_eq!(app.layout.editor.x, winc_theme::ISLAND_MARGIN);
    }
}

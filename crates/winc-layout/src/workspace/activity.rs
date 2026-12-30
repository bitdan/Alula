//! 侧栏左边的竖向图标栏（Activity Bar）的几何：开着设置 `ui.activityBar` 时，从侧栏卡片左边
//! 划出一条，文件、搜索、提交的切换竖着排在里面，代替顶上的三段切换。
//!
//! 图标栏是一张单独的卡片，与侧栏卡片隔 [`ISLAND_GAP`]；侧栏开关仍在它顶上那一行（窗口按钮
//! 右边，位置不变）。侧栏收起、展开时图标栏不动，侧栏卡片从它右边滑进滑出；收起后编辑区从它
//! 右边开始。

use super::*;

/// 图标栏的宽度（逻辑像素）：一个按钮加左右各 8。
pub const ACTIVITY_W: f32 = BUTTON + 16.0;
/// 图标栏里相邻两个按钮之间的距离（逻辑像素）。
pub const ACTIVITY_GAP: f32 = 4.0;

/// 图标栏连同它和侧栏卡片之间的缝一共占的宽度。
pub const ACTIVITY_TAKE: f32 = ACTIVITY_W + ISLAND_GAP;

/// 从侧栏卡片 `sidebar` 的左边划出图标栏：返回（图标栏，剩下的侧栏卡片）。
///
/// 侧栏最窄时（[`MIN_PANEL_WIDTH`]）剩下的也够放文件树，因此总能划出。
pub fn split_activity(sidebar: Rect) -> (Rect, Rect) {
    let bar = Rect::new(sidebar.x, sidebar.y, ACTIVITY_W, sidebar.h);
    let rest = Rect::new(
        sidebar.x + ACTIVITY_TAKE,
        sidebar.y,
        (sidebar.w - ACTIVITY_TAKE).max(0.0),
        sidebar.h,
    );
    (bar, rest)
}

/// 图标栏的位置：总在窗口左边，与侧栏卡片 `sidebar` 同高。
pub fn activity_bar(sidebar: Rect) -> Rect {
    Rect::new(ISLAND_MARGIN, sidebar.y, ACTIVITY_W, sidebar.h)
}

impl Layout {
    /// 侧栏收起，或者露出的部分比图标栏还窄时，编辑区一栏让出图标栏的位置；右边缘不变。
    ///
    /// 在 [`Layout::compute`] 之后、放置终端等面板之前调用。
    pub fn keep_activity_bar(&mut self) {
        let left = ISLAND_MARGIN + ACTIVITY_TAKE;
        let shift = left - self.top_bar.x;
        if shift <= 0.0 {
            return;
        }
        for part in [&mut self.top_bar, &mut self.editor, &mut self.text] {
            part.x += shift;
            part.w = (part.w - shift).max(0.0);
        }
        self.gutter.x += shift;
        // 标签仍在侧栏开关右边。
        let right = self.tabs.right();
        self.tabs.x = (left + TAB_INSET).max(self.sidebar_button.right() + TAB_GAP);
        self.tabs.w = (right - self.tabs.x).max(0.0);
        // 查找条贴着编辑区右边，放不下时变窄。
        let right = self.search.right();
        self.search.w = self.search.w.min((self.editor.w - 48.0).max(0.0));
        self.search.x = right - self.search.w;
    }
}

/// 图标栏 `bar` 里各视图按钮的位置，从顶栏那一行下面开始往下排，顺序同 `views`。
pub fn activity_tabs(bar: Rect, views: &[SidebarView]) -> Vec<(Rect, SidebarView)> {
    let x = bar.x + (bar.w - BUTTON) / 2.0;
    let top = TOP_BAR_END + ACTIVITY_GAP;
    (views.iter().enumerate())
        .map(|(i, &view)| {
            let y = top + i as f32 * (BUTTON + ACTIVITY_GAP);
            (Rect::new(x, y, BUTTON, BUTTON), view)
        })
        .collect()
}

/// 图标栏底部第 `i` 个工具按钮（从下往上数，从 0 起）的位置：终端、Git 面板这些面板开关，
/// 开着图标栏时从状态栏右端移到这里（IDEA 左下角的样子）。
pub fn activity_tool(bar: Rect, i: usize) -> Rect {
    let x = bar.x + (bar.w - BUTTON) / 2.0;
    let y = bar.bottom() - 8.0 - BUTTON - i as f32 * (BUTTON + ACTIVITY_GAP);
    Rect::new(x, y, BUTTON, BUTTON)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_carved_from_the_left_and_found_again() {
        let sidebar = Rect::new(6.0, 6.0, 250.0, 600.0);
        let (bar, rest) = split_activity(sidebar);
        assert_eq!(bar.x, sidebar.x);
        assert_eq!(rest.right(), sidebar.right());
        assert_eq!(rest.x - bar.right(), ISLAND_GAP);
        assert_eq!(activity_bar(rest), bar);
    }

    /// 侧栏露出 `shown` 时的布局，查找条开着。
    fn laid_out(width: f32, shown: f32) -> Layout {
        let rows = (30.0, 0.0);
        let mut layout = Layout::compute(width, 700.0, 250.0, shown, rows, 40.0, 24.0, (0.0, 0));
        layout.keep_activity_bar();
        layout
    }

    #[test]
    fn the_editor_starts_after_the_bar_when_the_sidebar_is_hidden() {
        for width in [1000.0, 360.0] {
            let before =
                Layout::compute(width, 700.0, 250.0, 0.0, (30.0, 0.0), 40.0, 24.0, (0.0, 0));
            let l = laid_out(width, 0.0);
            let bar = activity_bar(l.sidebar);
            assert_eq!((bar.x, bar.h), (ISLAND_MARGIN, l.sidebar.h));
            for part in [l.top_bar, l.editor, l.gutter] {
                assert_eq!(part.x - bar.right(), ISLAND_GAP);
            }
            assert_eq!(l.text.x, l.gutter.right());
            assert_eq!(l.editor.right(), before.editor.right());
            assert_eq!(l.text.right(), before.text.right());
            assert_eq!(l.tabs.right(), before.tabs.right());
            assert_eq!(l.search.right(), before.search.right());
            assert!(l.search.x >= l.editor.x && l.tabs.x >= l.sidebar_button.right());
        }
    }

    #[test]
    fn the_bar_stays_put_while_the_sidebar_slides() {
        let open = laid_out(1000.0, 1.0);
        let same = Layout::compute(1000.0, 700.0, 250.0, 1.0, (30.0, 0.0), 40.0, 24.0, (0.0, 0));
        assert_eq!(open.editor, same.editor, "展开时不变");
        let mut last = f32::MAX;
        for shown in [1.0, 0.7, 0.3, 0.1, 0.0] {
            let l = laid_out(1000.0, shown);
            assert_eq!(activity_bar(l.sidebar), activity_bar(open.sidebar));
            assert!(l.editor.x <= last && l.editor.x >= ISLAND_MARGIN + ACTIVITY_TAKE);
            last = l.editor.x;
        }
    }

    #[test]
    fn tools_stack_up_from_the_bottom_of_the_bar() {
        let (bar, _) = split_activity(Rect::new(6.0, 6.0, 250.0, 600.0));
        let (first, second) = (activity_tool(bar, 0), activity_tool(bar, 1));
        assert!(first.bottom() <= bar.bottom());
        assert!(second.bottom() <= first.y);
        assert_eq!(first.x, second.x);
        assert!(first.x >= bar.x && first.right() <= bar.right());
    }

    #[test]
    fn tabs_stack_below_the_top_row_inside_the_bar() {
        let (bar, _) = split_activity(Rect::new(6.0, 6.0, 250.0, 600.0));
        let views = [SidebarView::Files, SidebarView::Search, SidebarView::Commit];
        let tabs = activity_tabs(bar, &views);
        assert_eq!(tabs.len(), 3);
        assert!(tabs[0].0.y >= TOP_BAR_END);
        for pair in tabs.windows(2) {
            assert!(pair[1].0.y >= pair[0].0.bottom());
            assert_eq!(pair[0].0.x, pair[1].0.x);
        }
        assert!(
            tabs.iter()
                .all(|(r, _)| r.x >= bar.x && r.right() <= bar.right())
        );
    }
}

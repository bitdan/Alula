//! Agent 面板里画什么：会话、和一台设备的聊天，或者总览（见 `crate::app::agent::pane`）。

use cpui_render::{Font, Frame, Rect};

use super::*;
use crate::app::{App, AuxTab};

/// 顶上一行的高度，和会话的一样。
pub(super) const BAR: f32 = 32.0;
/// 顶上一行按钮的大小。
const BUTTON: f32 = 22.0;
/// 左右留白。
pub(super) const PAD: f32 = 12.0;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.settle_transfer_panel();
    if app.agent.overview.is_some() {
        agent_overview::draw(app, frame);
    } else if app.agent.transfer.is_some() {
        agent_transfer::draw(app, frame);
    } else {
        agent_chat::draw_agent_chat(app, frame);
    }
}

/// 面板里标签栏以下的地方，记下来给鼠标判断用；太小、画不下时为 `None`。
pub(super) fn area(app: &mut App) -> Option<Rect> {
    let card = app.terminal_dock_card(app.aux_tab_dock(AuxTab::Agent));
    let top = card.y + crate::app::terminal::header_height(card);
    let area = Rect::new(card.x, top, card.w, (card.bottom() - top).max(0.0));
    app.agent.view.area = area;
    (area.w >= 60.0 && area.h >= 80.0).then_some(area)
}

/// 顶上一行：标题从 `left` 起，后面淡色的说明，右边是「✕」，返回它的位置。
pub(super) fn bar(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    left: f32,
    title: &str,
    note: &str,
) -> Rect {
    let p = &*app.palette;
    let row = Rect::new(area.x, area.y, area.w, BAR);
    frame.rect_clipped(
        Rect::new(area.x, row.bottom(), area.w, 1.0),
        0.0,
        p.separator,
        area,
    );
    let y = row.y + (BAR - BUTTON) / 2.0;
    let close = Rect::new(row.right() - PAD + 4.0 - BUTTON, y, BUTTON, BUTTON);
    let (mx, my) = app.mouse_position();
    draw_button(frame, p, close, row, close.contains(mx, my), false);
    icons::close(frame, center(close), 7.0, p.text_muted, close);
    let small = app.fonts.ui_small;
    let room = (close.x - 8.0 - left).max(0.0);
    let title = ellipsize(frame, title, small, room);
    let bold = Font::ui(small).bold();
    let base = (row.y + BAR / 2.0 + small * 0.36).round();
    frame.text(bold, (left, base), &title, p.text, row);
    let used = frame.measure(bold, &title) + 8.0;
    let note = ellipsize(frame, note, small, (room - used).max(0.0));
    ui_text_small(frame, app, left + used, row, &note, p.text_dim, row);
    close
}

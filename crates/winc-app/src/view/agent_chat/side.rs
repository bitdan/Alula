//! 聊天面板显示「追问」时顶上的一行：说明它是只读的，右边是「返回差异」和「用到主会话」。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::{BUTTON_H, PAD, ellipsize};
use crate::app::App;
use crate::app::agent::chat::ChatHit;
use crate::view::ui_text_small;

/// 这一行的高度。
const ROW: f32 = 30.0;

/// 从 `top` 起画这一行，返回它的下边；不是追问时什么也不画。
pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    (area, top): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let chat = app.agent.chat.get();
    if !chat.side {
        return top;
    }
    let p = &*app.palette;
    let row = Rect::new(area.x, top, area.w, ROW);
    frame.rect(row, p.hover.alpha(p.hover.a * 0.6));
    let font = Font::ui(app.fonts.ui_small);
    let y = row.y + (ROW - BUTTON_H) / 2.0;
    let mut right = row.right() - PAD;
    let buttons = [
        Some((t!("agent-side-back"), ChatHit::SideBack)),
        (chat.side_answered()).then_some((t!("agent-side-use"), ChatHit::SideUse)),
    ];
    for (label, hit) in buttons.into_iter().flatten() {
        let w = frame.measure(font, label) + 16.0;
        let rect = Rect::new(right - w, y, w, BUTTON_H);
        let (mx, my) = app.mouse_position();
        let fill = if rect.contains(mx, my) {
            p.selection
        } else {
            p.hover
        };
        frame.rounded(rect, 5.0, fill);
        ui_text_small(frame, app, rect.x + 8.0, rect, label, p.text, rect);
        hits.push((rect, hit));
        right = rect.x - 4.0;
    }
    let room = right - row.x - PAD;
    if room > 24.0 {
        let text = ellipsize(frame, font, t!("agent-side-note"), room);
        ui_text_small(frame, app, row.x + PAD, row, &text, p.text_muted, row);
    }
    row.bottom()
}

//! 绘制浮在差异上的卡片：紧挨着选区的一行输入框、行号旁边的意见标记、底部的「N 条意见」（状态和
//! 动作见 `crate::app::agent::review`）。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::agent_chat::ellipsize;
use super::fields::{AREA_LINE, draw_area_field, wrap_area_field};
use crate::app::agent::AgentFocus;
use crate::app::agent::review::{Purpose, ReviewHit};
use crate::app::{App, Focus};

/// 输入框卡片的宽、高。
const CARD: (f32, f32) = (460.0, 64.0);
/// 卡片里的留白。
const PAD: f32 = 10.0;
/// 按钮的高度。
const BUTTON_H: f32 = 24.0;
/// 输入框最多显示几行，再多就在框里滚动。
const INPUT_ROWS: f32 = 8.0;

/// 绘制浮在差异上的卡片，记下能点的地方。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let mut cards = Vec::new();
    let mut hits = Vec::new();
    if app.review_shown() && !app.settings.open {
        draw_bar(app, frame, &mut cards, &mut hits);
        draw_input(app, frame, &mut cards, &mut hits);
    }
    let review = &mut app.agent.review;
    review.marks = std::mem::take(&mut review.drawn_marks);
    app.agent.review.cards = cards;
    app.agent.review.hits = hits;
}

/// 行号旁边的意见标记：一个小气泡。`cell` 是这一行里留给它的一格。
pub(super) fn draw_mark(app: &App, frame: &mut Frame<'_>, cell: Rect, clip: Rect) {
    let p = &*app.palette;
    let (mx, my) = app.mouse_position();
    let color = if cell.contains(mx, my) {
        p.accent
    } else {
        p.accent.alpha(0.8)
    };
    let (w, h) = (9.0, 7.0);
    let x = (cell.x + (cell.w - w) / 2.0).round();
    let y = (cell.y + (cell.h - h) / 2.0).round() - 1.0;
    frame.rect_clipped(Rect::new(x, y, w, h), 2.0, color, clip);
    frame.rect_clipped(Rect::new(x + 2.0, y + h - 1.0, 2.0, 3.0), 0.0, color, clip);
}

/// 编辑区底部的「N 条意见」，右边是「清空」和「发给 Agent」；没有意见时不画。
fn draw_bar(
    app: &App,
    frame: &mut Frame<'_>,
    cards: &mut Vec<Rect>,
    hits: &mut Vec<(Rect, ReviewHit)>,
) {
    let count = app.review_comments().count();
    if count == 0 {
        return;
    }
    let p = &*app.palette;
    let area = app.layout.editor;
    let font = Font::ui(app.fonts.ui_small);
    let label = t!("agent-comments-count", count = count);
    let buttons = [
        (t!("agent-comments-send"), ReviewHit::SendAll, true),
        (t!("agent-comments-clear"), ReviewHit::ClearAll, false),
    ];
    let wide: f32 = (buttons.iter())
        .map(|(text, ..)| frame.measure(font, text) + 18.0 + 6.0)
        .sum();
    let text_w = frame.measure(font, &label);
    let (w, h) = (text_w + 14.0 + wide + 2.0 * PAD, BUTTON_H + 12.0);
    if w > area.w || h + 2.0 * PAD > area.h {
        return;
    }
    let x = (area.x + (area.w - w) / 2.0).round();
    let card = Rect::new(x, area.bottom() - h - 14.0, w, h);
    draw_card(app, frame, card);
    cards.push(card);
    let base = (card.y + h / 2.0 + app.fonts.ui_small * 0.36).round();
    frame.text(font, (card.x + PAD + 2.0, base), &label, p.text, card);
    let mut right = card.right() - 6.0;
    for button in buttons {
        right = draw_button(app, frame, button, (right, card.y + 6.0), hits) - 6.0;
    }
}

/// 一张浮起来的卡片的底。
fn draw_card(app: &App, frame: &mut Frame<'_>, card: Rect) {
    let p = &*app.palette;
    frame.shadow(card, 8.0, 16.0, 4.0, p.shadow.alpha(0.2), None);
    frame.rounded(card.inset(-1.0, -1.0), 9.0, p.border);
    frame.rounded(card, 8.0, p.popup_bg);
}

/// 写着 `label` 的按钮有多宽。
fn button_w(frame: &mut Frame<'_>, font: Font, label: &str) -> f32 {
    frame.measure(font, label) + 18.0
}

/// 从 `right` 往左画一个按钮，返回它的左边。
fn draw_button(
    app: &App,
    frame: &mut Frame<'_>,
    (label, hit, primary): (&str, ReviewHit, bool),
    (right, y): (f32, f32),
    hits: &mut Vec<(Rect, ReviewHit)>,
) -> f32 {
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small);
    let w = button_w(frame, font, label);
    let rect = Rect::new(right - w, y, w, BUTTON_H);
    let (mx, my) = app.mouse_position();
    let (fill, ink) = match (primary, rect.contains(mx, my)) {
        (true, _) => (p.accent, p.text_on_accent),
        (false, true) => (p.selection, p.text),
        (false, false) => (p.hover, p.text),
    };
    frame.rounded(rect, 5.0, fill);
    let base = (y + BUTTON_H / 2.0 + app.fonts.ui_small * 0.36).round();
    frame.text(font, (rect.x + 9.0, base), label, ink, rect);
    hits.push((rect, hit));
    rect.x
}

/// 紧挨着选区的输入框：第一行写说的是哪一段，下面输入，行数多了往下长。选区下面放不下时画在上面。
fn draw_input(
    app: &mut App,
    frame: &mut Frame<'_>,
    cards: &mut Vec<Rect>,
    hits: &mut Vec<(Rect, ReviewHit)>,
) {
    if !app.review_input_shown() {
        return;
    }
    let Some(mut input) = app.agent.review.input.take() else {
        return;
    };
    let area = app.layout.editor;
    let w = CARD.0.min(area.w - 2.0 * PAD).max(0.0);
    let x = (input.anchor.0)
        .min(area.right() - PAD - w)
        .max(area.x + PAD);
    let p = app.palette.clone();
    let small = Font::ui(app.fonts.ui_small);
    let (send, placeholder) = match input.purpose {
        Purpose::Ask => (t!("agent-review-ask"), t!("agent-review-ask-hint")),
        Purpose::Comment(_) => (t!("agent-comments-save"), t!("agent-comments-hint")),
    };
    let send = (send, ReviewHit::Submit, true);
    let delete = matches!(input.purpose, Purpose::Comment(Some(_)))
        .then(|| (t!("agent-comments-delete"), ReviewHit::Delete, false));
    // 先按宽度折行，才知道卡片多高、放在上面还是下面。
    let buttons = button_w(frame, small, send.0)
        + delete.map_or(0.0, |(label, ..)| button_w(frame, small, label) + 6.0);
    let line_w = w - 2.0 * PAD - buttons - 8.0;
    let focused = app.focus == Focus::Agent(AgentFocus::Review);
    let text_w = (line_w - 14.0).max(0.0);
    let wrap = wrap_area_field(
        app,
        frame,
        text_w,
        &mut input.field,
        focused,
        Font::ui(app.fonts.ui),
    );
    let rows = (wrap.lines() as f32).clamp(1.0, INPUT_ROWS);
    let line_h = BUTTON_H + (rows - 1.0) * AREA_LINE;
    let h = CARD.1 - BUTTON_H + line_h;
    let below = input.anchor.1 + 4.0;
    let y = if below + h <= area.bottom() - PAD {
        below
    } else {
        (input.anchor.1 - app.fonts.line_height - h - 4.0).max(area.y + PAD)
    };
    let card = Rect::new(x, y, w, h);
    draw_card(app, frame, card);
    cards.push(card);
    let label = ellipsize(frame, small, &input.quote.label(), w - 2.0 * PAD);
    let base = (card.y + 18.0).round();
    frame.text(small, (card.x + PAD, base), &label, p.text_muted, card);
    let row = card.bottom() - PAD - BUTTON_H;
    let left = draw_button(app, frame, send, (card.right() - PAD, row), hits);
    if let Some(delete) = delete {
        draw_button(app, frame, delete, (left - 6.0, row), hits);
    }
    let line = Rect::new(card.x + PAD, card.bottom() - PAD - line_h, line_w, line_h);
    let ring = if focused { p.accent } else { p.border };
    frame.rounded(line.inset(-1.0, -1.0), 6.0, ring);
    frame.rounded(line, 5.0, p.editor_bg);
    let field = Rect::new(line.x + 7.0, line.y + 2.0, text_w, rows * AREA_LINE);
    let caret = frame.within(line, |frame| {
        draw_area_field(
            app,
            frame,
            field,
            &mut input.field,
            &wrap,
            focused,
            (Font::ui(app.fonts.ui), placeholder, None),
        )
    });
    if focused {
        app.ime.cursor = caret;
    }
    app.agent.review.input = Some(input);
}

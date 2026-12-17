//! 绘制浮在差异上的卡片：紧挨着选区的一行输入框（状态和动作见 `crate::app::agent::review`）。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::agent_chat::ellipsize;
use super::fields::draw_form_field;
use crate::app::agent::review::ReviewHit;
use crate::app::{App, Focus};

/// 输入框卡片的宽、高。
const CARD: (f32, f32) = (460.0, 64.0);
/// 卡片里的留白。
const PAD: f32 = 10.0;
/// 按钮的高度。
const BUTTON_H: f32 = 24.0;

/// 绘制浮在差异上的卡片，记下能点的地方。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let mut cards = Vec::new();
    let mut hits = Vec::new();
    if app.review_shown() && !app.settings.open {
        draw_input(app, frame, &mut cards, &mut hits);
    }
    app.agent.review.cards = cards;
    app.agent.review.hits = hits;
}

/// 一张浮起来的卡片的底。
fn draw_card(app: &App, frame: &mut Frame<'_>, card: Rect) {
    let p = &*app.palette;
    frame.shadow(card, 8.0, 16.0, 4.0, p.shadow.alpha(0.2), None);
    frame.rounded(card.inset(-1.0, -1.0), 9.0, p.border);
    frame.rounded(card, 8.0, p.popup_bg);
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
    let w = frame.measure(font, label) + 18.0;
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

/// 紧挨着选区的输入框：第一行写说的是哪一段，第二行输入。选区下面放不下时画在上面。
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
    let below = input.anchor.1 + 4.0;
    let y = if below + CARD.1 <= area.bottom() - PAD {
        below
    } else {
        (input.anchor.1 - app.fonts.line_height - CARD.1 - 4.0).max(area.y + PAD)
    };
    let card = Rect::new(x, y, w, CARD.1);
    draw_card(app, frame, card);
    cards.push(card);

    let p = app.palette.clone();
    let small = Font::ui(app.fonts.ui_small);
    let label = ellipsize(frame, small, &input.quote.label(), w - 2.0 * PAD);
    let base = (card.y + 18.0).round();
    frame.text(small, (card.x + PAD, base), &label, p.text_muted, card);

    let row = card.bottom() - PAD - BUTTON_H;
    let send = (t!("agent-review-ask"), ReviewHit::Submit, true);
    let left = draw_button(app, frame, send, (card.right() - PAD, row), hits);
    let line = Rect::new(card.x + PAD, row, left - 8.0 - card.x - PAD, BUTTON_H);
    let focused = app.focus == Focus::ReviewInput;
    let ring = if focused { p.accent } else { p.border };
    frame.rounded(line.inset(-1.0, -1.0), 6.0, ring);
    frame.rounded(line, 5.0, p.editor_bg);
    let field = Rect::new(line.x + 7.0, line.y, (line.w - 14.0).max(0.0), line.h);
    let placeholder = t!("agent-review-ask-hint");
    let caret = frame.within(line, |frame| {
        draw_form_field(app, frame, field, &mut input.field, placeholder, focused)
    });
    if focused {
        app.ime.cursor = caret;
    }
    app.agent.review.input = Some(input);
}

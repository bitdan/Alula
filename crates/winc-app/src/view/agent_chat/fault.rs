//! 出错诊断卡片，见 `app::agent::chat::fault`。

use cpui_render::{Font, Frame, Rect};

use super::{BAR, BUTTON_H, PAD, SMALL_LINE, baseline, ellipsize, wrap};
use crate::app::App;
use crate::app::agent::chat::ChatHit;
use crate::app::agent::chat::fault::{Fault, FaultButtons, FaultHit};

/// 卡片里的留白。
const INSET: f32 = 10.0;
/// 按钮之间、按钮的各行之间。
const SPACE: f32 = 4.0;
/// 原始错误最多显示几行，再多的用「复制」看。
const DETAIL_ROWS: usize = 8;
/// 面板很窄时给对话留的高度。
const KEEP: f32 = 48.0;

/// 画在 `bottom` 上方：原因、怎么处理、按钮，展开时还有原始错误。返回卡片的上边。
pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    fault: &Fault,
    (area, bottom): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let chat = app.agent.chat.get();
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small);
    let bold = font.bold();
    let x = area.x + PAD + INSET;
    let width = area.w - 2.0 * (PAD + INSET);
    let (title, advice) = chat.fault_text(fault);
    let (mut titles, mut advices, mut detail) = (Vec::new(), Vec::new(), Vec::new());
    // 右上角是关闭。
    wrap(frame, bold, &title, width - BUTTON_H, &mut titles);
    wrap(frame, font, &advice, width, &mut advices);

    // 按钮从左往右排，放不下就换行；第一个是推荐的。
    let mut buttons: Vec<_> = (chat.fault_buttons(fault).into_iter())
        .enumerate()
        .map(|(i, hit)| (hit, i == 0 && hit != ChatHit::AutoResume))
        .collect();
    if !fault.raw.is_empty() {
        buttons.push((ChatHit::Fault(FaultHit::Details), false));
        if fault.open {
            buttons.push((ChatHit::Fault(FaultHit::Copy), false));
        }
    }
    let mut placed = Vec::new();
    let (mut bx, mut row) = (0.0, 0);
    for (hit, primary) in buttons {
        let label = chat.fault_label(hit);
        let w = (frame.measure(font, &label) + 16.0).min(width);
        if bx > 0.0 && bx + w > width {
            bx = 0.0;
            row += 1;
        }
        placed.push((hit, primary, label, bx, row, w));
        bx += w + SPACE;
    }
    let rows = if placed.is_empty() { 0 } else { row + 1 } as f32;

    // 面板矮时先少显示原文，按钮和说明都要看得见。
    let fixed = 2.0 * 8.0
        + (titles.len() + advices.len()) as f32 * SMALL_LINE
        + 6.0
        + (rows * (BUTTON_H + SPACE) - SPACE).max(0.0);
    let room = bottom - (area.y + BAR + KEEP) - fixed;
    if fault.open && !fault.raw.is_empty() {
        wrap(frame, font, &fault.raw, width - 12.0, &mut detail);
        let most = ((room - 14.0) / SMALL_LINE).floor().max(0.0) as usize;
        let most = most.min(DETAIL_ROWS);
        if detail.len() > most {
            detail.truncate(most);
            if let Some(last) = detail.last_mut() {
                last.push('…');
                *last = ellipsize(frame, font, last, width - 12.0);
            }
        }
    }
    let detail_h = if detail.is_empty() {
        0.0
    } else {
        detail.len() as f32 * SMALL_LINE + 8.0 + 6.0
    };
    let h = fixed + detail_h;
    let card = Rect::new(area.x + PAD, bottom - h, area.w - 2.0 * PAD, h);
    let clip = Rect::new(
        card.x,
        card.y.max(area.y + BAR),
        card.w,
        (bottom - card.y.max(area.y + BAR)).max(0.0),
    );
    frame.within(clip, |frame| {
        frame.rounded(card, 8.0, p.error);
        frame.rounded(card.inset(1.0, 1.0), 7.0, p.editor_bg);
        let mut y = card.y + 8.0;
        for line in &titles {
            frame.text(bold, (x, baseline(y, SMALL_LINE)), line, p.error, card);
            y += SMALL_LINE;
        }
        for line in &advices {
            frame.text(font, (x, baseline(y, SMALL_LINE)), line, p.text, card);
            y += SMALL_LINE;
        }
        y += 6.0;
        if !detail.is_empty() {
            let back = Rect::new(x, y, width, detail_h - 6.0);
            frame.rounded(back, 4.0, p.hover);
            let mut line_y = y + 4.0;
            for line in &detail {
                let at = (x + 6.0, baseline(line_y, SMALL_LINE));
                frame.text(font, at, line, p.text_muted, back);
                line_y += SMALL_LINE;
            }
            y += detail_h;
        }
        let (mx, my) = app.mouse_position();
        for (hit, primary, label, bx, row, w) in placed {
            let by = y + row as f32 * (BUTTON_H + SPACE);
            let rect = Rect::new(x + bx, by, w, BUTTON_H);
            let over = rect.contains(mx, my);
            let quiet = matches!(hit, ChatHit::Fault(FaultHit::Details | FaultHit::Copy));
            if primary {
                frame.rounded(rect, 5.0, p.accent);
            } else if !quiet || over {
                frame.rounded(rect, 5.0, p.hover);
            }
            let ink = match (primary, quiet && !over) {
                (true, _) => p.text_on_accent,
                (false, true) => p.text_muted,
                (false, false) => p.text,
            };
            let label = ellipsize(frame, font, &label, w - 16.0);
            super::ui_text_small(frame, app, rect.x + 8.0, rect, &label, ink, rect);
            hits.push((rect, hit));
        }
        let close = Rect::new(
            card.right() - BUTTON_H - 5.0,
            card.y + 5.0,
            BUTTON_H,
            BUTTON_H,
        );
        super::hover_fill(app, frame, close);
        let center = (close.x + close.w / 2.0, close.y + close.h / 2.0);
        crate::icons::close(frame, center, 10.0, p.text_muted, card);
        hits.push((close, ChatHit::Fault(FaultHit::Close)));
    });
    card.y - 6.0
}

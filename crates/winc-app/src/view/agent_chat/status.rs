//! 输入框上方的状态条（计划、子代理、后台任务、改动各一个按钮，右边是看本轮改动的按钮）和展开后的计划、
//! 子代理列表；改动列表还是 `draw_changes` 画的那张卡片。

use alula_agent::chat::StepStatus;
use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::{PAD, ellipsize, hover_fill};
use crate::app::App;
use crate::app::agent::chat::{ChatHit, Strip};

/// 状态条的高度。
const STRIP_H: f32 = 24.0;
/// 列表每行的高度。
const ROW_H: f32 = 24.0;
/// 列表最多显示几行。
const ROWS: usize = 8;

pub(super) fn plan_height(count: usize) -> f32 {
    (count.min(ROWS) + 1) as f32 * ROW_H + 16.
}

/// 画状态条，返回它的上边；没有内容时什么都不画，返回 `bottom`。
pub(super) fn draw_strip(
    app: &App,
    frame: &mut Frame<'_>,
    (area, bottom): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let chat = app.agent.chat.get();
    let items = chat.strip_items();
    let turn = chat.turn_files() > 0;
    if items.is_empty() && !turn {
        return bottom;
    }
    let p = &*app.palette;
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let y = bottom - STRIP_H;
    let base = (y + STRIP_H / 2.0 + size * 0.36).round();
    let open = chat.open_strip(app.agent.view.strip);
    let mut top = y;
    let mut x = area.x + PAD;
    let mut end = area.right() - PAD;
    if turn {
        let labels: f32 = (items.iter())
            .map(|&item| frame.measure(small, &chat.strip_label(item)).min(220.0) + 26.0)
            .sum();
        let wide = turn_buttons_w(frame, small);
        // 一行放不下时单独占上面一行，不藏起来。
        if x + labels + wide > end && !items.is_empty() {
            top -= STRIP_H;
            draw_turn_buttons(app, frame, (area, area.right() - PAD, top), hits);
        } else {
            draw_turn_buttons(app, frame, (area, end, y), hits);
            end -= wide;
        }
    }
    for item in items {
        let label = chat.strip_label(item);
        let room = (end - x - 22.0).max(0.0);
        if room < 30.0 {
            break;
        }
        let label = ellipsize(frame, small, &label, room.min(220.0));
        let w = frame.measure(small, &label) + 22.0;
        let rect = Rect::new(x, y, w, STRIP_H);
        if open == Some(item) {
            frame.rounded(rect, 5.0, p.hover);
        } else {
            hover_fill(app, frame, rect);
        }
        let running = match item {
            Strip::Agents => chat.agents.iter().any(|a| a.done.is_none()),
            Strip::Plan => chat.plan.iter().any(|s| s.status == StepStatus::Active),
            Strip::Background => chat.background.running().next().is_some(),
            Strip::Changes => false,
        };
        let ink = if running { p.accent } else { p.text_muted };
        frame.text(small, (x + 6.0, base), &label, ink, area);
        let direction = if open == Some(item) {
            crate::icons::Direction::Down
        } else {
            crate::icons::Direction::Up
        };
        let arrow = (rect.right() - 9.0, y + STRIP_H / 2.0);
        crate::icons::chevron(frame, arrow, 7.0, direction, p.text_dim, area);
        hits.push((rect, ChatHit::Strip(item)));
        x = rect.right() + 4.0;
    }
    top
}

/// 看本轮改动的按钮：整体差异、上一处、下一处。
const TURN_BUTTONS: [ChatHit; 3] = [
    ChatHit::TurnDiff,
    ChatHit::StepChange(false),
    ChatHit::StepChange(true),
];

fn turn_label(hit: ChatHit) -> &'static str {
    match hit {
        ChatHit::StepChange(true) => t!("agent-turn-next"),
        ChatHit::StepChange(false) => t!("agent-turn-previous"),
        _ => t!("agent-turn-open"),
    }
}

/// 看本轮改动的几个按钮一共多宽。
fn turn_buttons_w(frame: &mut Frame<'_>, font: Font) -> f32 {
    (TURN_BUTTONS.iter())
        .map(|&hit| frame.measure(font, turn_label(hit)) + 14.0)
        .sum()
}

/// 从 `right` 往左画看本轮改动的按钮，`y` 是这一行的上边。
fn draw_turn_buttons(
    app: &App,
    frame: &mut Frame<'_>,
    (area, right, y): (Rect, f32, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let base = (y + STRIP_H / 2.0 + size * 0.36).round();
    let mut x = right - turn_buttons_w(frame, small);
    for hit in TURN_BUTTONS {
        let label = turn_label(hit);
        let rect = Rect::new(x, y, frame.measure(small, label) + 14.0, STRIP_H);
        hover_fill(app, frame, rect);
        frame.text(small, (x + 7.0, base), label, app.palette.accent, area);
        hits.push((rect, hit));
        x = rect.right();
    }
}

/// 展开的计划或子代理列表：状态条上方一张卡片，每项一行。返回卡片的上边。
pub(super) fn draw_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    item: Strip,
    (area, bottom): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let p = &*app.palette;
    let chat = app.agent.chat.get();
    // 每行：状态记号的颜色和种类、文字、文字是否淡。
    let rows: Vec<(Mark, String, bool)> = match item {
        Strip::Plan => (chat.plan.iter())
            .map(|s| match s.status {
                StepStatus::Done => (Mark::Done, s.text.clone(), true),
                StepStatus::Active => (Mark::Active, s.text.clone(), false),
                StepStatus::Pending => (Mark::Pending, s.text.clone(), false),
            })
            .collect(),
        Strip::Agents => (chat.agents.iter())
            .map(|a| match a.done {
                None => (Mark::Active, a.title.clone(), false),
                Some(true) => (Mark::Done, a.title.clone(), true),
                Some(false) => (Mark::Failed, a.title.clone(), false),
            })
            .collect(),
        // 另有自己的样子。
        Strip::Background | Strip::Changes => return bottom,
    };
    let shown = rows.len().min(ROWS);
    let plan = item == Strip::Plan;
    let h = if plan {
        plan_height(shown)
    } else {
        shown as f32 * ROW_H + 8.0
    };
    let card = Rect::new(area.x + PAD, bottom - h, area.w - 2.0 * PAD, h);
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    if plan {
        super::timeline::outline(app, frame, card);
        let title = ellipsize(
            frame,
            small.bold(),
            &chat.strip_label(item),
            (card.w - 24.).max(0.),
        );
        frame.text(
            small.bold(),
            (card.x + 12., card.y + 8. + ROW_H / 2. + size * 0.36),
            &title,
            p.text,
            card,
        );
    } else {
        super::popup(app, frame, card);
    }
    let offset = if plan { ROW_H + 8. } else { 4. };
    // 计划较长时让正在做的那一步露出来。
    let first = rows
        .iter()
        .position(|r| r.0 == Mark::Active)
        .map_or(0, |i| i.saturating_sub(ROWS / 2))
        .min(rows.len() - shown);
    let first = if item == Strip::Agents {
        let view = &mut app.agent.view.subagents;
        view.card = Some(card);
        view.max = (rows.len() - shown) as f32 * ROW_H;
        let offset = view.list.get_or_insert(first as f32 * ROW_H);
        *offset = offset.min(view.max);
        (*offset / ROW_H).round() as usize
    } else {
        first
    };
    for (i, (mark, text, dim)) in rows.iter().skip(first).take(shown).enumerate() {
        let row = Rect::new(
            card.x + 4.0,
            card.y + offset + i as f32 * ROW_H,
            card.w - 8.0,
            ROW_H,
        );
        if item == Strip::Agents {
            hover_fill(app, frame, row);
            hits.push((row, ChatHit::Subagent(Some(first + i))));
            crate::icons::chevron(
                frame,
                (row.right() - 10.0, row.y + ROW_H / 2.0),
                8.0,
                crate::icons::Direction::Right,
                p.text_dim,
                card,
            );
        }
        let base = (row.y + row.h / 2.0 + size * 0.36).round();
        let center = (row.x + 12.0, row.y + row.h / 2.0);
        match mark {
            Mark::Done if plan => {
                frame.rounded(
                    Rect::new(center.0 - 5., center.1 - 5., 10., 10.),
                    5.,
                    p.text_muted,
                );
                crate::icons::check(frame, center, 7., p.editor_bg, card);
            }
            Mark::Done => crate::icons::check(frame, center, 11.0, p.git_added, card),
            Mark::Failed => crate::icons::close(frame, center, 9.0, p.error, card),
            Mark::Active => {
                crate::icons::spinner(
                    frame,
                    center,
                    4.5,
                    crate::icons::spin_turn(),
                    p.accent,
                    card,
                );
            }
            Mark::Pending => {
                let dot = Rect::new(center.0 - 3.5, center.1 - 3.5, 7.0, 7.0);
                frame.rounded(dot.inset(-1.0, -1.0), 4.5, p.text_dim);
                frame.rounded(dot, 3.5, p.popup_bg);
            }
        }
        let pad = if item == Strip::Agents { 46.0 } else { 32.0 };
        let text = ellipsize(frame, small, text, (row.w - pad).max(0.0));
        let ink = if *dim { p.text_dim } else { p.text };
        let font = if *mark == Mark::Active {
            small.bold()
        } else {
            small
        };
        let end = frame.text(font, (row.x + 26.0, base), &text, ink, card);
        if plan && *dim && end > row.x + 26. {
            frame.rect(Rect::new(row.x + 26., center.1, end - row.x - 26., 1.), ink);
        }
    }
    if item == Strip::Plan {
        hits.push((card, ChatHit::Strip(item)));
    }
    card.y
}

/// 列表里一行前面的状态记号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mark {
    Pending,
    Active,
    Done,
    Failed,
}

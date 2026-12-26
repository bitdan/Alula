//! 绘制会话列表里的 PR：一行右侧的图标和数量，悬停出来的卡片（状态和动作见
//! `crate::app::agent::tasks` 的 `pulls`）。

use alula_host::pulls::{Pull, PullState, overall};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::agent_chat::ellipsize;
use crate::app::App;
use crate::app::agent::tasks::PullCard;
use crate::icons;

/// 卡片的宽度。
const CARD_W: f32 = 380.0;
/// 一个 PR 两行字的高度。
const ROW_H: f32 = 46.0;
/// 卡片上下的留白，以及和窗口边、会话那一行的距离。
const GAP: f32 = 6.0;
/// 字左右的留白。
const PAD: f32 = 10.0;
/// 图标占的宽度。
const ICON_W: f32 = 22.0;
/// 底部一行说明的高度。
const NOTE_H: f32 = 26.0;

/// 状态的颜色：进行中是绿的，合并了是紫的，关掉是红的，草稿和还没查到的是灰的。
pub(super) fn color(p: &winc_theme::Palette, state: Option<PullState>) -> Color {
    match state {
        Some(PullState::Open) => p.git_added,
        Some(PullState::Merged) => p.ansi[5],
        Some(PullState::Closed) => p.error,
        Some(PullState::Draft) | None => p.text_muted,
    }
}

pub(super) fn label(state: PullState) -> &'static str {
    match state {
        PullState::Open => t!("agent-pull-state-open"),
        PullState::Draft => t!("agent-pull-state-draft"),
        PullState::Merged => t!("agent-pull-state-merged"),
        PullState::Closed => t!("agent-pull-state-closed"),
    }
}

/// 对话顶栏的图标：开过 PR 时用它们的状态的颜色。
pub(super) fn bar_icon(
    app: &App,
    frame: &mut Frame<'_>,
    pulls: Option<&[Pull]>,
    center: (f32, f32),
    clip: Rect,
) {
    let ink = color(&app.palette, pulls.and_then(overall));
    icons::pull_request(frame, center, ink, clip);
}

/// 在右边界 `right`、基线 `base` 处画图标和数量，返回占了多宽；没有 PR 时不画。
pub(super) fn badge(
    app: &App,
    frame: &mut Frame<'_>,
    pulls: &[Pull],
    (right, base): (f32, f32),
    clip: Rect,
) -> f32 {
    if pulls.is_empty() {
        return 0.0;
    }
    let small = Font::ui(app.fonts.ui_small);
    let ink = color(&app.palette, overall(pulls));
    let count = pulls.len().to_string();
    let w = frame.measure(small, &count);
    frame.text(small, (right - w, base), &count, ink, clip);
    let center = (right - w - 10.0, base - small.size * 0.36);
    icons::pull_request(frame, center, ink, clip);
    w + 24.0
}

/// 绘制卡片，记下它在哪里、能点哪些。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.settle_pull_card();
    let Some(mut card) = app.agent.tasks.pull_card.take() else {
        return;
    };
    let window = app.layout.window;
    let note_h = if card.note.is_some() { NOTE_H } else { 0.0 };
    // 窗口放不下时先列最新的，其余在右键菜单里。
    let room = window.h - 4.0 * GAP - note_h - NOTE_H;
    let fit = ((room / ROW_H) as usize).max(1);
    let hidden = if card.pulls.len() > fit {
        card.pulls.len() - (((room - NOTE_H) / ROW_H) as usize).max(1)
    } else {
        0
    };
    let more_h = if hidden > 0 { NOTE_H } else { 0.0 };
    let shown = card.pulls.len() - hidden;
    let w = CARD_W.min(window.w - 2.0 * GAP);
    let h = shown as f32 * ROW_H + more_h + note_h + NOTE_H + 2.0 * GAP;
    // 紧挨着会话的一行；右边放不下时（侧栏在右边）放在左边。
    let beside = card.row.right() + GAP;
    let x = if beside + w + GAP <= window.right() {
        beside
    } else {
        (card.row.x - GAP - w).max(window.x + GAP)
    };
    let y = (card.row.y)
        .min(window.bottom() - GAP - h)
        .max(window.y + GAP);
    card.rect = Rect::new(x.round(), y.round(), w, h);
    draw_card(app, frame, &mut card, hidden);
    app.agent.tasks.pull_card = Some(card);
}

fn draw_card(app: &App, frame: &mut Frame<'_>, card: &mut PullCard, hidden: usize) {
    let p = &*app.palette;
    let rect = card.rect;
    let small = Font::ui(app.fonts.ui_small);
    frame.shadow(rect, 8.0, 16.0, 4.0, p.shadow.alpha(0.2), None);
    frame.rounded(rect.inset(-1.0, -1.0), 9.0, p.border);
    frame.rounded(rect, 8.0, p.popup_bg);
    card.hits.clear();
    let mut y = rect.y + GAP;
    for pull in card.pulls.iter().skip(hidden).rev() {
        let row = Rect::new(rect.x + 4.0, y, rect.w - 8.0, ROW_H);
        y += ROW_H;
        draw_pull(app, frame, pull, row);
        card.hits.push((row, pull.link.clone()));
    }
    let more = (hidden > 0).then(|| t!("agent-pull-more", count = hidden));
    for note in more.iter().chain(&card.note) {
        let base = (y + NOTE_H / 2.0 + small.size * 0.36).round();
        let text = ellipsize(frame, small, note, rect.w - 2.0 * PAD - 8.0);
        frame.text(small, (rect.x + PAD + 4.0, base), &text, p.text_dim, rect);
        y += NOTE_H;
    }
    let row = Rect::new(rect.x + 4.0, y, rect.w - 8.0, NOTE_H);
    let (mx, my) = app.mouse_position();
    if row.contains(mx, my) {
        frame.rounded(row, 5.0, p.hover);
    }
    let base = (y + NOTE_H / 2.0 + small.size * 0.36).round();
    let at = (rect.x + PAD + 4.0, base);
    frame.text(small, at, t!("agent-pull-look"), p.accent, row);
    card.look = row;
}

/// 一个 PR：上面是标题，下面是状态、仓库和编号，右边是增减行数。还没查到时只有仓库和编号。
fn draw_pull(app: &App, frame: &mut Frame<'_>, pull: &Pull, row: Rect) {
    let p = &*app.palette;
    let small = Font::ui(app.fonts.ui_small);
    let (mx, my) = app.mouse_position();
    if row.contains(mx, my) {
        frame.rounded(row, 5.0, p.hover);
    }
    let ink = color(p, pull.state());
    let base = |mid: f32| (row.y + mid + small.size * 0.36).round();
    let (top, bottom) = (base(14.0), base(32.0));
    let (left, right) = (row.x + PAD + ICON_W, row.right() - PAD);
    let place = format!("{}#{}", pull.link.repo(), pull.link.number());
    let icon = |frame: &mut Frame<'_>, mid: f32| {
        icons::pull_request(frame, (row.x + PAD + 6.0, row.y + mid), ink, row);
    };
    let Some(info) = &pull.info else {
        icon(frame, ROW_H / 2.0);
        let text = ellipsize(frame, small, &place, right - left);
        frame.text(small, (left, base(ROW_H / 2.0)), &text, p.text, row);
        return;
    };
    icon(frame, 14.0);
    let title = ellipsize(frame, small, &info.title, right - left);
    frame.text(small, (left, top), &title, p.text, row);

    let mut end = right;
    for (text, ink) in [
        (format!("−{}", info.removed), p.error),
        (format!("+{}", info.added), p.git_added),
    ] {
        end -= frame.measure(small, &text);
        frame.text(small, (end, bottom), &text, ink, row);
        end -= 6.0;
    }
    let state = label(info.state);
    frame.text(small, (left, bottom), state, ink, row);
    let left = left + frame.measure(small, state);
    let place = ellipsize(
        frame,
        small,
        &format!(" · {place}"),
        (end - 6.0 - left).max(0.0),
    );
    frame.text(small, (left, bottom), &place, p.text_muted, row);
}

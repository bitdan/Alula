//! 会话菜单：最上面一行搜索和「本项目 / 全部项目」，下面按组列出会话，放不下时滚动。
//!
//! ```text
//! 🔍 搜索会话…                本项目
//! ──────────────────────────────────
//! 进行中
//! ● 修复登录超时     Claude · 等你答复
//! 最近
//!   README 末尾加一行  Codex · 3 天前
//! 更多
//! › Claude 自己的记录
//! ```

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::{PAD, ellipsize, hover_fill};
use crate::app::App;
use crate::app::agent::chat::{ChatHit, ChatMenu, MenuKind};
use crate::view::agent_tasks::state_color;

/// 搜索一行的高度。
const SEARCH_H: f32 = 34.0;
/// 组名一行的高度。
const HEADING_H: f32 = 24.0;
/// 一段会话一行的高度。
const ROW_H: f32 = 28.0;
/// 菜单最宽多宽。
const WIDTH: f32 = 440.0;

fn row_height(menu: &ChatMenu, index: usize) -> f32 {
    let heading = (menu.items.get(index)).is_some_and(|i| i.row.heading.is_some());
    ROW_H + if heading { HEADING_H } else { 0.0 }
}

/// 开着的是会话菜单时画出它。`bar` 是这一帧已经画好的按钮，用来找菜单从哪里弹出。
pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    bar: &[(Rect, ChatHit)],
    hits: &mut Vec<(Rect, ChatHit)>,
) -> bool {
    let Some(menu) = (app.agent.view.menu.as_ref()).filter(|m| m.kind == MenuKind::Sessions) else {
        return false;
    };
    let p = &*app.palette;
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let middle = |r: Rect| (r.y + r.h / 2.0 + size * 0.36).round();

    let anchor = (bar.iter())
        .find(|(_, hit)| *hit == ChatHit::Menu(MenuKind::Sessions))
        .map_or(menu.anchor, |(rect, _)| *rect);
    let content: f32 = if menu.items.is_empty() {
        ROW_H
    } else {
        (0..menu.items.len()).map(|i| row_height(menu, i)).sum()
    };
    let top = anchor.bottom() + 4.0;
    let w = (area.w - 2.0 * PAD).min(WIDTH);
    let room = (area.bottom() - top - 8.0).max(SEARCH_H + ROW_H);
    let h = (SEARCH_H + content + 8.0).min(room);
    let x = anchor.x.min(area.right() - PAD - w).max(area.x + PAD);
    let card = Rect::new(x.round(), top.round(), w, h);
    frame.rounded(card.inset(-1.0, -1.0), 7.0, p.border);
    frame.rounded(card, 6.0, p.popup_bg);

    // 搜索一行，不跟着滚动。
    let search = Rect::new(card.x, card.y, card.w, SEARCH_H);
    let picker = &app.agent.view.picker;
    let scope = if picker.all {
        t!("agent-sessions-all")
    } else {
        t!("agent-sessions-here")
    };
    let scope_w = frame.measure(small, scope) + 28.0;
    let button = Rect::new(
        search.right() - 6.0 - scope_w,
        search.y + 6.0,
        scope_w,
        22.0,
    );
    hover_fill(app, frame, button);
    let base = middle(search);
    frame.text(small, (button.x + 8.0, base), scope, p.text_muted, card);
    let arrow = (button.right() - 11.0, button.y + 11.0);
    let down = crate::icons::Direction::Down;
    crate::icons::chevron(frame, arrow, 7.0, down, p.text_dim, card);
    let glass = (search.x + 16.0, search.y + SEARCH_H / 2.0);
    crate::icons::magnifier(frame, glass, p.text_dim, card);
    let text_x = search.x + 30.0;
    let text_w = (button.x - 10.0 - text_x).max(0.0);
    if menu.query.is_empty() {
        let hint = ellipsize(frame, small, t!("agent-sessions-search"), text_w);
        frame.text(small, (text_x, base), &hint, p.text_dim, card);
    } else {
        // 打得太长时看见的是最后打的。
        let mut shown = menu.query.as_str();
        while frame.measure(small, shown) > text_w {
            let mut rest = shown.chars();
            rest.next();
            shown = rest.as_str();
        }
        frame.text(small, (text_x, base), shown, p.text, card);
        let caret = text_x + frame.measure(small, shown) + 1.0;
        frame.rect(
            Rect::new(caret.round(), search.y + 9.0, 1.0, SEARCH_H - 18.0),
            p.accent,
        );
    }
    let line = Rect::new(card.x, search.bottom() - 1.0, card.w, 1.0);
    frame.rect(line, p.border);

    let mut own = vec![(button, ChatHit::SessionScope)];
    let list = Rect::new(
        card.x,
        search.bottom(),
        card.w,
        (card.bottom() - search.bottom()).max(0.0),
    );
    if menu.items.is_empty() {
        let row = Rect::new(list.x, list.y + 4.0, list.w, ROW_H);
        frame.text(
            small,
            (card.x + 12.0, middle(row)),
            &menu.empty,
            p.text_dim,
            card,
        );
    } else {
        draw_rows(app, frame, menu, list, content, &mut own);
    }
    own.push((card, ChatHit::MenuBody));
    hits.splice(0..0, own);
    true
}

/// 画各行，放进 `list`；`content` 是全部行的高度。
fn draw_rows(
    app: &App,
    frame: &mut Frame<'_>,
    menu: &ChatMenu,
    list: Rect,
    content: f32,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let picker = &app.agent.view.picker;
    let max = (content + 8.0 - list.h).max(0.0);
    let mut scroll = picker.scroll.get().clamp(0.0, max);
    if picker.reveal.take()
        && let Some(at) = menu.cursor
    {
        let top: f32 = (0..at).map(|i| row_height(menu, i)).sum();
        let bottom = top + row_height(menu, at) + 8.0;
        scroll = scroll.min(top).max(bottom - list.h).clamp(0.0, max);
    }
    picker.scroll.set(scroll);

    let (mx, my) = app.mouse_position();
    let mut y = list.y + 4.0 - scroll;
    for (index, item) in menu.items.iter().enumerate() {
        if let Some(heading) = &item.row.heading {
            let base = (y + HEADING_H / 2.0 + size * 0.36 + 1.0).round();
            frame.text(small, (list.x + 12.0, base), heading, p.text_dim, list);
            y += HEADING_H;
        }
        let row = Rect::new(list.x + 4.0, y, list.w - 8.0, ROW_H);
        y += ROW_H;
        if row.bottom() <= list.y || row.y >= list.bottom() {
            continue;
        }
        let hovered = row.contains(mx, my) && list.contains(mx, my);
        if hovered || menu.cursor == Some(index) {
            frame.rect_clipped(row, 4.0, p.hover, list);
        }
        let mid = row.y + ROW_H / 2.0;
        let base = (mid + size * 0.36).round();
        // 前面一小格：开着的是状态点，「更多」里是展开的箭头。
        let mark = (row.x + 12.0, mid);
        if let Some(state) = item.row.dot {
            let dot = Rect::new(mark.0 - 3.5, mark.1 - 3.5, 7.0, 7.0);
            frame.rect_clipped(dot, 3.5, state_color(p, state), list);
        } else if let Some(open) = item.row.fold {
            let direction = if open {
                crate::icons::Direction::Down
            } else {
                crate::icons::Direction::Right
            };
            crate::icons::chevron(frame, mark, 7.0, direction, p.text_dim, list);
        }
        let mut right = row.right() - 8.0;
        if item.checked {
            crate::icons::check(frame, (right - 6.0, mid), 12.0, p.accent, list);
            right -= 18.0;
        }
        let indent = if item.row.child { 36.0 } else { 22.0 };
        let left = row.x + indent;
        // 标题至少留一半，说明太长时截短。
        let space = (right - left).max(0.0);
        let detail = ellipsize(frame, small, &item.detail, space * 0.5);
        let detail_w = frame.measure(small, &detail);
        frame.text(small, (right - detail_w, base), &detail, p.text_dim, list);
        let gap = if detail.is_empty() { 0.0 } else { 12.0 };
        let font = if item.checked { small.bold() } else { small };
        let title = item.label.lines().next().unwrap_or_default();
        let title = ellipsize(frame, font, title, (space - detail_w - gap).max(0.0));
        let ink = if item.row.fold.is_some() {
            p.text_muted
        } else {
            p.text
        };
        frame.text(font, (left, base), &title, ink, list);
        // 露出来的一部分才点得到。
        let y0 = row.y.max(list.y);
        let shown = Rect::new(row.x, y0, row.w, row.bottom().min(list.bottom()) - y0);
        hits.push((shown, ChatHit::Pick(index)));
    }
    if max > 0.0 {
        let track = list.h - 8.0;
        let h = (track * list.h / (content + 8.0)).max(16.0);
        let top = list.y + 4.0 + (track - h) * scroll / max;
        let thumb = Rect::new(list.right() - 4.0, top, 3.0, h);
        frame.rect_clipped(thumb, 1.5, p.text_dim.alpha(0.5), list);
    }
}

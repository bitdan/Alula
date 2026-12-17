//! 侧栏「任务」视图：各窗口和停放着的 Agent 会话、终端里的 Agent，按状态分组，组内最近的在前。
//! 数据由 `crate::app::agent::tasks` 汇总，这里只画，并记下能点的地方。
//!
//! ```text
//! 等你处理 1
//!   ● 修复登录超时                 Claude
//!     app · 4 分钟
//!     $ npm install jsonwebtoken   [允许] [拒绝]
//! 运行中 1
//!   ◐ 补充导出测试                 Codex
//! › 空闲 3
//! ──────────────────────────────────
//! 历史会话…
//! ```
//!
//! 「空闲」平时收着，点标题展开；以前的会话不列在这里，点最下面一行去会话菜单里找。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::chat::Decision;
use winc_i18n::t;

use super::agent_chat::ellipsize;
use crate::app::App;
use crate::app::agent::tasks::{TaskHit, TaskRow, TaskState, TermRow};

/// 左右的留白。
const PAD: f32 = 10.0;
/// 「新建任务」一行的高度。
const NEW_H: f32 = 32.0;
/// 「历史会话…」一行的高度。
const HISTORY_H: f32 = 36.0;
/// 分组标题一行的高度。
const GROUP_H: f32 = 26.0;
/// 一段会话两行字的高度。
const ROW_H: f32 = 42.0;
/// 卡片上审批一行的高度。
const CARD_H: f32 = 30.0;
/// 终端里的 Agent 一行的高度。
const TERM_H: f32 = 28.0;

/// 画「任务」视图，放在侧栏第二行下面。
pub(crate) fn draw_agent_tasks(app: &mut App, frame: &mut Frame<'_>) {
    let sidebar = app.layout.sidebar;
    let top = app.layout.sidebar_header.bottom();
    let area = Rect::new(sidebar.x, top, sidebar.w, (sidebar.bottom() - top).max(0.0));
    app.agent.tasks.area = Some(area);
    let overview = app.link.shared.agents.borrow().overview().clone();
    let mut hits = Vec::new();
    let p = app.palette.clone();
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let bold = small.bold();
    let (mx, my) = app.mouse_position();

    // 最上面一行「＋ 新建任务」，不跟着滚动。
    let new = Rect::new(area.x + 4.0, area.y + 4.0, area.w - 8.0, NEW_H - 4.0);
    if new.contains(mx, my) {
        frame.rect_clipped(new, 5.0, p.hover, area);
    }
    let base = (new.y + new.h / 2.0 + size * 0.36).round();
    let plus = format!("＋  {}", t!("agent-task-new"));
    frame.text(small, (area.x + PAD, base), &plus, p.text, area);
    hits.push((new, TaskHit::New));

    // 最下面一行「历史会话…」，也不跟着滚动。
    let history = Rect::new(
        area.x + 4.0,
        area.bottom() - HISTORY_H + 4.0,
        area.w - 8.0,
        HISTORY_H - 8.0,
    );
    if history.contains(mx, my) {
        frame.rect_clipped(history, 5.0, p.hover, area);
    }
    let line = Rect::new(area.x, (area.bottom() - HISTORY_H).round(), area.w, 1.0);
    frame.rect(line, p.border);
    let icon = (area.x + PAD + 4.5, history.y + history.h / 2.0);
    crate::icons::history(frame, icon, p.text_muted, area);
    let base = (history.y + history.h / 2.0 + size * 0.36).round();
    let label = t!("agent-sessions-history");
    frame.text(
        small,
        (area.x + PAD + 18.0, base),
        label,
        p.text_muted,
        area,
    );
    hits.push((history, TaskHit::History));
    let area = Rect::new(
        area.x,
        area.y + NEW_H,
        area.w,
        (area.h - NEW_H - HISTORY_H).max(0.0),
    );
    let idle_open = app.agent.tasks.idle_open;
    let folded = |state: TaskState| state == TaskState::Idle && !idle_open;

    if overview.sessions.is_empty() && overview.terminals.is_empty() {
        let base = (area.y + 28.0).round();
        frame.text(
            small,
            (area.x + PAD, base),
            t!("agent-tasks-empty"),
            p.text_muted,
            area,
        );
        let hint = ellipsize(
            frame,
            small,
            t!("agent-tasks-empty-hint"),
            area.w - 2.0 * PAD,
        );
        frame.text(small, (area.x + PAD, base + 20.0), &hint, p.text_dim, area);
        app.agent.tasks.hits = hits;
        return;
    }

    // 先量出总高度，把滚动量限制在范围内。
    let height: f32 = TaskState::ALL
        .iter()
        .map(|&state| {
            let rows = overview.sessions.iter().filter(|r| r.state == state);
            let (count, cards) = rows.fold((0, 0), |(n, c), r| {
                (n + 1, c + usize::from(r.card.is_some()))
            });
            let terms = overview
                .terminals
                .iter()
                .filter(|r| r.state == state)
                .count();
            if count + terms == 0 {
                0.0
            } else if folded(state) {
                GROUP_H
            } else {
                GROUP_H + count as f32 * ROW_H + cards as f32 * CARD_H + terms as f32 * TERM_H
            }
        })
        .sum::<f32>()
        + 8.0;
    let max = (height - area.h).max(0.0);
    let scroll = app.agent.tasks.scroll.min(max);
    app.agent.tasks.scroll = scroll;

    let now = std::time::Instant::now();
    let mut y = area.y + 4.0 - scroll;
    for state in TaskState::ALL {
        let rows: Vec<&TaskRow> = overview
            .sessions
            .iter()
            .filter(|r| r.state == state)
            .collect();
        let terms: Vec<&TermRow> = overview
            .terminals
            .iter()
            .filter(|r| r.state == state)
            .collect();
        if rows.is_empty() && terms.is_empty() {
            continue;
        }
        // 分组标题：状态和个数。
        let base = (y + GROUP_H / 2.0 + size * 0.36).round();
        let label = format!("{}  {}", state.label(), rows.len() + terms.len());
        let mut label_x = area.x + PAD;
        if state == TaskState::Idle {
            let head = Rect::new(area.x + 4.0, y, area.w - 8.0, GROUP_H);
            if head.contains(mx, my) && area.contains(mx, my) {
                frame.rect_clipped(head, 5.0, p.hover, area);
            }
            let direction = if idle_open {
                crate::icons::Direction::Down
            } else {
                crate::icons::Direction::Right
            };
            let center = (area.x + PAD + 4.5, y + GROUP_H / 2.0);
            crate::icons::chevron(frame, center, 7.0, direction, p.text_dim, area);
            label_x += 14.0;
            hits.push((head, TaskHit::Idle));
        }
        frame.text(bold, (label_x, base), &label, state_color(&p, state), area);
        y += GROUP_H;
        if folded(state) {
            continue;
        }

        for row in rows {
            let rect = Rect::new(
                area.x + 4.0,
                y,
                area.w - 8.0,
                ROW_H + if row.card.is_some() { CARD_H } else { 0.0 },
            );
            if rect.contains(mx, my) && area.contains(mx, my) {
                frame.rect_clipped(rect, 5.0, p.hover, area);
            }
            if row.window.is_some() && row.window == app.link.key {
                // 本窗口正在看的会话：左边一道竖线。
                let mark = Rect::new(rect.x, rect.y + 6.0, 2.0, ROW_H - 12.0);
                frame.rect_clipped(mark, 1.0, p.accent, area);
            }
            // 第一行：状态点、标题，右边是 Agent。
            let dot = Rect::new(area.x + PAD + 1.0, y + 10.0, 7.0, 7.0);
            frame.rect_clipped(dot, 3.5, state_color(&p, state), area);
            let agent = row.backend.name();
            let agent_w = frame.measure(small, agent);
            let right = area.right() - PAD;
            let base = (y + 14.0 + size * 0.36).round();
            frame.text(small, (right - agent_w, base), agent, p.text_dim, area);
            let title_x = area.x + PAD + 14.0;
            let title = ellipsize(
                frame,
                small,
                &row.title,
                (right - agent_w - 8.0 - title_x).max(0.0),
            );
            frame.text(small, (title_x, base), &title, p.text, area);
            // 第二行：目录，运行中时加上用了多久。
            // 工作树任务写分支，否则写目录。
            let mut detail = (row.branch.clone())
                .unwrap_or_else(|| winc_editor::display_name(&row.dir).into_owned());
            if let (TaskState::Running, Some(since)) = (state, row.since) {
                let took = crate::app::agent::chat::took_text(now.saturating_duration_since(since));
                detail = format!("{detail} · {took}");
            }
            let detail = ellipsize(frame, small, &detail, (right - title_x).max(0.0));
            frame.text(small, (title_x, base + 18.0), &detail, p.text_muted, area);
            hits.push((rect, TaskHit::Session(row.clone())));

            // 卡片：审批要做的事，右边「允许」「拒绝」。
            if let Some(card) = &row.card {
                let cy = y + ROW_H;
                let h = 22.0;
                let by = cy + (CARD_H - h) / 2.0 - 3.0;
                let mut bx = right;
                for (decision, label, primary) in [
                    (Decision::Deny, t!("agent-chat-deny"), false),
                    (Decision::Allow, t!("agent-chat-allow"), true),
                ] {
                    let w = frame.measure(small, label) + 16.0;
                    bx -= w;
                    let button = Rect::new(bx, by, w, h);
                    let fill = if primary {
                        p.accent
                    } else {
                        p.selected_unfocused
                    };
                    frame.rect_clipped(button, 5.0, fill, area);
                    let ink = if primary { p.text_on_accent } else { p.text };
                    let lb = (by + h / 2.0 + size * 0.36).round();
                    frame.text(small, (bx + 8.0, lb), label, ink, area);
                    hits.push((button, TaskHit::Answer(row.clone(), decision)));
                    bx -= 6.0;
                }
                let text = card.text.lines().next().unwrap_or_default();
                let text = ellipsize(frame, small, text, (bx - 4.0 - title_x).max(0.0));
                let lb = (by + h / 2.0 + size * 0.36).round();
                frame.text(small, (title_x, lb), &text, p.text, area);
                y += CARD_H;
            }
            y += ROW_H;
        }

        for term in terms {
            let rect = Rect::new(area.x + 4.0, y, area.w - 8.0, TERM_H);
            if rect.contains(mx, my) && area.contains(mx, my) {
                frame.rect_clipped(rect, 5.0, p.hover, area);
            }
            let center = (area.x + PAD + 4.5, y + TERM_H / 2.0);
            crate::icons::terminal(frame, center, state_color(&p, state), area);
            let base = (y + TERM_H / 2.0 + size * 0.36).round();
            let title_x = area.x + PAD + 14.0;
            let where_ = format!(
                "{} · {}",
                t!("agent-tasks-terminal"),
                winc_editor::display_name(&term.dir)
            );
            let where_w = frame.measure(small, &where_).min((area.w / 2.0).max(0.0));
            let where_ = ellipsize(frame, small, &where_, where_w);
            let right = area.right() - PAD;
            frame.text(small, (right - where_w, base), &where_, p.text_dim, area);
            let title = ellipsize(
                frame,
                small,
                &term.title,
                (right - where_w - 8.0 - title_x).max(0.0),
            );
            frame.text(small, (title_x, base), &title, p.text, area);
            hits.push((rect, TaskHit::Terminal(term.clone())));
            y += TERM_H;
        }
    }
    // 卡片上的按钮先于整行。
    hits.sort_by_key(|(_, hit)| !matches!(hit, TaskHit::Answer(..)));
    hits.retain(|(rect, hit)| {
        matches!(hit, TaskHit::New | TaskHit::History)
            || (rect.bottom() > area.y && rect.y < area.bottom())
    });
    app.agent.tasks.hits = hits;
}

/// 状态的颜色。
pub(super) fn state_color(p: &crate::theme::Palette, state: TaskState) -> Color {
    match state {
        TaskState::Asking => p.warning,
        TaskState::Failed => p.error,
        TaskState::Preparing => p.text_muted,
        TaskState::Running => p.accent,
        TaskState::Done => p.git_added,
        TaskState::Idle => p.text_dim,
    }
}

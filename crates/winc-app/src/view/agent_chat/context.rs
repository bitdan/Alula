//! 输入框下方的上下文用量按钮和向上弹出的明细卡片。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::chat::ContextUsage;
use winc_agent::chat::context::{Category, CategoryName, Kind};
use winc_i18n::{Locale, locale, t};

use super::{BUTTON_H, PAD, ellipsize, hover_fill, ui_text_small, visible};
use crate::app::App;
use crate::app::agent::chat::{ChatHit, MenuKind};
use crate::icons::{Direction, chevron};
use crate::theme::Palette;

const ROW: f32 = 23.0;
const FOOT: f32 = 42.0;
const BUTTON: ChatHit = ChatHit::Menu(MenuKind::Context);

/// 不满一万时保留精确值；缩写时最多写一位小数。
fn tokens(n: u64, language: Locale) -> String {
    if n < 1_000 {
        return n.to_string();
    }
    if n < 10_000 {
        return format!("{},{:03}", n / 1000, n % 1000);
    }
    let (unit, suffix) = match language {
        Locale::ZhCn => (10_000, "万"),
        Locale::ZhHant => (10_000, "萬"),
        Locale::EnUs if n >= 999_950 => (1_000_000, "M"),
        Locale::EnUs => (1_000, "k"),
    };
    let tenths = n / (unit / 10) + u64::from(n % (unit / 10) >= unit / 20);
    let whole = tenths / 10;
    match tenths % 10 {
        0 => format!("{whole}{suffix}"),
        digit => format!("{whole}.{digit}{suffix}"),
    }
}

fn ink(p: &Palette, percent: Option<u8>) -> Color {
    match percent {
        Some(95..) => p.error,
        Some(80..) => p.warning,
        _ => p.text_muted,
    }
}

/// 只用「当前目录」和 Agent 之间剩下的空间。
pub(super) fn button(
    app: &App,
    frame: &mut Frame<'_>,
    space: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let Some(usage) = &app.agent.chat.context else {
        return;
    };
    let label = usage
        .percent
        .map_or_else(|| tokens(usage.used, locale()), |n| format!("{n}%"));
    let w = frame.measure(Font::ui(app.fonts.ui_small), &label) + 12.0;
    if w + 2.0 > space.w {
        return;
    }
    let rect = Rect::new(space.right() - w - 2.0, space.y, w, space.h);
    if app
        .agent
        .view
        .menu
        .as_ref()
        .is_some_and(|m| m.kind == MenuKind::Context)
    {
        frame.rounded(rect, 5.0, app.palette.hover);
    } else {
        hover_fill(app, frame, rect);
    }
    ui_text_small(
        frame,
        app,
        rect.x + 6.0,
        rect,
        &label,
        ink(&app.palette, usage.percent),
        rect,
    );
    hits.push((rect, BUTTON));
}

fn title(name: &CategoryName) -> &str {
    match name {
        CategoryName::SystemPrompt => t!("agent-context-prompt"),
        CategoryName::SystemTools => t!("agent-context-tools"),
        CategoryName::McpTools => t!("agent-context-mcp"),
        CategoryName::McpInstructions => t!("agent-context-instructions"),
        CategoryName::CustomAgents => t!("agent-context-agents"),
        CategoryName::MemoryFiles => t!("agent-context-memory"),
        CategoryName::Skills => t!("agent-context-skills"),
        CategoryName::Messages => t!("agent-context-messages"),
        CategoryName::Buffer => t!("agent-context-buffer"),
        CategoryName::Free => t!("agent-context-free"),
        CategoryName::Other(name) => name,
    }
}

fn color(p: &Palette, category: &Category) -> Color {
    match category.kind {
        Kind::Buffer => p.text_dim,
        Kind::Free => p.border,
        Kind::Deferred => p.text_muted,
        Kind::Used => match category.name {
            CategoryName::SystemPrompt => p.syntax_keyword,
            CategoryName::SystemTools => p.git_added,
            CategoryName::McpTools => p.syntax_number,
            CategoryName::McpInstructions => p.syntax_builtin,
            CategoryName::CustomAgents => p.syntax_decorator,
            CategoryName::MemoryFiles => p.syntax_string,
            CategoryName::Skills => p.warning,
            _ => p.accent,
        },
    }
}

/// 画菜单。按钮因面板缩窄或会话结束而消失时，同时收起卡片。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    bar: &[(Rect, ChatHit)],
    hits: &mut Vec<(Rect, ChatHit)>,
) -> bool {
    let view = &mut app.agent.view;
    if !view
        .menu
        .as_ref()
        .is_some_and(|m| m.kind == MenuKind::Context)
    {
        return false;
    }
    let (Some((anchor, _)), Some(usage)) = (
        bar.iter().find(|(_, hit)| *hit == BUTTON),
        app.agent.chat.context.as_deref(),
    ) else {
        view.menu = None;
        return true;
    };
    let panel = &view.context;
    let details = usage
        .details
        .iter()
        .map(|g| {
            1 + if panel.expanded.contains(&g.name) {
                g.items.len()
            } else {
                0
            }
        })
        .sum::<usize>();
    let head = if usage.max.is_some() { 78.0 } else { 62.0 };
    let gap = if details > 0 { 9.0 } else { 0.0 };
    let content = head + (usage.categories.len() + details) as f32 * ROW + gap + 5.0;
    let w = (area.w - 2.0 * PAD).min(380.0);
    let x = anchor.x.min(area.right() - PAD - w).max(area.x + PAD);
    let bottom = anchor.y - 4.0;
    let h = (content + FOOT).min(bottom - area.y - 4.0);
    let card = Rect::new(x.round(), bottom - h, w, h);
    let p = &*app.palette;
    frame.rounded(card.inset(-1.0, -1.0), 8.0, p.border);
    frame.rounded(card, 7.0, p.popup_bg);
    let mut own = Vec::new();
    let list = Rect::new(card.x, card.y, w, (h - FOOT).max(0.0));
    let max = (content - list.h).max(0.0);
    let scroll = panel.scroll.get().clamp(0.0, max);
    panel.scroll.set(scroll);
    if list.h > 0.0 {
        let top = list.y - scroll;
        draw_header(app, frame, usage, list, top);
        draw_rows(app, frame, usage, list, top + head, &mut own);
        if max > 0.0 {
            let track = (list.h - 8.0).max(0.0);
            let height = (track * list.h / content).max(16.0).min(track);
            let y = list.y + 4.0 + (track - height) * scroll / max;
            frame.rect_clipped(
                Rect::new(list.right() - 5.0, y, 3.0, height),
                1.5,
                p.text_dim.alpha(0.5),
                list,
            );
        }
    }
    draw_footer(app, frame, usage, card, &mut own);
    own.push((card, ChatHit::MenuBody));
    hits.splice(0..0, own);
    true
}

fn draw_header(app: &App, frame: &mut Frame<'_>, usage: &ContextUsage, list: Rect, top: f32) {
    let p = &*app.palette;
    let x = list.x + PAD;
    let font = Font::ui(app.fonts.ui_small);
    let language = locale();
    frame.text(
        Font::ui(app.fonts.ui).bold(),
        (x, top + 23.0),
        t!("agent-context-title"),
        p.text,
        list,
    );
    let used = usage.percent.map_or_else(
        || t!("agent-context-count").to_owned(),
        |percent| t!("agent-context-used", percent = percent),
    );
    let mut count = tokens(usage.used, language);
    if let Some(max) = usage.max {
        count.push_str(" / ");
        count.push_str(&tokens(max, language));
    }
    let right = list.right() - PAD - frame.measure(font, &count);
    let row = Rect::new(x, top + 31.0, list.w - 2.0 * PAD, ROW);
    ui_text_small(frame, app, x, row, &used, ink(p, usage.percent), list);
    ui_text_small(frame, app, right, row, &count, p.text, list);

    // 没有窗口大小时不猜比例。延迟加载的工具尚未占用窗口。
    let Some(max) = usage.max.filter(|&n| n > 0) else {
        return;
    };
    let bar = Rect::new(x, top + 59.0, row.w, 9.0);
    frame.rect_clipped(bar, 2.0, p.border, list);
    let mut left = x;
    let mut sum = 0_u64;
    let mut segment = |n: u64, fill| {
        sum = sum.saturating_add(n).min(max);
        let end = x + bar.w * (sum as f32 / max as f32);
        if end > left {
            frame.rect_clipped(Rect::new(left, bar.y, end - left, bar.h), 0.0, fill, list);
        }
        left = end;
    };
    if usage.categories.is_empty() {
        segment(usage.used, p.accent);
    } else {
        for category in &usage.categories {
            if category.kind != Kind::Deferred {
                segment(category.tokens, color(p, category));
            }
        }
    }
}

fn draw_rows(
    app: &App,
    frame: &mut Frame<'_>,
    usage: &ContextUsage,
    list: Rect,
    mut y: f32,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    let language = locale();
    let font = Font::ui(app.fonts.ui_small);
    let x = list.x + PAD;
    let right = list.right() - PAD;
    let row_at = |y| Rect::new(list.x + 5.0, y, list.w - 10.0, ROW);
    let percent_w = frame.measure(font, "100%") + 12.0;
    for c in &usage.categories {
        let row = row_at(y);
        y += ROW;
        if visible(row, list).is_none() {
            continue;
        }
        let mark = Rect::new(x, row.y + (ROW - 9.0) / 2.0, 9.0, 9.0);
        frame.rect_clipped(mark, 2.0, color(p, c), list);
        let mut label = title(&c.name).to_owned();
        let percent = match usage.max {
            _ if c.kind == Kind::Deferred => {
                label = t!("agent-context-deferred", name = label);
                "—".to_owned()
            }
            Some(n) if n > 0 => {
                let share = 100.0 * c.tokens as f64 / n as f64;
                if share > 0.0 && share < 0.1 {
                    "<0.1%".into()
                } else {
                    let value = format!("{share:.1}");
                    format!("{}%", value.trim_end_matches(".0"))
                }
            }
            _ => "—".to_owned(),
        };
        let pos = right - frame.measure(font, &percent);
        ui_text_small(frame, app, pos, row, &percent, p.text_muted, list);
        draw_pair(
            app,
            frame,
            row,
            list,
            (x + 16.0, right - percent_w),
            &label,
            &tokens(c.tokens, language),
        );
    }
    if !usage.details.is_empty() {
        frame.rect_clipped(Rect::new(x, y + 4.0, right - x, 1.0), 0.0, p.border, list);
        y += 9.0;
    }
    for (index, group) in usage.details.iter().enumerate() {
        let open = app.agent.view.context.expanded.contains(&group.name);
        let row = row_at(y);
        y += ROW;
        if let Some(seen) = visible(row, list) {
            let (mx, my) = app.mouse_position();
            if seen.contains(mx, my) {
                frame.rect_clipped(row, 4.0, p.hover, list);
            }
            let arrow = if open {
                Direction::Down
            } else {
                Direction::Right
            };
            chevron(
                frame,
                (x + 4.5, row.y + ROW / 2.0),
                7.0,
                arrow,
                p.text_muted,
                list,
            );
            let count = if open {
                String::new()
            } else {
                group.items.len().to_string()
            };
            draw_pair(
                app,
                frame,
                row,
                list,
                (x + 16.0, right),
                title(&group.name),
                &count,
            );
            hits.push((seen, ChatHit::ContextGroup(index)));
        }
        if open {
            for (name, n) in &group.items {
                if y >= list.bottom() {
                    return;
                }
                let row = row_at(y);
                y += ROW;
                if visible(row, list).is_some() {
                    draw_pair(
                        app,
                        frame,
                        row,
                        list,
                        (x + 30.0, right),
                        name,
                        &tokens(*n, language),
                    );
                }
            }
        }
    }
}

/// 右边的数字始终留全，太长的名称才从中间截短：路径的文件名、MCP 工具名都在末尾。
fn draw_pair(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    list: Rect,
    (x, right): (f32, f32),
    name: &str,
    value: &str,
) {
    let font = Font::ui(app.fonts.ui_small);
    let pos = right - frame.measure(font, value);
    let label = crate::view::ellipsize(frame, name, app.fonts.ui_small, pos - x - 8.0);
    ui_text_small(frame, app, x, row, &label, app.palette.text, list);
    ui_text_small(frame, app, pos, row, value, app.palette.text_muted, list);
}

fn draw_footer(
    app: &App,
    frame: &mut Frame<'_>,
    usage: &ContextUsage,
    card: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small);
    let x = card.x + PAD;
    let y = card.bottom() - FOOT;
    frame.rect_clipped(
        Rect::new(x, y, card.w - 2.0 * PAD, 1.0),
        0.0,
        p.border,
        card,
    );
    let label = t!("agent-context-compact");
    let w = frame.measure(font, label) + 20.0;
    let button = Rect::new(
        card.right() - PAD - w,
        y + (FOOT - BUTTON_H) / 2.0,
        w,
        BUTTON_H,
    );
    let disabled = app.agent.chat.busy() || app.agent.chat.side;
    let (fill, ink) = if disabled {
        (p.hover, p.text_dim)
    } else {
        hits.push((button, ChatHit::Compact));
        (p.accent_fill, p.text_on_accent)
    };
    frame.rect_clipped(button, 5.0, fill, card);
    ui_text_small(frame, app, button.x + 10.0, button, label, ink, card);
    if let Some(at) = usage.auto_compact_at {
        let remaining = tokens(at.saturating_sub(usage.used), locale());
        let text = t!("agent-context-remaining", tokens = remaining);
        let text = ellipsize(frame, font, &text, button.x - x - 8.0);
        ui_text_small(frame, app, x, button, &text, p.text_muted, card);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_counts_follow_the_language_and_drop_trailing_zeroes() {
        for language in Locale::ALL {
            assert_eq!(tokens(0, language), "0");
            assert_eq!(tokens(999, language), "999");
            assert_eq!(tokens(1_000, language), "1,000");
            assert_eq!(tokens(7_195, language), "7,195");
            assert_eq!(tokens(9_999, language), "9,999");
        }
        assert_eq!(tokens(10_000, Locale::ZhCn), "1万");
        assert_eq!(tokens(12_000, Locale::ZhCn), "1.2万");
        assert_eq!(tokens(268_950, Locale::ZhCn), "26.9万");
        assert_eq!(tokens(400_000, Locale::ZhCn), "40万");
        assert_eq!(tokens(27_000, Locale::ZhHant), "2.7萬");
        assert_eq!(tokens(12_000, Locale::EnUs), "12k");
        assert_eq!(tokens(400_000, Locale::EnUs), "400k");
        assert_eq!(tokens(1_000_000, Locale::EnUs), "1M");
        assert_eq!(tokens(1_250_000, Locale::EnUs), "1.3M");
    }
}

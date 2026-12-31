//! 子代理详情沿用状态条的弹出卡片，标题栏固定，正文可滚动。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::{PAD, SMALL_LINE, ellipsize, hover_fill, status, wrap};
use crate::app::App;
use crate::app::agent::chat::{ChatHit, Strip, took_text};

const HEADER: f32 = 32.0;

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    (area, bottom, top): (Rect, f32, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let chat = app.agent.chat.get();
    let selected = app.agent.view.subagents.selected.as_deref();
    let Some(run) = chat.agents.iter().find(|a| Some(a.id.as_str()) == selected) else {
        drop(chat);
        app.agent.view.subagents.selected = None;
        return status::draw_list(app, frame, Strip::Agents, (area, bottom), hits);
    };
    let p = &*app.palette;
    let size = app.fonts.ui_small;
    let font = Font::ui(size);
    let width = area.w - 2.0 * PAD;
    let inner = (width - 26.0).max(1.0);
    let mut rows = Vec::new();
    let mut add = |text: &str, face, ink| {
        let mut lines = Vec::new();
        wrap(frame, face, &text.replace('\t', "    "), inner, &mut lines);
        rows.extend(lines.into_iter().map(|line| (line, face, ink)));
    };
    add(&run.title, font.bold(), p.text);
    if !run.prompt.is_empty() && run.prompt != run.title {
        add(t!("agent-subagent-prompt"), font.bold(), p.text_muted);
        add(&run.prompt, font, p.text);
    }
    if !run.activity.is_empty() {
        add(t!("agent-subagent-activity"), font.bold(), p.text_muted);
        for text in &run.activity {
            add(&format!("• {text}"), font, p.text);
        }
    }
    if !run.output.is_empty() {
        add(t!("agent-subagent-output"), font.bold(), p.text_muted);
        add(&run.output, font, p.text);
    } else if run.activity.is_empty() {
        let note = if run.done.is_some() {
            t!("agent-subagent-empty")
        } else {
            t!("agent-subagent-waiting")
        };
        add(note, font, p.text_dim);
    }
    let content = rows.len() as f32 * SMALL_LINE + 12.0;
    let h = (HEADER + content).min((bottom - top).clamp(HEADER + 2.0 * SMALL_LINE, 380.0));
    let card = Rect::new(area.x + PAD, bottom - h, width, h);
    super::popup(app, frame, card);
    let (label, ink) = match run.done {
        None => (t!("agent-subagent-running"), p.accent),
        Some(true) => (t!("agent-subagent-done"), p.git_added),
        Some(false) => (t!("agent-subagent-failed"), p.error),
    };
    let took = took_text(run.took.unwrap_or_else(|| run.started.elapsed()));
    let running = run.done.is_none();
    drop(chat);
    let back = t!("agent-subagent-back");
    let button = Rect::new(
        card.x + 4.0,
        card.y + 4.0,
        frame.measure(font, back) + 28.0,
        HEADER - 8.0,
    );
    hover_fill(app, frame, button);
    hits.push((button, ChatHit::Subagent(None)));
    let center = card.y + HEADER / 2.0;
    let base = (center + size * 0.36).round();
    crate::icons::chevron(
        frame,
        (button.x + 10.0, center),
        8.0,
        crate::icons::Direction::Left,
        p.accent,
        card,
    );
    frame.text(font, (button.x + 20.0, base), back, p.accent, card);
    let status = ellipsize(
        frame,
        font,
        &format!("{label} · {took}"),
        (inner - button.w).max(0.0),
    );
    let x = card.right() - 12.0 - frame.measure(font, &status);
    frame.text(font, (x, base), &status, ink, card);
    let body = Rect::new(card.x, card.y + HEADER, width, h - HEADER);
    let view = &mut app.agent.view.subagents;
    view.card = Some(card);
    view.max = (content - body.h).max(0.0);
    view.scroll = view.scroll.min(view.max);
    let first = (view.scroll / SMALL_LINE) as usize;
    frame.within(body, |frame| {
        for (i, (line, face, color)) in rows.iter().enumerate().skip(first) {
            let y = body.y + 6.0 + i as f32 * SMALL_LINE - view.scroll;
            if y >= body.bottom() {
                break;
            }
            frame.text(*face, (body.x + 12.0, y + size), line, *color, body);
        }
        if view.max > 0.0 {
            let track = body.h - 8.0;
            let bar = (track * body.h / content).max(16.0).min(track);
            let y = body.y + 4.0 + (track - bar) * view.scroll / view.max;
            frame.rect_clipped(
                Rect::new(body.right() - 5.0, y, 3.0, bar),
                1.5,
                p.text_dim.alpha(0.5),
                body,
            );
        }
    });
    if running {
        app.watch_working();
    }
    card.y
}

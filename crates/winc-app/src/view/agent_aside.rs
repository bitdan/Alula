//! 临时只读提问共用 Agent 卡片，主会话仍在原来的位置绘制。

use super::agent_card::{Column, show};
use super::fields::{AREA_LINE, draw_area_field, wrap_area_field};
use super::*;
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::aside::Hit;
use crate::app::{App, Focus};
use cpui_render::{Font, Frame};
use winc_i18n::t;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut panel) = app.overlays.aside.take() else {
        return;
    };
    let p = &*app.palette;
    let agent = panel.agent.backend.name();
    let mut column = Column::<Hit, ()>::new(app, frame);
    column.text(t!("agent-aside-note"), p.text_muted, true);
    column.gap(8.0);
    column.lines(&panel.quote, p.text_dim, true, 3);
    for (question, answer) in &panel.turns {
        column.rule();
        column.text(t!("agent-aside-you"), p.accent, true);
        column.text(question, p.text, false);
        column.gap(8.0);
        column.text(agent, p.text_muted, true);
        column.text(answer, p.text, false);
    }
    if let Some(question) = &panel.pending {
        column.rule();
        column.text(question, p.text, false);
        column.text(t!("agent-aside-waiting"), p.text_muted, true);
    }
    if let Some(error) = &panel.error {
        column.gap(8.0);
        column.text(error, p.error, false);
    }
    column.gap(12.0);
    let font = Font::ui(app.fonts.ui);
    let focused = app.focus == Focus::Agent(AgentFocus::Aside);
    let wrap = wrap_area_field(
        app,
        column.frame,
        (column.w - 16.0).max(0.0),
        &mut panel.input,
        focused,
        font,
    );
    let rows = (wrap.lines() as f32).clamp(2.0, 6.0);
    column.field(t!("agent-aside-input"), (), rows * AREA_LINE + 8.0);
    let laid = column.end();
    let enabled = panel.pending.is_none() && !panel.input.text().trim().is_empty();
    let mut actions = vec![(
        t!("agent-aside-send"),
        ButtonRole::Primary,
        enabled,
        Hit::Send,
    )];
    if !panel.turns.is_empty() {
        actions.push((t!("agent-aside-copy"), ButtonRole::Normal, true, Hit::Copy));
    }
    let title = format!("{} · {agent}", t!("agent-aside-title"));
    let (card, caret) = show(
        (app, frame),
        (&title, Hit::Close),
        laid,
        actions,
        panel.scroll,
        |frame, rect, ()| {
            frame.rounded(
                rect.inset(-1.0, -1.0),
                RADIUS_ROW + 1.0,
                if focused { p.accent } else { p.border },
            );
            frame.rounded(rect, RADIUS_ROW, p.editor_bg);
            draw_area_field(
                app,
                frame,
                rect.inset(8.0, 4.0),
                &mut panel.input,
                &wrap,
                focused,
                (font, "", None),
            )
        },
    );
    panel.hits = card.hits;
    panel.body = card.body;
    panel.scroll = card.scroll;
    panel.most = card.most;
    if caret.is_some() {
        app.ime.cursor = caret;
    }
    app.overlays.aside = Some(panel);
}

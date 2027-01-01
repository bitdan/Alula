//! 对话标题栏里的分支。窄面板只留分支图标，完整分支和目录在悬停提示里。
use super::*;

pub(super) fn button(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    right: f32,
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let Some(branch) = app.chat_workspace_branch() else {
        return right;
    };
    let room = right - bar.x - PAD;
    if room < BUTTON_H {
        return right;
    }
    let font = Font::ui(app.fonts.ui_small);
    let limit = (room * 0.5 - BUTTON_H).clamp(0.0, 160.0);
    let label = if limit < 36.0 {
        String::new()
    } else {
        ellipsize(frame, font, &branch, limit)
    };
    let width = BUTTON_H + frame.measure(font, &label).ceil();
    let y = bar.y + (bar.h - BUTTON_H) / 2.0;
    let rect = Rect::new(right - width, y, width, BUTTON_H);
    let id = app.agent.chat.get().id;
    if app.chat_workspace_has_menu(id) {
        hover_fill(app, frame, rect);
        hits.push((rect, ChatHit::Workspace(id)));
    }
    let ink = app.palette.accent;
    let center = (rect.x + 11.0, rect.y + rect.h / 2.0);
    crate::icons::branch_small(frame, center, ink, rect);
    ui_text_small(frame, app, rect.x + 21.0, rect, &label, ink, rect);
    rect.x - 4.0
}

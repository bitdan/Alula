//! 对话里的工具记录和本轮任务。只绘制可见部分，不改变条目编号和搜索定位。

use super::{App, Entry, EntryKind, Frame, GAP, Rect, TOOL_GAP, status};
use crate::app::agent::chat::Strip;
use alula_agent::chat::StepStatus;

pub(super) const INSET: f32 = 10.0;

pub(super) fn outline(app: &App, frame: &mut Frame<'_>, rect: Rect) {
    let p = &*app.palette;
    frame.rounded(rect, 10., p.border);
    frame.rounded(rect.inset(1., 1.), 9., p.editor_bg);
}

/// 按排版后的实际距离分组，跨过折叠标题、工作卡片或正文就另起一组。
pub(super) fn tools(
    app: &App,
    frame: &mut Frame<'_>,
    entries: &[Entry],
    blocks: &[(usize, f32, f32)],
    (x, origin, width): (f32, f32, f32),
) {
    for group in blocks.chunk_by(|&(a, y, h), &(b, next, _)| {
        entries[a].kind == EntryKind::Tool
            && entries[b].kind == EntryKind::Tool
            && (next - y - h - TOOL_GAP).abs() < 0.5
    }) {
        let (i, top, _) = group[0];
        if entries[i].kind != EntryKind::Tool {
            continue;
        }
        let (_, last, h) = group[group.len() - 1];
        outline(
            app,
            frame,
            Rect::new(x, origin + top, width, last + h - top),
        );
        for &(_, y, _) in &group[1..] {
            frame.rect(
                Rect::new(x + 1., origin + y - 1., width - 2., 1.),
                app.palette.border,
            );
        }
    }
}

pub(super) fn plan_height(app: &App, available: f32) -> f32 {
    let chat = app.agent.chat.get();
    if chat.plan.is_empty() || chat.open_strip(app.agent.view.strip).is_some() {
        return 0.;
    }
    let h = status::plan_height(chat.plan.len()) + GAP;
    if h < available * 0.65 { h } else { 0. }
}

pub(super) fn plan(app: &mut App, frame: &mut Frame<'_>, col: Rect, bottom: f32) {
    // 内嵌清单随正文滚动，展开和收起仍由输入框上方的状态栏处理。
    status::draw_list(
        app,
        frame,
        Strip::Plan,
        (col, bottom - GAP),
        &mut Vec::new(),
    );
}

pub(super) fn current(app: &App) -> Option<String> {
    let chat = app.agent.chat.get();
    chat.plan
        .iter()
        .find(|step| step.status == StepStatus::Active)
        .map(|step| step.text.clone())
}

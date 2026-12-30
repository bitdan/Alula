//! 绘制总览（内容和动作见 `crate::app::agent::overview`）：等你处理、正在进行、刚做完，和剩余额度。
//!
//! 从上往下排，边排边画；前三节没有内容时不占地方。

mod manage;
mod schedule;
use alula_agent::chat::{Backend, Decision};
use alula_host::quota::{self, Quota};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::agent_pane::PAD;
use super::*;
use crate::app::App;
use crate::app::agent::chat::{ago, saved_now, took_text};
use crate::app::agent::overview::{Moving, OverviewHit, OverviewPanel};
use crate::app::agent::tasks::{TaskRow, TaskState, TermRow};
use crate::app::agent::transfer::{share, size_text, state_text};

/// 内容最宽多少，面板更宽时居中。
const COLUMN: f32 = 780.0;
/// 小标题的高度。
const HEAD: f32 = 30.0;
/// 一段会话两行字的高度。
const ROW: f32 = 46.0;
/// 命令、问题每行的高度。
const LINE: f32 = 18.0;
const BUTTON: f32 = 28.0;
/// 卡片里面的留白。
const INSET: f32 = 12.0;
/// 命令、文件最多显示几行：再长就要到会话里看全了才能答复。
const MOST_LINES: usize = 12;

struct Pen<'a, 'f> {
    app: &'a App,
    frame: &'a mut Frame<'f>,
    hits: Vec<(Rect, OverviewHit)>,
    /// 内容的左边和宽度。
    x: f32,
    w: f32,
    /// 画到哪里了。
    y: f32,
    /// 露出来的地方。
    clip: Rect,
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut panel) = app.agent.overview.take() else {
        return;
    };
    panel.hits.clear();
    if let Some(area) = agent_pane::area(app) {
        draw_in(app, frame, &mut panel, area);
    }
    app.agent.overview = Some(panel);
}

fn draw_in(app: &mut App, frame: &mut Frame<'_>, panel: &mut OverviewPanel, area: Rect) {
    app.refresh_agent_records();
    let digest = app.overview_digest();
    // 用时和「几分钟前」到时候要重画。
    for row in &digest.running {
        app.watch_elapsed(row.since);
    }
    for at in (digest.asking.iter().chain(&digest.done)).filter_map(|row| row.touched) {
        app.watch_ago(at.elapsed().as_secs());
    }
    use crate::app::agent::overview::schedule::View;
    let title =
        if panel.schedules == View::Overview && panel.editor.is_none() && panel.zones.is_none() {
            t!("agent-overview-title")
        } else {
            t!("schedule-title")
        };
    let close = agent_pane::bar(app, frame, area, area.x + PAD, title, "");
    let top = area.y + agent_pane::BAR + 1.0;
    let clip = Rect::new(area.x, top, area.w, (area.bottom() - top).max(0.0));
    let w = (area.w - 2.0 * PAD).clamp(0.0, COLUMN);
    let start = clip.y - panel.scroll;
    let mut pen = Pen {
        app,
        frame,
        hits: Vec::new(),
        x: (area.x + (area.w - w) / 2.0).round(),
        w,
        y: start,
        clip,
    };
    let p = std::sync::Arc::clone(&pen.app.palette);

    if let Some(problem) = panel.problem {
        pen.line(problem, p.warning);
    }
    if let Some(zones) = &panel.zones {
        pen.schedule_zones(zones);
    } else if let Some(editor) = &panel.editor {
        pen.schedule_editor(editor);
    } else if panel.schedules != View::Overview {
        pen.schedules(
            panel.schedules,
            (panel.schedules == View::Manage).then_some(&panel.manager),
        );
    } else {
        draw_digest(&mut pen, &digest);
    }

    let height = pen.y - start + 16.0;
    let mut hits = pen.hits;
    hits.push((close, OverviewHit::Close));
    panel.hits = hits;
    panel.most = (height - clip.h).max(0.0);
    // 内容变短了：下一帧滚回来。
    if panel.scroll > panel.most {
        panel.scroll = panel.most;
        app.request_redraw();
    }
    if panel.most > 0.0 {
        let h = (clip.h * clip.h / height).max(24.0);
        let y = clip.y + (clip.h - h) * panel.scroll / panel.most;
        let thumb = Rect::new(area.right() - 5.0, y, 3.0, h);
        frame.rounded(thumb, 1.5, p.text_dim.alpha(0.5));
    }
}

fn draw_digest(pen: &mut Pen<'_, '_>, digest: &crate::app::agent::overview::Digest) {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let waiting = digest.asking.len() + digest.asking_terminals.len();
    if waiting > 0 {
        pen.head(t!("agent-tasks-asking"), &waiting.to_string(), p.warning);
        for row in &digest.asking {
            pen.asking(row);
        }
        for row in &digest.asking_terminals {
            pen.terminal(row);
        }
    } else {
        pen.y += 10.0;
        pen.line(t!("agent-overview-calm"), p.text_dim);
    }
    if !(digest.running.is_empty()
        && digest.running_terminals.is_empty()
        && digest.moving.is_empty())
    {
        pen.head(t!("agent-overview-running"), "", p.text);
        digest.running.iter().for_each(|row| pen.session(row));
        digest
            .running_terminals
            .iter()
            .for_each(|row| pen.terminal(row));
        digest.moving.iter().for_each(|file| pen.moving(file));
    }
    pen.schedules(crate::app::agent::overview::schedule::View::Overview, None);
    if !(digest.done.is_empty() && digest.done_terminals.is_empty()) {
        pen.head(t!("agent-overview-done"), "", p.text);
        digest.done.iter().for_each(|row| pen.session(row));
        digest
            .done_terminals
            .iter()
            .for_each(|row| pen.terminal(row));
    }
    pen.head(t!("agent-overview-quota"), "", p.text);
    let quotas = quota::left(saved_now());
    if quotas.is_empty() {
        pen.line(t!("agent-overview-quota-none"), p.text_dim);
    }
    quotas.iter().for_each(|quota| pen.quota(quota));
}

impl Pen<'_, '_> {
    fn small(&self) -> Font {
        Font::ui(self.app.fonts.ui_small)
    }

    fn over(&self, rect: Rect) -> bool {
        let (mx, my) = self.app.mouse_position();
        rect.intersect(self.clip).contains(mx, my)
    }

    /// 记下点得到的一处，只算露出来的部分。
    fn hit(&mut self, rect: Rect, hit: OverviewHit) {
        let shown = rect.intersect(self.clip);
        if shown.w > 0.0 && shown.h > 0.0 {
            self.hits.push((shown, hit));
        }
    }

    /// 小字一行，从 `x` 起最多 `room` 宽，返回实际的宽度。
    fn text(&mut self, (x, room): (f32, f32), row: Rect, text: &str, ink: Color) -> f32 {
        let text = ellipsize(self.frame, text, self.app.fonts.ui_small, room.max(0.0));
        ui_text_small(self.frame, self.app, x, row, &text, ink, self.clip);
        self.frame.measure(self.small(), &text).ceil()
    }

    /// 小标题。
    fn head(&mut self, title: &str, count: &str, ink: Color) {
        self.y += 8.0;
        let bold = self.small().bold();
        let base = (self.y + HEAD / 2.0 + self.app.fonts.ui_small * 0.36).round();
        self.frame.text(bold, (self.x, base), title, ink, self.clip);
        let left = self.x + self.frame.measure(bold, title) + 8.0;
        let row = Rect::new(self.x, self.y, self.w, HEAD);
        self.text((left, 60.0), row, count, ink);
        self.y += HEAD;
    }

    /// 一段折行的小字。
    fn line(&mut self, text: &str, ink: Color) {
        let mut lines = Vec::new();
        agent_chat::wrap(self.frame, self.small(), text, self.w.max(1.0), &mut lines);
        for line in lines {
            let row = Rect::new(self.x, self.y, self.w, LINE);
            self.text((self.x, self.w), row, &line, ink);
            self.y += LINE;
        }
        self.y += 4.0;
    }

    /// Agent 的图标和两行字：标题和右边的时间，下面 `note` 和 `line`。返回下边。
    fn title(&mut self, rect: Rect, row: &TaskRow, line: &str, ink: Color) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let mark = Rect::new(rect.x + INSET, rect.y + 9.0, 26.0, 26.0);
        agent_tasks::draw_agent_mark(self.frame, &p, mark, row.backend, row.state, self.clip);
        let (left, right) = (mark.right() + 10.0, rect.right() - INSET);
        let first = Rect::new(left, rect.y + 4.0, right - left, 20.0);
        let time = match (row.state, row.since, row.touched) {
            (TaskState::Running, Some(since), _) => took_text(since.elapsed()),
            (TaskState::Running | TaskState::Preparing, ..) | (.., None) => String::new(),
            (.., Some(at)) => ago(at.elapsed().as_secs(), 0),
        };
        let time_w = self.frame.measure(self.small(), &time).ceil();
        self.text((right - time_w, time_w + 1.0), first, &time, p.text_dim);
        let title = row.title.lines().next().unwrap_or_default();
        self.text((left, right - time_w - 10.0 - left), first, title, p.text);
        let second = Rect::new(left, rect.y + 22.0, right - left, 20.0);
        let project = self.app.agent_project_name(row);
        let used = self.text((left, (right - left) * 0.4), second, &project, p.text_dim);
        if !line.is_empty() {
            let left = left + used + 10.0;
            self.text((left, right - left), second, line, ink);
        }
    }

    /// 垫在一行下面的底色和细边。
    fn card(&mut self, rect: Rect, over: bool) {
        let p = &*self.app.palette;
        let edge = rect.inset(-1.0, -1.0);
        self.frame
            .rect_clipped(edge, RADIUS_ROW + 3.0, p.border, self.clip);
        self.frame
            .rect_clipped(rect, RADIUS_ROW + 2.0, p.editor_bg, self.clip);
        if over {
            self.frame
                .rect_clipped(rect, RADIUS_ROW + 2.0, p.hover, self.clip);
        }
    }

    /// 一段正在进行或刚做完的会话，有计划时下面有进度条。
    fn session(&mut self, row: &TaskRow) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let step = row.brief.as_ref().and_then(|brief| brief.step);
        let step = step.filter(|_| row.state == TaskState::Running);
        let h = if step.is_some() { ROW + 8.0 } else { ROW };
        let rect = Rect::new(self.x, self.y, self.w, h);
        self.card(rect, self.over(rect));
        let ink = match row.state {
            TaskState::Failed => p.error,
            _ => p.text_muted,
        };
        self.title(rect, row, &row.progress(), ink);
        if let Some((at, all)) = step {
            // 正在做的一步还没做完。
            let done = at.saturating_sub(1) as f32 / all.max(1) as f32;
            self.track(rect, done);
        }
        self.hit(rect, OverviewHit::Open(Box::new(row.clone())));
        self.y += h + 8.0;
    }

    /// `rect` 底下的进度条。
    fn track(&mut self, rect: Rect, done: f32) {
        let p = &*self.app.palette;
        let left = rect.x + INSET;
        let track = Rect::new(left, rect.bottom() - 10.0, rect.w - 2.0 * INSET, 4.0);
        self.frame.rect_clipped(track, 2.0, p.border, self.clip);
        let bar = Rect::new(left, track.y, track.w * done.clamp(0.0, 1.0), 4.0);
        self.frame.rect_clipped(bar, 2.0, p.accent, self.clip);
    }

    fn terminal(&mut self, row: &TermRow) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let rect = Rect::new(self.x, self.y, self.w, ROW);
        self.card(rect, self.over(rect));
        let mark = Rect::new(rect.x + INSET, rect.y + 9.0, 26.0, 26.0);
        self.frame.rect_clipped(mark, 7.0, p.hover, self.clip);
        icons::terminal(self.frame, center(mark), p.text_muted, self.clip);
        let left = mark.right() + 10.0;
        let room = rect.right() - INSET - left;
        let first = Rect::new(left, rect.y + 4.0, room, 20.0);
        self.text((left, room), first, &row.title, p.text);
        let (state, ink) = (row.state.label(), agent_tasks::state_color(&p, row.state));
        let second = Rect::new(left, rect.y + 22.0, room, 20.0);
        let used = self.text((left, room), second, state, ink);
        let note = t!("agent-overview-in-terminal");
        self.text(
            (left + used + 10.0, room - used - 10.0),
            second,
            note,
            p.text_dim,
        );
        self.hit(rect, OverviewHit::Terminal(row.clone()));
        self.y += ROW + 8.0;
    }

    fn moving(&mut self, file: &Moving) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let h = ROW + 8.0;
        let rect = Rect::new(self.x, self.y, self.w, h);
        self.card(rect, self.over(rect));
        let mark = Rect::new(rect.x + INSET, rect.y + 9.0, 26.0, 26.0);
        self.frame.rect_clipped(mark, 13.0, p.hover, self.clip);
        icons::phone(self.frame, center(mark), p.text_muted, self.clip);
        let left = mark.right() + 10.0;
        let room = rect.right() - INSET - left;
        let record = &file.record;
        let alula_remote::Goods::File { name, size, .. } = &record.goods else {
            return;
        };
        let first = Rect::new(left, rect.y + 4.0, room, 20.0);
        self.text((left, room), first, name, p.text);
        let (from, size) = (file.name.as_str(), size_text(*size));
        let about = match record.incoming {
            true => t!("agent-overview-from", name = from, size = size),
            false => t!("agent-overview-to", name = from, size = size),
        };
        let second = Rect::new(left, rect.y + 22.0, room, 20.0);
        let about = format!("{} · {about}", state_text(record));
        self.text((left, room), second, &about, p.text_muted);
        self.track(rect, share(record));
        self.hit(rect, OverviewHit::Device(file.device.clone()));
        self.y += h + 8.0;
    }

    /// 等用户处理的一段会话：写出要批准的全文，能就地答复时有「允许」「拒绝」。
    fn asking(&mut self, row: &TaskRow) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let mono = Font::mono(self.app.fonts.ui_small);
        let inner = self.w - 2.0 * INSET;
        let (caption, text) = match &row.card {
            Some(card) => (card.caption, card.text.trim_end()),
            None => (row.state_label(), ""),
        };
        let mut lines = Vec::new();
        // 很长的不用折完，知道放不下就行。
        let short: String = text.chars().take(4000).collect();
        let shown = short.replace('\t', "    ");
        agent_chat::wrap(
            self.frame,
            mono,
            &shown,
            (inner - 20.0).max(1.0),
            &mut lines,
        );
        if text.is_empty() {
            lines.clear();
        }
        let cut = lines.len() > MOST_LINES || short.len() < text.len();
        lines.truncate(MOST_LINES);
        let block = match lines.len() {
            0 => 0.0,
            n => n as f32 * LINE + 12.0,
        };
        let note = if cut { LINE + 4.0 } else { 0.0 };
        let h = ROW + block + note + 10.0 + BUTTON + INSET;
        let rect = Rect::new(self.x, self.y, self.w, h);
        self.card(rect, false);
        self.title(rect, row, caption, p.warning);
        let left = rect.x + INSET;
        let mut y = rect.y + ROW;
        if block > 0.0 {
            let fill = Rect::new(left, y, inner, block);
            self.frame
                .rect_clipped(fill, RADIUS_ROW, p.hover, self.clip);
            for (at, line) in lines.iter().enumerate() {
                let top = y + 6.0 + at as f32 * LINE;
                let base = (top + LINE / 2.0 + self.app.fonts.ui_small * 0.36).round();
                let clip = fill.intersect(self.clip);
                self.frame
                    .text(mono, (left + 10.0, base), line, p.text, clip);
            }
            y += block;
        }
        if cut {
            let row = Rect::new(left, y + 2.0, inner, LINE);
            self.text(
                (left, inner),
                row,
                t!("agent-overview-more-lines"),
                p.text_dim,
            );
            y += note;
        }
        y += 10.0;
        let answer = |decision| OverviewHit::Answer(Box::new(row.clone()), decision);
        let mut buttons = vec![(
            t!("agent-overview-look"),
            ButtonRole::Normal,
            OverviewHit::Open(Box::new(row.clone())),
        )];
        let here = row.card.as_ref().is_some_and(|card| card.request.is_some());
        if here && !cut {
            let deny = (
                t!("agent-chat-deny"),
                ButtonRole::Normal,
                answer(Decision::Deny),
            );
            let allow = (
                t!("agent-chat-allow"),
                ButtonRole::Primary,
                answer(Decision::Allow),
            );
            buttons.extend([deny, allow]);
        }
        // 主要的在最右边；放不下时「打开会话」让出来，整张卡片的标题也能点。
        let mut right = rect.right() - INSET;
        for (label, role, hit) in buttons.into_iter().rev() {
            let font = Font::ui(self.app.fonts.ui);
            let w = (self.frame.measure(font, label) + 24.0).ceil();
            if right - w < left {
                break;
            }
            let button = Rect::new(right - w, y, w, BUTTON);
            // 没有整个露出来时不给点。
            let whole = button.y >= self.clip.y && button.bottom() <= self.clip.bottom();
            let over = self.over(button);
            let app = self.app;
            self.frame.within(self.clip, |frame| {
                draw_action_button(app, frame, button, label, role, true, over);
            });
            if whole {
                self.hits.push((button, hit));
            }
            right = button.x - 8.0;
        }
        let title = Rect::new(rect.x, rect.y, rect.w, ROW);
        self.hit(title, OverviewHit::Open(Box::new(row.clone())));
        self.y += h + 8.0;
    }

    /// 一家 Agent 的剩余额度：最紧的一种画成条，别的写在下面。
    fn quota(&mut self, quota: &Quota) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let Some((first, rest)) = quota.windows.split_first() else {
            return;
        };
        let backend = Backend::ALL
            .into_iter()
            .find(|backend| backend.key() == quota.agent);
        let h = if rest.is_empty() { 44.0 } else { 62.0 };
        let rect = Rect::new(self.x, self.y, self.w, h);
        self.card(rect, false);
        let (left, right) = (rect.x + INSET, rect.right() - INSET);
        let row = Rect::new(left, rect.y + 6.0, right - left, 20.0);
        let middle = row.y + row.h / 2.0;
        let mut x = left;
        if let Some(backend) = backend {
            let at = (left + 8.0, middle);
            icons::agent(self.frame, backend, at, 14.0, p.text, self.clip);
            x += 24.0;
        }
        let name = backend.map_or(quota.agent.as_str(), |backend| backend.name());
        x += self.text((x, right - x), row, name, p.text) + 10.0;
        let ink = match first.left {
            0..=10 => p.error,
            11..=25 => p.warning,
            _ => p.text_muted,
        };
        let left_text = window_text(first);
        let w = self.frame.measure(self.small(), &left_text).ceil();
        let from = (right - w).max(x);
        self.text((from, right - from + 1.0), row, &left_text, ink);
        let track = Rect::new(left, rect.y + 30.0, right - left, 4.0);
        self.frame.rect_clipped(track, 2.0, p.border, self.clip);
        let fill = if first.left <= 25 { ink } else { p.accent };
        let bar = Rect::new(left, track.y, track.w * f32::from(first.left) / 100.0, 4.0);
        self.frame.rect_clipped(bar, 2.0, fill, self.clip);
        if !rest.is_empty() {
            let others: Vec<String> = rest.iter().map(window_text).collect();
            let row = Rect::new(left, rect.y + 38.0, right - left, 18.0);
            self.text((left, right - left), row, &others.join(" · "), p.text_dim);
        }
        self.y += h + 8.0;
    }
}

/// 一种额度：还剩多少，和什么时候恢复。
fn window_text(window: &quota::QuotaWindow) -> String {
    let (name, percent) = (window.name.as_str(), u64::from(window.left));
    let text = t!(
        "agent-overview-quota-window",
        window = name,
        percent = percent
    );
    let left = window
        .resets
        .and_then(|at| (at / 1000).checked_sub(saved_now()));
    match left.filter(|_| window.left < 100) {
        Some(left) => format!("{text}{}", crate::app::agent::chat::resets_text(left)),
        None => text,
    }
}

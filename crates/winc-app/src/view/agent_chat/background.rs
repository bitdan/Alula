//! 状态条的「后台任务」展开后的列表：「运行中」和「已完成」两组，每个任务一行；点开看命令全文和输出。
//! 列表太长时滚动，输出另有自己的滚动，平时跟着最新的一行。

use std::time::Instant;

use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::{PAD, SMALL_LINE, ellipsize, wrap};
use crate::app::App;
use crate::app::agent::chat::background::BackgroundHit;
use crate::app::agent::chat::{BackgroundState, BackgroundTask, ChatHit, took_text};

/// 每行的高度。
const ROW: f32 = 26.0;
/// 列表最高多少，面板矮时再少些。
const MOST: f32 = 380.0;
/// 输出最多同时显示几行。
const OUTPUT_ROWS: usize = 12;
/// 展开的内容离左边多远，和行里的标题对齐。
const INDENT: f32 = 26.0;

/// 展开的任务要画的内容，按宽度折好行。
struct Detail {
    command: Vec<String>,
    error: Vec<String>,
    output: Vec<String>,
    /// 没有输出、只显示了一部分时的说明。
    note: Option<&'static str>,
}

impl Detail {
    fn new(frame: &mut Frame<'_>, app: &App, task: &BackgroundTask, width: f32) -> Self {
        let size = app.fonts.ui_small;
        let mono = Font::mono(size);
        let mut detail = Self {
            command: Vec::new(),
            error: Vec::new(),
            output: Vec::new(),
            note: None,
        };
        if !task.command.is_empty() {
            let command = task.command.trim().replace('\t', "    ");
            wrap(frame, mono, &command, width, &mut detail.command);
        }
        if let Some(error) = &task.error {
            let error = alula_agent::failure::redact(error);
            wrap(frame, Font::ui(size), &error, width, &mut detail.error);
        }
        let output = &task.output;
        if output.text.is_empty() {
            detail.note = Some(match task.running() {
                _ if task.unreadable => t!("agent-background-unreadable"),
                true => t!("agent-background-no-output"),
                false => t!("agent-background-ended-silent"),
            });
        } else {
            let text = output.text.replace('\t', "    ");
            wrap(frame, mono, &text, width - 16.0, &mut detail.output);
            detail.note = output.cut.then(|| t!("agent-background-cut"));
        }
        detail
    }

    fn output_h(&self) -> f32 {
        match self.output.len().min(OUTPUT_ROWS) {
            0 => 0.0,
            rows => rows as f32 * SMALL_LINE + 12.0,
        }
    }

    fn height(&self) -> f32 {
        let lines = self.command.len() + self.error.len() + usize::from(self.note.is_some());
        lines as f32 * SMALL_LINE + self.output_h() + 10.0
    }
}

/// 画列表，返回卡片的上边。`area` 是输入框那一栏，`top` 是卡片最高到哪里。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    (area, bottom, top): (Rect, f32, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    app.prepare_agent_background();
    let mut view = std::mem::take(&mut app.agent.view.background);
    let tasks = &app.agent.chat.get().background;
    let (running, finished): (Vec<_>, Vec<_>) =
        (tasks.running().collect(), tasks.finished().collect());
    let w = area.w - 2.0 * PAD;
    let small = Font::ui(app.fonts.ui_small);
    let inner = w - 8.0 - INDENT - 14.0;
    let open = view.open.and_then(|key| tasks.get(key));
    let detail = open.map(|task| Detail::new(frame, app, task, inner));
    let mut failures: Vec<(u64, Vec<String>)> = Vec::new();
    for task in &running {
        if let Some(error) = &task.stop_error {
            let mut lines = Vec::new();
            wrap(frame, small, error, inner, &mut lines);
            failures.push((task.key, lines));
        }
    }
    let heads = [&running, &finished]
        .iter()
        .filter(|g| !g.is_empty())
        .count();
    let rows = (heads + running.len() + finished.len()) as f32 * ROW;
    let failed: usize = failures.iter().map(|(_, lines)| lines.len()).sum();
    let content =
        rows + failed as f32 * SMALL_LINE + detail.as_ref().map_or(0.0, Detail::height) + 8.0;
    let h = content.min(MOST).min((bottom - top).max(ROW * 3.0));
    let card = Rect::new(area.x + PAD, bottom - h, w, h);
    super::popup(app, frame, card);
    view.max = (content - h).max(0.0);
    view.scroll = view.scroll.clamp(0.0, view.max);
    view.card = Some(card);
    view.output = None;

    let mut list = List {
        app,
        card,
        y: card.y + 4.0 - view.scroll,
        hits,
    };
    frame.within(card, |frame| {
        for (group, done) in [(&running, false), (&finished, true)] {
            if group.is_empty() {
                continue;
            }
            let label = match done {
                true => t!("agent-background-finished", count = group.len()),
                false => t!("agent-background-running", count = group.len()),
            };
            list.head(frame, &label, done);
            for task in group {
                list.row(frame, task, view.open == Some(task.key));
                if let Some((_, lines)) = failures.iter().find(|(key, _)| *key == task.key) {
                    list.lines(frame, small, lines, list.app.palette.error);
                }
                if view.open == Some(task.key)
                    && let Some(detail) = &detail
                {
                    list.detail(frame, detail, &mut view);
                }
            }
        }
        if view.max > 0.0 {
            let track = card.h - 8.0;
            let bar = (track * card.h / content).max(16.0).min(track);
            let y = card.y + 4.0 + (track - bar) * view.scroll / view.max;
            let thumb = Rect::new(card.right() - 5.0, y, 3.0, bar);
            let ink = list.app.palette.text_dim.alpha(0.5);
            frame.rect_clipped(thumb, 1.5, ink, card);
        }
    });
    app.agent.view.background = view;
    card.y
}

/// 正在从上往下画的列表。
struct List<'a> {
    app: &'a App,
    card: Rect,
    y: f32,
    hits: &'a mut Vec<(Rect, ChatHit)>,
}

impl List<'_> {
    /// 往下占一行。
    fn take(&mut self, h: f32) -> Rect {
        let row = Rect::new(self.card.x + 4.0, self.y, self.card.w - 8.0, h);
        self.y += h;
        row
    }

    /// 只有露出来的部分能点。
    fn hit(&mut self, rect: Rect, hit: BackgroundHit) {
        let rect = rect.intersect(self.card);
        if rect.w > 0.0 && rect.h > 0.0 {
            self.hits.push((rect, ChatHit::Background(hit)));
        }
    }

    fn base(&self, row: Rect) -> f32 {
        (row.y + row.h / 2.0 + self.app.fonts.ui_small * 0.36).round()
    }

    fn hovered(&self, rect: Rect) -> bool {
        let (x, y) = self.app.mouse_position();
        rect.contains(x, y) && self.card.contains(x, y)
    }

    /// 一组的标题；已完成的那组右边是「清空」。
    fn head(&mut self, frame: &mut Frame<'_>, label: &str, clear: bool) {
        let row = self.take(ROW);
        let p = &*self.app.palette;
        let small = Font::ui(self.app.fonts.ui_small);
        let base = self.base(row);
        frame.text(small, (row.x + 6.0, base), label, p.text_muted, self.card);
        if clear {
            let label = t!("agent-background-clear");
            self.button(
                frame,
                (row, row.right() - 8.0),
                label,
                p.accent,
                BackgroundHit::Clear,
            );
        }
    }

    /// 右边到 `right` 的文字按钮，返回它的左边。
    fn button(
        &mut self,
        frame: &mut Frame<'_>,
        (row, right): (Rect, f32),
        label: &str,
        ink: Color,
        hit: BackgroundHit,
    ) -> f32 {
        let small = Font::ui(self.app.fonts.ui_small);
        let w = frame.measure(small, label) + 12.0;
        let button = Rect::new(right - w, row.y + 2.0, w, row.h - 4.0);
        if self.hovered(button) {
            frame.rounded(button, 4.0, self.app.palette.selected_unfocused);
        }
        let at = (button.x + 6.0, self.base(row));
        frame.text(small, at, label, ink, self.card);
        self.hit(button, hit);
        button.x
    }

    /// 一个任务：状态、标题、结果和用时，运行中的有「停止」。
    fn row(&mut self, frame: &mut Frame<'_>, task: &BackgroundTask, open: bool) {
        let row = self.take(ROW);
        let (app, card) = (self.app, self.card);
        let p = &*app.palette;
        let small = Font::ui(app.fonts.ui_small);
        if open || self.hovered(row) {
            frame.rounded(row, 4.0, p.hover);
        }
        let base = self.base(row);
        let middle = row.y + row.h / 2.0;
        let mark = (row.x + 12.0, middle);
        match task.state {
            BackgroundState::Running => {
                let turn = crate::icons::spin_turn();
                crate::icons::spinner(frame, mark, 4.5, turn, p.accent, card);
            }
            BackgroundState::Done => crate::icons::check(frame, mark, 11.0, p.git_added, card),
            BackgroundState::Failed => crate::icons::close(frame, mark, 9.0, p.error, card),
            BackgroundState::Stopped | BackgroundState::Interrupted | BackgroundState::Unknown => {
                crate::icons::minus(frame, mark, 9.0, p.text_dim, card);
            }
        }
        let direction = match open {
            true => crate::icons::Direction::Down,
            false => crate::icons::Direction::Right,
        };
        let arrow = (row.right() - 12.0, middle);
        crate::icons::chevron(frame, arrow, 7.0, direction, p.text_dim, card);
        let mut right = row.right() - 24.0;
        if task.stopping {
            let label = t!("agent-background-stopping");
            right -= frame.measure(small, label);
            frame.text(small, (right, base), label, p.text_muted, card);
            right -= 8.0;
        } else if task.running() {
            let (label, hit) = (t!("agent-background-stop"), BackgroundHit::Stop(task.key));
            right = self.button(frame, (row, right), label, p.error, hit) - 6.0;
        }
        let took = took_text(task.elapsed(Instant::now()));
        let x = row.x + INDENT;
        // 窄的时候先留给标题。
        let w = frame.measure(small, &took);
        if right - w - x > 60.0 {
            right -= w;
            frame.text(small, (right, base), &took, p.text_dim, card);
            right -= 8.0;
        }
        if let Some(result) = task.result() {
            let w = frame.measure(small, &result);
            if right - w - x > 60.0 {
                right -= w;
                let ink = match task.state {
                    BackgroundState::Failed => p.error,
                    _ => p.text_muted,
                };
                frame.text(small, (right, base), &result, ink, card);
                right -= 8.0;
            }
        }
        let title = ellipsize(frame, small, &task.title, (right - x).max(0.0));
        let ink = if task.running() { p.text } else { p.text_muted };
        frame.text(small, (x, base), &title, ink, card);
        self.hit(row, BackgroundHit::Toggle(task.key));
    }

    /// 几行字，和标题对齐。
    fn lines(&mut self, frame: &mut Frame<'_>, font: Font, lines: &[String], ink: Color) {
        for line in lines {
            let row = self.take(SMALL_LINE);
            if row.bottom() > self.card.y && row.y < self.card.bottom() {
                let at = (row.x + INDENT, super::baseline(row.y, SMALL_LINE));
                frame.text(font, at, line, ink, self.card);
            }
        }
    }

    /// 展开的内容：命令全文、失败的说明、输出。
    fn detail(
        &mut self,
        frame: &mut Frame<'_>,
        detail: &Detail,
        view: &mut crate::app::agent::chat::background::BackgroundView,
    ) {
        let p = &*self.app.palette;
        let size = self.app.fonts.ui_small;
        let (small, mono) = (Font::ui(size), Font::mono(size));
        self.y += 2.0;
        self.lines(frame, mono, &detail.command, p.text);
        self.lines(frame, small, &detail.error, p.error);
        if let Some(note) = detail.note {
            self.lines(frame, small, &[note.to_owned()], p.text_dim);
        }
        let shown = detail.output.len().min(OUTPUT_ROWS);
        view.back_max = (detail.output.len() - shown) as f32;
        view.back = view.back.clamp(0.0, view.back_max);
        if shown > 0 {
            let row = self.take(detail.output_h());
            let output = Rect::new(
                row.x + INDENT,
                row.y + 2.0,
                row.w - INDENT - 14.0,
                row.h - 4.0,
            );
            frame.rect_clipped(output, 4.0, p.editor_bg, self.card);
            let end = detail.output.len() - view.back.round() as usize;
            for (i, line) in detail.output[end - shown..end].iter().enumerate() {
                let y = output.y + 4.0 + i as f32 * SMALL_LINE;
                let at = (output.x + 8.0, super::baseline(y, SMALL_LINE));
                frame.text(mono, at, line, p.text_muted, output.intersect(self.card));
            }
            view.output = Some(output.intersect(self.card)).filter(|r| r.h > 0.0);
        }
        self.y += 8.0;
    }
}

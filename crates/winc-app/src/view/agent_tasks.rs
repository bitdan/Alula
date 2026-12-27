//! 侧栏「会话」视图：「＋ 新会话」「互传」和搜索框固定在上面，下面是按项目分组的会话。各行由
//! `crate::app::agent::tasks::list` 排好，这里只画，并记下能点的地方。
//!
//! 一段会话两行字：状态点、标题，右边是多久以前；下面是 Agent、状态和分支。在别的窗口打开的右边
//! 有一个 `↗`。

use alula_agent::chat::{Backend, Decision};
use alula_host::pulls::Pull;
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::agent_chat::{ellipsize, wrap};
use crate::app::agent::AgentFocus;
use crate::app::agent::tasks::{Line, LiveLine, SavedLine, TaskHit, TaskRow, TaskState, TermRow};
use crate::app::{App, Focus};
use crate::icons::{self, Direction};

/// 左右的留白。
const PAD: f32 = 10.0;
/// 「新会话」一行的高度。
const NEW_H: f32 = 32.0;
/// 「互传」一行的高度。
const TRANSFER_H: f32 = 28.0;
/// 搜索框的高度。
const SEARCH_H: f32 = 26.0;
/// 搜索框下面的空。
const SEARCH_GAP: f32 = 6.0;
/// 项目标题、「已归档」这些一行字的高度。
const HEAD_H: f32 = 28.0;
/// 一段会话两行字的高度。
const ROW_H: f32 = 42.0;
/// 卡片上审批一行的高度。
const CARD_H: f32 = 30.0;
/// 会话的字比左边的状态点靠右多少。
const INDENT: f32 = 14.0;

/// 说明折行后每行的高度。
const HINT_LINE: f32 = 18.0;

/// 一行的高度；`hint` 是说明折成了几行。
fn line_height(line: &Line, hint: usize) -> f32 {
    match line {
        Line::Hint(_) => hint as f32 * HINT_LINE + 8.0,
        Line::Live(live) if live.row.card.is_some() => ROW_H + CARD_H,
        Line::Live(_) | Line::Saved(_) => ROW_H,
        _ => HEAD_H,
    }
}

/// 画「会话」视图，放在侧栏第二行下面。
pub(crate) fn draw_agent_tasks(app: &mut App, frame: &mut Frame<'_>) {
    let sidebar = app.layout.sidebar;
    let top = app.layout.sidebar_header.bottom();
    let area = Rect::new(sidebar.x, top, sidebar.w, (sidebar.bottom() - top).max(0.0));
    app.agent.tasks.area = Some(area);
    let p = app.palette.clone();
    let size = app.fonts.ui_small;
    let mut hits = Vec::new();

    // 最上面的「＋ 新会话」「互传」和搜索框，不跟着滚动。
    let new = Rect::new(area.x + 4.0, area.y + 4.0, area.w - 68.0, NEW_H - 4.0);
    let (mx, my) = app.mouse_position();
    if new.contains(mx, my) {
        frame.rect_clipped(new, 5.0, p.hover, area);
    }
    let mid = new.y + new.h / 2.0;
    icons::plus(frame, (area.x + PAD + 4.5, mid), 10.0, p.text_muted, area);
    let at = (area.x + PAD + INDENT, (mid + size * 0.36).round());
    frame.text(Font::ui(size), at, t!("agent-task-new"), p.text, area);
    hits.push((new, TaskHit::New));
    let issue = Rect::new(new.right() + 2., new.y, 28., new.h);
    if issue.contains(mx, my) {
        frame.rect_clipped(issue, 5., p.hover, area);
    }
    let at = (issue.x + 14., mid);
    icons::progress_ring(frame, at, 0., p.text_muted, p.text_muted, area);
    let dot = Rect::new(at.0 - 1.5, at.1 - 1.5, 3., 3.);
    frame.rect_clipped(dot, 1.5, p.text_muted, area);
    hits.push((issue, TaskHit::Issue));
    let cli = Rect::new(issue.right() + 2., new.y, 28., new.h);
    if cli.contains(mx, my) {
        frame.rect_clipped(cli, 5., p.hover, area);
    }
    icons::terminal(frame, (cli.x + 14., mid), p.text_muted, area);
    hits.push((cli, TaskHit::Cli));
    let transfer = Rect::new(area.x + 4.0, new.bottom(), area.w - 8.0, TRANSFER_H);
    super::agent_transfer::draw_entry(app, frame, transfer, area);
    hits.push((transfer, TaskHit::Transfer));
    let search = Rect::new(
        area.x + 8.0,
        transfer.bottom() + 4.0,
        (area.w - 16.0).max(0.0),
        SEARCH_H,
    );
    let mut field = std::mem::take(&mut app.agent.tasks.search);
    let (focus, hint) = (
        Focus::Agent(AgentFocus::Sessions),
        t!("agent-sessions-search"),
    );
    super::draw_search_field(app, frame, search, p.sidebar_bg, &mut field, focus, hint);
    app.agent.tasks.search = field;

    let top = search.bottom() + SEARCH_GAP;
    let list = Rect::new(area.x, top, area.w, (area.bottom() - top).max(0.0));
    app.refresh_agent_records();
    let lines = app.agent_session_lines();
    let mut hint = Vec::new();
    if let Some(text) = lines.iter().find_map(|l| match l {
        Line::Hint(text) => Some(*text),
        _ => None,
    }) {
        let room = (list.w - 2.0 * PAD).max(1.0);
        wrap(frame, Font::ui(size), text, room, &mut hint);
    }
    let line_height = |line: &Line| line_height(line, hint.len());
    let height = lines.iter().map(&line_height).sum::<f32>() + 8.0;
    let max = (height - list.h).max(0.0);
    let mut scroll = app.agent.tasks.scroll.clamp(0.0, max);
    let cursor = (app.agent.tasks.cursor.as_ref())
        .filter(|_| app.focus == Focus::Agent(AgentFocus::Sessions))
        .and_then(|key| lines.iter().position(|l| l.key().as_ref() == Some(key)));
    if std::mem::take(&mut app.agent.tasks.reveal)
        && let Some(at) = cursor
    {
        let top: f32 = lines[..at].iter().map(&line_height).sum();
        let bottom = top + line_height(&lines[at]);
        scroll = scroll.min(top).max(bottom - list.h).clamp(0.0, max);
    }
    app.agent.tasks.scroll = scroll;

    let mut watched = Vec::new();
    let mut y = list.y - scroll;
    for (at, line) in lines.into_iter().enumerate() {
        let h = line_height(&line);
        let rect = Rect::new(list.x + 4.0, y, list.w - 8.0, h);
        y += h;
        // 露出来的一部分才画、才点得到。
        let shown_top = rect.y.max(list.y);
        let shown = Rect::new(
            rect.x,
            shown_top,
            rect.w,
            rect.bottom().min(list.bottom()) - shown_top,
        );
        if shown.h <= 0.0 {
            continue;
        }
        if let Line::Live(live) = &line
            && live.row.state == TaskState::Running
        {
            app.watch_elapsed(live.row.since);
        }
        watched.extend(app.watched_pulls(&line));
        let hovered = line.key().is_some() && shown.contains(mx, my);
        let mut row = RowPen {
            app,
            frame,
            hits: &mut hits,
            rect,
            clip: list,
            hint: &hint,
        };
        let current = match &line {
            Line::Live(live) => live.current,
            Line::Saved(saved) => saved.current,
            _ => false,
        };
        if current {
            (row.frame).rect_clipped(rect, 5.0, p.selected_unfocused, list);
        }
        if hovered || cursor == Some(at) {
            row.frame.rect_clipped(rect, 5.0, p.hover, list);
        }
        row.draw(&line);
        if line.key().is_some() {
            hits.push((shown, TaskHit::Line(line)));
        }
    }
    if max > 0.0 {
        let track = list.h - 8.0;
        let h = (track * list.h / height).max(16.0);
        let thumb_y = list.y + 4.0 + (track - h) * scroll / max;
        let thumb = Rect::new(list.right() - 4.0, thumb_y, 3.0, h);
        frame.rect_clipped(thumb, 1.5, p.text_dim.alpha(0.5), list);
    }
    app.agent.tasks.hits = hits;
    app.check_pulls(watched);
}

/// 会话标题旁边的标记。
struct Marks<'a> {
    /// 开过的 PR：下面一行的右侧是图标和数量。
    pulls: &'a [Pull],
    /// 本窗口正在看它。
    current: bool,
    pinned: bool,
    /// 点了在别的窗口打开。
    away: bool,
    /// 哪家 Agent：图标画在说明前面。
    backend: Backend,
}

/// 画一行用的东西。
struct RowPen<'a, 'f> {
    app: &'a App,
    frame: &'a mut Frame<'f>,
    hits: &'a mut Vec<(Rect, TaskHit)>,
    rect: Rect,
    clip: Rect,
    /// 说明折好的各行。
    hint: &'a [String],
}

impl RowPen<'_, '_> {
    fn draw(&mut self, line: &Line) {
        if matches!(line,Line::Live(l) if l.nested) || matches!(line,Line::Saved(s) if s.nested) {
            self.clip.x += INDENT;
            self.clip.w = (self.clip.w - INDENT).max(0.);
        }

        let p = self.app.palette.clone();
        match line {
            Line::Asking(count) => {
                let label = format!("{}  {count}", TaskState::Asking.label());
                self.head(None, &label, "", p.warning, true);
            }
            Line::Project {
                name, count, open, ..
            } => {
                let arrow = if *open {
                    Direction::Down
                } else {
                    Direction::Right
                };
                self.head(Some(arrow), name, &count.to_string(), p.text_muted, true)
            }
            Line::Agent { backend, note } => {
                let center = (self.clip.x + PAD + 6.0, self.rect.y + HEAD_H / 2.0);
                icons::agent(self.frame, *backend, center, 13.0, p.text, self.clip);
                self.clip.x += 18.0;
                self.clip.w = (self.clip.w - 18.0).max(0.0);
                self.head(None, backend.name(), note, p.text_muted, true)
            }
            Line::Pinned(n) => self.head(
                None,
                t!("agent-sessions-pinned"),
                &n.to_string(),
                p.text_muted,
                true,
            ),
            Line::Archived(n, search) => {
                let label = if *search {
                    t!("agent-sessions-matches", count = *n)
                } else {
                    t!("agent-sessions-archived", count = *n)
                };
                self.head(Some(Direction::Right), &label, "", p.text_muted, false);
            }
            Line::Back(title) => self.head(Some(Direction::Left), title, "", p.text, true),
            Line::Hint(_) => {
                let small = self.small();
                for (i, text) in self.hint.iter().enumerate() {
                    let at = (
                        self.clip.x + PAD,
                        self.base(i as f32 * HINT_LINE, HINT_LINE),
                    );
                    self.frame.text(small, at, text, p.text_dim, self.clip);
                }
            }
            Line::Empty(text) => self.head(None, text, "", p.text_dim, false),
            Line::Live(live) => self.live(live),
            Line::Terminal { row, away } => self.terminal(row, *away),
            Line::Saved(saved) => self.saved(saved),
        }
    }

    /// 字的基线：行里从 `top` 起高 `h` 的一条正中。
    fn base(&self, top: f32, h: f32) -> f32 {
        (self.rect.y + top + h / 2.0 + self.app.fonts.ui_small * 0.36).round()
    }

    fn small(&self) -> Font {
        Font::ui(self.app.fonts.ui_small)
    }

    /// 字从哪里开始、到哪里为止。
    fn span(&self) -> (f32, f32) {
        let left = self.clip.x + PAD + INDENT;
        (left, self.clip.right() - PAD)
    }

    /// 单行标题，左侧可带箭头，右侧可带说明。
    fn head(&mut self, arrow: Option<Direction>, label: &str, note: &str, ink: Color, bold: bool) {
        let p = self.app.palette.clone();
        let (mut left, right) = self.span();
        if let Some(direction) = arrow {
            let center = (self.clip.x + PAD + 4.5, self.rect.y + HEAD_H / 2.0);
            icons::chevron(self.frame, center, 7.0, direction, p.text_dim, self.clip);
        } else if bold {
            left = self.clip.x + PAD;
        }
        let small = self.small();
        let base = self.base(0.0, HEAD_H);
        let note = ellipsize(self.frame, small, note, (right - left) * 0.5);
        let note_w = self.frame.measure(small, &note);
        (self.frame).text(small, (right - note_w, base), &note, p.text_dim, self.clip);
        let font = if bold { small.bold() } else { small };
        let label = ellipsize(
            self.frame,
            font,
            label,
            (right - note_w - 8.0 - left).max(0.0),
        );
        self.frame.text(font, (left, base), &label, ink, self.clip);
    }

    /// 一段会话的两行字：标题和右边的时间、`↗`，下面的说明。收藏的标题前有星标。
    fn session(&mut self, title: &str, marks: Marks<'_>, time: &str, detail: &str) {
        let p = self.app.palette.clone();
        let small = self.small();
        let Marks {
            pulls,
            current,
            pinned,
            away,
            backend,
        } = marks;
        let (mut left, mut right) = self.span();
        if pinned {
            let center = (left + 5.5, self.rect.y + 14.0);
            icons::star(self.frame, center, true, p.warning, self.clip);
            left += 16.0;
        }
        if away {
            let center = (right - 5.0, self.rect.y + 14.0);
            icons::external(self.frame, center, p.text_dim, self.clip);
            right -= 16.0;
        }
        let base = self.base(4.0, 20.0);
        let time_w = self.frame.measure(small, time);
        (self.frame).text(small, (right - time_w, base), time, p.text_dim, self.clip);
        let font = if current { small.bold() } else { small };
        let title = title.lines().next().unwrap_or_default();
        let gap = if time.is_empty() { 0.0 } else { 8.0 };
        let title = ellipsize(
            self.frame,
            font,
            title,
            (right - time_w - gap - left).max(0.0),
        );
        self.frame
            .text(font, (left, base), &title, p.text, self.clip);
        let (mut left, mut right) = self.span();
        right -=
            super::agent_pulls::badge(self.app, self.frame, pulls, (right, base + 18.0), self.clip);
        let center = (left + 6.0, self.rect.y + 32.0);
        icons::agent(self.frame, backend, center, 12.0, p.text_muted, self.clip);
        left += 16.0;
        let detail = ellipsize(self.frame, small, detail, (right - left).max(0.0));
        let at = (left, base + 18.0);
        self.frame.text(small, at, &detail, p.text_muted, self.clip);
    }

    fn live(&mut self, live: &LiveLine) {
        let row = &live.row;
        let dot = Rect::new(self.clip.x + PAD + 1.0, self.rect.y + 10.5, 7.0, 7.0);
        let color = state_color(&self.app.palette, row.state);
        self.frame.rect_clipped(dot, 3.5, color, self.clip);

        let mut detail = vec![row.backend.name().to_owned()];
        // 嵌套的任务由指挥会话显示项目名。
        if live.project.is_none() || row.integrating {
            detail.push(row.state_label().to_owned());
        }
        detail.extend(live.project.clone());
        detail.extend(row.branch.clone());
        let time = match (row.state, row.since, row.touched) {
            (TaskState::Running, Some(since), _) => {
                crate::app::agent::chat::took_text(since.elapsed())
            }
            (TaskState::Running | TaskState::Preparing, ..) | (.., None) => String::new(),
            (.., Some(touched)) => {
                let secs = touched.elapsed().as_secs();
                crate::app::agent::chat::ago(secs, 0)
            }
        };
        self.session(
            &row.title,
            Marks {
                pulls: &live.pulls,
                current: live.current,
                pinned: live.pinned,
                away: live.away,
                backend: row.backend,
            },
            &time,
            &detail.join(" · "),
        );
        if let Some(card) = &row.card {
            let text = card.text.lines().next().unwrap_or_default().to_owned();
            self.card(row, &text);
        }
    }

    /// 卡片：审批要做的事，右边「允许」「拒绝」。
    fn card(&mut self, row: &TaskRow, text: &str) {
        let p = self.app.palette.clone();
        let small = self.small();
        let (left, mut right) = self.span();
        let h = 22.0;
        let top = ROW_H + (CARD_H - h) / 2.0 - 3.0;
        let base = self.base(top, h);
        for (decision, label, primary) in [
            (Decision::Deny, t!("agent-chat-deny"), false),
            (Decision::Allow, t!("agent-chat-allow"), true),
        ] {
            let w = self.frame.measure(small, label) + 16.0;
            right -= w;
            let button = Rect::new(right, self.rect.y + top, w, h);
            let (fill, ink) = if primary {
                (p.accent, p.text_on_accent)
            } else {
                (p.selected_unfocused, p.text)
            };
            self.frame.rect_clipped(button, 5.0, fill, self.clip);
            (self.frame).text(small, (right + 8.0, base), label, ink, self.clip);
            // 滚到边上、没有整个露出来时不给点。
            if button.y >= self.clip.y && button.bottom() <= self.clip.bottom() {
                (self.hits).push((button, TaskHit::Answer(row.clone(), decision)));
            }
            right -= 6.0;
        }
        let text = ellipsize(self.frame, small, text, (right - 4.0 - left).max(0.0));
        (self.frame).text(small, (left, base), &text, p.text, self.clip);
    }

    fn terminal(&mut self, row: &TermRow, away: bool) {
        let center = (self.clip.x + PAD + 4.5, self.rect.y + HEAD_H / 2.0);
        let color = state_color(&self.app.palette, row.state);
        icons::terminal(self.frame, center, color, self.clip);
        let p = self.app.palette.clone();
        if away {
            let (_, right) = self.span();
            let center = (right - 5.0, self.rect.y + HEAD_H / 2.0);
            icons::external(self.frame, center, p.text_dim, self.clip);
            self.clip.w -= 16.0;
        }
        self.head(None, &row.title, t!("agent-tasks-terminal"), p.text, false);
    }

    fn saved(&mut self, saved: &SavedLine) {
        let record = &saved.record;
        let mut detail = vec![record.backend.name().to_owned()];
        detail.extend(saved.detail_label().map(str::to_owned));
        if record.unread {
            let dot = Rect::new(self.clip.x + PAD + 1., self.rect.y + 10.5, 7., 7.);
            self.frame.rect_clipped(
                dot,
                3.5,
                state_color(&self.app.palette, TaskState::Done),
                self.clip,
            );
        }
        detail.extend(record.task.as_ref().map(|t| t.branch.clone()));
        let time = if record.updated > 0 {
            let now = crate::app::agent::chat::saved_now();
            crate::app::agent::chat::ago(now, record.updated)
        } else {
            String::new()
        };
        self.session(
            &saved.title,
            Marks {
                pulls: &record.pulls,
                current: saved.current,
                pinned: record.pinned,
                away: saved.away,
                backend: record.backend,
            },
            &time,
            &detail.join(" · "),
        );
    }
}

/// 状态的颜色。
fn state_color(p: &winc_theme::Palette, state: TaskState) -> Color {
    match state {
        TaskState::Asking => p.warning,
        TaskState::Failed => p.error,
        TaskState::Preparing => p.text_muted,
        TaskState::Running => p.accent,
        TaskState::Done => p.git_added,
        TaskState::Idle => p.text_dim,
    }
}

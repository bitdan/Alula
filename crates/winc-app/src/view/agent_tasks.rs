//! 侧栏「聊天」视图：搜索框、「总览」和「＋」固定在上面，下面是项目和设备。各行由
//! `crate::app::agent::tasks::list` 排好，这里只画，并记下能点的地方。
//!
//! 每行左边是图标：项目是带首字的色块，会话是它的 Agent，设备是圆的；右边两行字，上面是名字和多久以前，
//! 下面是一行进展，按状态上色。鼠标所在的会话右边有「⋯」。在别的窗口打开的有一个 `↗`。

use alula_agent::chat::Backend;
use alula_host::pulls::Pull;
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::agent_chat::{ellipsize, wrap};
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::{ago, saved_now};
use crate::app::agent::tasks::{
    DeviceLine, Line, LiveLine, SavedLine, TaskHit, TaskState, TermRow,
};
use crate::app::{App, Focus};
use crate::icons::{self, Direction};

/// 左右的留白。
const PAD: f32 = 10.0;
/// 搜索框和旁边按钮的高度。
const SEARCH_H: f32 = 28.0;
/// 标题、「已归档」这些一行字的高度。
const HEAD_H: f32 = 28.0;
/// 项目和设备的高度。
const CHAT_H: f32 = 48.0;
/// 项目和设备图标的大小。
const FACE: f32 = 30.0;
/// 一段会话的高度。
const ROW_H: f32 = 44.0;
/// 会话图标的大小。
const MARK: f32 = 22.0;
/// 项目下面的会话缩进多少。
const INDENT: f32 = 12.0;
/// 项目的色块，字都是白的。
const FACES: [Color; 6] = [
    Color::hex(0x4f7cc9),
    Color::hex(0x3f9276),
    Color::hex(0xb5722f),
    Color::hex(0x8866bd),
    Color::hex(0xb9566b),
    Color::hex(0x51808f),
];

/// 说明折行后每行的高度。
const HINT_LINE: f32 = 18.0;

/// 一行的高度；`hint` 是说明折成了几行。
fn line_height(line: &Line, hint: usize) -> f32 {
    match line {
        Line::Hint(_) => hint as f32 * HINT_LINE + 8.0,
        Line::Project { .. } | Line::Device(_) => CHAT_H,
        Line::Workspace { .. }
        | Line::Schedule { .. }
        | Line::Live(_)
        | Line::Saved(_)
        | Line::Terminal { .. } => ROW_H,
        _ => HEAD_H,
    }
}

/// 画「聊天」视图，放在侧栏第二行下面。
pub(crate) fn draw_agent_tasks(app: &mut App, frame: &mut Frame<'_>) {
    let sidebar = app.layout.sidebar;
    let top = app.layout.sidebar_header.bottom();
    let area = Rect::new(sidebar.x, top, sidebar.w, (sidebar.bottom() - top).max(0.0));
    app.agent.tasks.area = Some(area);
    let p = app.palette.clone();
    let mut hits = Vec::new();
    let (mx, my) = app.mouse_position();

    // 最上面的搜索框、「总览」和「＋」，不跟着滚动。
    let y = area.y + 6.0;
    let new = Rect::new(area.right() - 8.0 - SEARCH_H, y, SEARCH_H, SEARCH_H);
    let overview = Rect::new(new.x - 2.0 - SEARCH_H, y, SEARCH_H, SEARCH_H);
    let left = area.x + 8.0;
    let search = Rect::new(left, y, (overview.x - 4.0 - left).max(0.0), SEARCH_H);
    let open = app.agent.overview.is_some() && app.agent_panel_shown();
    let over = |rect: Rect| rect.contains(mx, my);
    super::draw_button(frame, &p, overview, area, over(overview), open);
    let at = super::center(overview);
    icons::overview(frame, at, p.text_muted, area);
    let asking = app.agent_tasks_asking();
    if asking > 0 {
        count_badge(
            app,
            frame,
            (overview.right() + 1.0, overview.y - 1.0),
            asking,
            area,
        );
    }
    super::draw_button(
        frame,
        &p,
        new,
        area,
        over(new),
        app.overlays.new_chat.is_some(),
    );
    icons::plus(frame, super::center(new), 12.0, p.text, area);
    hits.extend([(overview, TaskHit::Overview), (new, TaskHit::New)]);
    let mut field = std::mem::take(&mut app.agent.tasks.search);
    let focus = Focus::Agent(AgentFocus::Sessions);
    let hint = t!("agent-chats-search");
    super::draw_search_field(app, frame, search, p.sidebar_bg, &mut field, focus, hint);
    app.agent.tasks.search = field;

    let top = search.bottom() + 6.0;
    let list = Rect::new(area.x, top, area.w, (area.bottom() - top).max(0.0));
    app.refresh_agent_records();
    let lines = app.agent_session_lines();
    let mut hint = Vec::new();
    if let Some(text) = lines.iter().find_map(|l| match l {
        Line::Hint(text) => Some(*text),
        _ => None,
    }) {
        let room = (list.w - 2.0 * PAD).max(1.0);
        wrap(frame, Font::ui(app.fonts.ui_small), text, room, &mut hint);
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
            hovered,
        };
        let current = match &line {
            Line::Schedule { current, .. } => *current && app.agent_talking(),
            Line::Live(live) => live.current && app.agent_talking(),
            Line::Saved(saved) => saved.current && app.agent_talking(),
            Line::Device(device) => app.device_chat_with(&device.id),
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

/// 右上角在 (`right`, `y`) 的个数。
fn count_badge(app: &App, frame: &mut Frame<'_>, (right, y): (f32, f32), n: usize, clip: Rect) {
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small - 2.0).bold();
    let text = if n > 99 {
        "99+".to_owned()
    } else {
        n.to_string()
    };
    let w = (frame.measure(font, &text) + 8.0).max(15.0).ceil();
    let rect = Rect::new(right - w, y, w, 15.0);
    frame.rect_clipped(rect, 7.5, p.warning, clip);
    let at = (
        rect.x + (w - frame.measure(font, &text)) / 2.0,
        (y + 7.5 + (app.fonts.ui_small - 2.0) * 0.36).round(),
    );
    frame.text(font, at, &text, Color::hex(0xffffff), clip);
}

/// `backend` 的图标垫着底色画在 `rect` 里，右下角的圆点是状态，空闲时没有。
pub(super) fn draw_agent_mark(
    frame: &mut Frame<'_>,
    p: &winc_theme::Palette,
    rect: Rect,
    backend: Backend,
    state: TaskState,
    clip: Rect,
) {
    frame.rect_clipped(rect, rect.w * 0.27, p.hover, clip);
    let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    icons::agent(frame, backend, center, rect.w * 0.6, p.text, clip);
    if state != TaskState::Idle {
        let dot = Rect::new(rect.right() - 6.0, rect.bottom() - 6.0, 8.0, 8.0);
        frame.rect_clipped(dot.inset(-1.5, -1.5), 5.5, p.sidebar_bg, clip);
        frame.rect_clipped(dot, 4.0, state_color(p, state), clip);
    }
}

/// 会话标题旁边的标记。
struct Marks<'a> {
    /// 开过的 PR：下面一行的右侧是图标和数量。
    pulls: &'a [Pull],
    pinned: bool,
    /// 点了在别的窗口打开。
    away: bool,
    backend: Backend,
    state: TaskState,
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
    /// 鼠标在这一行上。
    hovered: bool,
}

impl RowPen<'_, '_> {
    fn draw(&mut self, line: &Line) {
        if line.is_session() {
            self.clip.x += INDENT;
            self.clip.w = (self.clip.w - INDENT).max(0.);
        }
        if matches!(line,Line::Live(l) if l.nested) || matches!(line,Line::Saved(s) if s.nested) {
            self.clip.x += INDENT;
            self.clip.w = (self.clip.w - INDENT).max(0.);
        }

        let p = self.app.palette.clone();
        match line {
            Line::Section(title) => self.head(None, title, "", p.text_muted, true),
            Line::Workspace {
                title,
                detail,
                missing,
                ..
            } => self.lines(
                (self.clip.x + PAD, 3.),
                (self.clip.right() - PAD, self.clip.right() - PAD),
                (title, true, ""),
                (detail, if *missing { p.text_dim } else { p.text_muted }),
            ),
            Line::Schedules => self.head(
                None,
                t!("schedule-title"),
                t!("agent-chats-manage"),
                p.text_muted,
                true,
            ),
            Line::Schedule {
                backend,
                title,
                detail,
                state,
                ..
            } => {
                let center = (self.clip.x + PAD + MARK / 2., self.rect.y + ROW_H / 2.);
                icons::agent(self.frame, *backend, center, MARK, p.text_muted, self.clip);
                self.lines(
                    (center.0 + MARK / 2. + 8., 3.),
                    (self.clip.right() - PAD, self.clip.right() - PAD),
                    (title, true, ""),
                    (detail, self.ink(*state)),
                );
            }
            Line::Project { .. } => self.project(line),
            Line::Device(device) => self.device(device),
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
                let arrow = if self.app.agent.tasks.archive_open {
                    Direction::Down
                } else {
                    Direction::Right
                };
                self.head(Some(arrow), &label, "", p.text_muted, true);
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
            Line::Live(live) => self.live(line, live),
            Line::Terminal { row, away } => self.terminal(row, *away),
            Line::Saved(saved) => self.saved(line, saved),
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

    /// 多久以前；没有时刻时为空。
    fn ago(at: u64) -> String {
        match at {
            0 => String::new(),
            at => ago(saved_now(), at),
        }
    }

    /// 图标右边的两行字，`top` 是第一行的上边：标题和右边的时间，下面一行说明。`right` 是第一行、
    /// 第二行右边到哪里为止。
    fn lines(
        &mut self,
        (left, top): (f32, f32),
        (first, second): (f32, f32),
        (title, bold, time): (&str, bool, &str),
        (text, ink): (&str, Color),
    ) {
        let p = self.app.palette.clone();
        let small = self.small();
        let base = self.base(top, 20.0);
        let time_w = self.frame.measure(small, time);
        (self.frame).text(small, (first - time_w, base), time, p.text_dim, self.clip);
        let font = if bold { small.bold() } else { small };
        let gap = if time.is_empty() { 0.0 } else { 8.0 };
        let room = (first - time_w - gap - left).max(0.0);
        let title = ellipsize(self.frame, font, title, room);
        (self.frame).text(font, (left, base), &title, p.text, self.clip);
        let text = ellipsize(self.frame, small, text, (second - left).max(0.0));
        (self.frame).text(small, (left, base + 18.0), &text, ink, self.clip);
    }

    /// 一行进展的颜色：要紧的用状态的颜色，别的是淡色。
    fn ink(&self, state: TaskState) -> Color {
        let p = &*self.app.palette;
        match state {
            TaskState::Asking | TaskState::Failed | TaskState::Running => state_color(p, state),
            _ => p.text_muted,
        }
    }

    fn project(&mut self, line: &Line) {
        let Line::Project {
            archived_only,
            key,
            name,
            count,
            open,
            asking,
            top,
            at,
        } = line
        else {
            return;
        };
        let p = self.app.palette.clone();
        let face = Rect::new(self.clip.x + PAD, self.rect.y + 9.0, FACE, FACE);
        let sum = key
            .bytes()
            .fold(0_usize, |sum, b| sum.wrapping_mul(31) + usize::from(b));
        (self.frame).rect_clipped(face, 8.0, FACES[sum % FACES.len()], self.clip);
        let letter: String = (name.chars().find(|c| c.is_alphanumeric()))
            .map_or_else(String::new, |c| c.to_uppercase().collect());
        let font = Font::ui(self.app.fonts.ui + 1.0).bold();
        let w = self.frame.measure(font, &letter);
        let at_letter = (
            face.x + (FACE - w) / 2.0,
            (face.y + FACE / 2.0 + font_rise(self.app)).round(),
        );
        let white = Color::hex(0xffffff);
        self.frame.text(font, at_letter, &letter, white, self.clip);

        let right = self.clip.right() - PAD;
        let direction = if *open {
            Direction::Down
        } else {
            Direction::Right
        };
        let arrow = (right - 4.0, self.rect.y + 34.0);
        icons::chevron(self.frame, arrow, 7.0, direction, p.text_dim, self.clip);
        let mut second = right - 16.0;
        if *asking > 0 {
            let at = (second, self.rect.y + 26.0);
            count_badge(self.app, self.frame, at, *asking, self.clip);
            second -= 24.0;
        }
        // 展开时下面就是各段会话，只说有几个。
        let counted = t!("agent-chats-count", count = *count);
        let (text, state) = match top {
            _ if *archived_only => (t!("agent-chats-all-archived"), TaskState::Idle),
            Some((text, state)) if !open => (text.as_str(), *state),
            _ => (counted.as_str(), TaskState::Idle),
        };
        let ink = self.ink(state);
        let left = face.right() + 10.0;
        let time = if *open { String::new() } else { Self::ago(*at) };
        self.lines(
            (left, 5.0),
            (right, second),
            (name, true, &time),
            (text, ink),
        );
    }

    fn device(&mut self, device: &DeviceLine) {
        let p = self.app.palette.clone();
        let face = Rect::new(self.clip.x + PAD, self.rect.y + 9.0, FACE, FACE);
        (self.frame).rect_clipped(face, FACE / 2.0, p.selected_unfocused, self.clip);
        icons::phone(self.frame, super::center(face), p.text_muted, self.clip);
        if device.online {
            let dot = Rect::new(face.right() - 8.0, face.bottom() - 8.0, 8.0, 8.0);
            (self.frame).rect_clipped(dot.inset(-1.5, -1.5), 5.5, p.sidebar_bg, self.clip);
            self.frame.rect_clipped(dot, 4.0, p.git_added, self.clip);
        }
        let right = self.clip.right() - PAD;
        let mut second = right;
        if device.new > 0 {
            let at = (right, self.rect.y + 26.0);
            count_badge(self.app, self.frame, at, device.new, self.clip);
            second -= 24.0;
        }
        let ink = self.ink(device.state);
        self.lines(
            (face.right() + 10.0, 5.0),
            (right, second),
            (&device.name, true, &Self::ago(device.at)),
            (&device.text, ink),
        );
    }

    /// 一段会话：图标、标题和右边的时间，下面是进展。收藏的标题前有星标；鼠标在上面时，时间换成「⋯」。
    fn session(&mut self, line: &Line, title: &str, marks: Marks<'_>, time: &str, text: &str) {
        let p = self.app.palette.clone();
        let Marks {
            pulls,
            pinned,
            away,
            backend,
            state,
        } = marks;
        let mark = Rect::new(self.clip.x + PAD, self.rect.y + 11.0, MARK, MARK);
        draw_agent_mark(self.frame, &p, mark, backend, state, self.clip);
        let left = mark.right() + 9.0;
        let right = self.clip.right() - PAD;
        let mut first = right;
        let mut time = time;
        if self.hovered && self.app.agent_line_menu(line).is_some() {
            let more = Rect::new(right - 20.0, self.rect.y + 4.0, 22.0, 20.0);
            let (mx, my) = self.app.mouse_position();
            super::draw_button(
                self.frame,
                &p,
                more,
                self.clip,
                more.contains(mx, my),
                false,
            );
            icons::more(self.frame, super::center(more), p.text_muted, self.clip);
            let shown = more.intersect(self.clip);
            if shown.h > 0.0 {
                self.hits.push((shown, TaskHit::More(line.clone())));
            }
            (first, time) = (more.x - 4.0, "");
        }
        if away {
            let center = (first - 5.0, self.rect.y + 14.0);
            icons::external(self.frame, center, p.text_dim, self.clip);
            first -= 16.0;
        }
        let base = self.base(22.0, 20.0);
        let badge =
            super::agent_pulls::badge(self.app, self.frame, pulls, (right, base), self.clip);
        let title = title.lines().next().unwrap_or_default();
        let mut from = left;
        if pinned {
            let center = (left + 5.5, self.rect.y + 14.0);
            icons::star(self.frame, center, true, p.warning, self.clip);
            from += 16.0;
        }
        let ink = self.ink(state);
        self.lines((from, 4.0), (first, first), (title, false, time), ("", ink));
        // 第二行不用给星标让地方，所以单独画。
        let small = self.small();
        let room = (right - badge - left).max(0.0);
        let text = ellipsize(self.frame, small, text, room);
        self.frame.text(small, (left, base), &text, ink, self.clip);
    }

    fn live(&mut self, line: &Line, live: &LiveLine) {
        let row = &live.row;
        // 不在自己的项目下面时先说是哪个项目，工作树的分支写在最后。
        let progress = row.progress();
        let parts = [
            live.project.as_deref(),
            Some(&progress),
            row.branch.as_deref(),
        ];
        let text: Vec<&str> = parts.into_iter().flatten().collect();
        let time = match (row.state, row.since, row.touched) {
            (TaskState::Running, Some(since), _) => {
                crate::app::agent::chat::took_text(since.elapsed())
            }
            (TaskState::Running | TaskState::Preparing, ..) | (.., None) => String::new(),
            (.., Some(touched)) => Self::ago(touched),
        };
        let marks = Marks {
            pulls: &live.pulls,
            pinned: live.pinned,
            away: live.away,
            backend: row.backend,
            state: row.state,
        };
        self.session(line, &row.title, marks, &time, &text.join(" · "));
    }

    fn terminal(&mut self, row: &TermRow, away: bool) {
        let p = self.app.palette.clone();
        let mark = Rect::new(self.clip.x + PAD, self.rect.y + 11.0, MARK, MARK);
        self.frame.rect_clipped(mark, 6.0, p.hover, self.clip);
        let color = state_color(&p, row.state);
        icons::terminal(self.frame, super::center(mark), color, self.clip);
        let right = self.clip.right() - PAD;
        let mut first = right;
        if away {
            let center = (right - 5.0, self.rect.y + 14.0);
            icons::external(self.frame, center, p.text_dim, self.clip);
            first -= 16.0;
        }
        let text = format!("{} · {}", row.state.label(), t!("agent-tasks-terminal"));
        let ink = self.ink(row.state);
        let left = mark.right() + 9.0;
        self.lines(
            (left, 4.0),
            (first, right),
            (&row.title, false, ""),
            (&text, ink),
        );
    }

    fn saved(&mut self, line: &Line, saved: &SavedLine) {
        let record = &saved.record;
        let progress = saved.progress();
        let branch = record.task.as_ref().map(|t| t.branch.as_str());
        let parts = [saved.detail_label(), Some(progress), branch];
        let text: Vec<&str> = parts
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .collect();
        let text = match text.is_empty() {
            true => record.backend.name().to_owned(),
            false => text.join(" · "),
        };
        let marks = Marks {
            pulls: &record.pulls,
            pinned: record.pinned,
            away: saved.away,
            backend: record.backend,
            state: saved.state(),
        };
        let time = Self::ago(record.updated);
        self.session(line, &saved.title, marks, &time, &text);
    }
}

/// 色块里的字，基线比中线低多少。
fn font_rise(app: &App) -> f32 {
    (app.fonts.ui + 1.0) * 0.36
}

/// 状态的颜色。
pub(super) fn state_color(p: &winc_theme::Palette, state: TaskState) -> Color {
    match state {
        TaskState::Asking => p.warning,
        TaskState::Failed => p.error,
        TaskState::Preparing => p.text_muted,
        TaskState::Running => p.accent,
        TaskState::Done => p.git_added,
        TaskState::Idle => p.text_dim,
    }
}

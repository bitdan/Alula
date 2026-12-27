//! 对话里的搜索：在排好的行上找字，标出命中，画搜索条。状态和按键见
//! `crate::app::agent::chat::find`。
//!
//! 命中按段缓存：只有改过的段、重新折行的段才重找，长对话里回答一直在增加也不用从头找。
//! 收着的工具块没有排好的行，直接在它的输出里找；点开后各行连起来就是同一段字，处数不变。

use super::*;
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::find::ChatFind;

/// 搜索条的高度。
const BAR_H: f32 = 36.0;
/// 命中在工具块的标题行上。
const TITLE: u32 = u32::MAX;
/// 命中在收着的工具块里，没有对应的行。
const CLOSED: u32 = u32::MAX - 1;
/// 标题太长、当前命中在后面被截掉时，从它前面几个字开始显示。
const TITLE_LEAD: usize = 6;

/// 一处命中在一行里占的字（在折行处断开的一处有几个）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    row: u32,
    start: u32,
    end: u32,
    /// 段里的第几处。
    hit: u32,
}

/// 一段里的全部命中。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Hits {
    /// 各处在这一段的字里从第几个字开始。
    pub starts: Vec<u32>,
    /// 按行排好，绘制时按行取。
    marks: Vec<Mark>,
}

/// 画一段时要标出来的命中，`current` 是当前那一处。
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Found<'a> {
    marks: &'a [Mark],
    current: Option<u32>,
}

impl<'a> Found<'a> {
    /// 工具块的标题里有命中。
    pub(super) fn in_title(self) -> bool {
        self.on_row(TITLE).next().is_some()
    }

    /// 第 `row` 行上的命中：（起、止、是不是当前那一处）。
    pub(super) fn on_row(self, row: u32) -> impl Iterator<Item = (usize, usize, bool)> + 'a {
        let from = self.marks.partition_point(|m| m.row < row);
        (self.marks[from..].iter())
            .take_while(move |m| m.row == row)
            .map(move |m| {
                let current = self.current == Some(m.hit);
                (m.start as usize, m.end as usize, current)
            })
    }
}

/// 不分大小写：变成小写后还是一个字的才换，位置因此不变。
fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(low), None) => low,
        _ => c,
    }
}

/// 一段的字，和每个字在第几行第几个。
#[derive(Default)]
struct Text {
    chars: Vec<char>,
    at: Vec<(u32, u32)>,
}

impl Text {
    fn push(&mut self, row: u32, from: usize, chars: impl Iterator<Item = char>) {
        for (i, c) in chars.enumerate() {
            self.chars.push(fold(c));
            self.at.push((row, (from + i) as u32));
        }
    }

    /// 命中不跨过这里。
    fn cut(&mut self) {
        self.chars.push('\n');
        self.at.push((CLOSED, 0));
    }

    fn rows(&mut self, rows: &[Row]) {
        let mut r = 0;
        while r < rows.len() {
            if !matches!(rows[r].kind, RowKind::Table { .. }) {
                if !rows[r].soft {
                    self.cut();
                }
                let chars = rows[r].spans.iter().flat_map(|s| s.text.chars());
                self.push(r as u32, 0, chars);
                r += 1;
                continue;
            }
            // 表格的一行可能折成几行：一格一格地连起来，在格里折断的字也找得到。
            let last = (r..rows.len())
                .find(|&i| !matches!(rows[i].kind, RowKind::Table { end: false, .. }))
                .unwrap_or(rows.len() - 1);
            for c in 0..rows[r].cells.len() {
                self.cut();
                for (i, row) in rows.iter().enumerate().take(last + 1).skip(r) {
                    let len = |cell: &markdown::Cell| -> usize {
                        cell.spans.iter().map(|s| s.text.chars().count()).sum()
                    };
                    // 各格之间隔一个制表符，见 `Row::text`。
                    let from: usize = row.cells.iter().take(c).map(|cell| len(cell) + 1).sum();
                    if let Some(cell) = row.cells.get(c) {
                        let chars = cell.spans.iter().flat_map(|s| s.text.chars());
                        self.push(i as u32, from, chars);
                    }
                }
            }
            r = last + 1;
        }
    }
}

/// 在一段里找 `needle`，`rows` 是它排好的行。
fn search(entry: &Entry, rows: &[Row], needle: &[char]) -> Hits {
    let mut hits = Hits::default();
    if needle.is_empty() {
        return hits;
    }
    let mut text = Text::default();
    if let Some(tool) = entry.tool.as_deref() {
        text.push(TITLE, 0, tool.title.chars());
        if rows.is_empty() {
            text.cut();
            text.push(CLOSED, 0, tool.detail.chars());
        }
    } else if entry.text.is_empty() {
        return hits;
    }
    text.rows(rows);
    let mut i = 0;
    while i + needle.len() <= text.chars.len() {
        if !text.chars[i..].starts_with(needle) {
            i += 1;
            continue;
        }
        let hit = hits.starts.len() as u32;
        hits.starts.push(i as u32);
        let mut open: Option<Mark> = None;
        for &(row, ch) in &text.at[i..i + needle.len()] {
            if row == CLOSED {
                continue;
            }
            match &mut open {
                Some(mark) if mark.row == row && mark.end == ch => mark.end += 1,
                _ => {
                    let next = Mark {
                        row,
                        start: ch,
                        end: ch + 1,
                        hit,
                    };
                    hits.marks.extend(open.replace(next));
                }
            }
        }
        hits.marks.extend(open);
        i += needle.len();
    }
    hits.marks.sort_by_key(|m| (m.row, m.start));
    hits
}

impl Hits {
    /// 第 `nth` 处从哪一行开始；在收着的工具块里时为 `None`。
    fn row_of(&self, nth: usize) -> Option<u32> {
        let mark = self.marks.iter().find(|m| m.hit as usize == nth)?;
        Some(mark.row)
    }
}

impl LayoutCache {
    /// 第 `i` 段排好的行。
    fn rows(&self, i: usize) -> &[Row] {
        match self.entries.get(i) {
            Some(Some((_, _, rows))) => rows,
            _ => &[],
        }
    }

    /// 第 `i` 段重新排过了，命中要重找。
    pub(super) fn forget_hits(&mut self, i: usize) {
        if let Some(hits) = self.hits.get_mut(i) {
            *hits = None;
        }
    }

    /// 按搜索条里的字更新各段的命中。
    pub(super) fn search(&mut self, entries: &[Entry], query: &str) {
        let needle: Vec<char> = query.chars().map(fold).collect();
        if needle != self.needle {
            self.hits.clear();
            self.needle = needle;
        }
        if self.needle.is_empty() {
            return;
        }
        self.hits.resize(entries.len(), None);
        for (i, entry) in entries.iter().enumerate() {
            if self.hits[i].is_none() {
                self.hits[i] = Some(search(entry, self.rows(i), &self.needle));
            }
        }
    }

    /// 第 `i` 段的各处从第几个字开始。
    pub(super) fn starts(&self, i: usize) -> &[u32] {
        match self.hits.get(i) {
            Some(Some(hits)) => &hits.starts,
            _ => &[],
        }
    }

    /// 画第 `i` 段时要标的命中。
    pub(super) fn found(&self, i: usize, find: Option<&ChatFind>) -> Found<'_> {
        let current = find.and_then(|f| f.current).filter(|c| c.0 == i);
        match self.hits.get(i) {
            Some(Some(hits)) => Found {
                marks: &hits.marks,
                current: current.map(|c| c.1 as u32),
            },
            _ => Found::default(),
        }
    }

    /// 当前命中所在的一行离第 `i` 段上边多远、多高；在收着的工具块里时为 `None`。
    pub(super) fn place(&self, entry: &Entry, (i, nth): (usize, usize)) -> Option<(f32, f32)> {
        let row = self.hits.get(i)?.as_ref()?.row_of(nth)?;
        if row == TITLE {
            return Some((0.0, TOOL_H));
        }
        let rows = self.rows(i);
        let line = rows.get(row as usize)?;
        let above: f32 = rows[..row as usize].iter().map(|r| r.h).sum();
        let inset = match entry.kind {
            EntryKind::User => {
                let width = self.entries.get(i)?.as_ref()?.1;
                let above = super::pictures::height(entry, f32::from_bits(width));
                above.unwrap_or(0.0) + ask_insets(rows).0
            }
            EntryKind::Proposal => BUBBLE - 2.0,
            EntryKind::Tool => TOOL_H + 2.0,
            _ => 0.0,
        };
        Some((inset + above, line.h))
    }

    /// 当前命中在第 `at` 段：点开折着的那一串；命中在收着的输出里时把工具块也点开。返回工具块
    /// 是不是刚点开，点开了要重新排这一段。
    pub(super) fn unfold(&self, entries: &mut [Entry], (at, nth): (usize, usize)) -> bool {
        if entries[at].kind != EntryKind::Tool {
            return false;
        }
        let folds = crate::app::agent::chat::fold::folds(entries);
        // 只有一块、还没折起来时先记在它自己上：后面再来几块折成一串，它也还看得见。
        let start = (folds.iter())
            .find(|f| (f.start..f.end).contains(&at))
            .map_or(at, |f| f.start);
        entries[start].unfolded = true;
        let closed = matches!(self.hits.get(at), Some(Some(h)) if h.row_of(nth).is_none());
        match entries[at].tool.as_deref_mut() {
            Some(tool) if closed && !tool.open => {
                tool.open = true;
                true
            }
            _ => false,
        }
    }
}

/// 命中的底色。
pub(super) fn mark_color(app: &App, current: bool) -> Color {
    if current {
        app.palette.search_current
    } else {
        app.palette.search_match
    }
}

/// 工具块的标题：放不下时截掉后面，当前命中在截掉的部分里时改从它前面不远处开始显示。命中先
/// 铺底色，落在看不见的部分里的铺在「…」上。返回要画的字。
pub(super) fn title(
    app: &App,
    frame: &mut Frame<'_>,
    (font, title): (Font, &str),
    (x, row): (f32, Rect),
    found: Found<'_>,
) -> String {
    let mut shown = ellipsize(frame, font, title, row.w);
    let mut skip = 0;
    if shown != title
        && let Some((start, end, _)) = found.on_row(TITLE).find(|m| m.2)
        && end + 1 > shown.chars().count()
    {
        skip = start.saturating_sub(TITLE_LEAD);
        if skip > 0 {
            let rest: String = title.chars().skip(skip).collect();
            let room = row.w - frame.measure(font, "…");
            shown = format!("…{}", ellipsize(frame, font, &rest, room));
        }
    }
    let chars: Vec<char> = shown.chars().collect();
    let place = |ch: usize| match skip {
        0 => ch,
        _ => (ch + 1).saturating_sub(skip),
    };
    for (start, end, current) in found.on_row(TITLE) {
        let start = place(start).min(chars.len().saturating_sub(1));
        let end = place(end).min(chars.len()).max(start + 1);
        let mut width = |n: usize| {
            let text: String = chars.iter().take(n).collect();
            frame.measure(font, &text)
        };
        let (left, right) = (width(start), width(end));
        let band = Rect::new(x + left, row.y + 4.0, right - left, row.h - 8.0);
        frame.rect_clipped(band, 2.0, mark_color(app, current), row);
    }
    shown
}

/// 搜索条：输入框（右边写第几处、共几处）、上一处、下一处、关闭。返回它的下边。
pub(super) fn draw_find(
    app: &mut App,
    frame: &mut Frame<'_>,
    (area, top): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let Some(mut find) = app.agent.view.find.take() else {
        return top;
    };
    let p = app.palette.clone();
    let focused = app.focus == Focus::Agent(AgentFocus::Find);
    let bar = Rect::new(area.x, top, area.w, BAR_H);
    let line = Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0);
    frame.rect_clipped(line, 0.0, p.separator, area);
    let y = (bar.y + (bar.h - 1.0 - BUTTON_H) / 2.0).round();
    let mut right = bar.right() - PAD + 4.0;
    for hit in [ChatHit::FindClose, ChatHit::FindNext, ChatHit::FindPrevious] {
        let rect = Rect::new(right - BUTTON_H, y, BUTTON_H, BUTTON_H);
        let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let on = find.total > 0 || hit == ChatHit::FindClose;
        if on {
            hover_fill(app, frame, rect);
        }
        let ink = if on { p.text_muted } else { p.text_dim };
        let direction = match hit {
            ChatHit::FindPrevious => Some(crate::icons::Direction::Up),
            ChatHit::FindNext => Some(crate::icons::Direction::Down),
            _ => None,
        };
        match direction {
            Some(direction) => crate::icons::chevron(frame, center, 8.0, direction, ink, bar),
            None => crate::icons::close(frame, center, 7.0, ink, bar),
        }
        hits.push((rect, hit));
        right = rect.x - 2.0;
    }

    let left = bar.x + PAD;
    let edge = Rect::new(left, y - 1.0, (right - 4.0 - left).max(0.0), BUTTON_H + 2.0);
    let ring = if focused { p.accent } else { p.border };
    frame.rounded(edge.inset(-1.0, -1.0), 6.0, ring);
    frame.rounded(edge, 5.0, p.editor_bg);
    let count = match (find.field.text().is_empty(), find.total, find.index) {
        (true, ..) => String::new(),
        (_, 0, _) => t!("terminal-find-no-results").to_owned(),
        (_, n, Some(i)) => format!("{}/{n}", i + 1),
        (_, n, None) => n.to_string(),
    };
    let ink = if find.total == 0 { p.error } else { p.text_dim };
    let count_x = edge.right() - 8.0 - frame.measure(Font::ui(app.fonts.ui_small), &count);
    ui_text_small(frame, app, count_x, edge, &count, ink, edge);
    let x = edge.x + 8.0;
    let text = Rect::new(x, edge.y, (count_x - 8.0 - x).max(0.0), edge.h);
    let hint = t!("agent-chat-find");
    let caret =
        super::super::fields::draw_bar_field(app, frame, text, &mut find.field, hint, focused);
    if focused && caret.is_some() {
        app.ime.cursor = caret;
    }
    app.agent.view.find = Some(find);
    bar.bottom()
}

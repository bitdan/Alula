//! 先估计未见段的高度。滚动时按纵坐标二分，补排前后各一屏，用首个可见段固定视口。
use super::*;
use crate::app::agent::chat::fold::Fold;

#[derive(Default, Debug)]
pub(super) struct Positions {
    revision: u64,
    width: u32,
    pub blocks: Vec<(usize, f32, f32)>,
    pub summaries: Vec<(Fold, f32)>,
    pub tasks: Vec<(usize, f32, f32)>,
    pub height: f32,
}

fn estimate(entry: &Entry, width: f32) -> f32 {
    let base = entry_height(entry, &[], width);
    if entry.kind == EntryKind::Tool || entry.text.is_empty() {
        return base;
    }
    base + 22.
        * (entry.text.len() as f32 / (width.max(1.) / 5.))
            .ceil()
            .clamp(1., 40.)
}

impl Positions {
    pub fn window(&self, top: f32, bottom: f32) -> &[(usize, f32, f32)] {
        let start = self.blocks.partition_point(|&(_, y, h)| y + h < top);
        let end = self.blocks.partition_point(|&(_, y, _)| y <= bottom);
        &self.blocks[start..end.max(start)]
    }
    fn anchor(&self, scroll: f32) -> Option<(usize, f32)> {
        let i = self.blocks.partition_point(|&(_, y, h)| y + h < scroll);
        self.blocks.get(i).map(|&(at, y, _)| (at, y - scroll))
    }
    fn restore(&self, anchor: Option<(usize, f32)>, scroll: &mut f32) {
        if let Some((at, offset)) = anchor
            && let Ok(i) = self.blocks.binary_search_by_key(&at, |b| b.0)
        {
            *scroll = self.blocks[i].1 - offset;
        }
    }
}

impl LayoutCache {
    pub(super) fn rebuild(&mut self, app: &App, entries: &[Entry], width: f32, cards: &[WorkCard]) {
        // 各段的位置。空的段（分隔）不占地方；提问靠右、回答靠左，不用写是谁说的，只有计划
        // 前面写一行「实施计划」。
        // 连着的工具块折成一行（见 `fold`）：先占一行，点开了才接着排里面的块。
        let folds = crate::app::agent::chat::fold::folds(entries);
        let mut summaries = Vec::new();
        let mut blocks = Vec::new();
        let mut y = GAP;
        let mut next_fold = folds.iter().peekable();
        let mut hidden = 0..0;
        // 前面紧挨着工具块：接着的不是工具块时补足段间距。
        let mut after_tool = false;
        let mut tasks = Vec::new();
        let mut place = |index, y: &mut f32| {
            for (n, card) in cards.iter().enumerate().filter(|(_, c)| c.at == index) {
                let line = work_line(app);
                let rows = [&card.title, &card.state, &card.last, &card.counts]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .count();
                let buttons = if card.open || card.stop.is_some() {
                    line.max(BUTTON_H) + 4.
                } else {
                    0.
                };
                let h = 12. + rows as f32 * line + buttons;
                tasks.push((n, *y, h));
                *y += h + GAP;
            }
        };
        for (i, entry) in entries.iter().enumerate() {
            place(i, &mut y);
            if let Some(fold) = next_fold.next_if(|f| f.start == i) {
                summaries.push((fold.clone(), y));
                y += TOOL_H + TOOL_GAP;
                after_tool = true;
                if !entry.unfolded {
                    hidden = fold.start..fold.end;
                }
            }
            if hidden.contains(&i) {
                continue;
            }
            let rows = self.entries[i]
                .as_ref()
                .map_or(&[][..], |(_, _, r)| r.as_slice());
            if entry.kind != EntryKind::Tool
                && (entry.text.is_empty() || (self.entries[i].is_some() && rows.is_empty()))
                && entry.images.is_empty()
            {
                continue;
            }
            let tool = entry.kind == EntryKind::Tool;
            if after_tool && !tool {
                y += GAP - TOOL_GAP;
            }
            after_tool = tool;
            if entry.kind == EntryKind::User && !blocks.is_empty() {
                y += TURN_GAP;
            }
            if entry.kind == EntryKind::Proposal {
                y += SMALL_LINE;
            }
            let h = if self.entries[i].is_some() {
                entry_height(entry, rows, width)
            } else {
                estimate(entry, width)
            };
            blocks.push((i, y, h));
            y += h + if tool { TOOL_GAP } else { GAP };
        }
        place(entries.len(), &mut y);
        if after_tool {
            y += GAP - TOOL_GAP;
        }
        self.positions = Positions {
            revision: app.agent.chat.get().next_revision,
            width: width.to_bits(),
            blocks,
            summaries,
            tasks,
            height: y,
        };
    }

    // 补排只影响后续坐标。若原先估计有内容的段实际为空，间距也要重算。
    fn correct_heights(&mut self, entries: &[Entry], width: f32, missing: &[usize]) -> bool {
        let positions = &mut self.positions;
        let start = positions.blocks.partition_point(|b| b.0 < missing[0]);
        let mut next = missing.iter().copied().peekable();
        let mut delta = 0.;
        let mut summaries = positions
            .summaries
            .partition_point(|(f, _)| f.start <= missing[0]);
        let mut tasks = positions
            .tasks
            .partition_point(|t| t.1 <= positions.blocks[start].1);
        for (i, top, h) in &mut positions.blocks[start..] {
            while let Some((fold, y)) = positions.summaries.get_mut(summaries)
                && fold.start <= *i
            {
                *y += delta;
                summaries += 1;
            }
            while let Some((_, y, _)) = positions.tasks.get_mut(tasks)
                && *y <= *top
            {
                *y += delta;
                tasks += 1;
            }
            *top += delta;
            if next.next_if_eq(i).is_some() {
                let entry = &entries[*i];
                let rows = &self.entries[*i].as_ref().unwrap().2;
                if rows.is_empty() && entry.kind != EntryKind::Tool && entry.images.is_empty() {
                    return false;
                }
                let actual = entry_height(entry, rows, width);
                delta += actual - *h;
                *h = actual;
                if delta == 0. && next.peek().is_none() {
                    return true;
                }
            }
        }
        for (_, y) in &mut positions.summaries[summaries..] {
            *y += delta;
        }
        for (_, y, _) in &mut positions.tasks[tasks..] {
            *y += delta;
        }
        positions.height += delta;
        true
    }

    fn measure(
        &mut self,
        app: &App,
        frame: &mut Frame<'_>,
        entries: &[Entry],
        i: usize,
        width: f32,
    ) {
        let entry = &entries[i];
        self.entries[i] = Some((
            entry.revision,
            width.to_bits(),
            layout_entry(app, frame, entry, width),
        ));
        self.forget_hits(i);
    }

    pub(super) fn prepare(
        &mut self,
        app: &mut App,
        frame: &mut Frame<'_>,
        entries: &[Entry],
        width: f32,
        cards: &[WorkCard],
        height: f32,
    ) {
        let revision = app.agent.chat.get().next_revision;
        let view = &app.agent.view;
        let eager = entries.len() <= 128
            || view
                .find
                .as_ref()
                .is_some_and(|f| !f.field.text().is_empty());
        let anchor = (!view.follow && entries.len() > 128 && view.scroll > 0.)
            .then(|| self.positions.anchor(view.scroll))
            .flatten();
        let key = width.to_bits();
        let mut rebuild = self.positions.width != key
            || self.entries.len() != entries.len()
            || self.positions.revision != revision
            || !cards.is_empty()
            || !self.positions.tasks.is_empty()
            || eager;
        // 单次追加到最后的回答时，前面的段、折叠和间距都没有变化。
        if !eager
            && cards.is_empty()
            && self.positions.tasks.is_empty()
            && self.positions.width == key
            && self.entries.len() == entries.len()
            && self.positions.revision.checked_add(1) == Some(revision)
            && let Some(last) = entries.last()
            && last.revision == revision
            && last.kind == EntryKind::Agent
            && !last.text.is_empty()
            && self
                .positions
                .blocks
                .last()
                .is_some_and(|b| b.0 + 1 == entries.len())
        {
            let i = entries.len() - 1;
            self.entries[i] = None;
            self.forget_hits(i);
            self.positions.revision = revision;
            rebuild = false;
        }
        let selection = view
            .sel
            .map(|(a, b)| a.entry.min(b.entry)..=a.entry.max(b.entry));
        if rebuild || selection.is_some() {
            self.entries.resize(entries.len(), None);
            for (i, e) in entries.iter().enumerate() {
                if self.entries[i]
                    .as_ref()
                    .is_some_and(|(r, w, _)| *r != e.revision || *w != key)
                {
                    self.entries[i] = None;
                    self.forget_hits(i);
                    rebuild = true;
                }
                if self.entries[i].is_none()
                    && (eager || selection.as_ref().is_some_and(|range| range.contains(&i)))
                {
                    self.measure(app, frame, entries, i, width);
                    rebuild = true;
                }
            }
            if rebuild {
                self.rebuild(app, entries, width, cards);
            }
        }
        self.positions.restore(anchor, &mut app.agent.view.scroll);
        loop {
            let view = &app.agent.view;
            let max = (self.positions.height - height).max(0.);
            let scroll = if view.follow {
                max
            } else {
                view.scroll.clamp(0., max)
            };
            let missing: Vec<_> = self
                .positions
                .window(
                    scroll - height - SMALL_LINE,
                    scroll + 2. * height + SMALL_LINE,
                )
                .iter()
                .filter(|b| self.entries[b.0].is_none())
                .map(|b| b.0)
                .collect();
            if missing.is_empty() {
                break;
            }
            for &i in &missing {
                self.measure(app, frame, entries, i, width);
            }
            if !self.correct_heights(entries, width, &missing) {
                self.rebuild(app, entries, width, cards);
            }
            self.positions.restore(anchor, &mut app.agent.view.scroll);
        }
    }
}

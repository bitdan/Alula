//! 绘制右侧辅助栏的「Agent」聊天（状态和动作见 `crate::app::agent::chat`）。
//!
//! 从上到下：标题和指挥标记、对话（含任务卡片和可展开报告）、审批卡片（转交说明可滚动）、
//! 带上的选区、多行输入框。对话按面板宽度折行，折好的行按段缓存（段改了或宽度变了才重折）。

use alula_agent::chat::{Approval, ApprovalKind, Decision, Remember};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::fields::{AREA_LINE, draw_area_field, wrap_area_field};
use super::ui_text_small;
use crate::app::agent::AgentFocus;
use crate::app::agent::chat::lead::{Progress, WorkCard, lead_badge};
use crate::app::agent::chat::{
    ChatHit, ChatMenu, DelegationScroll, Entry, EntryKind, MenuItem, MenuKind, SessionMenus,
    approval_text, mode_label,
};
use crate::app::agent::tasks::SetupState;
use crate::app::{App, Focus};

/// 顶上一行的高度。
const BAR: f32 = 32.0;
/// 左右留白。
const PAD: f32 = 12.0;
/// 小字和代码的行高。
pub(crate) const SMALL_LINE: f32 = 17.0;
/// 段与段的间距。
const GAP: f32 = 15.0;
/// 挨着的工具块之间的距离：成一组，比段间距小。
const TOOL_GAP: f32 = 2.0;
/// 对话和输入框最宽多少；面板更宽时居中，一行字不至于太长。
const COLUMN: f32 = 780.0;
/// 输入框最多显示几行，再多就在框里滚动。
const INPUT_ROWS: f32 = 12.0;
/// 按钮的高度。
const BUTTON_H: f32 = 22.0;

mod background;
mod context;
mod fault;
mod find;
mod markdown;
mod media;
mod phone_status;
mod pictures;
mod positions;
mod quota;
mod side;
mod status;
mod subagents;
mod timeline;
mod workspace;

use markdown::{CELL_PAD, Row, RowKind, Sizes, Span, Style};
pub(super) use quota::draw_quota;

use crate::app::agent::chat::refs::SeenRef;
use crate::app::agent::chat::{ChatPoint, ChatRun, ChatView, chars_in};

/// 第 `entry` 段排好了几行（还没排过时为 `None`）。
pub(crate) fn row_count(view: &ChatView, entry: usize) -> Option<usize> {
    Some(view.layout.entries.get(entry)?.as_ref()?.2.len())
}

/// 第 `entry` 段第 `row` 行的字。
pub(crate) fn row_text(view: &ChatView, entry: usize, row: usize) -> Option<String> {
    Some(view.layout.entries.get(entry)?.as_ref()?.2.get(row)?.text())
}

/// 从 `from` 到 `to`（`from` 在前）的字：同一段里折下来的行直接接上，别的行之间换行，段与段之间
/// 空一行；从行首选起的列表行带上项目符号。
pub(crate) fn selection_text(view: &ChatView, from: ChatPoint, to: ChatPoint) -> String {
    let mut out = String::new();
    let mut last: Option<usize> = None;
    let slots = view.layout.entries.iter().enumerate();
    for (i, slot) in slots.take(to.entry + 1).skip(from.entry) {
        let Some((_, _, rows)) = slot else {
            continue;
        };
        for (r, row) in rows.iter().enumerate() {
            let text = row.text();
            let Some((s, e)) = chars_in(Some((from, to)), (i, r), text.chars().count()).or(
                // 选区里整行空着的行（段落间距）也算，换行要留下来。
                ((i, r) > (from.entry, from.row) && (i, r) < (to.entry, to.row)).then_some((0, 0)),
            ) else {
                continue;
            };
            match last {
                Some(prev) if prev != i => out.push_str("\n\n"),
                Some(_) if !row.soft => out.push('\n'),
                _ => {}
            }
            last = Some(i);
            if s == 0
                && let Some(marker) = &row.marker
            {
                out.push_str(marker);
                out.push(' ');
            }
            out.extend(text.chars().skip(s).take(e - s));
        }
    }
    out.trim_end().to_owned()
}

/// 画对话时记下的东西：各行字和各处引用的位置。
#[derive(Default)]
struct Drawn {
    runs: Vec<ChatRun>,
    refs: Vec<SeenRef>,
}

impl Drawn {
    /// 画一段字，返回它的右端：是引用时记下位置，点得动的用链接的颜色。
    fn span(
        &mut self,
        app: &App,
        frame: &mut Frame<'_>,
        (span, size): (&Span, f32),
        (x, base): (f32, f32),
        (row, clip): (Rect, Rect),
    ) -> f32 {
        let p = &*app.palette;
        let opens = (span.link.as_deref()).is_some_and(|link| app.agent.view.refs.opens(link));
        let color = match span.style {
            _ if opens => p.accent,
            // 打不开的链接和正文一样。
            Style::Link => p.text,
            style => span_color(p, style),
        };
        let font = markdown::font(span.style, size);
        let end = frame.text(font, (x, base), &span.text, color, clip);
        if let Some(link) = &span.link
            && let Some(seen) = visible(Rect::new(x, row.y, end - x, row.h), clip)
        {
            self.refs.push((seen, link.clone()));
        }
        end
    }
}

/// 画一行字时用的：第几段、选区、记到哪里。
struct Pick<'a> {
    entry: usize,
    sel: Option<(ChatPoint, ChatPoint)>,
    /// 搜索条找到的字。
    found: find::Found<'a>,
    drawn: &'a mut Drawn,
}

impl Pick<'_> {
    /// 记下第 `row` 行（矩形 `rect`，字从 `x0` 起，各字右边界 `edges`），有选中的部分先铺上选区
    /// 的底色。
    fn record(
        &mut self,
        app: &App,
        frame: &mut Frame<'_>,
        (row, rect, x0): (usize, Rect, f32),
        edges: Vec<f32>,
        clip: Rect,
    ) {
        for (s, e, current) in self.found.on_row(row as u32) {
            let Some(&right) = edges.get(e - 1) else {
                continue;
            };
            let left = if s == 0 { x0 } else { edges[s - 1] };
            let band = Rect::new(left, rect.y + 1.0, right - left, rect.h - 2.0);
            frame.rect_clipped(band, 2.0, find::mark_color(app, current), clip);
        }
        if let Some((s, e)) = chars_in(self.sel, (self.entry, row), edges.len()) {
            let left = if s == 0 { x0 } else { edges[s - 1] };
            let band = Rect::new(left, rect.y, edges[e - 1] - left, rect.h);
            frame.rect_clipped(band, 2.0, app.palette.selection, clip);
        }
        self.drawn.runs.push(ChatRun {
            entry: self.entry,
            row,
            rect,
            x: x0,
            edges,
        });
    }
}

/// 从 `x` 起一个个量 `spans` 里的字，把右边界追加到 `edges`，返回量到的右端。
fn char_edges(
    frame: &mut Frame<'_>,
    spans: &[Span],
    size: f32,
    mut x: f32,
    edges: &mut Vec<f32>,
) -> f32 {
    let mut buf = [0u8; 4];
    for span in spans {
        let font = markdown::font(span.style, size);
        for c in span.text.chars() {
            x += frame.measure(font, c.encode_utf8(&mut buf));
            edges.push(x);
        }
    }
    x
}

/// 各段排好的行：段的位置 → （段的版本、宽度、行）。
#[derive(Debug, Default)]
pub(crate) struct LayoutCache {
    positions: positions::Positions,
    entries: Vec<Option<(u64, u32, Vec<Row>)>>,
    /// 搜索条里要找的字和各段的命中，见 `find`。
    needle: Vec<char>,
    hits: Vec<Option<find::Hits>>,
}

/// 计划的卡片里文字离边的距离。
const BUBBLE: f32 = 8.0;
/// 提问的气泡里文字离左右边、上下边的距离。
const ASK_PAD: (f32, f32) = (14.0, 9.0);
/// 提问的气泡最多占对话宽度的这么多，左边总留着空，一眼看出是谁说的。
const ASK_SHARE: f32 = 0.85;
/// 每次提问前面比段间距多留的空。
const TURN_GAP: f32 = 14.0;

/// 对话宽 `width` 时，提问的气泡里文字最宽多少。
fn ask_width(width: f32) -> f32 {
    (width * ASK_SHARE - 2.0 * ASK_PAD.0).max(1.0)
}

/// 提问的气泡里文字离上边、下边的距离：代码块的底色会多出一点，挨着边时让开。
fn ask_insets(rows: &[Row]) -> (f32, f32) {
    let inset = |row: Option<&Row>| match row.map(|r| r.kind) {
        Some(RowKind::Code { .. }) => ASK_PAD.1 + 4.0,
        _ => ASK_PAD.1,
    };
    (inset(rows.first()), inset(rows.last()))
}

/// 提问的各行实际占多宽（不超过 `max`）：气泡跟着内容收窄。代码块和分隔线铺满。
fn rows_width(frame: &mut Frame<'_>, rows: &[Row], max: f32) -> f32 {
    let mut edges = Vec::new();
    let widths = rows.iter().map(|row| match row.kind {
        RowKind::Code { .. } | RowKind::Rule => max,
        RowKind::Table { .. } => row.cells.last().map_or(0.0, |c| c.x + c.w),
        _ => char_edges(frame, &row.spans, row.size, row.indent, &mut edges),
    });
    widths.fold(0.0, f32::max).ceil().min(max)
}

/// 一段排好的行：提问和回答按 Markdown，过程说明和出错是纯文字，差异按代码。
fn layout_entry(app: &App, frame: &mut Frame<'_>, entry: &Entry, width: f32) -> Vec<Row> {
    if app.agent.chat.get().fault_hides(entry.revision) {
        return Vec::new();
    }
    let sizes = Sizes {
        text: app.fonts.ui,
        small: app.fonts.ui_small,
    };
    let mut measure = |font: Font, text: &str| frame.measure(font, text);
    let width = if entry.kind == EntryKind::Tool {
        (width - 2. * timeline::INSET).max(1.)
    } else {
        width
    };
    match entry.kind {
        EntryKind::User => markdown::layout(&entry.text, ask_width(width), sizes, &mut measure),
        EntryKind::Agent => markdown::layout(&entry.text, width, sizes, &mut measure),
        EntryKind::Proposal => {
            markdown::layout(&entry.text, width - 2.0 * BUBBLE, sizes, &mut measure)
        }
        EntryKind::Note => {
            markdown::plain(&entry.text, Style::Muted, width, sizes.small, &mut measure)
        }
        EntryKind::Error => {
            markdown::plain(&entry.text, Style::Error, width, sizes.text, &mut measure)
        }
        EntryKind::Tool => match entry.tool.as_deref() {
            Some(tool) if tool.open && !tool.detail.is_empty() && tool.thinking => {
                markdown::plain(&tool.detail, Style::Muted, width, sizes.small, &mut measure)
            }
            Some(tool) if tool.open && !tool.detail.is_empty() && tool.diff => {
                markdown::diff(&tool.detail, width, sizes.small, &mut measure)
            }
            Some(tool) if tool.open && !tool.detail.is_empty() => {
                markdown::output(&tool.detail, width, sizes.small, &mut measure)
            }
            _ => Vec::new(),
        },
    }
}

/// 工具块标题行的高度。
const TOOL_H: f32 = 32.0;

/// 一段的高度（不含段间距）。
fn entry_height(entry: &Entry, rows: &[Row], width: f32) -> f32 {
    let body: f32 = rows.iter().map(|r| r.h).sum();
    let foot = if entry.end.is_some() { FOOT } else { 0.0 };
    foot + match entry.kind {
        EntryKind::User => {
            let (top, bottom) = ask_insets(rows);
            let text = top + body + bottom;
            match pictures::height(entry, width) {
                Some(above) if entry.text.is_empty() => above,
                above => above.unwrap_or(0.0) + text,
            }
        }
        EntryKind::Proposal => body + 2.0 * (BUBBLE - 2.0),
        EntryKind::Tool if rows.is_empty() => TOOL_H,
        EntryKind::Tool => TOOL_H + body + 6.0,
        _ => body,
    }
}

/// 一轮回答末尾那一行（复制、分叉、用时）的高度。
const FOOT: f32 = BUTTON_H + 6.0;

/// 一轮回答末尾的一行：复制和分叉按钮，右边是用时、用量和多久以前。
fn draw_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    (index, entry, fork): (usize, &Entry, bool),
    (x, bottom, width): (f32, f32, f32),
    clip: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let small = Font::ui(app.fonts.ui_small);
    let line = Rect::new(x, bottom - BUTTON_H, width, BUTTON_H);
    let base = (line.y + BUTTON_H / 2.0 + app.fonts.ui_small * 0.36).round();
    let took = entry.took.map(crate::app::agent::chat::took_text);
    let tokens = entry.tokens.map(crate::app::agent::chat::tokens_text);
    let mut ago = None;
    if let Some(at) = entry.end.as_ref().and_then(|end| end.at) {
        let now = crate::app::agent::chat::saved_now();
        ago = Some(crate::app::agent::chat::ago(now, at));
        if line.y < clip.bottom() && line.bottom() > clip.y {
            app.watch_ago(now.saturating_sub(at));
        }
    }
    let p = &*app.palette;
    // 图标的左边和正文对齐。
    let mut button = Rect::new(x - 5.0, line.y, BUTTON_H, BUTTON_H);
    let (mx, my) = app.mouse_position();
    let fork = fork.then_some(ChatHit::ForkAnswer(index));
    for hit in [
        Some(ChatHit::CopyAnswer(index)),
        Some(ChatHit::Aside(index)),
        fork,
    ]
    .into_iter()
    .flatten()
    {
        let ink = if button.contains(mx, my) {
            frame.rounded(button, 5.0, p.hover);
            p.text
        } else {
            p.text_muted
        };
        let center = (button.x + BUTTON_H / 2.0, button.y + BUTTON_H / 2.0);
        if hit == ChatHit::CopyAnswer(index) {
            crate::icons::copy(frame, center, ink, clip);
        } else if hit == ChatHit::Aside(index) {
            crate::icons::chats(frame, center, ink, clip);
        } else {
            crate::icons::branch_small(frame, center, ink, clip);
        }
        hits.push((button, hit));
        button.x += BUTTON_H;
    }
    let at = (button.x + 4.0, base);
    // 放不下时先省掉用量，再省掉用时。
    let said = [vec![&took, &tokens, &ago], vec![&took, &ago], vec![&ago]].map(|parts| {
        let parts: Vec<&str> = parts.into_iter().filter_map(|s| s.as_deref()).collect();
        parts.join(" · ")
    });
    let room = x + width - at.0;
    let fits = said.iter().find(|s| frame.measure(small, s) <= room);
    let said = fits.unwrap_or(&said[2]);
    frame.text(small, at, said, p.text_dim, clip);
}

/// 把 `text` 按 `width` 折行：优先在空格处折，没有空格（中文、长路径）时在字符处折。
pub(super) fn wrap(
    frame: &mut Frame<'_>,
    font: Font,
    text: &str,
    width: f32,
    out: &mut Vec<String>,
) {
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut w = 0.0;
        // 行内最后一个空格之后的位置和到那里的宽度。
        let mut space: Option<(usize, f32)> = None;
        for c in paragraph.chars() {
            let a = frame.advance(font, c);
            if w + a > width && !line.is_empty() {
                match space.take() {
                    Some((at, before)) if at < line.len() => {
                        let rest = line.split_off(at);
                        out.push(std::mem::take(&mut line).trim_end().to_owned());
                        line = rest;
                        w -= before;
                    }
                    _ => {
                        out.push(std::mem::take(&mut line));
                        w = 0.0;
                    }
                }
            }
            line.push(c);
            w += a;
            if c == ' ' {
                space = Some((line.len(), w));
            }
        }
        out.push(line);
    }
}

fn baseline(top: f32, line: f32) -> f32 {
    (top + line * 0.72).round()
}

/// 对话、输入框和各种卡片所在的一栏：`area` 太宽时居中。
fn column(area: Rect) -> Rect {
    let w = area.w.min(COLUMN + 2.0 * PAD);
    Rect::new((area.x + (area.w - w) / 2.0).round(), area.y, w, area.h)
}

/// 浮着的卡片：阴影、细边、底色。
fn popup(app: &App, frame: &mut Frame<'_>, card: Rect) {
    let p = &*app.palette;
    frame.shadow(card, CARD_RADIUS, 18.0, 5.0, p.shadow.alpha(0.18), None);
    frame.rounded(card.inset(-1.0, -1.0), CARD_RADIUS + 1.0, p.popup_border);
    frame.rounded(card, CARD_RADIUS, p.popup_bg);
}

/// 绘制聊天面板。面板在辅助栏的卡片里，标签栏以下都归它。
pub(in crate::view) fn draw_agent_chat(app: &mut App, frame: &mut Frame<'_>) {
    let dock = app.aux_tab_dock(crate::app::AuxTab::Agent);
    let card = app.terminal_dock_card(dock);
    let top = card.y + crate::app::terminal::header_height(card);
    let area = Rect::new(card.x, top, card.w, (card.bottom() - top).max(0.0));
    app.agent.view.area = area;
    app.agent.view.cards = app.agent.chat.get().cards;
    let mut hits = Vec::new();
    if area.w < 60.0 || area.h < 80.0 {
        app.agent.view.hits = hits;
        return;
    }
    let p = app.palette.clone();
    let separator = Rect::new(area.x, area.y + BAR, area.w, 1.0);
    frame.rect_clipped(separator, 0.0, p.separator, area);
    draw_bar(
        app,
        frame,
        Rect::new(area.x, area.y, area.w, BAR),
        &mut hits,
    );

    let col = column(area);
    // 底下的输入框（同 Claude 的样子）：附件标签在框里最上面，接着是文字，最底下一行左边「＋」、
    // 右边发送；Agent、模型、权限模式在框下面。先按宽度折行，框高随行数，最多 `INPUT_ROWS` 行。
    let focused = app.focus == Focus::Agent(AgentFocus::Input);
    let box_w = col.w - 2.0 * PAD;
    let text_w = box_w - 20.0;
    let chips = layout_chips(app, frame, box_w - 16.0);
    let chips_h = chips.height();
    let mut field = std::mem::take(&mut app.agent.view.input);
    let wrap_info = wrap_area_field(
        app,
        frame,
        text_w,
        &mut field,
        focused,
        Font::ui(app.fonts.ui),
    );
    // 面板矮时留出大半给对话。
    let most = (area.h * 0.4 / AREA_LINE).floor().clamp(2.0, INPUT_ROWS);
    let rows = (wrap_info.lines() as f32).clamp(2.0, most);
    let box_h = chips_h + rows * AREA_LINE + 16.0 + TOOLBAR;
    let options = Rect::new(col.x + PAD, area.bottom() - 8.0 - OPTIONS, box_w, OPTIONS);
    let input = Rect::new(col.x + PAD, options.y - 6.0 - box_h, box_w, box_h);
    let shadow = p.shadow.alpha(p.shadow.a * 0.5);
    frame.shadow(input, INPUT_RADIUS, 12.0, 3.0, shadow, None);
    let ring = if focused { p.accent } else { p.popup_border };
    frame.rounded(input.inset(-1.0, -1.0), INPUT_RADIUS + 1.0, ring);
    frame.rounded(input, INPUT_RADIUS, p.editor_bg);
    draw_chips(
        app,
        frame,
        &chips,
        (input.x + 8.0, input.y + 8.0),
        &mut hits,
    );
    let text_area = Rect::new(
        input.x + 10.0,
        input.y + 8.0 + chips_h,
        text_w,
        rows * AREA_LINE,
    );
    let steer = app
        .agent
        .chat
        .get()
        .backend
        .supports(alula_agent::chat::Capability::Steer);
    let placeholder = if let Some(text) = app.suggestion_text() {
        t!("agent-chat-suggestion", text = text)
    } else if app.agent.chat.get().plan_waiting() {
        t!("agent-chat-revise-hint").to_owned()
    } else if app.agent.chat.get().busy() && app.agent.chat.get().questions.is_empty() {
        if steer {
            t!("agent-chat-queue-hint").to_owned()
        } else {
            t!("agent-chat-queue-hint-plain").to_owned()
        }
    } else {
        t!(
            "agent-chat-placeholder",
            agent = app.agent.chat.get().backend.name()
        )
    };
    let caret = frame.within(input, |frame| {
        draw_area_field(
            app,
            frame,
            text_area,
            &mut field,
            &wrap_info,
            focused,
            (Font::ui(app.fonts.ui), &placeholder, None),
        )
    });
    app.agent.view.input = field;
    if focused {
        app.ime.cursor = caret;
    }
    let toolbar = Rect::new(input.x, input.bottom() - TOOLBAR, input.w, TOOLBAR);
    draw_toolbar(app, frame, toolbar, &mut hits);
    draw_options(app, frame, options, &mut hits);
    let mut bottom = input.y - 6.0;
    bottom = draw_actions(app, frame, col, bottom, &mut hits);

    // 状态条：计划、子代理、改动；展开的一项画在它上方。
    let strip_top = status::draw_strip(app, frame, (col, bottom), &mut hits);
    app.agent.view.strip_card = None;
    app.agent.view.background.card = None;
    app.agent.view.subagents.card = None;
    if strip_top < bottom {
        bottom = strip_top - 4.0;
        let strip = app.agent.chat.get().open_strip(app.agent.view.strip);
        let card_bottom = bottom;
        let card_top = match strip {
            Some(crate::app::agent::chat::Strip::Agents) => {
                subagents::draw(app, frame, (col, bottom, area.y + BAR + 8.0), &mut hits)
            }
            Some(crate::app::agent::chat::Strip::Changes) => {
                draw_changes(app, frame, (col, bottom), &mut hits)
            }
            Some(crate::app::agent::chat::Strip::Background) => {
                let top = area.y + BAR + 8.0;
                background::draw(app, frame, (col, bottom, top), &mut hits)
            }
            Some(item) => status::draw_list(app, frame, item, (col, bottom), &mut hits),
            None => card_bottom,
        };
        if card_top < card_bottom {
            app.agent.view.strip_card = Some(Rect::new(
                col.x + PAD,
                card_top,
                col.w - 2.0 * PAD,
                card_bottom - card_top,
            ));
            bottom = card_top - 6.0;
        }
    }

    // 问题卡片。
    let asking = app.agent.chat.get().questions.front().cloned();
    if let Some(asking) = asking {
        bottom = draw_question(app, frame, &asking, (col, bottom), &mut hits) - 6.0;
    }

    // 审批卡片。
    if !matches!(
        app.agent.chat.get().approvals.front().map(|a| &a.what),
        Some(ApprovalKind::Delegation { .. })
    ) {
        app.agent.view.delegation = None;
    }
    let approval = app.agent.chat.get().approvals.front().cloned();
    if let Some(approval) = approval {
        bottom = draw_approval(app, frame, &approval, (col, bottom), &mut hits) - 6.0;
    }

    let top = side::draw(app, frame, (area, separator.bottom()), &mut hits);
    let top = find::draw_find(app, frame, (area, top), &mut hits);
    let transcript = Rect::new(area.x, top, area.w, (bottom - top).max(0.0));
    app.agent.view.transcript = transcript;
    if app.agent.view.media.is_some() {
        media::draw(app, frame, transcript, &mut hits);
    } else {
        draw_transcript(app, frame, transcript, &mut hits);
    }
    // `@文件` 补全盖在输入框上方，点击先算它。
    let mut popup = Vec::new();
    draw_mention(app, frame, (col, input.y - 4.0), &mut popup);
    if !context::draw(app, frame, area, &hits, &mut popup) {
        draw_menu(app, frame, area, &mut popup);
    }
    popup.append(&mut hits);
    app.agent.view.hits = popup;
}

/// 输入框上方的待发消息和当前可用操作。审批和提问优先。
fn draw_actions(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    mut bottom: f32,
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let chat = app.agent.chat.get();
    if !chat.questions.is_empty() || !chat.approvals.is_empty() {
        return bottom;
    }
    // 准备工作树的说明优先；出错诊断卡片已经带上了登录、重试和额度那几行的按钮。
    let fault = chat.fault().filter(|_| chat.setup_state().is_none());
    let steer = chat.backend.supports(alula_agent::chat::Capability::Steer);
    let mut row = |title: &str, buttons: &[(&str, ChatHit, bool)]| {
        if bottom < area.y + BAR + BUTTON_H {
            return;
        }
        let font = Font::ui(app.fonts.ui_small);
        let p = &*app.palette;
        let y = bottom - BUTTON_H;
        let width = area.w - PAD * 2.0;
        let mut right = area.right() - PAD;
        let max = (width - 4.0) / buttons.len() as f32;
        for &(label, hit, primary) in buttons {
            let w = (frame.measure(font, label) + 16.0).min(max);
            let rect = Rect::new(right - w, y, w, BUTTON_H);
            let label = ellipsize(frame, font, label, (w - 16.0).max(0.0));
            let ink = if primary { p.text_on_accent } else { p.text };
            frame.rounded(rect, 5.0, if primary { p.accent } else { p.hover });
            ui_text_small(frame, app, rect.x + 8.0, rect, &label, ink, rect);
            hits.push((rect, hit));
            right = rect.x - 4.0;
        }
        let room = right - area.x - PAD;
        if room > 12.0 && !title.is_empty() {
            let label = ellipsize(frame, font, title, room);
            let rect = Rect::new(area.x + PAD, y, room, BUTTON_H);
            ui_text_small(frame, app, rect.x, rect, &label, p.text_muted, rect);
        }
        bottom = y - 5.0;
    };
    if let Some(state) = chat.setup_state() {
        let skip = (t!("agent-task-setup-skip"), ChatHit::SkipSetup, false);
        match state {
            SetupState::Running => row(t!("agent-task-setup-running"), &[skip]),
            SetupState::Stuck => row(
                "",
                &[
                    (t!("agent-chat-retry"), ChatHit::RetrySetup, true),
                    skip,
                    (t!("agent-task-menu-remove"), ChatHit::RemoveTask, false),
                ],
            ),
        }
    } else if fault.is_some() {
    } else if chat.login_required {
        row(
            "",
            &[
                (t!("agent-chat-retry"), ChatHit::RetryOpen, true),
                (t!("agent-acp-login"), ChatHit::Login, false),
            ],
        );
    } else if chat.flow.failed {
        row(
            "",
            &[
                (t!("agent-chat-retry"), ChatHit::RetryOpen, true),
                (t!("agent-chat-start-new"), ChatHit::FreshSession, false),
            ],
        );
    } else if chat.can_use_proposal() {
        // Codex 换到「自动」执行，Antigravity 换回「默认」。
        let execute = if chat.dynamic_options() {
            t!("agent-chat-execute-default")
        } else {
            t!("agent-chat-execute")
        };
        row(
            t!("agent-chat-proposal"),
            &[
                (execute, ChatHit::ExecutePlan, true),
                (t!("agent-chat-revise"), ChatHit::RevisePlan, false),
            ],
        );
    } else if let Some(limit) = chat.limit_hit().filter(|_| !chat.busy()) {
        // 额度用完了：左边写多久后重置，右边勾「重置后自动继续」。
        let auto = chat.auto_resume_at();
        let now = crate::app::agent::chat::saved_now();
        let text = crate::app::agent::chat::limit_row_text(limit, auto, now);
        let label = format!(
            "{} {}",
            if auto.is_some() { "☑" } else { "☐" },
            t!("agent-limit-auto")
        );
        row(&text, &[(&label, ChatHit::AutoResume, false)]);
    } else if chat.busy() && !app.agent.view.input.text().trim().is_empty() {
        let mut buttons = Vec::new();
        if steer {
            buttons.push((t!("agent-chat-steer"), ChatHit::Steer, true));
        }
        buttons.push((t!("agent-chat-queue"), ChatHit::Queue, !steer));
        row("", &buttons);
    }
    if let Some(text) = chat.summary_progress() {
        let cancel = t!("agent-chat-summary-cancel");
        row(&text, &[(cancel, ChatHit::CancelSummary, false)]);
    }
    if let Some(text) = chat.flow.next_label() {
        let mut buttons = vec![(t!("agent-chat-remove-next"), ChatHit::RemoveNext, false)];
        if chat.can_steer_next() {
            buttons.push((t!("agent-chat-steer"), ChatHit::SteerNext, true));
        } else if !chat.busy() && chat.flow.can_resume() {
            buttons.push((t!("agent-chat-send-next"), ChatHit::SendNext, true));
        }
        row(&text, &buttons);
    }
    match fault {
        Some(fault) => fault::draw(app, frame, fault, (area, bottom), hits),
        None => bottom,
    }
}

/// 顶栏：会话的标题（名字或第一个问题），点了改名；右边是搜索、找会话、新会话和「更多」。
fn draw_bar(app: &App, frame: &mut Frame<'_>, bar: Rect, hits: &mut Vec<(Rect, ChatHit)>) {
    let p = &*app.palette;
    let chat = app.agent.chat.get();
    let y = bar.y + (bar.h - BUTTON_H) / 2.0;
    let mut right = bar.right() - PAD + 4.0;
    let more = (!chat.more_actions().is_empty()).then_some(ChatHit::Menu(MenuKind::More));
    let tools = [
        ChatHit::New,
        ChatHit::History,
        ChatHit::Find,
        ChatHit::Media,
    ];
    let pulls = app.chat_pulls();
    for hit in (more.into_iter().chain(tools)).chain(pulls.map(|_| ChatHit::Pulls)) {
        let rect = Rect::new(right - BUTTON_H, y, BUTTON_H, BUTTON_H);
        let open = match hit {
            ChatHit::Menu(kind) => (app.agent.view.menu.as_ref()).is_some_and(|m| m.kind == kind),
            ChatHit::Find => app.agent.view.find.is_some(),
            ChatHit::Media => app.agent.view.media.is_some(),
            _ => false,
        };
        if open {
            frame.rounded(rect, 5.0, p.hover);
        } else {
            hover_fill(app, frame, rect);
        }
        let center = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        match hit {
            ChatHit::New => crate::icons::plus(frame, center, 12.0, p.text_muted, bar),
            ChatHit::Media => media::icon(app, frame, center, bar),
            ChatHit::History => crate::icons::history(frame, center, p.text_muted, bar),
            ChatHit::Find => crate::icons::search(frame, center, 1.0, p.text_muted, bar),
            ChatHit::Pulls => super::agent_pulls::bar_icon(app, frame, pulls, center, bar),
            _ => crate::icons::more(frame, center, p.text_muted, bar),
        }
        hits.push((rect, hit));
        right = rect.x - 2.0;
    }
    right = workspace::button(app, frame, bar, right, hits);
    if let Some(hit) = lead_badge(&chat) {
        let font = Font::ui(app.fonts.ui_small);
        let label = if hit == ChatHit::Lead {
            let full = t!("agent-lead-badge");
            if right - bar.x - PAD - frame.measure(font, full) - 16. >= app.fonts.ui_small * 7. {
                full
            } else {
                alula_agent::chat::Backend::Codex.name()
            }
        } else {
            t!("agent-lead-back")
        };
        let w = (frame.measure(font, label) + 12.).min((right - bar.x - PAD).max(0.));
        let rect = Rect::new(right - w, y, w, BUTTON_H);
        frame.rounded(rect, 5., p.hover);
        ui_text_small(frame, app, rect.x + 6., rect, label, p.accent, rect);
        hits.push((rect, hit));
        right = rect.x - 4.;
    }
    let title = chat
        .title()
        .unwrap_or_else(|| t!("agent-chat-title-new").to_owned());
    let font = Font::ui(app.fonts.ui_small).bold();
    let room = (right - bar.x - PAD - 4.0).max(0.0);
    let title = ellipsize(frame, font, &title, room);
    let width = frame.measure(font, &title);
    if chat.can_rename() {
        let button = Rect::new(bar.x + PAD - 4.0, y, width + 8.0, BUTTON_H);
        hover_fill(app, frame, button);
        hits.push((button, ChatHit::Title));
    }
    let base = (bar.y + bar.h / 2.0 + app.fonts.ui_small * 0.36).round();
    frame.text(font, (bar.x + PAD, base), &title, p.text, bar);
}

/// 输入框最底下一行的高度。
const TOOLBAR: f32 = 32.0;
/// 输入框下面选项一行的高度。
const OPTIONS: f32 = 26.0;
/// 输入框的圆角。
const INPUT_RADIUS: f32 = 14.0;
/// 菜单和卡片的圆角。
const CARD_RADIUS: f32 = 10.0;

/// 输入框最底下一行：左边「＋」（添加附件、斜杠命令……），右边发送（回答中是停止）。
fn draw_toolbar(app: &App, frame: &mut Frame<'_>, bar: Rect, hits: &mut Vec<(Rect, ChatHit)>) {
    let p = &*app.palette;
    let chat = app.agent.chat.get();
    let h = 26.0;
    let y = bar.y + (bar.h - h) / 2.0 - 2.0;

    // 左边：「＋」菜单。
    let add = Rect::new(bar.x + 6.0, y, h, h);
    let kind = MenuKind::Add;
    if app.agent.view.menu.as_ref().is_some_and(|m| m.kind == kind) {
        frame.rounded(add, h / 2.0, p.hover);
    } else {
        let (mx, my) = app.mouse_position();
        if add.contains(mx, my) {
            frame.rounded(add, h / 2.0, p.hover);
        }
    }
    let center = (add.x + h / 2.0, add.y + h / 2.0);
    crate::icons::plus(frame, center, 12.0, p.text_muted, bar);
    hits.push((add, ChatHit::Menu(kind)));

    // 右边：发送或停止。
    let send = Rect::new(bar.right() - 8.0 - h, y, h, h);
    let busy = chat.busy();
    let ready = busy || !app.agent.view.input.text().trim().is_empty();
    let fill = match (busy, ready) {
        (true, _) => p.text,
        (false, true) => p.accent,
        (false, false) => p.hover,
    };
    frame.rounded(send, 8.0, fill);
    let center = (send.x + h / 2.0, send.y + h / 2.0);
    if busy {
        frame.rounded(
            Rect::new(center.0 - 4.0, center.1 - 4.0, 8.0, 8.0),
            1.5,
            p.editor_bg,
        );
    } else {
        let ink = if ready { p.text_on_accent } else { p.text_dim };
        crate::icons::stroke(frame, crate::icons::Icon::ArrowUp, center, ink, bar);
    }
    hits.push((send, ChatHit::Send));
}

/// 输入框下面一行按钮的疏密。
#[derive(Clone, Copy)]
struct Spacing {
    /// 按钮两端到内容的距离。
    pad: f32,
    /// 文字到箭头的距离。
    arrow: f32,
    /// 按钮之间的距离。
    gap: f32,
}

impl Spacing {
    const ROOMY: Self = Self {
        pad: 8.0,
        arrow: 6.0,
        gap: 6.0,
    };
    /// 面板窄时先收紧间距，再截短文字。
    const TIGHT: Self = Self {
        pad: 5.0,
        arrow: 3.0,
        gap: 2.0,
    };

    /// 下拉按钮除文字和图标外占多宽。
    fn dropdown(self) -> f32 {
        self.pad * 2.0 + self.arrow + OPTION_ARROW
    }
}

/// 下拉按钮箭头的宽度。
const OPTION_ARROW: f32 = 7.0;

/// 输入框下面一行：左边是工作位置或上下文用量，右边是 Agent、模型（含思考强度）、权限模式
/// 三个下拉，放不下的截短。
fn draw_options(app: &App, frame: &mut Frame<'_>, bar: Rect, hits: &mut Vec<(Rect, ChatHit)>) {
    let p = &*app.palette;
    let chat = app.agent.chat.get();
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let (y, h) = (bar.y, bar.h);
    let base = (y + h / 2.0 + size * 0.36).round();
    let mode = chat
        .session_mode_label()
        .unwrap_or_else(|| mode_label(chat.mode().as_deref()));
    let buttons = [
        (MenuKind::Agent, chat.backend.name().to_owned()),
        (MenuKind::Model, chat.model_button()),
        (MenuKind::Mode, mode),
    ];
    let place = app.agent_task_place_shown().then(|| {
        if app.workspace_selected() {
            t!("agent-task-place-worktree")
        } else {
            t!("agent-task-place-here")
        }
    });
    // 先按宽松的间距量一遍，整行放不下就收紧。左边始终给用量留位置，免得它出现时右边的按钮挪动。
    let roomy = Spacing::ROOMY;
    let mut need = AGENT_ICON;
    for (_, label) in buttons.iter().filter(|(kind, _)| chat.offers(*kind)) {
        need += frame.measure(small, label).min(OPTION_TEXT) + roomy.dropdown() + roomy.gap;
    }
    need += match place {
        Some(label) => frame.measure(small, label) + roomy.dropdown(),
        None => frame.measure(small, "100%") + roomy.pad * 2.0,
    };
    let space = if need <= bar.w { roomy } else { Spacing::TIGHT };
    // 总宽放不下时每个最多分到一样宽。
    let share = ((bar.w - 2.0 * space.gap - AGENT_ICON) / 3.0 - space.dropdown()).max(24.0);
    let labels: Vec<(MenuKind, String, f32)> = buttons
        .into_iter()
        .filter(|(kind, _)| chat.offers(*kind))
        .map(|(kind, label)| {
            let label = ellipsize(frame, small, &label, share.min(OPTION_TEXT));
            let icon = if kind == MenuKind::Agent {
                AGENT_ICON
            } else {
                0.0
            };
            let w = frame.measure(small, &label) + space.dropdown() + icon;
            (kind, label, w)
        })
        .collect();
    let gaps = labels.len().saturating_sub(1) as f32 * space.gap;
    let total = labels.iter().map(|(_, _, w)| w).sum::<f32>() + gaps;
    let mut x = (bar.right() - total).max(bar.x);
    // 左边：在当前目录还是新工作树里做（见 `tasks::new`），只在会话还没开始时有。
    let mut left = bar.x;
    if let Some(label) = place {
        let worktree = app.workspace_selected();
        let room = (x - bar.x - space.dropdown() - space.gap).max(0.0);
        let label = ellipsize(frame, small, label, room);
        let w = frame.measure(small, &label) + space.dropdown();
        if w <= x - bar.x {
            let rect = Rect::new(bar.x, y, w, h);
            let open = (app.agent.view.menu.as_ref()).is_some_and(|m| m.kind == MenuKind::Place);
            if open {
                frame.rounded(rect, 5.0, p.hover);
            } else {
                hover_fill(app, frame, rect);
            }
            let ink = if worktree { p.accent } else { p.text_muted };
            frame.text(small, (rect.x + space.pad, base), &label, ink, bar);
            let arrow = (rect.right() - space.pad - OPTION_ARROW / 2.0, y + h / 2.0);
            let direction = if open {
                crate::icons::Direction::Up
            } else {
                crate::icons::Direction::Down
            };
            crate::icons::chevron(frame, arrow, OPTION_ARROW, direction, p.text_dim, bar);
            hits.push((rect, ChatHit::Menu(MenuKind::Place)));
            left = rect.right() + space.gap;
        }
    }
    let room = Rect::new(left, y, x - space.gap - left, h);
    context::button(app, frame, room, space.pad, hits);
    for (kind, label, w) in labels {
        let rect = Rect::new(x, y, w, h);
        let open = app.agent.view.menu.as_ref().is_some_and(|m| m.kind == kind);
        if open {
            frame.rounded(rect, 5.0, p.hover);
        } else {
            hover_fill(app, frame, rect);
        }
        let ink = if kind == MenuKind::Mode && chat.mode().as_deref().is_some_and(is_open_mode) {
            p.warning
        } else {
            p.text_muted
        };
        let mut left = x + space.pad;
        if kind == MenuKind::Agent {
            let center = (left + 6.5, y + h / 2.0);
            crate::icons::agent(frame, chat.backend, center, 13.0, p.text, bar);
            left += AGENT_ICON;
        }
        frame.text(small, (left, base), &label, ink, bar);
        let arrow = (rect.right() - space.pad - OPTION_ARROW / 2.0, y + h / 2.0);
        let direction = if open {
            crate::icons::Direction::Up
        } else {
            crate::icons::Direction::Down
        };
        crate::icons::chevron(frame, arrow, OPTION_ARROW, direction, p.text_dim, bar);
        hits.push((rect, ChatHit::Menu(kind)));
        x = rect.right() + space.gap;
    }
}

/// 输入框下面每个下拉的文字最多多宽。
const OPTION_TEXT: f32 = 180.0;
/// 输入框下面 Agent 名字前的图标连同间隔占多宽。
const AGENT_ICON: f32 = 18.0;

/// 不用审批就能动手的权限模式：工具条上用醒目的颜色。
fn is_open_mode(mode: &str) -> bool {
    matches!(mode, "bypassPermissions" | "full-access")
}

/// 开着的下拉菜单：在按钮上方弹出，每项名字、说明，选中的打勾；有二级菜单时在旁边再弹一张。
fn draw_menu(app: &App, frame: &mut Frame<'_>, area: Rect, hits: &mut Vec<(Rect, ChatHit)>) {
    let Some(menu) = &app.agent.view.menu else {
        return;
    };
    let card = menu_card(app, frame, menu, area, None);
    let mut own = Vec::new();
    draw_menu_items(app, frame, menu, card, ChatHit::Pick, &mut own);
    // 菜单底下的东西点不到；各项先于整张卡片。
    own.push((card, ChatHit::Menu(menu.kind)));
    if let Some(sub) = &menu.sub {
        let sub_card = menu_card(app, frame, sub, area, Some(card));
        let mut sub_hits = Vec::new();
        draw_menu_items(app, frame, sub, sub_card, ChatHit::SubPick, &mut sub_hits);
        sub_hits.push((sub_card, ChatHit::Menu(menu.kind)));
        sub_hits.append(&mut own);
        own = sub_hits;
    }
    hits.splice(0..0, own);
}

/// 分隔线占的高度。
const SEP_H: f32 = 9.0;
/// 菜单底下说明的高度。
const NOTE_H: f32 = 24.0;

/// 菜单里一行的高度：有说明的两行字。
fn menu_row_h(item: &MenuItem) -> f32 {
    if item.detail.is_empty() { 28.0 } else { 40.0 }
}

/// 菜单 `menu` 里最长的一行要多宽。
fn menu_width(app: &App, frame: &mut Frame<'_>, menu: &ChatMenu) -> f32 {
    let small = Font::ui(app.fonts.ui_small);
    let mut width = frame
        .measure(small, &menu.empty)
        .max(frame.measure(small, &menu.note));
    for item in &menu.items {
        let font = if item.checked { small.bold() } else { small };
        let mut text = frame.measure(font, &item.label);
        if !item.value.is_empty() {
            text += frame.measure(small, &item.value) + 16.0;
        }
        text = text.max(frame.measure(small, &item.detail));
        // 图标，以及右边的打勾或 ›。
        text += if item.icon.is_some() { 24.0 } else { 0.0 };
        width = width.max(text + 20.0);
    }
    let shield = menu.kind == MenuKind::Model && app.can_check_models();
    (width + if shield { 56.0 } else { 30.0 }).ceil()
}

/// 画出菜单 `menu` 的卡片底，返回卡片的位置。`beside` 是它的上一级菜单：二级菜单贴在它旁边
/// （右边放不下就放左边），和弹出它的那一行对齐。
fn menu_card(
    app: &App,
    frame: &mut Frame<'_>,
    menu: &ChatMenu,
    area: Rect,
    beside: Option<Rect>,
) -> Rect {
    // 没有项时一行「正在加载」。
    let first = menu.items.first().map_or(28.0, menu_row_h);
    let rows: f32 = menu.items.iter().map(menu_row_h).sum();
    let natural = menu_width(app, frame, menu);
    let seps = menu.items.iter().filter(|i| i.separator).count() as f32;
    let note = if menu.note.is_empty() { 0.0 } else { NOTE_H };
    let checks = menu.kind == MenuKind::Model && app.can_check_models();
    let full = rows.max(first) + seps * SEP_H + note + 8.0 + if checks { 32.0 } else { 0.0 };
    let card = match beside {
        None => {
            let above = menu.anchor.y - 4.0 - area.y - 4.0;
            let below = area.bottom() - menu.anchor.bottom() - 8.0;
            let limit = if menu.kind == MenuKind::Fingerprint {
                420.0
            } else {
                300.0
            };
            let w = natural.clamp(180.0, limit).min(area.w - 2.0 * PAD);
            let w = w.max(menu.anchor.w);
            let x = menu.anchor.x.min(area.right() - PAD - w).max(area.x + PAD);
            // 上方放不下、下方更宽敞时（顶栏的菜单）往下弹。
            if full > above && below > above {
                let h = full.min(below.max(first + 8.0));
                Rect::new(x, menu.anchor.bottom() + 4.0, w, h)
            } else {
                let h = full.min(above.max(first + 8.0));
                Rect::new(x, menu.anchor.y - 4.0 - h, w, h)
            }
        }
        Some(parent) => {
            let w = natural.clamp(140.0, 260.0).min(area.w - 2.0 * PAD);
            let right = parent.right() + 4.0;
            let x = if right + w <= area.right() - 2.0 {
                right
            } else {
                (parent.x - 4.0 - w).max(area.x + 2.0)
            };
            let h = full.min(area.h - 8.0);
            // 两边都放不下时盖住上一级的一部分：让开弹出它的那一行。
            let covers = x < parent.right() && x + w > parent.x;
            let top = if covers {
                menu.anchor.bottom() + 2.0
            } else {
                menu.anchor.y - 4.0
            };
            // 下面放得下就往下排，否则往上。
            let y = if top + h <= area.bottom() - 4.0 {
                top
            } else if covers {
                (menu.anchor.y - 2.0 - h).max(area.y + 4.0)
            } else {
                (menu.anchor.bottom() + 4.0 - h).max(area.y + 4.0)
            };
            Rect::new(x, y, w, h)
        }
    };
    popup(app, frame, card);
    card
}

/// 画菜单 `menu` 的各项，放进卡片 `card`；点第几项是 `pick(index)`。
fn draw_menu_items(
    app: &App,
    frame: &mut Frame<'_>,
    menu: &ChatMenu,
    card: Rect,
    pick: fn(usize) -> ChatHit,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    if menu.items.is_empty() {
        let base = (card.y + 4.0 + 14.0 + size * 0.36).round();
        frame.text(small, (card.x + 12.0, base), &menu.empty, p.text_dim, card);
        return;
    }
    let open_sub = menu.sub.is_some();
    let (mx, my) = app.mouse_position();
    // 底下的说明占最后一行。
    let bottom = if menu.note.is_empty() {
        card.bottom() - 4.0
    } else {
        let line = card.bottom() - 4.0 - NOTE_H;
        frame.rect(
            Rect::new(card.x + 8.0, line.round(), card.w - 16.0, 1.0),
            p.border,
        );
        let base = (line + NOTE_H / 2.0 + size * 0.36).round();
        let note = ellipsize(frame, small, &menu.note, card.w - 20.0);
        frame.text(small, (card.x + 12.0, base), &note, p.text_dim, card);
        line
    };
    let checks = menu.kind == MenuKind::Model && app.can_check_models();
    let bottom = if checks {
        let footer = Rect::new(card.x + 4.0, bottom - 30.0, card.w - 8.0, 30.0);
        hover_fill(app, frame, footer);
        frame.rect(
            Rect::new(card.x + 8.0, footer.y - 1.0, card.w - 16.0, 1.0),
            p.border,
        );
        crate::icons::stroke(
            frame,
            crate::icons::Icon::ShieldCheck,
            (footer.x + 16.0, footer.y + 15.0),
            p.accent,
            card,
        );
        frame.text(
            small,
            (footer.x + 31.0, footer.y + 15.0 + size * 0.36),
            &app.check_tip(None),
            p.accent,
            card,
        );
        hits.push((footer, ChatHit::CheckModel(None)));
        footer.y - 2.0
    } else {
        bottom
    };
    let mut y = card.y + 4.0;
    for (index, item) in menu.items.iter().enumerate() {
        let keyed = menu.cursor == Some(index);
        if item.separator {
            let line = (y + SEP_H / 2.0).round();
            frame.rect(Rect::new(card.x + 8.0, line, card.w - 16.0, 1.0), p.border);
            y += SEP_H;
        }
        let row_h = menu_row_h(item);
        if y + row_h > bottom + 0.5 {
            break;
        }
        let row = Rect::new(card.x + 4.0, y, card.w - 8.0, row_h);
        y += row_h;
        if !item.disabled && (row.contains(mx, my) || keyed || (item.submenu && open_sub)) {
            frame.rounded(row, 6.0, p.hover);
        }
        let (name_base, detail_base) = if item.detail.is_empty() {
            ((row.y + row.h / 2.0 + size * 0.36).round(), 0.0)
        } else {
            ((row.y + 16.0).round(), (row.y + 32.0).round())
        };
        // 右边：现值和 ›，或者打勾。
        let mut right = row.right() - 8.0;
        if item.submenu {
            let center = (right - 4.0, row.y + row.h / 2.0);
            let arrow = crate::icons::Direction::Right;
            crate::icons::chevron(frame, center, 7.0, arrow, p.text_dim, card);
            right -= 14.0;
            if !item.value.is_empty() {
                let w = frame.measure(small, &item.value);
                frame.text(
                    small,
                    (right - w, name_base),
                    &item.value,
                    p.text_muted,
                    card,
                );
                right -= w + 8.0;
            }
        } else if item.checked {
            let center = (right - 6.0, row.y + row.h / 2.0);
            crate::icons::check(frame, center, 12.0, p.accent, card);
            right -= 18.0;
        }
        if checks && !item.submenu {
            let button = Rect::new(row.right() - 54.0, row.y, 28.0, row.h);
            right = button.x;
            let hovered = button.contains(mx, my);
            if row.contains(mx, my) || keyed {
                crate::icons::draw(
                    frame,
                    crate::icons::Icon::ShieldCheck,
                    (button.x + 14.0, button.y + button.h / 2.0),
                    16.0,
                    1.5,
                    if hovered { p.accent } else { p.text_muted },
                    card,
                );
            }
            hits.push((button, ChatHit::CheckModel(Some(index))));
        }
        let left = row.x + 10.0 + if item.icon.is_some() { 24.0 } else { 0.0 };
        if let Some(backend) = item.icon {
            let center = (row.x + 18.0, row.y + row.h / 2.0);
            crate::icons::agent(frame, backend, center, 15.0, p.text, card);
        }
        let text_w = (right - left).max(0.0);
        let name = ellipsize(frame, small, &item.label, text_w);
        let font = if item.checked { small.bold() } else { small };
        frame.text(
            font,
            (left, name_base),
            &name,
            if item.disabled { p.text_dim } else { p.text },
            card,
        );
        if !item.detail.is_empty() {
            let detail = ellipsize(frame, small, &item.detail, text_w);
            frame.text(small, (left, detail_base), &detail, p.text_dim, card);
        }
        if !item.disabled {
            hits.push((row, pick(index)));
        }
    }
}

/// 鼠标在按钮上时铺浅色底。
fn hover_fill(app: &App, frame: &mut Frame<'_>, rect: Rect) {
    let (mx, my) = app.mouse_position();
    if rect.contains(mx, my) {
        frame.rounded(rect, 5.0, app.palette.hover);
    }
}

/// 审批卡片：要做的事、原因、差异的开头，右下角「允许」「拒绝」。返回卡片的上边。
fn draw_approval(
    app: &mut App,
    frame: &mut Frame<'_>,
    approval: &Approval,
    (area, bottom): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let what = &approval.what;
    let p = &*app.palette;
    let width = area.w - 2.0 * PAD - 20.0;
    let font = Font::ui(app.fonts.ui_small);
    let mut lines = Vec::new();
    let more = app.agent.chat.get().approvals.len();
    // 记录里可用短命令，审批时必须能看到完整命令，包括末尾的参数。
    let mut head = match what {
        ApprovalKind::Command { command, .. } => {
            t!("agent-chat-ask-command", command = command.as_str())
        }
        ApprovalKind::Delegation { .. } => String::new(),
        _ => approval_text(what),
    };
    if more > 1 {
        head.push_str(&format!("（1/{more}）"));
    }
    wrap(frame, font, &head, width, &mut lines);
    let reason = match what {
        ApprovalKind::Permissions { reason, .. }
        | ApprovalKind::Command { reason, .. }
        | ApprovalKind::Files { reason, .. } => reason.as_deref(),
        ApprovalKind::Delegation { .. }
        | ApprovalKind::Tool { .. }
        | ApprovalKind::Setup { .. }
        | ApprovalKind::Plan => None,
    };
    let mut detail = Vec::new();
    if let Some(reason) = reason {
        wrap(frame, font, reason, width, &mut detail);
    }
    if let ApprovalKind::Files { changes, .. } = what {
        let diff: Vec<&str> = changes
            .iter()
            .flat_map(|c| c.diff.lines())
            .take(6)
            .collect();
        for line in diff {
            detail.push(line.to_owned());
        }
    }
    // 选项依服务端的顺序排列；窄面板里放不下时，按钮另起一行。
    let mut buttons = Vec::new();
    let left = area.x + PAD + 8.0;
    let edge = area.right() - PAD - 8.0;
    let mut right = edge;
    let mut by = bottom - 8.0 - BUTTON_H;
    for &decision in approval.decisions.iter().rev() {
        let plan = *what == ApprovalKind::Plan;
        let label = match decision {
            Decision::AllowAndRemember if plan => t!("agent-chat-plan-auto"),
            Decision::Allow if plan => t!("agent-chat-plan-ask"),
            Decision::Deny if plan => t!("agent-chat-plan-revise"),
            Decision::Allow => t!("agent-chat-allow"),
            Decision::AllowAndRemember => match approval.remember {
                Remember::No => continue,
                Remember::Session => t!("agent-chat-allow-session"),
                Remember::Always => t!("agent-chat-allow-always"),
            },
            Decision::Deny => t!("agent-chat-deny"),
            Decision::Cancel => t!("agent-chat-cancel-turn"),
        };
        let w = frame.measure(font, label) + 20.0;
        if right - w < left && right < edge {
            right = edge;
            by -= BUTTON_H + 6.0;
        }
        if right - w >= left {
            buttons.push((label, decision, Rect::new(right - w, by, w, BUTTON_H)));
            right -= w + 6.0;
        }
    }
    let mut title_lines = 0..0;
    let mut warnings = usize::MAX;
    let mut scrollable = false;
    let mut task_height = 0.;
    if let ApprovalKind::Delegation {
        title,
        text,
        folder,
        worktree,
        ..
    } = what
    {
        lines.clear();
        let new = approval.remember == Remember::Session;
        let heading = if new {
            t!("agent-lead-new")
        } else {
            t!("agent-lead-again")
        };
        wrap(frame, font, heading, width, &mut lines);
        let start = lines.len();
        wrap(frame, font.bold(), title, width, &mut lines);
        title_lines = start..lines.len();
        if new {
            wrap(
                frame,
                font,
                if *worktree {
                    t!("agent-task-place-worktree")
                } else {
                    t!("agent-task-place-here")
                },
                width,
                &mut lines,
            );
        }
        wrap(frame, font, folder, width, &mut lines);
        wrap(frame, font, t!("agent-lead-auto"), width, &mut lines);
        warnings = lines.len();
        if !new {
            wrap(
                frame,
                font,
                app.agent.chat.get().rework_reason(&approval.id),
                width,
                &mut lines,
            );
        }
        if *worktree && new {
            wrap(frame, font, t!("agent-lead-snapshot"), width, &mut lines);
        } else if !*worktree && app.delegation_dirty() {
            wrap(frame, font, t!("agent-lead-dirty"), width, &mut lines);
        }
        wrap(frame, font, text, width, &mut detail);
        // 长说明给上文留四成空间。小面板优先保留三行正文和全部按钮。
        let room = bottom - area.y - BAR;
        let fixed = bottom - by + 14. + lines.len() as f32 * SMALL_LINE + 2. * GAP;
        let minimum = detail.len().min(3) as f32 * SMALL_LINE;
        let budget = (room * 0.6 - fixed).max(minimum).min(room - GAP - fixed);
        task_height = (budget / SMALL_LINE).floor().min(detail.len() as f32) * SMALL_LINE;
        scrollable = task_height >= minimum;
    }
    let mut text_h = (lines.len() + detail.len()) as f32 * SMALL_LINE;
    let buttons_h = bottom - by + 14.0;
    // 卡片顶部超出可见区域时，不能让用户只看见一部分权限就点允许。
    if scrollable {
        text_h = lines.len() as f32 * SMALL_LINE + task_height + 2. * GAP;
    } else if matches!(what, ApprovalKind::Delegation { .. })
        || bottom - text_h - buttons_h < area.y + BAR
    {
        buttons.retain(|(_, d, _)| matches!(d, Decision::Deny | Decision::Cancel));
        lines.clear();
        detail.clear();
        wrap(
            frame,
            font,
            t!("agent-chat-approval-unsupported"),
            width,
            &mut lines,
        );
        text_h = lines.len() as f32 * SMALL_LINE;
    }
    let h = text_h + buttons_h;
    let card = Rect::new(area.x + PAD, bottom - h, area.w - 2.0 * PAD, h);
    frame.rounded(card.inset(-1.0, -1.0), CARD_RADIUS + 1.0, p.warning);
    frame.rounded(card, CARD_RADIUS, p.popup_bg);
    let mut y = card.y + 8.0;
    let x = card.x + 10.0;
    for (index, line) in lines.iter().enumerate() {
        let (face, ink) = if !scrollable {
            (font, p.text)
        } else if index < title_lines.start {
            (font, p.accent)
        } else if title_lines.contains(&index) {
            (font.bold(), p.text)
        } else if index >= warnings {
            (font, p.warning)
        } else {
            (font, p.text_muted)
        };
        frame.text(face, (x, baseline(y, SMALL_LINE)), line, ink, card);
        y += SMALL_LINE;
    }
    if scrollable {
        frame.rect(Rect::new(x, y + GAP, width, 1.), p.separator);
        y += 2. * GAP;
        let body = Rect::new(x, y, width, task_height);
        let total = detail.len() as f32 * SMALL_LINE;
        let max = (total - body.h).max(0.);
        let offset = app
            .agent
            .view
            .delegation
            .as_ref()
            .filter(|d| d.id == approval.id)
            .map_or(0., |d| d.offset.min(max));
        app.agent.view.delegation = Some(DelegationScroll {
            id: approval.id.clone(),
            card,
            max,
            offset,
        });
        let first = (offset / SMALL_LINE) as usize;
        for (i, line) in detail.iter().enumerate().skip(first) {
            let top = y + i as f32 * SMALL_LINE - offset;
            if top >= body.bottom() {
                break;
            }
            frame.text(font, (x, baseline(top, SMALL_LINE)), line, p.text, body);
        }
        if max > 0. {
            let h = (body.h * body.h / total).max(12.);
            frame.rounded(
                Rect::new(card.right() - 6., y + (body.h - h) * offset / max, 3., h),
                1.5,
                p.text_dim,
            );
        }
    } else {
        app.agent.view.delegation =
            matches!(what, ApprovalKind::Delegation { .. }).then(|| DelegationScroll {
                id: approval.id.clone(),
                card,
                max: 0.,
                offset: 0.,
            });
        for line in &detail {
            let ink = diff_ink(p, line).unwrap_or(p.text_muted);
            frame.text(font, (x, baseline(y, SMALL_LINE)), line, ink, card);
            y += SMALL_LINE;
        }
    }
    for (label, decision, rect) in buttons {
        // 计划的第一种方式是推荐的。
        let primary = match what {
            ApprovalKind::Plan => decision == Decision::AllowAndRemember,
            _ => decision == Decision::Allow,
        };
        if primary {
            frame.rounded(rect, 5.0, p.accent);
        } else {
            frame.rounded(rect, 5.0, p.hover);
        }
        let ink = if primary { p.text_on_accent } else { p.text };
        ui_text_small(frame, app, rect.x + 10.0, rect, label, ink, card);
        hits.push((rect, ChatHit::Approve(decision)));
    }
    card.y
}

/// 问题的一个答案一行（有说明时两行）的高度。
const OPTION_H: f32 = 22.0;

/// 问题卡片：谁问的（第几个问题）、问题、各个答案；能自己写答案时提示用输入框。单选点答案就答了，
/// 多选勾好后点「确定」。返回卡片的上边。
fn draw_question(
    app: &App,
    frame: &mut Frame<'_>,
    asking: &crate::app::agent::chat::Asking,
    (area, bottom): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let Some(item) = asking.item() else {
        return bottom + 6.0;
    };
    let p = &*app.palette;
    let width = area.w - 2.0 * PAD - 20.0;
    let small = Font::ui(app.fonts.ui_small);
    let text = Font::ui(app.fonts.ui);
    let line = (app.fonts.ui * 1.5).round();

    let mut head = t!(
        "agent-chat-asks",
        agent = app.agent.chat.get().backend.name()
    );
    let count = asking.question.items.len();
    if count > 1 {
        head.push_str(&format!("（{}/{count}）", asking.step + 1));
    }
    if !item.header.is_empty() {
        head.push_str(" · ");
        head.push_str(&item.header);
    }
    let mut question = Vec::new();
    wrap(frame, text, &item.question, width, &mut question);
    let option_h = |o: &alula_agent::chat::QuestionOption| {
        if o.description.is_empty() {
            OPTION_H
        } else {
            OPTION_H + SMALL_LINE - 4.0
        }
    };
    let options_h: f32 = item.options.iter().map(option_h).sum();
    let mut hint = Vec::new();
    if item.other {
        wrap(
            frame,
            small,
            t!("agent-chat-question-hint"),
            width,
            &mut hint,
        );
    }
    let h = 8.0
        + SMALL_LINE
        + question.len() as f32 * line
        + 4.0
        + options_h
        + hint.len() as f32 * SMALL_LINE
        + 8.0
        + BUTTON_H
        + 8.0;
    let card = Rect::new(area.x + PAD, bottom - h, area.w - 2.0 * PAD, h);
    frame.rounded(card.inset(-1.0, -1.0), CARD_RADIUS + 1.0, p.accent);
    frame.rounded(card, CARD_RADIUS, p.popup_bg);
    let x = card.x + 10.0;
    let mut y = card.y + 8.0;
    let backend = app.agent.chat.get().backend;
    let center = (x + 6.5, y + SMALL_LINE / 2.0);
    crate::icons::agent(frame, backend, center, 13.0, p.text, card);
    frame.text(
        small,
        (x + AGENT_ICON, baseline(y, SMALL_LINE)),
        &head,
        p.text_muted,
        card,
    );
    y += SMALL_LINE;
    for row in &question {
        frame.text(text, (x, baseline(y, line)), row, p.text, card);
        y += line;
    }
    y += 4.0;

    // 答案：单选是圆圈，多选是方框。
    let (mx, my) = app.mouse_position();
    for (i, option) in item.options.iter().enumerate() {
        let rh = option_h(option);
        let row = Rect::new(card.x + 4.0, y, card.w - 8.0, rh);
        if row.contains(mx, my) {
            frame.rounded(row, 4.0, p.hover);
        }
        let picked = asking.picked.contains(&i);
        let mark = match (item.multi, picked) {
            (true, true) => "☑",
            (true, false) => "☐",
            (false, _) => "○",
        };
        let ink = if picked { p.accent } else { p.text_muted };
        frame.text(small, (x, baseline(y, OPTION_H)), mark, ink, card);
        let label_x = x + 18.0;
        let room = card.right() - 10.0 - label_x;
        let label = ellipsize(frame, small, &option.label, room);
        frame.text(
            small,
            (label_x, baseline(y, OPTION_H)),
            &label,
            p.text,
            card,
        );
        if !option.description.is_empty() {
            let note = ellipsize(frame, small, &option.description, room);
            let at = (label_x, baseline(y + OPTION_H - 6.0, SMALL_LINE));
            frame.text(small, at, &note, p.text_dim, card);
        }
        hits.push((row, ChatHit::Choose(i)));
        y += rh;
    }
    for row in &hint {
        frame.text(small, (x, baseline(y, SMALL_LINE)), row, p.text_dim, card);
        y += SMALL_LINE;
    }

    // 按钮：跳过；多选还有「确定」（勾了才能点）。
    let mut right = card.right() - 8.0;
    let by = card.bottom() - 8.0 - BUTTON_H;
    let confirm = item.multi.then(|| t!("agent-chat-question-confirm"));
    let buttons = [
        confirm.map(|label| (label, ChatHit::ConfirmChoice, !asking.picked.is_empty())),
        Some((t!("agent-chat-question-skip"), ChatHit::SkipQuestion, false)),
    ];
    for (label, hit, primary) in buttons.into_iter().flatten() {
        let w = frame.measure(small, label) + 20.0;
        let rect = Rect::new(right - w, by, w, BUTTON_H);
        frame.rounded(rect, 5.0, if primary { p.accent } else { p.hover });
        let ink = if primary { p.text_on_accent } else { p.text };
        ui_text_small(frame, app, rect.x + 10.0, rect, label, ink, card);
        hits.push((rect, hit));
        right = rect.x - 6.0;
    }
    card.y
}

/// 差异行的颜色：加的行、删的行；不是差异行时为 `None`。
fn diff_ink(p: &winc_theme::Palette, line: &str) -> Option<Color> {
    if line.starts_with('+') && !line.starts_with("+++") {
        Some(p.git_added)
    } else if line.starts_with('-') && !line.starts_with("---") {
        Some(p.git_deleted)
    } else {
        None
    }
}

/// 文件数、返工数和活动各行随界面字号变化。
fn work_line(app: &App) -> f32 {
    (app.fonts.ui_small * 1.5).ceil()
}

/// 标题、进度、最近动作、文件和返工次数。操作按钮靠右。
fn draw_work(
    app: &App,
    frame: &mut Frame<'_>,
    card: &WorkCard,
    rect: Rect,
    area: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    frame.rounded(rect, 6., p.hover);
    let font = Font::ui(app.fonts.ui_small);
    let state = match card.progress {
        Progress::Running if card.asking => p.warning,
        Progress::Running => p.accent,
        Progress::Quota => p.warning,
        Progress::Failed => p.error,
        Progress::Done | Progress::Interrupted => p.text_muted,
    };
    let line = work_line(app);
    let mut y = rect.y + 6.;
    for (text, face, ink) in [
        (&card.title, font.bold(), p.text),
        (&card.state, font, state),
        (&card.last, font, p.text_muted),
        (&card.counts, font, p.text_muted),
    ] {
        if text.is_empty() {
            continue;
        }
        let label = ellipsize(frame, face, text, (rect.w - 16.).max(0.));
        frame.text(face, (rect.x + 8., baseline(y, line)), &label, ink, rect);
        y += line;
    }
    let button_h = line.max(BUTTON_H);
    let mut right = rect.right() - 6.;
    for (label, hit) in [
        (t!("agent-lead-stop"), card.stop.map(ChatHit::StopWorker)),
        (
            t!("agent-task-menu-open"),
            card.open.then_some(ChatHit::OpenWorker(card.id)),
        ),
    ] {
        let Some(hit) = hit else { continue };
        let w = frame.measure(font, label) + 16.;
        let button = Rect::new(right - w, rect.bottom() - button_h - 5., w, button_h);
        frame.rounded(button, 4., p.popup_bg);
        ui_text_small(frame, app, button.x + 8., button, label, p.accent, rect);
        if let Some(r) = visible(button, area) {
            hits.push((r, hit));
        }
        right -= w + 5.;
    }
}

/// 对话：滚到底时跟着新内容。
fn draw_transcript(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    if area.h <= 0.0 {
        return;
    }
    let p = app.palette.clone();
    let col = column(area);
    let width = col.w - 2.0 * PAD;
    let busy = app.agent.chat.get().busy();
    // 搜索从看得见的地方找起。
    let top_entry = app.agent.view.runs.iter().map(|r| r.entry).min();
    app.agent.view.runs.clear();
    app.agent.view.seen_refs.clear();
    let cards = app.work_cards();
    if app.agent.chat.get().entries.is_empty() && cards.is_empty() {
        let text = t!(
            "agent-chat-empty",
            agent = app.agent.chat.get().backend.name()
        );
        let font = Font::ui(app.fonts.ui_small);
        let mut lines = Vec::new();
        wrap(frame, font, &text, width.min(320.0), &mut lines);
        // 图标、问候、说明三样，矮的面板只留说明。
        let hello = Font::ui((app.fonts.ui * 1.35).round()).bold();
        let text_h = lines.len() as f32 * SMALL_LINE;
        let full = area.h >= text_h + HELLO_H + 24.0;
        let head = if full { HELLO_H } else { 0.0 };
        let mut y = area.y + (area.h - text_h - head) / 2.0;
        if full {
            let mid = area.x + area.w / 2.0;
            let backend = app.agent.chat.get().backend;
            crate::icons::agent(frame, backend, (mid, y + 18.0), 34.0, p.text, area);
            let title = ellipsize(frame, hello, t!("agent-chat-hello"), width);
            let x = mid - frame.measure(hello, &title) / 2.0;
            frame.text(hello, (x, (y + 68.0).round()), &title, p.text, area);
            y += head;
        }
        for line in lines {
            let w = frame.measure(font, &line);
            let x = area.x + (area.w - w) / 2.0;
            frame.text(font, (x, baseline(y, SMALL_LINE)), &line, p.text_dim, area);
            y += SMALL_LINE;
        }
        return;
    }

    // 排版（用缓存）。
    let mut cache = std::mem::take(&mut app.agent.view.layout);
    let key = width.to_bits();
    let mut entries = std::mem::take(&mut app.agent.chat.get_mut().entries);
    cache.prepare(app, frame, &entries, width, &cards, area.h);
    // 搜索：定下当前一处，它藏在折起来的步骤里时先点开。
    let mut finding = app.agent.view.find.take();
    let query = finding.as_ref().map_or("", |f| f.field.text());
    cache.search(&entries, query);
    let mut reveal = false;
    if let Some(find) = &mut finding {
        let top = top_entry.unwrap_or(entries.len());
        reveal = find.settle(|i| cache.starts(i), entries.len(), top);
        if reveal
            && let Some(at) = find.current
            && cache.unfold(&mut entries, at)
        {
            let entry = &mut entries[at.0];
            entry.revision = app.agent.chat.get_mut().bump_revision();
            let rows = layout_entry(app, frame, entry, width);
            cache.entries[at.0] = Some((entry.revision, key, rows));
            cache.forget_hits(at.0);
            cache.search(&entries, find.field.text());
        }
    }
    if reveal {
        cache.rebuild(app, &entries, width, &cards);
    }
    let positions = &cache.positions;
    let blocks = &positions.blocks;
    let plan_h = if busy {
        timeline::plan_height(app, area.h)
    } else {
        0.
    };
    let mut y = positions.height + plan_h;
    if busy {
        y += SMALL_LINE + GAP;
    }
    let total = y;

    // 当前命中离对话开头多远、那一行多高；收在折起来的一串里时没有。
    let spot = finding.as_ref().and_then(|f| f.current).and_then(|at| {
        let (_, top, _) = blocks.iter().find(|b| b.0 == at.0)?;
        let (above, h) = cache.place(&entries[at.0], at)?;
        Some((top + above, h))
    });

    let view = &mut app.agent.view;
    let max = (total - area.h).max(0.0);
    if let (Some(find), Some((y, h))) = (&finding, spot) {
        if reveal {
            view.follow = false;
            // 已经看得见时不动，否则放在上面三分之一处。
            if y < view.scroll + GAP || y + h + GAP > view.scroll + area.h {
                view.scroll = y - area.h / 3.0;
            }
        } else if let Some(at) = find.at.filter(|_| find.hold && !view.follow) {
            view.scroll = y - at;
        }
    }
    if view.follow {
        view.scroll = max;
    }
    view.scroll = view.scroll.clamp(0.0, max);
    if view.scroll >= max - 1.0 && !finding.as_ref().is_some_and(|f| f.hold) {
        view.follow = true;
    }
    let scroll = view.scroll;
    if let Some(find) = &mut finding {
        find.at = spot.map(|(y, _)| y - scroll);
    }
    let sel = view.sel;
    let visible_blocks = positions.window(scroll - SMALL_LINE, scroll + area.h + SMALL_LINE);
    app.agent.chat.get_mut().entries = entries;
    let forks: Vec<_> = visible_blocks
        .iter()
        .filter_map(|&(i, _, _)| app.agent.chat.get().fork_after(i).map(|_| i))
        .collect();
    let entries = std::mem::take(&mut app.agent.chat.get_mut().entries);
    let mut drawn = Drawn::default();
    let started = app.agent.chat.get().turn_started();

    frame.within(area, |frame| {
        let small = Font::ui(app.fonts.ui_small);
        for &(n, top, h) in &positions.tasks {
            let card = &cards[n];
            let rect = Rect::new(col.x + PAD, area.y + top - scroll, width, h);
            if visible(rect, area).is_some() {
                app.watch_elapsed(card.since);
                draw_work(app, frame, card, rect, area, hits);
            }
        }
        timeline::tools(
            app,
            frame,
            &entries,
            visible_blocks,
            (col.x + PAD, area.y - scroll, width),
        );
        for (fold, top) in &positions.summaries {
            let y = area.y + top - scroll;
            if y + TOOL_H < area.y || y > area.bottom() {
                continue;
            }
            let open = entries[fold.start].unfolded;
            // 折着、还在做的最后一串：后面接上正在做的那一块。
            let live = (busy && !open && fold.at_tail(&entries))
                .then(|| fold.last_title(&entries))
                .flatten();
            let row = (col.x + PAD, y, width);
            draw_fold(app, frame, (fold, open, live), row, area, hits);
        }
        for &(i, top, h) in visible_blocks {
            let entry = &entries[i];
            let y = area.y + top - scroll;
            if y + h < area.y - SMALL_LINE || y > area.bottom() + SMALL_LINE {
                continue;
            }
            let x = col.x + PAD;
            if entry.kind == EntryKind::Proposal {
                let at = (x, baseline(y - SMALL_LINE, SMALL_LINE));
                frame.text(small, at, t!("agent-chat-proposal"), p.text_dim, area);
            }
            let rows = cache.entries[i]
                .as_ref()
                .map_or(&[][..], |(_, _, r)| r.as_slice());
            if entry.kind == EntryKind::Tool
                && let Some(tool) = entry.tool.as_deref()
            {
                let found = cache.found(i, finding.as_ref());
                let x = x + timeline::INSET;
                let width = (width - 2. * timeline::INSET).max(1.);
                draw_tool(app, frame, (i, tool, found), (x, y, width), area, hits);
                let pick = Pick {
                    entry: i,
                    sel,
                    found: cache.found(i, finding.as_ref()),
                    drawn: &mut drawn,
                };
                draw_rows(app, frame, rows, (x, y + TOOL_H + 2.0), width, area, pick);
            } else if entry.kind == EntryKind::User {
                // 提问：靠右的浅色气泡，右边和输入框对齐。
                let text_w = rows_width(frame, rows, ask_width(width));
                let w = pictures::bubble_width(entry, width, text_w + 2.0 * ASK_PAD.0);
                let bubble = Rect::new(x + width - w, y, w, h);
                frame.rounded(bubble, 12.0, p.hover);
                let above = pictures::draw(app, frame, (i, entry), (bubble, width), area, hits);
                let inner = (bubble.x + ASK_PAD.0, y + above + ask_insets(rows).0);
                let pick = Pick {
                    entry: i,
                    sel,
                    found: cache.found(i, finding.as_ref()),
                    drawn: &mut drawn,
                };
                draw_rows(app, frame, rows, inner, text_w, area, pick);
            } else if entry.kind == EntryKind::Proposal {
                frame.rounded(Rect::new(x - 4.0, y, width + 8.0, h), 8.0, p.popup_bg);
                frame.rounded(
                    Rect::new(x - 4.0, y + 4.0, 2.0, (h - 8.0).max(0.0)),
                    1.0,
                    p.accent,
                );
                let inner = (x - 4.0 + BUBBLE, y + BUBBLE - 2.0);
                let pick = Pick {
                    entry: i,
                    sel,
                    found: cache.found(i, finding.as_ref()),
                    drawn: &mut drawn,
                };
                draw_rows(app, frame, rows, inner, width - 2.0 * BUBBLE, area, pick);
            } else {
                let pick = Pick {
                    entry: i,
                    sel,
                    found: cache.found(i, finding.as_ref()),
                    drawn: &mut drawn,
                };
                draw_rows(app, frame, rows, (x, y), width, area, pick);
            }
            if entry.end.is_some() {
                let foot = (i, entry, forks.contains(&i));
                draw_footer(app, frame, foot, (x, y + h, width), area, hits);
            }
        }
        if busy {
            let y = area.y + total - scroll - SMALL_LINE - GAP;
            let x = col.x + PAD;
            if plan_h > 0. && y - plan_h < area.bottom() {
                timeline::plan(app, frame, col, y);
            }
            draw_working(frame, (x + 7.0, y + SMALL_LINE / 2.0), p.accent, area);
            let text =
                timeline::current(app).unwrap_or_else(|| t!("agent-chat-working").to_owned());
            let elapsed = started
                .map(|since| crate::app::agent::chat::took_text(since.elapsed()))
                .unwrap_or_default();
            let room = (width - 34. - frame.measure(small, &elapsed)).max(0.);
            let text = ellipsize(frame, small, &text, room);
            let base = baseline(y, SMALL_LINE);
            let end = frame.text(small, (x + 24., base), &text, p.text_muted, area);
            frame.text(small, (end + 10., base), &elapsed, p.text_dim, area);
            if y < area.bottom() {
                app.watch_working();
            }
        }
    });
    if max - scroll > SMALL_LINE * 2.0 {
        draw_to_bottom(app, frame, area, hits);
    }
    app.agent.view.pictures.end_frame();
    app.agent.chat.get_mut().entries = entries;
    app.agent.view.layout = cache;
    app.agent.view.find = finding;
    app.agent.view.runs = drawn.runs;
    app.agent.view.seen_refs = drawn.refs;
    app.check_agent_refs();
}

/// 空对话里图标和问候占的高度。
const HELLO_H: f32 = 88.0;

/// 正在回答的动画：四个点轮流变大。
fn draw_working(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let phase = crate::icons::spin_turn() * 0.7;
    for (i, (dx, dy)) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .into_iter()
        .enumerate()
    {
        // 离轮到的那个点越近越大，也越实。
        let near = (phase - i as f32 / 4.0).rem_euclid(1.0);
        let near = (1.0 - 2.0 * near.min(1.0 - near)).powi(2);
        let r = 1.3 + 0.9 * near;
        let dot = Rect::new(cx + dx * 3.4 - r, cy + dy * 3.4 - r, 2.0 * r, 2.0 * r);
        frame.rect_clipped(dot, r, color.alpha(0.45 + 0.55 * near), clip);
    }
}

/// 没有滚到底时，对话下边正中的「回到最新内容」。
fn draw_to_bottom(app: &App, frame: &mut Frame<'_>, area: Rect, hits: &mut Vec<(Rect, ChatHit)>) {
    const SIZE: f32 = 28.0;
    if area.h < 3.0 * SIZE {
        return;
    }
    let p = &*app.palette;
    let x = (area.x + (area.w - SIZE) / 2.0).round();
    let button = Rect::new(x, (area.bottom() - SIZE - 6.0).round(), SIZE, SIZE);
    let r = SIZE / 2.0;
    frame.shadow(button, r, 10.0, 2.0, p.shadow.alpha(0.18), None);
    frame.rounded(button.inset(-1.0, -1.0), r + 1.0, p.popup_border);
    frame.rounded(button, r, p.popup_bg);
    let (mx, my) = app.mouse_position();
    if button.contains(mx, my) {
        frame.rounded(button, r, p.hover);
    }
    let center = (button.x + r, button.y + r);
    let icon = crate::icons::Icon::ArrowDown;
    crate::icons::stroke(frame, icon, center, p.text_muted, button);
    // 盖在对话上面，先算它。
    hits.insert(0, (button, ChatHit::ToBottom));
}

/// 画排好的行，左上角在 (`x`, `y`)。
fn draw_rows(
    app: &App,
    frame: &mut Frame<'_>,
    rows: &[Row],
    (x, mut y): (f32, f32),
    width: f32,
    clip: Rect,
    mut pick: Pick<'_>,
) {
    let p = &*app.palette;
    for (r, row) in rows.iter().enumerate() {
        if y > clip.bottom() {
            break;
        }
        if y + row.h < clip.y {
            y += row.h;
            continue;
        }
        if let RowKind::Table { header, end, .. } = row.kind {
            let mut edges = Vec::new();
            for (c, cell) in row.cells.iter().enumerate() {
                char_edges(
                    frame,
                    &cell.spans,
                    row.size,
                    x + cell.x + CELL_PAD,
                    &mut edges,
                );
                if let Some(next) = row.cells.get(c + 1) {
                    edges.push(x + next.x + CELL_PAD);
                }
            }
            let x0 = x + row.cells.first().map_or(0.0, |c| c.x) + CELL_PAD;
            pick.record(
                app,
                frame,
                (r, Rect::new(x, y, width, row.h), x0),
                edges,
                clip,
            );
            draw_table_row(app, frame, row, (x, y), (header, end), clip, pick.drawn);
            y += row.h;
            continue;
        }
        match row.kind {
            RowKind::Space | RowKind::Text | RowKind::Table { .. } => {}
            RowKind::Rule => {
                let line = Rect::new(x, (y + row.h / 2.0).round(), width, 1.0);
                frame.rect_clipped(line, 0.0, p.separator, clip);
            }
            RowKind::Quote => {
                let bar = Rect::new(x + 2.0, y, 3.0, row.h);
                frame.rect_clipped(bar, 0.0, p.border, clip);
            }
            RowKind::Code { first, last } => {
                // 代码块的底色上下各多出一点留白。
                let top = if first { 4.0 } else { 0.0 };
                let bottom = if last { 4.0 } else { 0.0 };
                let bg = Rect::new(x, y - top, width, row.h + top + bottom);
                let (above, below) = (if first { 8.0 } else { 0.0 }, if last { 8.0 } else { 0.0 });
                frame.rect_clipped(bg, [above, above, below, below], p.hover, clip);
            }
        }
        let x0 = x + row.indent;
        let mut edges = Vec::new();
        char_edges(frame, &row.spans, row.size, x0, &mut edges);
        pick.record(
            app,
            frame,
            (r, Rect::new(x, y, width, row.h), x0),
            edges,
            clip,
        );
        // 文字的基线：行高中间往下半个字高。
        let base = (y + row.h / 2.0 + row.size * 0.36).round();
        if let Some(marker) = &row.marker {
            let font = Font::ui(row.size);
            let w = frame.measure(font, marker);
            let at = x + row.indent - w - 6.0;
            frame.text(font, (at, base), marker, p.text_muted, clip);
        }
        let mut cx = x + row.indent;
        for span in &row.spans {
            if span.style == Style::Code {
                let font = markdown::font(span.style, row.size);
                let w = frame.measure(font, &span.text);
                let h = (row.size * 1.3).round();
                let bg = Rect::new(cx - 2.0, (y + (row.h - h) / 2.0).round(), w + 4.0, h);
                frame.rounded(bg, 3.0, p.hover);
            }
            let line = Rect::new(x, y, width, row.h);
            let at = (cx, base);
            cx = (pick.drawn).span(app, frame, (span, row.size), at, (line, clip));
        }
        y += row.h;
    }
}

/// 表格的一行：只在每行下面画线，表头下面的深一些；各格的字从格的左边留白处开始。
fn draw_table_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: &Row,
    (x, y): (f32, f32),
    (header, end): (bool, bool),
    clip: Rect,
    drawn: &mut Drawn,
) {
    let p = &*app.palette;
    let Some(last) = row.cells.last() else {
        return;
    };
    let w = last.x + last.w;
    if end {
        let ink = if header { p.text_dim } else { p.border };
        let line = Rect::new(x, y + row.h - 1.0, w, 1.0);
        frame.rect_clipped(line, 0.0, ink, clip);
    }
    let base = (y + row.h / 2.0 + row.size * 0.36).round();
    for cell in &row.cells {
        let cell_clip = Rect::new(x + cell.x, y, cell.w - CELL_PAD / 2.0, row.h).intersect(clip);
        let mut cx = x + cell.x + CELL_PAD;
        for span in &cell.spans {
            let at = (cx, base);
            let bounds = (Rect::new(x, y, w, row.h), cell_clip);
            cx = drawn.span(app, frame, (span, row.size), at, bounds);
        }
    }
}

/// 一段字的颜色。
fn span_color(p: &winc_theme::Palette, style: Style) -> Color {
    match style {
        Style::Plain | Style::Bold | Style::Italic | Style::Code => p.text,
        Style::Link => p.accent,
        Style::Token(kind) => p.token(kind),
        Style::Added => p.git_added,
        Style::Deleted => p.git_deleted,
        Style::Muted => p.text_muted,
        Style::Error => p.error,
    }
}

/// 工具块的字离左边多远：前面是图标。
const TOOL_X: f32 = 20.0;

/// 工具块名字后面的小箭头：收着朝右，点开朝下。
fn draw_arrow(app: &App, frame: &mut Frame<'_>, at: (f32, f32), open: bool, clip: Rect) {
    let direction = if open {
        crate::icons::Direction::Down
    } else {
        crate::icons::Direction::Right
    };
    crate::icons::chevron(frame, at, 7.0, direction, app.palette.text_dim, clip);
}

/// 按标题看是哪种工具，用哪个图标。
fn tool_icon(tool: &crate::app::agent::chat::Tool) -> crate::icons::Icon {
    use crate::icons::Icon;
    if tool.thinking {
        return Icon::Lightbulb;
    }
    if tool.file.is_some() {
        return Icon::Edit;
    }
    if tool.title.starts_with("$ ") {
        return Icon::Prompt;
    }
    // 标题里的工具名已经是界面语言的，见 `wording`。
    let named = |names: &[&str]| names.iter().any(|name| tool.title.starts_with(name));
    if named(&[t!("agent-tool-read"), t!("agent-tool-file")]) {
        return Icon::FileText;
    }
    if named(&[
        t!("agent-tool-search"),
        t!("agent-tool-fetch"),
        t!("agent-chat-web-search"),
    ]) {
        return Icon::Globe;
    }
    if named(&[
        t!("agent-tool-grep"),
        t!("agent-tool-glob"),
        t!("agent-tool-find"),
    ]) {
        return Icon::Search;
    }
    match tool.title.split_whitespace().next().unwrap_or_default() {
        "Search" => Icon::Search,
        _ => Icon::Wrench,
    }
}

/// 折起来的一串工具块那一行：「运行 3 条命令 · 思考 2 次」、箭头、正在做的事，右边失败几个。
fn draw_fold(
    app: &App,
    frame: &mut Frame<'_>,
    (fold, open, live): (&crate::app::agent::chat::fold::Fold, bool, Option<&str>),
    (x, y, width): (f32, f32, f32),
    clip: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    let row = Rect::new(x - 4.0, y, width + 8.0, TOOL_H);
    let (mx, my) = app.mouse_position();
    if row.contains(mx, my) && clip.contains(mx, my) {
        frame.rounded(row, 5.0, p.hover);
    }
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let base = (y + TOOL_H / 2.0 + size * 0.36).round();
    let hovered = row.contains(mx, my) && clip.contains(mx, my);
    let mut right = row.right() - 6.0;
    if let Some(failed) = fold.failed_text() {
        let w = frame.measure(small, &failed);
        frame.text(small, (right - w, base), &failed, p.error, clip);
        right -= w + 8.0;
    }
    let room = Rect::new(x, y, (right - x).max(0.0), TOOL_H).intersect(clip);
    let summary = ellipsize(frame, small, &fold.summary(), (room.w - 16.0).max(0.0));
    let ink = if hovered { p.text } else { p.text_muted };
    let end = frame.text(small, (x, base), &summary, ink, room);
    draw_arrow(app, frame, (end + 10.0, y + TOOL_H / 2.0), open, clip);
    if let Some(live) = live {
        let at = end + 24.0;
        let font = Font::mono(size);
        let text = ellipsize(frame, font, live, (room.right() - at).max(0.0));
        frame.text(font, (at, base), &text, p.text_dim, room);
    }
    if let Some(seen) = visible(row, clip) {
        hits.push((seen, ChatHit::Fold(fold.start)));
    }
}

/// 工具块的标题行：图标、标题、结果、箭头，改文件的块右边有「差异」。点标题行点开或收起。
fn draw_tool(
    app: &App,
    frame: &mut Frame<'_>,
    (index, tool, found): (usize, &crate::app::agent::chat::Tool, find::Found<'_>),
    (x, y, width): (f32, f32, f32),
    clip: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    let row = Rect::new(x - 4.0, y, width + 8.0, TOOL_H);
    let (mx, my) = app.mouse_position();
    let hovered = row.contains(mx, my) && clip.contains(mx, my);
    if hovered {
        frame.rounded(row, 6.0, p.hover);
    }
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let base = (y + TOOL_H / 2.0 + size * 0.36).round();
    let has_detail = !tool.detail.is_empty();
    let mid = y + TOOL_H / 2.0;
    let ink = if tool.ok { p.text_dim } else { p.error };
    crate::icons::stroke(frame, tool_icon(tool), (x + 6.0, mid), ink, clip);

    // 最右边：「差异」按钮。
    let mut right = row.right() - 6.0;
    if tool.file.is_some() {
        let label = t!("agent-chat-diff");
        let w = frame.measure(small, label) + 12.0;
        let button = Rect::new(right - w, y + 3.0, w, TOOL_H - 6.0);
        if button.contains(mx, my) {
            frame.rounded(button, 4.0, p.selected_unfocused);
        }
        frame.text(small, (button.x + 6.0, base), label, p.accent, clip);
        if let Some(seen) = visible(button, clip) {
            hits.push((seen, ChatHit::Diff(index)));
        }
        right = button.x - 4.0;
    }
    // 结果和箭头跟在标题后面，先给它们留出地方。
    let result_w = match tool.result.as_str() {
        "" => 0.0,
        result => frame.measure(small, result) + 8.0,
    };
    let arrow_w = if has_detail { 16.0 } else { 0.0 };
    right -= result_w + arrow_w;
    // 只给命令使用等宽字体。
    let font = if !tool.title.starts_with("$ ") {
        small
    } else {
        Font::mono(size)
    };
    let title_clip =
        Rect::new(x + TOOL_X, y, (right - x - TOOL_X).max(0.0), TOOL_H).intersect(clip);
    let ink = match (tool.ok, tool.thinking) {
        (false, _) => p.error,
        _ if hovered => p.text,
        _ => p.text_muted,
    };
    let at = (x + TOOL_X, title_clip);
    // 命令前面有图标了，不再写 `$`；标题里有搜索命中时照原样，命中的位置才对得上。
    let title = match tool.title.strip_prefix("$ ") {
        Some(command) if !found.in_title() => command,
        _ => &tool.title,
    };
    let title = find::title(app, frame, (font, title), at, found);
    let mut end = frame.text(font, (x + TOOL_X, base), &title, ink, title_clip);
    if !tool.result.is_empty() {
        end += 8.0;
        // 「+3 −1」：加的绿、删的红。
        let counts = (tool.result.split_once(' ')).filter(|_| tool.ok && tool.file.is_some());
        end = match counts {
            Some((added, deleted)) => {
                let end = frame.text(small, (end, base), added, p.git_added, clip);
                frame.text(small, (end + 4.0, base), deleted, p.git_deleted, clip)
            }
            None => {
                let ink = if tool.ok { p.text_dim } else { p.error };
                frame.text(small, (end, base), &tool.result, ink, clip)
            }
        };
    }
    if has_detail {
        draw_arrow(app, frame, (end + 10.0, mid), tool.open, clip);
    }
    if has_detail && let Some(seen) = visible(row, clip) {
        hits.push((seen, ChatHit::Toggle(index)));
    }
}

/// `rect` 露在 `clip` 里的部分；完全看不见时为 `None`。
fn visible(rect: Rect, clip: Rect) -> Option<Rect> {
    let seen = rect.intersect(clip);
    (seen.w > 0.0 && seen.h > 0.0).then_some(seen)
}

/// 放不下时从后面截掉，加上「…」。
pub(super) fn ellipsize(frame: &mut Frame<'_>, font: Font, text: &str, room: f32) -> String {
    if frame.measure(font, text) <= room {
        return text.to_owned();
    }
    let mut out = String::new();
    let dots = frame.measure(font, "…");
    let mut w = 0.0;
    for c in text.chars() {
        let a = frame.advance(font, c);
        if w + a + dots > room {
            break;
        }
        out.push(c);
        w += a;
    }
    out.push('…');
    out
}

/// 改动列表最多列出几个文件。
const CHANGE_ROWS: usize = 6;
/// 改动列表一行的高度。
const CHANGE_H: f32 = 22.0;

/// 本次会话的改动：标题行（几个文件、全部保留、全部丢弃），点开后每个文件一行（差异、保留、
/// 丢弃）。返回上边。
fn draw_changes(
    app: &App,
    frame: &mut Frame<'_>,
    (area, bottom): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    let p = &*app.palette;
    let chat = app.agent.chat.get();
    let shown = chat.changes.len().min(CHANGE_ROWS);
    let more = chat.changes.len() > CHANGE_ROWS;
    let rows = shown + usize::from(more);
    let h = 26.0 + rows as f32 * CHANGE_H + if rows > 0 { 4.0 } else { 0.0 };
    let card = Rect::new(area.x + PAD, bottom - h, area.w - 2.0 * PAD, h);
    popup(app, frame, card);
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let (mx, my) = app.mouse_position();

    // 标题行。
    let head = Rect::new(card.x, card.y, card.w, 26.0);
    let base = (head.y + head.h / 2.0 + size * 0.36).round();
    frame.text(small, (head.x + 10.0, base), "▾", p.text_dim, card);
    let (added, deleted) =
        (chat.changes.iter()).fold((0, 0), |(a, d), c| (a + c.added, d + c.deleted));
    let title = t!("agent-chat-changes", count = chat.changes.len());
    let end = frame.text(small, (head.x + 24.0, base), &title, p.text, card);
    let counts = format!("+{added} −{deleted}");
    frame.text(small, (end + 8.0, base), &counts, p.text_muted, card);
    let mut right = head.right() - 6.0;
    let discard = if app.agent.view.confirm_discard {
        t!("agent-chat-discard-confirm")
    } else {
        t!("agent-chat-discard-all")
    };
    for (label, hit, ink) in [
        (discard, ChatHit::DiscardAll, p.error),
        (t!("agent-chat-keep-all"), ChatHit::KeepAll, p.accent),
    ] {
        let w = frame.measure(small, label) + 12.0;
        let button = Rect::new(right - w, head.y + 3.0, w, head.h - 6.0);
        if button.contains(mx, my) || (hit == ChatHit::DiscardAll && app.agent.view.confirm_discard)
        {
            frame.rounded(button, 4.0, p.hover);
        }
        frame.text(small, (button.x + 6.0, base), label, ink, card);
        hits.push((button, hit));
        right = button.x - 2.0;
    }
    hits.push((head, ChatHit::Changes));

    // 各个文件。
    let mut y = head.bottom();
    for (index, change) in chat.changes.iter().enumerate().take(shown) {
        let row = Rect::new(card.x + 4.0, y, card.w - 8.0, CHANGE_H);
        let base = (row.y + row.h / 2.0 + size * 0.36).round();
        if row.contains(mx, my) {
            frame.rounded(row, 4.0, p.hover);
        }
        let mut right = row.right() - 4.0;
        let mut buttons = vec![(t!("agent-chat-keep"), ChatHit::Keep(index), p.text_muted)];
        if change.original.is_some() {
            buttons.insert(
                0,
                (t!("agent-chat-discard"), ChatHit::Discard(index), p.error),
            );
            buttons.push((t!("agent-chat-diff"), ChatHit::ChangeDiff(index), p.accent));
        }
        for (label, hit, ink) in buttons {
            let w = frame.measure(small, label) + 10.0;
            let button = Rect::new(right - w, row.y + 2.0, w, row.h - 4.0);
            if button.contains(mx, my) {
                frame.rounded(button, 4.0, p.selected_unfocused);
            }
            frame.text(small, (button.x + 5.0, base), label, ink, card);
            hits.push((button, hit));
            right = button.x - 2.0;
        }
        let counts = format!("+{} −{}", change.added, change.deleted);
        let w = frame.measure(small, &counts);
        frame.text(small, (right - w - 4.0, base), &counts, p.text_muted, card);
        right -= w + 12.0;
        // 可能是命令改的：写在行数前面；放不下时文件名前加一个问号。
        let guessed = change.doubt != Default::default();
        let guess = t!("agent-turn-guess");
        let guess_w = frame.measure(small, guess);
        let roomy = right - guess_w - (row.x + 20.0) >= 110.0;
        if guessed && roomy {
            frame.text(small, (right - guess_w, base), guess, p.warning, card);
            right -= guess_w + 8.0;
        } else if guessed {
            frame.text(small, (row.x + 8.0, base), "?", p.warning, card);
        }
        let name = app.agent.chat.get().display_path(&change.path);
        let room = (right - (row.x + 20.0)).max(0.0);
        let name = ellipsize(frame, small, &name, room);
        let ink = if change.created { p.git_added } else { p.text };
        frame.text(small, (row.x + 20.0, base), &name, ink, card);
        if change.original.is_some() {
            hits.push((row, ChatHit::ChangeDiff(index)));
        }
        y += CHANGE_H;
    }
    if more {
        let row = Rect::new(card.x + 4.0, y, card.w - 8.0, CHANGE_H);
        let base = (row.y + row.h / 2.0 + size * 0.36).round();
        let text = t!(
            "agent-chat-more-changes",
            count = chat.changes.len() - shown
        );
        frame.text(small, (row.x + 20.0, base), &text, p.text_dim, card);
    }
    card.y
}

/// `@文件` 补全：输入框上方一张卡片，每个候选一行（文件名、所在目录）。
fn draw_mention(
    app: &App,
    frame: &mut Frame<'_>,
    (area, bottom): (Rect, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let Some(mention) = &app.agent.view.mention else {
        return;
    };
    let p = &*app.palette;
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let row_h = 24.0;
    let rows = mention
        .results
        .len()
        .clamp(1, crate::app::agent::chat::MENTION_ROWS);
    let h = rows as f32 * row_h + 8.0;
    let card = Rect::new(
        area.x + PAD,
        (bottom - h).max(area.y),
        area.w - 2.0 * PAD,
        h,
    );
    popup(app, frame, card);
    let (mx, my) = app.mouse_position();
    if mention.results.is_empty() {
        let base = (card.y + 4.0 + row_h / 2.0 + size * 0.36).round();
        let empty = if mention.slash {
            t!("agent-chat-no-commands")
        } else {
            t!("agent-chat-no-files")
        };
        frame.text(small, (card.x + 10.0, base), empty, p.text_dim, card);
        return;
    }
    let shown = crate::app::agent::chat::MENTION_ROWS;
    let total = mention.results.len();
    // 多于能显示的行数时，右边一条细滚动条。
    if total > shown {
        let track = Rect::new(card.right() - 5.0, card.y + 4.0, 3.0, card.h - 8.0);
        let thumb_h = (track.h * shown as f32 / total as f32).max(12.0);
        let thumb_y = track.y + (track.h - thumb_h) * mention.top as f32 / (total - shown) as f32;
        frame.rounded(
            Rect::new(track.x, thumb_y, track.w, thumb_h),
            1.5,
            p.text_dim,
        );
    }
    let visible = mention
        .results
        .iter()
        .enumerate()
        .skip(mention.top)
        .take(shown);
    for (slot, (index, candidate)) in visible.enumerate() {
        let path = candidate.shown.trim_end_matches('/');
        let row = Rect::new(
            card.x + 4.0,
            card.y + 4.0 + slot as f32 * row_h,
            card.w - 10.0,
            row_h,
        );
        if index == mention.selected {
            frame.rounded(row, 4.0, p.selected_unfocused);
        } else if row.contains(mx, my) {
            frame.rounded(row, 4.0, p.hover);
        }
        let base = (row.y + row.h / 2.0 + size * 0.36).round();
        if let Some(detail) = &candidate.detail {
            let end = frame.text(small, (row.x + 8.0, base), &candidate.shown, p.text, card);
            let room = (row.right() - end - 18.0).max(0.0);
            let detail = ellipsize(frame, small, detail, room);
            frame.text(small, (end + 10.0, base), &detail, p.text_dim, card);
            hits.push((row, ChatHit::Mention(index)));
            continue;
        }
        let (dir, name) = match path.rsplit_once('/') {
            Some((dir, name)) => (dir, name),
            None => ("", path),
        };
        let icon = if candidate.dir { "▸ " } else { "" };
        let name = format!("{icon}{name}{}", if candidate.dir { "/" } else { "" });
        let ink = if candidate.extra && !candidate.dir {
            p.text_muted
        } else {
            p.text
        };
        let end = frame.text(small, (row.x + 8.0, base), &name, ink, card);
        if !dir.is_empty() {
            let room = (row.right() - end - 18.0).max(0.0);
            let dir = ellipsize(frame, small, dir, room);
            frame.text(small, (end + 10.0, base), &dir, p.text_dim, card);
        }
        hits.push((row, ChatHit::Mention(index)));
    }
}

/// 附件标签的高度。
const CHIP_H: f32 = 22.0;

/// 输入框里的附件标签：各标签的字、点 `×` 是什么、是否跟着编辑器、是否图片，以及排好的行
/// （每行各标签的宽度和序号）。
struct Chips {
    items: Vec<(String, ChatHit, bool, bool)>,
    rows: Vec<Vec<(f32, usize)>>,
}

impl Chips {
    /// 占的高度；没有附件时为 0。
    fn height(&self) -> f32 {
        self.rows.len() as f32 * (CHIP_H + 4.0)
    }
}

/// 在宽 `width` 里排好附件标签。
fn layout_chips(app: &App, frame: &mut Frame<'_>, width: f32) -> Chips {
    let mut items: Vec<(String, ChatHit, bool, bool)> =
        (app.agent.view.attachments.iter().enumerate())
            .map(|(i, a)| {
                let image = matches!(a, crate::app::agent::chat::Attachment::Image(_));
                (app.attachment_label(a), ChatHit::Detach(i), false, image)
            })
            .collect();
    if let Some(live) = app.agent_shown_live() {
        let image = matches!(live, crate::app::agent::chat::Attachment::Image(_));
        items.push((
            app.attachment_label(&live),
            ChatHit::DismissLive,
            true,
            image,
        ));
    }
    let small = Font::ui(app.fonts.ui_small);
    let mut rows: Vec<Vec<(f32, usize)>> = Vec::new();
    let mut x = 0.0;
    for (i, (label, _, _, image)) in items.iter().enumerate() {
        let icon = if *image { "▣ " } else { "" };
        let text_w = frame
            .measure(small, &format!("{icon}{label}"))
            .min(width - 30.0);
        let w = text_w + 30.0;
        if rows.is_empty() || x + w > width && x > 0.0 {
            rows.push(Vec::new());
            x = 0.0;
        }
        if let Some(row) = rows.last_mut() {
            row.push((w, i));
        }
        x += w + 4.0;
    }
    Chips { items, rows }
}

/// 从 (`left`, `top`) 起往下画排好的附件标签。
fn draw_chips(
    app: &App,
    frame: &mut Frame<'_>,
    chips: &Chips,
    (left, top): (f32, f32),
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let p = &*app.palette;
    let size = app.fonts.ui_small;
    let small = Font::ui(size);
    let (mx, my) = app.mouse_position();
    for (r, row) in chips.rows.iter().enumerate() {
        let y = top + r as f32 * (CHIP_H + 4.0);
        let mut x = left;
        for &(w, i) in row {
            let (label, hit, live, image) = &chips.items[i];
            let chip = Rect::new(x, y, w, CHIP_H);
            if *live {
                frame.rounded(chip.inset(-1.0, -1.0), 7.0, p.border);
                frame.rounded(chip, 6.0, p.editor_bg);
            } else {
                frame.rounded(chip.inset(-1.0, -1.0), 7.0, p.border);
                frame.rounded(chip, 6.0, p.selected_unfocused);
            }
            let base = (y + CHIP_H / 2.0 + size * 0.36).round();
            let icon = if *image { "▣ " } else { "" };
            let ink = if *live { p.text_muted } else { p.text };
            let clip = Rect::new(chip.x, chip.y, w - 18.0, CHIP_H);
            let text = ellipsize(frame, small, &format!("{icon}{label}"), w - 30.0);
            frame.text(small, (chip.x + 8.0, base), &text, ink, clip);
            let close = Rect::new(chip.right() - 18.0, y + 3.0, 15.0, CHIP_H - 6.0);
            if close.contains(mx, my) {
                frame.rounded(close, 3.0, p.hover);
            }
            frame.text(small, (close.x + 3.5, base), "×", p.text_dim, chip);
            hits.push((close, *hit));
            // 交接摘要点开可以改。
            if let ChatHit::Detach(at) = *hit
                && matches!(
                    app.agent.view.attachments.get(at),
                    Some(crate::app::agent::chat::Attachment::Summary { .. })
                )
            {
                let body = Rect::new(chip.x, chip.y, close.x - chip.x, chip.h);
                hits.push((body, ChatHit::EditAttachment(at)));
            }
            x += w + 4.0;
        }
    }
}

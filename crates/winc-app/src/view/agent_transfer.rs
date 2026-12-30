//! 绘制 Agent 面板里和一台设备的聊天（状态和动作见 `crate::app::agent::transfer`）。
//!
//! 顶上是设备的名字和在不在线，下面是接收文件夹，再下面是收发记录：发出的靠右，收到的靠左，最新的在
//! 最下面。

mod history;
mod links;
mod media;
mod preview;
mod time;

use std::path::Path;

use alula_host::phone::transfer::Record;
use alula_remote::{Goods, Leg};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::agent_pane::PAD;
use super::fields::{AREA_LINE, draw_area_field, wrap_area_field};
use super::*;
use crate::app::agent::AgentFocus;
use crate::app::agent::phone::Status;
use crate::app::agent::transfer::{TransferHit, TransferPanel, share, size_text, state_text};
use crate::app::{App, Focus};

/// 接收文件夹一行的高度。
const FOLDER: f32 = 36.0;
const LINE: f32 = 20.0;
const BUTTON: f32 = 28.0;
/// 记录下面的小按钮的高度。
const CHIP: f32 = 24.0;
/// 输入框显示几行：最少、最多。
const ROWS: (f32, f32) = (1.0, 6.0);
/// 一段文字最多显示几行，复制的是全文。
const TEXT_LINES: usize = 14;
/// 一段文字最多排这么多个字符：每帧都要折行。
const TEXT_CHARS: usize = 1200;
/// 记录四周的留白。
const INSET: f32 = 10.0;
/// 两条记录之间的空。
const GAP: f32 = 10.0;

/// 画的时候要用的。
struct Pen<'a, 'f> {
    app: &'a mut App,
    frame: &'a mut Frame<'f>,
    hits: Vec<(Rect, TransferHit)>,
}

impl Pen<'_, '_> {
    fn over(&self, rect: Rect) -> bool {
        let (mx, my) = self.app.mouse_position();
        rect.contains(mx, my)
    }

    fn small(&mut self, text: &str) -> f32 {
        let font = Font::ui(self.app.fonts.ui_small);
        self.frame.measure(font, text).ceil() + 1.0
    }

    /// 从 `left` 起画一个按钮，返回它的右边。
    fn button(
        &mut self,
        (left, y): (f32, f32),
        label: &str,
        role: ButtonRole,
        on: bool,
        hit: TransferHit,
    ) -> f32 {
        let font = Font::ui(self.app.fonts.ui);
        let w = (self.frame.measure(font, label) + 24.0).ceil();
        let rect = Rect::new(left, y, w, BUTTON);
        let over = self.over(rect);
        draw_action_button(self.app, self.frame, rect, label, role, on, over);
        if on {
            self.hits.push((rect, hit));
        }
        rect.right()
    }

    /// 小按钮，只在 `clip` 里画、点得到。返回它的宽度。
    fn chip(&mut self, (left, y): (f32, f32), label: &str, hit: TransferHit, clip: Rect) -> f32 {
        let w = self.small(label) + 16.0;
        let p = &*self.app.palette;
        let rect = Rect::new(left, y, w, CHIP);
        let shown = rect.intersect(clip);
        let fill = if self.over(shown) {
            p.selected
        } else {
            p.hover
        };
        self.frame.rect_clipped(rect, RADIUS_ROW, fill, clip);
        ui_text_small(self.frame, self.app, left + 8.0, rect, label, p.text, clip);
        if shown.w > 0.0 && shown.h > 0.0 {
            self.hits.push((shown, hit));
        }
        w
    }

    /// 从 `top` 起一段折行的说明，返回下边。
    fn note(&mut self, area: Rect, top: f32, text: &str, color: Color) -> f32 {
        let mut y = top;
        for line in text.lines() {
            for line in git::log::wrap(self.frame, self.app.fonts.ui, line, area.w) {
                let row = Rect::new(area.x, y, area.w, LINE);
                ui_text(self.frame, self.app, area.x, row, line, color, area);
                y += LINE;
            }
        }
        y
    }
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut panel) = app.agent.transfer.take() else {
        return;
    };
    panel.hits.clear();
    if let Some(area) = agent_pane::area(app)
        && let Some(caret) = draw_in(app, frame, &mut panel, area)
    {
        app.ime.cursor = Some(caret);
    }
    app.agent.transfer = Some(panel);
}

/// 画在 `area` 里，返回光标的位置。
fn draw_in(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel: &mut TransferPanel,
    area: Rect,
) -> Option<Rect> {
    let p = std::sync::Arc::clone(&app.palette);
    let (status, device) = {
        let hub = app.link.shared.agents.borrow();
        let transfers = hub.phone.transfers.as_ref();
        let found = (hub.phone.devices.iter()).find(|d| Some(&d.id) == panel.device.as_ref());
        let device = found.map(|device| Device {
            name: device.name.clone(),
            online: device.online,
            unavailable: transfers.is_some_and(|all| all.is_able(&device.id) == Some(false)),
        });
        (hub.phone.status.clone(), device)
    };
    let (name, state) = match &device {
        Some(device) if device.online => (device.name.as_str(), t!("agent-chats-online")),
        Some(device) => (device.name.as_str(), t!("agent-phone-offline")),
        None => (t!("agent-transfer-title"), ""),
    };
    let at = (area.x + PAD + 6.0, area.y + agent_pane::BAR / 2.0);
    icons::phone(frame, at, p.text_muted, area);
    let close = agent_pane::bar(app, frame, area, area.x + PAD + 20.0, name, state);
    let mut pen = Pen {
        app,
        frame,
        hits: vec![(close, TransferHit::Close)],
    };
    let top = area.y + agent_pane::BAR + 1.0;
    let body = Rect::new(area.x, top, area.w, (area.bottom() - top).max(0.0));
    let mut caret = None;
    panel.bubbles.clear();
    match (&status, &device) {
        (Status::On, Some(_)) if panel.media => caret = media::draw(&mut pen, panel, body),
        (Status::On, Some(device)) => {
            let top = folder(&mut pen, panel, body);
            let rest = Rect::new(body.x, top, body.w, (body.bottom() - top).max(0.0));
            caret = chat(&mut pen, panel, device, rest);
        }
        _ => {
            let (text, label, hit) = match &status {
                Status::Failed(problem) => {
                    let hub = pen.app.link.shared.agents.borrow();
                    let text = problem.text(hub.phone.tried.unwrap_or_default());
                    (text, t!("agent-transfer-look"), TransferHit::Phone)
                }
                Status::On => {
                    let text = t!("agent-transfer-no-devices").to_owned();
                    let label = t!("settings-agent-phone-pair-button");
                    (text, label, TransferHit::Pair)
                }
                _ => {
                    let text = t!("agent-transfer-off").to_owned();
                    (text, t!("agent-phone-turn-on"), TransferHit::TurnOn)
                }
            };
            let room = body.inset(PAD, PAD);
            let end = pen.note(room, room.y, &text, p.text_muted);
            let at = (room.x, end + 12.0);
            pen.button(at, label, ButtonRole::Primary, true, hit);
        }
    }
    panel.hits = pen.hits;
    caret
}

/// 正在看的设备。
struct Device {
    name: String,
    online: bool,
    /// 设备没有声明互传能力。
    unavailable: bool,
}

/// 接收文件夹一行，返回它下边的位置。
fn folder(pen: &mut Pen<'_, '_>, panel: &TransferPanel, body: Rect) -> f32 {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let (choose, open) = (t!("agent-transfer-change"), t!("agent-transfer-open"));
    let row = Rect::new(body.x, body.y, body.w, FOLDER);
    let y = row.y + (FOLDER - CHIP) / 2.0;
    let row = Rect::new(row.x, y, row.w, CHIP);
    let mut right = body.right() - PAD;
    right -= pen.small(choose) + 16.0;
    pen.chip((right, y), choose, TransferHit::ChooseFolder, body);
    let found = panel.folder.as_ref();
    if matches!(found, Some(Ok(_))) {
        right -= pen.small(open) + 16.0 + 6.0;
        pen.chip((right, y), open, TransferHit::OpenFolder, body);
    }
    let label = t!("agent-transfer-browse");
    let width = pen.small(label) + 16.0;
    let another = right - width - 6.0 < body.x + PAD + 40.0;
    let at = if another {
        (body.x + PAD, y + FOLDER)
    } else {
        right -= width + 6.0;
        (right, y)
    };
    pen.chip(at, label, TransferHit::Media, body);
    let left = body.x + PAD;
    let room = (right - 12.0 - left).max(0.0);
    let mut bottom = body.y + FOLDER * if another { 2.0 } else { 1.0 };
    match found {
        None => {}
        Some(Ok(path)) => {
            let shown = path.display().to_string();
            let text = t!("agent-transfer-folder", path = shown);
            let size = pen.app.fonts.ui_small;
            let text = ellipsize(pen.frame, &text, size, room);
            ui_text_small(pen.frame, pen.app, left, row, &text, p.text_muted, body);
        }
        // 出了事要看得全，放不下就折行。
        Some(Err(problem)) => {
            let area = Rect::new(left, row.y + 2.0, room, body.h);
            let end = pen.note(area, area.y, problem, p.error);
            bottom = bottom.max(end + 8.0);
        }
    }
    let rule = Rect::new(body.x, bottom, body.w, 1.0);
    pen.frame.rect(rule, p.border);
    rule.bottom()
}

/// 记录和输入框，返回光标的位置。
fn chat(
    pen: &mut Pen<'_, '_>,
    panel: &mut TransferPanel,
    device: &Device,
    area: Rect,
) -> Option<Rect> {
    let p = std::sync::Arc::clone(&pen.app.palette);
    // 输入框：下面一行是两个按钮，和没做成的原因。
    let field_w = (area.w - 2.0 * PAD).max(0.0);
    let focused = pen.app.focus == Focus::Agent(AgentFocus::Transfer);
    let text_w = (field_w - 16.0).max(0.0);
    let wrap = wrap_area_field(
        pen.app,
        pen.frame,
        text_w,
        &mut panel.input,
        focused,
        Font::ui(pen.app.fonts.ui),
    );
    let rows = (wrap.lines() as f32).clamp(ROWS.0, ROWS.1);
    let field_h = rows * AREA_LINE + 12.0;
    let buttons = area.bottom() - PAD - BUTTON;
    let field = Rect::new(area.x + PAD, buttons - 8.0 - field_h, field_w, field_h);
    let mut top = field.y - 10.0;

    let mut notes: Vec<(String, Color)> = Vec::new();
    if device.unavailable {
        notes.push((t!("agent-transfer-device-disabled").to_owned(), p.warning));
    } else if !device.online {
        notes.push((t!("agent-transfer-offline").to_owned(), p.text_dim));
    }
    if panel.pasted.is_some() {
        notes.push((t!("agent-transfer-paste-confirm").to_owned(), p.accent));
    }
    if let Some(error) = &panel.error {
        notes.push((error.clone(), p.error));
    }
    let size = pen.app.fonts.ui_small;
    for (text, color) in notes.iter().rev() {
        let mut lines = Vec::new();
        for line in text.lines() {
            let wrapped = git::log::wrap(pen.frame, size, line, field_w);
            lines.extend(wrapped.into_iter().map(str::to_owned));
        }
        lines.truncate(4);
        top -= lines.len() as f32 * 18.0;
        for (at, line) in lines.iter().enumerate() {
            let row = Rect::new(field.x, top + at as f32 * 18.0, field_w, 18.0);
            ui_text_small(pen.frame, pen.app, row.x, row, line, *color, area);
        }
        top -= 4.0;
    }

    let list = Rect::new(area.x, area.y, area.w, (top - 4.0 - area.y).max(0.0));
    records(pen, panel, list);

    let ring = if focused { p.accent } else { p.border };
    let outer = field.inset(-1.0, -1.0);
    pen.frame.rounded(outer, RADIUS_ROW + 1.0, ring);
    pen.frame.rounded(field, RADIUS_ROW, p.editor_bg);
    let inner = Rect::new(field.x + 8.0, field.y + 6.0, text_w, field.h - 12.0);
    let hint = t!("agent-transfer-hint");
    let caret = draw_area_field(
        pen.app,
        pen.frame,
        inner,
        &mut panel.input,
        &wrap,
        focused,
        (Font::ui(pen.app.fonts.ui), hint, None),
    );
    let choose = t!("agent-transfer-choose");
    let at = (field.x, buttons);
    let end = pen.button(
        at,
        choose,
        ButtonRole::Normal,
        true,
        TransferHit::Choose(true),
    );
    let end = pen.button(
        (end + 6.0, buttons),
        t!("agent-transfer-media"),
        ButtonRole::Normal,
        true,
        TransferHit::Choose(false),
    );
    let send = t!("agent-transfer-send");
    let font = Font::ui(pen.app.fonts.ui);
    let send_w = (pen.frame.measure(font, send) + 24.0).ceil();
    let left = (field.right() - send_w).max(end + 8.0);
    let ready = panel.pasted.is_some() || !panel.input.text().trim().is_empty();
    let role = ButtonRole::Primary;
    pen.button((left, buttons), send, role, ready, TransferHit::Send);
    let tip = t!("agent-transfer-drop");
    let row = Rect::new(end + 12.0, buttons, (left - end - 24.0).max(0.0), BUTTON);
    if panel.up > 0.0 {
        history::jump(pen, panel, row);
    } else {
        let tip = ellipsize(pen.frame, tip, size, row.w);
        ui_text_small(pen.frame, pen.app, row.x, row, &tip, p.text_dim, row);
    }
    caret
}

/// 排好的一条记录。
struct Row<'a> {
    record: &'a Record,
    stamp: time::Stamp,
    date: Option<String>,
    gap_after: f32,
    h: f32,
    measured: Option<Bubble<'a>>,
}

struct Bubble<'a> {
    record: &'a Record,
    link: Option<&'a str>,
    preview: Option<preview::Source<'a>>,
    /// 文字的各行；文件只有一行名字。
    lines: Vec<String>,
    /// 下面一行说明。
    about: String,
    w: f32,
    h: f32,
}

/// 记录，最新的贴着下边。
fn records(pen: &mut Pen<'_, '_>, panel: &mut TransferPanel, list: Rect) {
    let p = std::sync::Arc::clone(&pen.app.palette);
    panel.list = list;
    let all = panel.records.len();
    if all == 0 {
        (panel.up, panel.most) = (0.0, 0.0);
        panel.anchor = None;
        panel.newer = false;
        let area = list.inset(PAD, PAD);
        pen.note(area, area.y, t!("agent-transfer-empty"), p.text_dim);
        return;
    }
    let from = all.saturating_sub(panel.shown);
    let widest = ((list.w - 2.0 * PAD) * 0.82).max(0.0);
    let local = time::local_clock();
    let mut previous = None;
    let mut bubbles: Vec<Row<'_>> = (panel.records[from..].iter())
        .map(|record| {
            let stamp = time::Stamp::new(record.at, previous, &local);
            let date = stamp.divider(previous);
            previous = Some(stamp);
            Row {
                record,
                stamp,
                date,
                gap_after: GAP,
                h: panel
                    .row_heights
                    .get(&record.id)
                    .copied()
                    .unwrap_or(LINE + 34.0),
                measured: None,
            }
        })
        .collect();
    for index in 1..bubbles.len() {
        let before = bubbles[index - 1].record;
        let current = bubbles[index].record;
        if bubbles[index].date.is_none()
            && time::continues(before.at, current.at, before.incoming == current.incoming)
        {
            bubbles[index - 1].gap_after = 3.0;
        }
    }
    let earlier = if from > 0 { CHIP + GAP } else { 0.0 };
    // 未测量的行用上次的高度估算。每轮至少补齐一行，直到可见区域全部排好。
    let previous = panel.anchor.take();
    let original_up = panel.up;
    let height = loop {
        let height = bubbles
            .iter()
            .map(|b| b.h + b.gap_after + if b.date.is_some() { DIVIDER } else { 0.0 })
            .sum::<f32>()
            + earlier
            + GAP;
        panel.most = (height - list.h).max(0.0);
        panel.up = original_up;
        panel.anchor = history::restore(
            &bubbles,
            previous.as_ref(),
            &mut panel.up,
            panel.most,
            list.h,
        );
        let mut bottom = if panel.most > 0.0 {
            list.h + panel.up
        } else {
            height
        };
        let mut changed = false;
        for row in bubbles.iter_mut().rev() {
            bottom -= row.gap_after;
            if bottom <= 0.0 {
                break;
            }
            if bottom - row.h < list.h && row.measured.is_none() {
                let copied = panel.copied.as_deref() == Some(&row.record.id);
                let bubble = lay_out(pen, row.record, widest, row.stamp.clock(), copied);
                changed |= row.h != bubble.h;
                row.h = bubble.h;
                panel.row_heights.insert(row.record.id.clone(), row.h);
                row.measured = Some(bubble);
            }
            bottom -= row.h + if row.date.is_some() { DIVIDER } else { 0.0 };
        }
        if !changed {
            break height;
        }
    };
    if panel.up == 0.0 {
        panel.newer = false;
    }
    // 放得下时从上往下排。
    let mut y = match panel.most > 0.0 {
        true => list.bottom() - height + panel.up,
        false => list.y,
    } + GAP;
    if from > 0 {
        let label = t!("agent-transfer-earlier");
        let w = pen.small(label) + 16.0;
        let at = (list.x + ((list.w - w) / 2.0).round(), y);
        pen.chip(at, label, TransferHit::Earlier, list);
        y += earlier;
    }
    for row in bubbles {
        if let Some(date) = &row.date {
            if y + DIVIDER > list.y && y < list.bottom() {
                let x = list.x + (list.w - pen.small(date)) * 0.5;
                let row = Rect::new(list.x, y, list.w, DIVIDER);
                ui_text_small(pen.frame, pen.app, x, row, date, p.text_muted, list);
            }
            y += DIVIDER;
        }
        let Some(bubble) = row.measured else {
            y += row.h + row.gap_after;
            continue;
        };
        let x = match bubble.record.incoming {
            true => list.x + PAD,
            false => list.right() - PAD - bubble.w,
        };
        let rect = Rect::new(x, y, bubble.w, bubble.h);
        y += bubble.h + row.gap_after;
        if rect.bottom() > list.y && rect.y < list.bottom() {
            panel
                .bubbles
                .push((rect.intersect(list), bubble.record.id.clone()));
            draw_bubble(pen, &bubble, rect, panel, list);
        }
    }
    pen.app.agent.view.pictures.end_frame();
    if panel.most > 0.0 {
        let h = (list.h * list.h / height).max(24.0);
        let top = list.y + (list.h - h) * (1.0 - panel.up / panel.most);
        let thumb = Rect::new(list.right() - 6.0, top, 3.0, h);
        pen.frame.rounded(thumb, 1.5, p.text_dim.alpha(0.5));
    }
}

const DIVIDER: f32 = 30.0;

fn progress(record: &Record) -> bool {
    matches!(record.goods, Goods::File { size, .. } if size > 0)
        && (record.leg == Leg::Moving
            || (record.leg == Leg::Waiting && record.have > 0 && !record.preparing))
}

fn lay_out<'a>(
    pen: &mut Pen<'_, '_>,
    record: &'a Record,
    widest: f32,
    clock: String,
    copied: bool,
) -> Bubble<'a> {
    let inner = (widest - 2.0 * INSET).max(0.0);
    let size = pen.app.fonts.ui;
    let clock = if copied {
        format!("{} · {clock}", t!("agent-transfer-copied"))
    } else {
        clock
    };
    let footer = match record.leg {
        Leg::Done if record.incoming => clock,
        Leg::Done => format!("{clock} ✓✓"),
        Leg::Waiting if !record.preparing && record.have == 0 => format!("{clock} ◷"),
        _ => format!("{clock} · {}", state_text(record)),
    };
    let (lines, about) = match &record.goods {
        Goods::Text(text) => {
            let (short, mut cut) = match text.char_indices().nth(TEXT_CHARS) {
                Some((end, _)) => (&text[..end], true),
                None => (text.trim_end(), false),
            };
            let mut lines: Vec<String> = Vec::new();
            for line in short.lines() {
                match line.trim().is_empty() {
                    true => lines.push(String::new()),
                    false => {
                        let line = line.replace('\t', "    ");
                        let wrapped = git::log::wrap(pen.frame, size, &line, inner);
                        lines.extend(wrapped.into_iter().map(str::to_owned));
                    }
                }
                if lines.len() > TEXT_LINES {
                    break;
                }
            }
            cut |= lines.len() > TEXT_LINES;
            lines.truncate(TEXT_LINES);
            if let Some(last) = lines.last_mut().filter(|_| cut) {
                last.push('…');
            }
            (lines, footer)
        }
        Goods::File {
            name, size: bytes, ..
        } => {
            // 收好的显示它真正的名字，重名时加过编号。
            let landed = (record.path.as_deref().filter(|_| record.incoming))
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned());
            let name = landed.unwrap_or_else(|| name.clone());
            let name = ellipsize(pen.frame, &name, size, (inner - 20.0).max(0.0)).into_owned();
            let bytes = if progress(record) {
                format!(
                    "{} / {}",
                    size_text(record.have.min(*bytes)),
                    size_text(*bytes)
                )
            } else {
                size_text(*bytes)
            };
            (vec![name], format!("{bytes} · {footer}"))
        }
    };
    let is_file = matches!(record.goods, Goods::File { .. });
    let font = Font::ui(size);
    let mut w = lines
        .iter()
        .map(|line| pen.frame.measure(font, line).ceil() + 1.0)
        .fold(0.0, f32::max);
    if is_file {
        w += 20.0;
    }
    let small = pen.app.fonts.ui_small;
    let about = git::log::wrap(pen.frame, small, &about, inner)
        .into_iter()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    for line in about.lines() {
        w = w.max(pen.small(line));
    }
    if !record.leg.is_over() {
        w = w.max(pen.small(t!("common-cancel")) + 16.0);
    }
    w = w.min(inner);
    let mut h = lines.len() as f32 * LINE + about.lines().count() as f32 * 18.0;
    if progress(record) {
        w = inner;
        h += 10.0;
    }
    if !record.leg.is_over() {
        h += CHIP + 4.0;
    }
    let preview = preview::source(record);
    if preview.is_some() {
        w = w.max(inner.min(preview::WIDTH));
        h += preview::HEIGHT + 6.0;
    }
    let link = match &record.goods {
        Goods::Text(text) => links::preview(text),
        _ => None,
    };
    if link.is_some() {
        w = w.max(inner.min(240.0));
        h += links::CARD;
    }
    Bubble {
        link,
        record,
        preview,
        lines,
        about,
        w: w + 2.0 * INSET,
        h: h + 2.0 * 8.0,
    }
}

fn draw_bubble(
    pen: &mut Pen<'_, '_>,
    bubble: &Bubble<'_>,
    rect: Rect,
    panel: &TransferPanel,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let record = bubble.record;
    let fill = match record.incoming {
        true => p.hover,
        false => p.selected_unfocused,
    };
    pen.frame.rect_clipped(rect, 8.0, fill, clip);
    let (left, right) = (rect.x + INSET, rect.right() - INSET);
    let mut y = rect.y + 8.0;
    if let Some(source) = bubble.preview {
        let area = Rect::new(left, y, right - left, preview::HEIGHT);
        preview::draw(pen, panel, record, source, area, clip);
        y += preview::HEIGHT + 6.0;
    }
    let mut x = left;
    if matches!(record.goods, Goods::File { .. }) {
        let name = bubble.lines.first().map_or("", String::as_str);
        let at = (left, y + LINE / 2.0);
        draw_file_icon(pen.frame, pen.app, at, name, clip);
        x += 20.0;
    }
    let top = y;
    y = links::draw(pen, bubble, x, right, y, clip);
    if matches!(record.goods, Goods::Text(_)) {
        // Link targets are registered first and take precedence over copying the message.
        let body = Rect::new(left, top, right - left, y - top).intersect(clip);
        pen.hits.push((body, TransferHit::Copy(record.id.clone())));
    }
    if let Some(url) = bubble.link {
        links::card(
            pen,
            url,
            Rect::new(left, y, right - left, links::CARD - 4.0),
            clip,
        );
        y += links::CARD;
    }
    if progress(record) {
        let track = Rect::new(left, y + 3.0, right - left, 4.0);
        pen.frame.rect_clipped(track, 2.0, p.border, clip);
        let bar = Rect::new(left, track.y, track.w * share(record), 4.0);
        pen.frame.rect_clipped(bar, 2.0, p.accent, clip);
        y += 10.0;
    }
    let ink = match record.leg {
        Leg::Failed(_) => p.error,
        Leg::Expired => p.warning,
        _ => p.text_dim,
    };
    for line in bubble.about.lines() {
        let row = Rect::new(left, y, right - left, 18.0);
        let x = (right - pen.small(line)).max(left);
        ui_text_small(pen.frame, pen.app, x, row, line, ink, clip);
        y += 18.0;
    }
    if !record.leg.is_over() {
        pen.chip(
            (left, y + 4.0),
            t!("common-cancel"),
            TransferHit::Cancel(record.id.clone()),
            clip,
        );
    }
    let menu_w = pen.small("⋯") + 16.0;
    let menu_x = if record.incoming {
        rect.right()
    } else {
        rect.x - menu_w
    };
    let menu = Rect::new(menu_x, rect.y, menu_w, CHIP);
    if pen.over(rect.intersect(clip)) || pen.over(menu.intersect(clip)) {
        pen.chip(
            (menu_x, rect.y),
            "⋯",
            TransferHit::Menu(record.id.clone()),
            clip,
        );
    }
}

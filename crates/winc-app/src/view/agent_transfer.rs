//! 绘制「互传」卡片和侧栏的入口（状态和动作见 `crate::app::agent::transfer`）。
//!
//! 上面是接收文件夹；左边是设备，右边是和它的收发记录：发出的靠右，收到的靠左，最新的在最下面。

use std::path::Path;

use alula_host::phone::transfer::Record;
use alula_remote::{Goods, Leg};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::fields::{AREA_LINE, draw_area_field, wrap_area_field};
use super::*;
use crate::app::agent::AgentFocus;
use crate::app::agent::phone::Status;
use crate::app::agent::transfer::{TransferHit, TransferPanel, size_text, state_text};
use crate::app::{App, Focus};

/// 卡片的大小，窗口小时跟着变小。
const SIZE: (f32, f32) = (860.0, 660.0);
/// 卡片到窗口边缘至少留这么多。
const MARGIN: f32 = 16.0;
const PAD: f32 = 16.0;
const HEADER: f32 = 44.0;
/// 接收文件夹一行的高度。
const FOLDER: f32 = 36.0;
const LINE: f32 = 20.0;
const BUTTON: f32 = 28.0;
/// 记录下面的小按钮的高度。
const CHIP: f32 = 24.0;
/// 设备一列的宽度：平时的，和卡片窄时的。
const DEVICES: (f32, f32) = (210.0, 120.0);
/// 卡片比这更窄时设备一列用窄的。
const NARROW: f32 = 620.0;
/// 一台设备的高度。
const DEVICE: f32 = 48.0;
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

/// 侧栏的「互传」一行：右边是没传完的数量，收到了还没看过的有一个圆点。
pub(super) fn draw_entry(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    let p = &*app.palette;
    let (mx, my) = app.mouse_position();
    if rect.contains(mx, my) {
        frame.rect_clipped(rect, 5.0, p.hover, clip);
    }
    let middle = rect.y + rect.h / 2.0;
    icons::transfer(frame, (rect.x + 10.5, middle), p.text_muted, clip);
    let (count, new) = app.transfer_entry();
    let mut right = rect.right() - 8.0;
    if count > 0 {
        let count = t!("agent-transfer-unfinished", count = count);
        let w = frame.measure(Font::ui(app.fonts.ui_small), &count).ceil();
        right -= w;
        ui_text_small(frame, app, right, rect, &count, p.text_dim, clip);
        right -= 8.0;
    }
    if new {
        let dot = Rect::new(right - 7.0, middle - 3.5, 7.0, 7.0);
        frame.rect_clipped(dot, 3.5, p.accent, clip);
    }
    let title = t!("agent-transfer-title");
    ui_text_small(frame, app, rect.x + 20.0, rect, title, p.text, clip);
}

/// 画的时候要用的。
struct Pen<'a, 'f> {
    app: &'a App,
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
        let p = &*self.app.palette;
        let w = self.small(label) + 16.0;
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
    app.settle_transfer_panel();
    let Some(mut panel) = app.overlays.transfer.take() else {
        return;
    };
    let window = app.layout.window;
    let w = SIZE.0.min(window.w - 2.0 * MARGIN).max(0.0);
    let h = SIZE.1.min(window.h - 2.0 * MARGIN).max(0.0);
    let x = window.x + ((window.w - w) / 2.0).round();
    let y = window.y + ((window.h - h) / 2.0).round();
    let card = Rect::new(x, y, w, h);
    panel.card = card;

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let covered = frame.covered(card, RADIUS_CARD);
    frame.rect_except(window, 0.0, p.scrim, covered);
    draw_card_frame(frame, p, card, RADIUS_CARD);
    frame.rounded(card, RADIUS_CARD, p.editor_bg);
    let header = Rect::new(x, y, w, HEADER);
    let title = t!("agent-transfer-title");
    ui_text(frame, app, x + PAD, header, title, p.text, card);
    let mut pen = Pen {
        app,
        frame,
        hits: Vec::new(),
    };
    let close = Rect::new(card.right() - 36.0, y + 10.0, 24.0, 24.0);
    let over = pen.over(close);
    draw_button(pen.frame, p, close, card, over, false);
    icons::close(pen.frame, center(close), 7.0, p.text_muted, close);
    pen.hits.push((close, TransferHit::Close));

    let body = Rect::new(x, y + HEADER, w, (h - HEADER).max(0.0));
    let (status, devices) = {
        let hub = app.link.shared.agents.borrow();
        let all: Vec<Device> = (hub.phone.devices.iter())
            .map(|device| Device {
                id: device.id.clone(),
                name: device.name.clone(),
                online: device.online,
                unfinished: (hub.phone.transfers.as_ref())
                    .map_or(0, |all| all.unfinished(&device.id)),
                old: (hub.phone.transfers.as_ref())
                    .is_some_and(|all| all.is_able(&device.id) == Some(false)),
            })
            .collect();
        (hub.phone.status.clone(), all)
    };
    let mut caret = None;
    if status == Status::On {
        let folder = folder(&mut pen, &panel, body);
        let left = if w < NARROW { DEVICES.1 } else { DEVICES.0 };
        let rest = (body.bottom() - folder).max(0.0);
        let column = Rect::new(x, folder, left, rest);
        let edge = Rect::new(column.right(), folder, 1.0, rest);
        pen.frame.rect(edge, p.border);
        device_list(&mut pen, &panel, &devices, column);
        let right = Rect::new(edge.right(), folder, w - left - 1.0, rest);
        match devices
            .iter()
            .find(|d| Some(&d.id) == panel.device.as_ref())
        {
            Some(device) => caret = chat(&mut pen, &mut panel, device, right),
            None => {
                let area = right.inset(-PAD, -PAD);
                let end = pen.note(area, area.y, t!("agent-transfer-no-devices"), p.text_muted);
                let pair = t!("settings-agent-phone-pair-button");
                let at = (area.x, end + 12.0);
                pen.button(at, pair, ButtonRole::Primary, true, TransferHit::Pair);
            }
        }
    } else {
        let area = body.inset(-PAD, -PAD);
        let (text, label, hit) = match status {
            Status::Failed(problem) => {
                let hub = app.link.shared.agents.borrow();
                let text = problem.text(hub.phone.tried.unwrap_or_default());
                (text, t!("agent-transfer-look"), TransferHit::Phone)
            }
            _ => {
                let text = t!("agent-transfer-off").to_owned();
                (text, t!("agent-phone-turn-on"), TransferHit::TurnOn)
            }
        };
        let end = pen.note(area, area.y, &text, p.text_muted);
        let at = (area.x, end + 12.0);
        pen.button(at, label, ButtonRole::Primary, true, hit);
    }
    panel.hits = pen.hits;
    if caret.is_some() {
        app.ime.cursor = caret;
    }
    app.overlays.transfer = Some(panel);
}

/// 左边的一台设备。
struct Device {
    id: String,
    name: String,
    online: bool,
    unfinished: usize,
    /// App 太旧，不会互传。
    old: bool,
}

/// 接收文件夹一行，返回它下边的位置。
fn folder(pen: &mut Pen<'_, '_>, panel: &TransferPanel, body: Rect) -> f32 {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let (choose, open) = (t!("agent-transfer-change"), t!("agent-transfer-open"));
    let row = Rect::new(body.x, body.y, body.w, FOLDER);
    let y = row.y + (FOLDER - CHIP) / 2.0 - 4.0;
    let row = Rect::new(row.x, y, row.w, CHIP);
    let mut right = body.right() - PAD;
    right -= pen.small(choose) + 16.0;
    pen.chip((right, y), choose, TransferHit::ChooseFolder, body);
    let found = panel.folder.as_ref();
    if matches!(found, Some(Ok(_))) {
        right -= pen.small(open) + 16.0 + 6.0;
        pen.chip((right, y), open, TransferHit::OpenFolder, body);
    }
    let left = body.x + PAD;
    let room = (right - 12.0 - left).max(0.0);
    let mut bottom = body.y + FOLDER;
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

/// 左边一列：各台设备，最下面是「连接新设备」。
fn device_list(pen: &mut Pen<'_, '_>, panel: &TransferPanel, devices: &[Device], area: Rect) {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let small = pen.app.fonts.ui_small;
    let foot = Rect::new(area.x + 6.0, area.bottom() - 38.0, area.w - 12.0, 30.0);
    let mut y = area.y + 6.0;
    for device in devices {
        let row = Rect::new(area.x + 6.0, y, area.w - 12.0, DEVICE);
        // 放不下的不画；真的有这么多台时可以先撤销不用的。
        if row.bottom() > foot.y {
            break;
        }
        y += DEVICE + 2.0;
        if panel.device.as_ref() == Some(&device.id) {
            pen.frame.rounded(row, RADIUS_ROW, p.selected_unfocused);
        } else if pen.over(row) {
            pen.frame.rounded(row, RADIUS_ROW, p.hover);
        }
        let ink = if device.online { p.accent } else { p.text_dim };
        let dot = Rect::new(row.x + 8.0, row.y + 12.0, 8.0, 8.0);
        pen.frame.rounded(dot, 4.0, ink);
        let left = row.x + 24.0;
        let room = (row.right() - 6.0 - left).max(0.0);
        let first = Rect::new(left, row.y + 5.0, room, LINE);
        let name = ellipsize(pen.frame, &device.name, pen.app.fonts.ui, room);
        ui_text(pen.frame, pen.app, left, first, &name, p.text, row);
        let mut state = match device.online {
            true => t!("agent-phone-online").to_owned(),
            false => t!("agent-phone-offline").to_owned(),
        };
        let mut ink = p.text_dim;
        if device.old {
            (state, ink) = (t!("agent-transfer-old-app-short").to_owned(), p.warning);
        } else if device.unfinished > 0 {
            let count = t!("agent-transfer-unfinished", count = device.unfinished);
            // 窄的时候只放得下数量，在不在线看圆点。
            state = match area.w < DEVICES.0 {
                true => count,
                false => format!("{state} · {count}"),
            };
        }
        let second = Rect::new(left, row.y + 24.0, room, 18.0);
        let state = ellipsize(pen.frame, &state, small, room);
        ui_text_small(pen.frame, pen.app, left, second, &state, ink, row);
        pen.hits.push((row, TransferHit::Device(device.id.clone())));
    }
    if pen.over(foot) {
        pen.frame.rounded(foot, RADIUS_ROW, p.hover);
    }
    let at = (foot.x + 12.0, foot.y + foot.h / 2.0);
    icons::plus(pen.frame, at, 9.0, p.text_muted, foot);
    let label = t!("settings-agent-phone-pair");
    let label = ellipsize(pen.frame, label, small, (foot.w - 28.0).max(0.0));
    ui_text_small(
        pen.frame,
        pen.app,
        foot.x + 24.0,
        foot,
        &label,
        p.text_muted,
        foot,
    );
    pen.hits.push((foot, TransferHit::Pair));
}

/// 右边：记录和输入框，返回光标的位置。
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
    let wrap = wrap_area_field(pen.app, pen.frame, text_w, &mut panel.input, focused);
    let rows = (wrap.lines() as f32).clamp(ROWS.0, ROWS.1);
    let field_h = rows * AREA_LINE + 12.0;
    let buttons = area.bottom() - PAD - BUTTON;
    let field = Rect::new(area.x + PAD, buttons - 8.0 - field_h, field_w, field_h);
    let mut top = field.y - 10.0;

    let mut notes: Vec<(String, Color)> = Vec::new();
    if device.old {
        notes.push((t!("agent-transfer-old-app").to_owned(), p.warning));
    } else if !device.online {
        notes.push((t!("agent-transfer-offline").to_owned(), p.text_dim));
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
        wrap,
        hint,
        focused,
    );
    let choose = t!("agent-transfer-choose");
    let at = (field.x, buttons);
    let end = pen.button(at, choose, ButtonRole::Normal, true, TransferHit::Choose);
    let send = t!("agent-transfer-send");
    let font = Font::ui(pen.app.fonts.ui);
    let send_w = (pen.frame.measure(font, send) + 24.0).ceil();
    let left = (field.right() - send_w).max(end + 8.0);
    let ready = !panel.input.text().trim().is_empty();
    let role = ButtonRole::Primary;
    pen.button((left, buttons), send, role, ready, TransferHit::Send);
    let tip = t!("agent-transfer-drop");
    let row = Rect::new(end + 12.0, buttons, (left - end - 24.0).max(0.0), BUTTON);
    let tip = ellipsize(pen.frame, tip, size, row.w);
    ui_text_small(pen.frame, pen.app, row.x, row, &tip, p.text_dim, row);
    caret
}

/// 排好的一条记录。
struct Bubble<'a> {
    record: &'a Record,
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
        let area = list.inset(-PAD, -PAD);
        pen.note(area, area.y, t!("agent-transfer-empty"), p.text_dim);
        return;
    }
    let from = all.saturating_sub(panel.shown);
    let widest = ((list.w - 2.0 * PAD) * 0.82).max(0.0);
    let now = crate::app::agent::chat::saved_now();
    let bubbles: Vec<Bubble<'_>> = (panel.records[from..].iter())
        .map(|record| lay_out(pen, record, widest, now))
        .collect();
    let earlier = if from > 0 { CHIP + GAP } else { 0.0 };
    let height = bubbles.iter().map(|b| b.h + GAP).sum::<f32>() + earlier + GAP;
    panel.most = (height - list.h).max(0.0);
    panel.up = panel.up.clamp(0.0, panel.most);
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
    for bubble in bubbles {
        let x = match bubble.record.incoming {
            true => list.x + PAD,
            false => list.right() - PAD - bubble.w,
        };
        let rect = Rect::new(x, y, bubble.w, bubble.h);
        y += bubble.h + GAP;
        if rect.bottom() > list.y && rect.y < list.bottom() {
            draw_bubble(pen, &bubble, rect, panel.copied.as_deref(), list);
        }
    }
    if panel.most > 0.0 {
        let h = (list.h * list.h / height).max(24.0);
        let top = list.y + (list.h - h) * (1.0 - panel.up / panel.most);
        let thumb = Rect::new(list.right() - 6.0, top, 3.0, h);
        pen.frame.rounded(thumb, 1.5, p.text_dim.alpha(0.5));
    }
}

fn lay_out<'a>(pen: &mut Pen<'_, '_>, record: &'a Record, widest: f32, now: u64) -> Bubble<'a> {
    let inner = (widest - 2.0 * INSET).max(0.0);
    let size = pen.app.fonts.ui;
    let ago = crate::app::agent::chat::ago(now, record.at / 1000);
    let state = state_text(record);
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
            (lines, format!("{state} · {ago}"))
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
            let bytes = size_text(*bytes);
            (vec![name], format!("{bytes} · {state} · {ago}"))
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
    let chips: f32 = (chips(record, None).iter())
        .map(|(label, _)| pen.small(label) + 22.0)
        .sum();
    // 小按钮放不下时换行。
    let chip_rows = (chips / inner.max(1.0)).ceil().max(0.0);
    w = w.max(chips.min(inner)).min(inner);
    let mut h = lines.len() as f32 * LINE + about.lines().count() as f32 * 18.0;
    if record.leg == Leg::Moving {
        w = inner;
        h += 10.0;
    }
    h += chip_rows * (CHIP + 6.0);
    Bubble {
        record,
        lines,
        about,
        w: w + 2.0 * INSET,
        h: h + 2.0 * 8.0,
    }
}

/// 一条记录下面的按钮。
fn chips(record: &Record, copied: Option<&str>) -> Vec<(&'static str, TransferHit)> {
    let mut chips = Vec::new();
    if matches!(record.goods, Goods::Text(_)) {
        let label = match copied == Some(record.id.as_str()) {
            true => t!("agent-transfer-copied"),
            false => t!("agent-transfer-copy"),
        };
        chips.push((label, TransferHit::Copy(record.id.clone())));
    }
    if !record.leg.is_over() {
        let hit = TransferHit::Cancel(record.id.clone());
        chips.push((t!("common-cancel"), hit));
    }
    if record.incoming
        && record.leg == Leg::Done
        && let Some(path) = &record.path
    {
        let (open, show) = (path.clone(), path.clone());
        chips.push((t!("agent-transfer-open"), TransferHit::Open(open)));
        chips.push((t!("agent-transfer-reveal"), TransferHit::Reveal(show)));
        chips.push((t!("agent-transfer-hand"), TransferHit::Hand(path.clone())));
    }
    chips
}

fn draw_bubble(
    pen: &mut Pen<'_, '_>,
    bubble: &Bubble<'_>,
    rect: Rect,
    copied: Option<&str>,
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
    let mut x = left;
    if matches!(record.goods, Goods::File { .. }) {
        let name = bubble.lines.first().map_or("", String::as_str);
        let at = (left, y + LINE / 2.0);
        draw_file_icon(pen.frame, &p, at, name, clip);
        x += 20.0;
    }
    for line in &bubble.lines {
        let row = Rect::new(x, y, right - x, LINE);
        ui_text(pen.frame, pen.app, x, row, line, p.text, clip);
        y += LINE;
    }
    if record.leg == Leg::Moving {
        let track = Rect::new(left, y + 3.0, right - left, 4.0);
        let done = (record.have as f64 / record.size().max(1) as f64) as f32;
        pen.frame.rect_clipped(track, 2.0, p.border, clip);
        let bar = Rect::new(left, track.y, track.w * done.clamp(0.0, 1.0), 4.0);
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
        ui_text_small(pen.frame, pen.app, left, row, line, ink, clip);
        y += 18.0;
    }
    y += 6.0;
    let mut x = left;
    for (label, hit) in chips(record, copied) {
        let w = pen.small(label) + 16.0;
        if x > left && x + w > right + 1.0 {
            (x, y) = (left, y + CHIP + 6.0);
        }
        pen.chip((x, y), label, hit, clip);
        x += w + 6.0;
    }
}

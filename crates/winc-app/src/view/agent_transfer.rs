//! 绘制 Agent 面板里和一台设备的聊天（状态和动作见 `crate::app::agent::transfer`）。
//!
//! 顶上是设备的名字和在不在线，下面是接收文件夹，再下面是收发记录：发出的靠右，收到的靠左，最新的在
//! 最下面。

mod media;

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
            old: transfers.is_some_and(|all| all.is_able(&device.id) == Some(false)),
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
        (Status::On, Some(_)) if panel.media => media::draw(&mut pen, panel, body),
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
    /// App 太旧，不会互传。
    old: bool,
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
    let label = t!("agent-message-media");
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
        let area = list.inset(PAD, PAD);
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
            panel
                .bubbles
                .push((rect.intersect(list), bubble.record.id.clone()));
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
    chips.push(("⋯", TransferHit::Menu(record.id.clone())));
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

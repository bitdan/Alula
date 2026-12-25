//! 绘制「手机远程」卡片（状态和动作见 `crate::app::agent::phone::panel`）。
//!
//! 正文先从上到下排一遍，知道有多高以后再画：放得下时卡片跟着内容长，放不下时在卡片里滚动。

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use alula_remote::{Access, Device, Via};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::*;
use crate::app::agent::phone::address::{LocalAddress, NoAddress};
use crate::app::agent::phone::panel::{LEVELS, PhoneHit, access_detail, access_label};
use crate::app::agent::phone::{Pairing, Status};

/// 卡片的宽度，窗口窄时跟着变窄。
const WIDTH: f32 = 480.0;
/// 卡片到窗口边缘至少留这么多。
const MARGIN: f32 = 16.0;
const PAD: f32 = 20.0;
const HEADER: f32 = 44.0;
const LINE: f32 = 20.0;
const BUTTON: f32 = 28.0;
/// 二维码连同白边的边长。
const CODE: f32 = 228.0;
/// 二维码四周留的格数，规范要求至少 4 格。
const QUIET: i32 = 4;
/// 正文比这更窄时，说明放到二维码下面。
const BESIDE: f32 = 420.0;

/// 排好的一样东西，位置从正文的左上角算起。
enum Item {
    Text(Rect, String, Color, bool),
    Button(Rect, String, ButtonRole, PhoneHit),
    /// 一档权限：选中没有。
    Level(Rect, &'static str, bool, PhoneHit),
    Code(Rect),
    Dot(Rect, Color),
    Rule(Rect),
}

/// 从上往下排。
struct Column<'a, 'f> {
    app: &'a App,
    frame: &'a mut Frame<'f>,
    items: Vec<Item>,
    x: f32,
    w: f32,
    y: f32,
}

impl Column<'_, '_> {
    /// 一段折行的文字。
    fn text(&mut self, text: &str, color: Color, small: bool) {
        let size = match small {
            true => self.app.fonts.ui_small,
            false => self.app.fonts.ui,
        };
        for line in super::git::log::wrap(self.frame, size, text, self.w) {
            let rect = Rect::new(self.x, self.y, self.w, LINE);
            (self.items).push(Item::Text(rect, line.to_owned(), color, small));
            self.y += LINE;
        }
    }

    fn gap(&mut self, h: f32) {
        self.y += h;
    }

    fn button_width(&mut self, label: &str) -> f32 {
        (self.frame.measure(Font::ui(self.app.fonts.ui), label) + 24.0).ceil()
    }

    /// 一排按钮，放不下时换行。
    fn buttons(&mut self, buttons: &[(&str, ButtonRole, PhoneHit)]) {
        let mut x = self.x;
        for (label, role, hit) in buttons {
            let w = self.button_width(label).min(self.w);
            if x > self.x && x + w > self.x + self.w {
                (x, self.y) = (self.x, self.y + BUTTON + 6.0);
            }
            let rect = Rect::new(x, self.y, w, BUTTON);
            (self.items).push(Item::Button(rect, (*label).to_owned(), *role, hit.clone()));
            x += w + 8.0;
        }
        self.y += BUTTON;
    }

    /// 三档权限，下面写选中的是什么意思。
    fn levels(&mut self, now: Access, hit: impl Fn(Access) -> PhoneHit) {
        let mut x = self.x;
        for level in LEVELS {
            let label = access_label(level);
            let w = (self.frame.measure(Font::ui(self.app.fonts.ui_small), label) + 20.0).ceil();
            if x > self.x && x + w > self.x + self.w {
                (x, self.y) = (self.x, self.y + 28.0);
            }
            let rect = Rect::new(x, self.y, w, 24.0);
            (self.items).push(Item::Level(rect, label, level == now, hit(level)));
            x += w + 6.0;
        }
        self.y += 28.0;
        let color = match now {
            Access::FullAuto => self.app.palette.warning,
            _ => self.app.palette.text_dim,
        };
        self.text(access_detail(now), color, true);
    }

    fn rule(&mut self) {
        self.gap(14.0);
        (self.items).push(Item::Rule(Rect::new(self.x, self.y, self.w, 1.0)));
        self.gap(14.0);
    }
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut panel) = app.overlays.phone.take() else {
        return;
    };
    let shared = std::rc::Rc::clone(&app.link.shared);
    let hub = shared.agents.borrow();
    let window = app.layout.window;
    let w = WIDTH.min(window.w - 2.0 * MARGIN).max(0.0);
    let (items, height) = {
        let mut column = Column {
            app,
            frame,
            items: Vec::new(),
            x: PAD,
            w: (w - 2.0 * PAD).max(0.0),
            y: 0.0,
        };
        status(&mut column, &hub.phone);
        if hub.phone.status == Status::On {
            column.rule();
            pairing(&mut column, &hub.phone.pairing, &panel);
            column.rule();
            if let Some(found) = &hub.phone.addresses {
                addresses(&mut column, found, panel.copied_address.as_deref());
                column.rule();
            }
            devices(&mut column, &hub.phone);
        }
        column.gap(PAD);
        (column.items, column.y)
    };
    let room = (window.h - 2.0 * MARGIN - HEADER).max(0.0);
    let body_h = height.min(room);
    panel.most = (height - body_h).max(0.0);
    panel.scroll = panel.scroll.min(panel.most);
    let x = window.x + ((window.w - w) / 2.0).round();
    let y = window.y + ((window.h - HEADER - body_h) / 2.0).round();
    let card = Rect::new(x, y, w, HEADER + body_h);
    let body = Rect::new(x, y + HEADER, w, body_h);
    panel.card = card;
    panel.hits.clear();

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let covered = frame.covered(card, RADIUS_CARD);
    frame.rect_except(window, 0.0, p.scrim, covered);
    draw_card_frame(frame, p, card, RADIUS_CARD);
    frame.rounded(card, RADIUS_CARD, p.editor_bg);
    let header = Rect::new(x, y, w, HEADER);
    ui_text(
        frame,
        app,
        x + PAD,
        header,
        t!("agent-phone-title"),
        p.text,
        card,
    );
    let (mx, my) = app.mouse_position();
    let close = Rect::new(card.right() - 36.0, y + 10.0, 24.0, 24.0);
    draw_button(frame, p, close, card, close.contains(mx, my), false);
    icons::close(frame, center(close), 7.0, p.text_muted, close);
    panel.hits.push((close, PhoneHit::Close));

    let offset = (body.x, body.y - panel.scroll);
    let code = match &hub.phone.pairing {
        Pairing::Waiting(offer) => Some(&offer.code),
        _ => None,
    };
    let hits = &mut panel.hits;
    frame.within(body, |frame| {
        for item in items {
            draw_item(app, frame, item, offset, (body, code), hits);
        }
    });
    if panel.most > 0.0 {
        let h = (body.h * body.h / height).max(24.0);
        let top = body.y + (body.h - h) * panel.scroll / panel.most;
        let thumb = Rect::new(body.right() - 6.0, top, 3.0, h);
        frame.rounded(thumb, 1.5, p.text_dim.alpha(0.5));
    }
    // 剩余时间每秒变一次。
    if code.is_some() {
        app.watch_elapsed(Some(Instant::now()));
    }
    drop(hub);
    app.overlays.phone = Some(panel);
}

fn draw_item(
    app: &App,
    frame: &mut Frame<'_>,
    item: Item,
    (dx, dy): (f32, f32),
    (body, code): (Rect, Option<&qrcodegen::QrCode>),
    hits: &mut Vec<(Rect, PhoneHit)>,
) {
    let p = &*app.palette;
    let at = |r: Rect| Rect::new(r.x + dx, r.y + dy, r.w, r.h);
    let (mx, my) = app.mouse_position();
    let over = |rect: Rect| rect.intersect(body).contains(mx, my);
    match item {
        Item::Text(rect, text, color, small) => {
            let rect = at(rect);
            match small {
                true => ui_text_small(frame, app, rect.x, rect, &text, color, rect),
                false => ui_text(frame, app, rect.x, rect, &text, color, rect),
            };
        }
        Item::Button(rect, label, role, hit) => {
            let rect = at(rect);
            draw_action_button(app, frame, rect, &label, role, true, over(rect));
            hits.push((rect.intersect(body), hit));
        }
        Item::Level(rect, label, on, hit) => {
            let rect = at(rect);
            let (fill, ink) = match (on, over(rect)) {
                (true, _) => (p.selected, p.accent),
                (false, true) => (p.hover, p.text),
                (false, false) => (p.hover.alpha(p.hover.a * 0.5), p.text_muted),
            };
            frame.rounded(rect, RADIUS_ROW, fill);
            ui_text_small(frame, app, rect.x + 10.0, rect, label, ink, rect);
            hits.push((rect.intersect(body), hit));
        }
        Item::Code(rect) => {
            if let Some(code) = code {
                draw_code(frame, at(rect), code, body);
            }
        }
        Item::Dot(rect, color) => frame.rounded(at(rect), rect.w / 2.0, color),
        Item::Rule(rect) => frame.rect(at(rect), p.border),
    }
}

/// 二维码总是白底黑块：深色主题下反过来画，很多扫码程序认不出来。
fn draw_code(frame: &mut Frame<'_>, area: Rect, code: &qrcodegen::QrCode, clip: Rect) {
    frame.rounded(area, 6.0, Color::hex(0xFF_FF_FF));
    let cells = code.size() + 2 * QUIET;
    // 每格取整数个半像素，格子之间没有缝，也不会有的宽有的窄。
    let cell = (area.w * 2.0 / cells as f32).floor() / 2.0;
    let inset = ((area.w - cell * code.size() as f32) / 2.0).round();
    let black = Color::hex(0);
    for row in 0..code.size() {
        let mut from = None;
        // 连着的黑格画成一条。
        for column in 0..=code.size() {
            match (from, code.get_module(column, row)) {
                (None, true) => from = Some(column),
                (Some(start), false) => {
                    let rect = Rect::new(
                        area.x + inset + start as f32 * cell,
                        area.y + inset + row as f32 * cell,
                        (column - start) as f32 * cell,
                        cell,
                    );
                    frame.rect_clipped(rect, 0.0, black, clip);
                    from = None;
                }
                _ => {}
            }
        }
    }
}

/// 第一段：开着没有，出了什么事。
fn status(column: &mut Column<'_, '_>, phone: &crate::app::agent::phone::Phone) {
    let p = std::sync::Arc::clone(&column.app.palette);
    let port = phone.tried.unwrap_or_default();
    match &phone.status {
        Status::On => {
            let port = (phone.server.as_ref()).map_or(port, |server| server.port());
            let text = t!(
                "agent-phone-running",
                port = port.to_string(),
                count = phone.online()
            );
            column.text(&text, p.text_muted, false);
        }
        Status::Off if phone.stopping.is_some() => {
            column.text(t!("agent-phone-stopping"), p.text_muted, false);
        }
        Status::Off => {
            column.text(t!("agent-phone-off"), p.text_muted, false);
            column.gap(10.0);
            let on = t!("agent-phone-turn-on");
            column.buttons(&[(on, ButtonRole::Primary, PhoneHit::TurnOn)]);
        }
        Status::Failed(problem) => {
            use crate::app::agent::phone::Problem;
            column.text(&problem.text(port), p.error, false);
            column.gap(10.0);
            let retry = (t!("agent-phone-retry"), ButtonRole::Normal, PhoneHit::Retry);
            let first = match problem {
                Problem::PortInUse | Problem::PortDenied => {
                    let label = t!("agent-phone-change-port");
                    Some((label, ButtonRole::Primary, PhoneHit::Port))
                }
                Problem::Damaged => {
                    let label = t!("agent-phone-reset");
                    Some((label, ButtonRole::Destructive, PhoneHit::Reset))
                }
                Problem::Other(_) => None,
            };
            let buttons: Vec<_> = first.into_iter().chain([retry]).collect();
            column.buttons(&buttons);
        }
    }
}

/// 第二段：连接新设备。
fn pairing(
    column: &mut Column<'_, '_>,
    pairing: &Pairing,
    panel: &crate::app::agent::phone::panel::Panel,
) {
    let p = std::sync::Arc::clone(&column.app.palette);
    column.text(t!("settings-agent-phone-pair"), p.text, false);
    column.gap(6.0);
    let show = |label, role| [(label, role, PhoneHit::Pair)];
    match pairing {
        Pairing::Idle => {
            column.text(t!("agent-phone-pair-hint"), p.text_muted, true);
            column.gap(8.0);
            let label = t!("settings-agent-phone-pair-button");
            column.buttons(&show(label, ButtonRole::Primary));
        }
        Pairing::Waiting(offer) => {
            let side = CODE.min(column.w);
            let top = column.y;
            (column.items).push(Item::Code(Rect::new(column.x, top, side, side)));
            let (x, w) = (column.x, column.w);
            if w >= BESIDE {
                (column.x, column.w) = (x + side + 16.0, w - side - 16.0);
            } else {
                column.y += side + 10.0;
            }
            column.text(t!("agent-phone-scan"), p.text_muted, true);
            column.gap(6.0);
            let left = offer.until.saturating_duration_since(Instant::now());
            // 向上取整：显示 0:00 时已经不能用了。
            let left = left.as_secs() + u64::from(left.subsec_nanos() > 0);
            let time = format!("{}:{:02}", left / 60, left % 60);
            column.text(&t!("agent-phone-left", time = time), p.text, true);
            column.gap(6.0);
            for address in offer.addresses.iter().take(3) {
                column.text(address, p.text_dim, true);
            }
            column.gap(8.0);
            let label = match panel.copied {
                true => t!("agent-phone-copied"),
                false => t!("agent-phone-copy"),
            };
            column.buttons(&[(label, ButtonRole::Normal, PhoneHit::Copy)]);
            (column.x, column.w) = (x, w);
            column.y = column.y.max(top + side);
        }
        Pairing::Paired(name) => {
            let text = t!("agent-phone-paired", name = name.as_str());
            column.text(&text, p.accent, false);
            column.gap(8.0);
            column.buttons(&show(t!("agent-phone-pair-another"), ButtonRole::Normal));
        }
        Pairing::Expired => {
            column.text(t!("agent-phone-expired"), p.warning, false);
            column.gap(8.0);
            column.buttons(&show(t!("agent-phone-pair-again"), ButtonRole::Primary));
        }
        Pairing::NoAddress(why) => {
            column.text(why.text(), p.error, false);
            column.gap(8.0);
            column.buttons(&show(t!("agent-phone-retry"), ButtonRole::Normal));
        }
        Pairing::Failed => {
            column.text(t!("agent-phone-pair-failed"), p.error, false);
            column.gap(8.0);
            column.buttons(&show(t!("agent-phone-retry"), ButtonRole::Normal));
        }
    }
    column.gap(14.0);
    column.text(t!("agent-phone-new-access"), p.text_muted, true);
    column.gap(4.0);
    column.levels(panel.access, PhoneHit::PairAccess);
}

fn via_text(via: Via) -> &'static str {
    match via {
        Via::Lan => t!("agent-phone-via-lan"),
        Via::Tailscale => "Tailscale",
    }
}

/// 第三段：这台电脑的地址。
fn addresses(
    column: &mut Column<'_, '_>,
    found: &Result<Vec<LocalAddress>, NoAddress>,
    copied: Option<&str>,
) {
    let p = std::sync::Arc::clone(&column.app.palette);
    column.text(t!("agent-phone-addresses"), p.text, false);
    let found = match found {
        Ok(found) => found,
        Err(why) => {
            column.gap(4.0);
            return column.text(why.text(), p.warning, true);
        }
    };
    for address in found {
        column.gap(8.0);
        let label = match copied == Some(address.text.as_str()) {
            true => t!("agent-phone-copied"),
            false => t!("agent-phone-copy-address"),
        };
        let button = column.button_width(label);
        let (w, top) = (column.w, column.y);
        let rect = Rect::new(column.x + w - button, top + 6.0, button, BUTTON);
        let hit = PhoneHit::CopyAddress(address.text.clone());
        (column.items).push(Item::Button(
            rect,
            label.to_owned(),
            ButtonRole::Normal,
            hit,
        ));
        column.w = (w - button - 12.0).max(0.0);
        let via = via_text(address.via);
        match address.manual {
            true => column.text(&t!("agent-phone-manual", via = via), p.text_dim, true),
            false => column.text(via, p.text_dim, true),
        }
        column.text(&address.text, p.text, false);
        column.w = w;
    }
}

/// 设备连着时经过哪里，没连着时上次什么时候在线；不知道时为 `None`。
fn presence(device: &Device) -> Option<String> {
    if device.online {
        let via = device.via.map(via_text)?;
        return Some(t!("agent-phone-connected-via", via = via));
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let ago = crate::app::agent::chat::ago(now, device.seen? / 1000);
    Some(t!("agent-phone-last-seen", ago = ago))
}

/// 第四段：已配对的设备。
fn devices(column: &mut Column<'_, '_>, phone: &crate::app::agent::phone::Phone) {
    let devices: &[Device] = &phone.devices;
    let p = std::sync::Arc::clone(&column.app.palette);
    column.text(t!("settings-agent-phone-devices"), p.text, false);
    if devices.is_empty() {
        column.gap(4.0);
        column.text(t!("agent-phone-no-devices"), p.text_dim, true);
    }
    for (at, device) in devices.iter().enumerate() {
        column.gap(14.0);
        let revoke = t!("agent-phone-revoke");
        let button = column.button_width(revoke);
        let (x, w, top) = (column.x, column.w, column.y);
        let right = Rect::new(x + w - button, top, button, BUTTON);
        let hit = PhoneHit::Revoke(at);
        (column.items).push(Item::Button(
            right,
            revoke.to_owned(),
            ButtonRole::Destructive,
            hit,
        ));
        let color = if device.online { p.accent } else { p.text_dim };
        (column.items).push(Item::Dot(Rect::new(x, top + 10.0, 8.0, 8.0), color));
        let state = match device.online {
            true => t!("agent-phone-online"),
            false => t!("agent-phone-offline"),
        };
        let small = Font::ui(column.app.fonts.ui_small);
        let state_w = column.frame.measure(small, state).ceil() + 1.0;
        let room = (w - button - 16.0 - state_w - 18.0).max(0.0);
        let size = column.app.fonts.ui;
        let name = ellipsize(column.frame, &device.name, size, room).into_owned();
        let name_w = column.frame.measure(Font::ui(size), &name).ceil() + 1.0;
        let row = |x, w| Rect::new(x, top + 4.0, w, LINE);
        (column.items).push(Item::Text(row(x + 16.0, name_w), name, p.text, false));
        let state_x = x + 16.0 + name_w + 8.0;
        let state = Item::Text(row(state_x, state_w), state.to_owned(), color, true);
        column.items.push(state);
        (column.x, column.w) = (x + 16.0, w - 16.0);
        column.y = top + BUTTON;
        if let Some(text) = presence(device) {
            column.text(&text, p.text_dim, true);
        }
        column.gap(6.0);
        column.levels(device.access, |access| PhoneHit::DeviceAccess(at, access));
        let raised = phone.raised.get(&device.id).copied().unwrap_or(0);
        if raised > 0 && device.access != Access::FullAuto {
            // 降权限不会切回它以前开的。
            let text = t!("agent-phone-still-raised", count = raised);
            column.text(&text, p.warning, true);
        }
        (column.x, column.w) = (x, w);
    }
}

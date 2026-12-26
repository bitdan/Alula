//! 盖在窗口上的卡片：「PR」和「从 Issue 新建」共用的框架。
//!
//! 上面是标题，下面是按钮，都不动；中间的正文先从上到下排一遍，知道有多高以后再画，放不下时滚动。

use cpui_render::{Color, Font, Frame, Rect};

use super::*;
use crate::app::App;

/// 卡片的宽度，窗口窄时跟着变窄。
const WIDTH: f32 = 600.0;
/// 卡片到窗口边缘至少留这么多。
const MARGIN: f32 = 16.0;
const PAD: f32 = 20.0;
const HEADER: f32 = 44.0;
/// 底下一排按钮的高度，放不下时再加一排。
const FOOTER: f32 = 48.0;
pub(super) const LINE: f32 = 20.0;
pub(super) const BUTTON: f32 = 28.0;
/// 排好的一样东西，位置从正文的左上角算起。
pub(super) enum Item<H, F> {
    Text(Rect, String, Color, bool),
    Button(Rect, String, bool, H),
    /// 点了打开网页的一行：左边是圆点，右边是状态。
    Row(Rect, Color, String, &'static str, Option<H>),
    /// 点得动的一行：左边淡色的，中间放不下时截短的，右边淡色的。
    Line(Rect, String, String, String, H),
    /// 下拉：写着选中的，展开着没有。
    Choice(Rect, String, bool, H),
    /// 第几个 PR：选中没有。
    Tab(Rect, String, Color, bool, H),
    /// 打勾的选项。
    Check(Rect, &'static str, bool, H),
    Field(Rect, F),
    Rule(Rect),
    /// 垫在后面文字下面的底色。
    Fill(Rect),
}

/// 从上往下排。
pub(super) struct Column<'a, 'f, H, F> {
    pub(super) app: &'a App,
    pub(super) frame: &'a mut Frame<'f>,
    pub(super) items: Vec<Item<H, F>>,
    pub(super) x: f32,
    pub(super) w: f32,
    pub(super) y: f32,
}

impl<'a, 'f, H, F> Column<'a, 'f, H, F> {
    /// 从卡片正文的左上角开始排。
    pub(super) fn new(app: &'a App, frame: &'a mut Frame<'f>) -> Self {
        Self {
            app,
            frame,
            items: Vec::new(),
            x: PAD,
            w: (width(app) - 2.0 * PAD).max(0.0),
            y: 0.0,
        }
    }

    /// 排完了：各样东西和一共多高。
    pub(super) fn end(self) -> (Vec<Item<H, F>>, f32) {
        (self.items, self.y + 8.0)
    }

    /// 一段折行的文字，最多 `most` 行。
    pub(super) fn lines(&mut self, text: &str, color: Color, small: bool, most: usize) {
        let size = match small {
            true => self.app.fonts.ui_small,
            false => self.app.fonts.ui,
        };
        // 折行把换行当成空格，先分好行；空行也占一行。
        let mut lines = Vec::new();
        for line in text.lines() {
            match line.trim().is_empty() {
                true => lines.push(""),
                false => lines.extend(git::log::wrap(self.frame, size, line, self.w)),
            }
        }
        let cut = lines.len() > most;
        for (at, line) in lines.into_iter().take(most).enumerate() {
            let rect = Rect::new(self.x, self.y, self.w, LINE);
            let mut line = line.trim_end().to_owned();
            if cut && at + 1 == most {
                line.push_str(" …");
            }
            (self.items).push(Item::Text(rect, line, color, small));
            self.y += LINE;
        }
    }

    pub(super) fn text(&mut self, text: &str, color: Color, small: bool) {
        self.lines(text, color, small, usize::MAX);
    }

    pub(super) fn gap(&mut self, h: f32) {
        self.y += h;
    }

    pub(super) fn rule(&mut self) {
        self.gap(12.0);
        (self.items).push(Item::Rule(Rect::new(self.x, self.y, self.w, 1.0)));
        self.gap(12.0);
    }

    pub(super) fn field(&mut self, title: &str, field: F, h: f32) {
        let muted = self.app.palette.text_muted;
        self.text(title, muted, true);
        self.gap(2.0);
        let rect = Rect::new(self.x, self.y, self.w, h);
        self.items.push(Item::Field(rect, field));
        self.y += h;
        self.gap(10.0);
    }
}

/// 底下的一个按钮。
pub(super) type Action<H> = (&'static str, ButtonRole, bool, H);

/// 画好的卡片。
pub(super) struct Card<H> {
    /// 能点的地方。
    pub(super) hits: Vec<(Rect, H)>,
    pub(super) card: Rect,
    /// 能滚动的正文。
    pub(super) body: Rect,
    /// 正文滚动了多少，和最多能滚动多少。
    pub(super) scroll: f32,
    pub(super) most: f32,
}

/// 卡片多宽。
fn width(app: &App) -> f32 {
    WIDTH.min(app.layout.window.w - 2.0 * MARGIN).max(0.0)
}

/// 在窗口中间画一张卡片：标题和关闭按钮的去处、排好的正文、底下的按钮（主要的在前）、正文滚动了多少。
/// 输入框由 `field` 画，返回光标的位置。
pub(super) fn show<H, F>(
    (app, frame): (&App, &mut Frame<'_>),
    (title, leave): (&str, H),
    (items, height): (Vec<Item<H, F>>, f32),
    actions: Vec<Action<H>>,
    scroll: f32,
    mut field: impl FnMut(&mut Frame<'_>, Rect, F) -> Option<Rect>,
) -> (Card<H>, Option<Rect>) {
    let (window, w) = (app.layout.window, width(app));
    let (buttons, footer) = lay_out(app, frame, actions, w);
    let room = (window.h - 2.0 * MARGIN - HEADER - footer).max(0.0);
    let body_h = height.min(room);
    let most = (height - body_h).max(0.0);
    let scroll = scroll.min(most);
    let x = window.x + ((window.w - w) / 2.0).round();
    let y = window.y + ((window.h - HEADER - body_h - footer) / 2.0).round();
    let card = Rect::new(x, y, w, HEADER + body_h + footer);
    let body = Rect::new(x, y + HEADER, w, body_h);

    let p = &*app.palette;
    let covered = frame.covered(card, RADIUS_CARD);
    frame.rect_except(window, 0.0, p.scrim, covered);
    draw_card_frame(frame, p, card, RADIUS_CARD);
    frame.rounded(card, RADIUS_CARD, p.editor_bg);
    let header = Rect::new(x, y, w, HEADER);
    let room = (w - PAD - 44.0).max(0.0);
    let title = ellipsize(frame, title, app.fonts.ui, room);
    ui_text(frame, app, x + PAD, header, &title, p.text, card);
    let (mx, my) = app.mouse_position();
    let close = Rect::new(card.right() - 36.0, y + 10.0, 24.0, 24.0);
    draw_button(frame, p, close, card, close.contains(mx, my), false);
    icons::close(frame, center(close), 7.0, p.text_muted, close);
    let mut hits = vec![(close, leave)];

    let offset = (body.x, body.y - scroll);
    let mut caret = None;
    frame.within(body, |frame| {
        for item in items {
            match item {
                Item::Field(rect, which) => {
                    caret = caret.or(field(frame, shift(rect, offset), which));
                }
                item => draw_item(app, frame, item, offset, body, &mut hits),
            }
        }
    });
    if most > 0.0 {
        let h = (body.h * body.h / height).max(24.0);
        let top = body.y + (body.h - h) * scroll / most;
        let thumb = Rect::new(body.right() - 6.0, top, 3.0, h);
        frame.rounded(thumb, 1.5, p.text_dim.alpha(0.5));
    }
    for (rect, (label, role, on, hit)) in buttons {
        let rect = shift(rect, (x, body.bottom()));
        draw_action_button(app, frame, rect, label, role, on, rect.contains(mx, my));
        if on {
            hits.push((rect, hit));
        }
    }
    // 滚出去的点不到。
    hits.retain(|(rect, _)| rect.w > 0.0 && rect.h > 0.0);
    let card = Card {
        hits,
        card,
        body,
        scroll,
        most,
    };
    (card, caret)
}

pub(super) fn shift(rect: Rect, (dx, dy): (f32, f32)) -> Rect {
    Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h)
}

/// 排底下的按钮：靠右，第一个在最右边，放不下时往下换一排。返回各自的位置和一共多高。
fn lay_out<H>(
    app: &App,
    frame: &mut Frame<'_>,
    actions: Vec<Action<H>>,
    w: f32,
) -> (Vec<(Rect, Action<H>)>, f32) {
    if actions.is_empty() {
        return (Vec::new(), PAD);
    }
    let font = Font::ui(app.fonts.ui);
    let (mut right, mut y) = (w - PAD, 8.0);
    let mut buttons = Vec::new();
    for action in actions {
        let width = (frame.measure(font, action.0) + 24.0)
            .ceil()
            .min(w - 2.0 * PAD);
        if right < w - PAD && right - width < PAD {
            (right, y) = (w - PAD, y + BUTTON + 6.0);
        }
        buttons.push((Rect::new(right - width, y, width, BUTTON), action));
        right -= width + 8.0;
    }
    (buttons, y - 8.0 + FOOTER)
}

fn draw_item<H, F>(
    app: &App,
    frame: &mut Frame<'_>,
    item: Item<H, F>,
    offset: (f32, f32),
    body: Rect,
    hits: &mut Vec<(Rect, H)>,
) {
    let p = &*app.palette;
    let (mx, my) = app.mouse_position();
    let over = |rect: Rect| rect.intersect(body).contains(mx, my);
    match item {
        Item::Text(rect, text, color, small) => {
            let rect = shift(rect, offset);
            // 预览可能有几百行，只画露出来的。
            if rect.bottom() < body.y || rect.y > body.bottom() {
                return;
            }
            match small {
                true => ui_text_small(frame, app, rect.x, rect, &text, color, rect),
                false => ui_text(frame, app, rect.x, rect, &text, color, rect),
            };
        }
        Item::Button(rect, label, on, hit) => {
            let rect = shift(rect, offset);
            let role = ButtonRole::Normal;
            draw_action_button(app, frame, rect, &label, role, on, over(rect));
            if on {
                hits.push((rect.intersect(body), hit));
            }
        }
        Item::Row(rect, ink, name, state, hit) => {
            let rect = shift(rect, offset);
            if hit.is_some() && over(rect) {
                frame.rounded(rect, RADIUS_ROW, p.hover);
            }
            let dot = Rect::new(rect.x + 6.0, rect.y + rect.h / 2.0 - 4.0, 8.0, 8.0);
            frame.rounded(dot, 4.0, ink);
            let small = Font::ui(app.fonts.ui_small);
            let state_w = frame.measure(small, state).ceil();
            let right = rect.right() - 6.0 - state_w;
            ui_text_small(frame, app, right, rect, state, ink, rect);
            let left = rect.x + 22.0;
            let room = (right - 12.0 - left).max(0.0);
            let name = ellipsize(frame, &name, app.fonts.ui_small, room);
            ui_text_small(frame, app, left, rect, &name, p.text, rect);
            hits.extend(hit.map(|hit| (rect.intersect(body), hit)));
        }
        Item::Line(rect, lead, name, tail, hit) => {
            let rect = shift(rect, offset);
            if over(rect) {
                frame.rounded(rect, RADIUS_ROW, p.hover);
            }
            let small = app.fonts.ui_small;
            let measure = |frame: &mut Frame<'_>, text: &str| {
                let w = frame.measure(Font::ui(small), text).ceil();
                if w > 0.0 { w + 10.0 } else { 0.0 }
            };
            let left = rect.x + 6.0;
            ui_text_small(frame, app, left, rect, &lead, p.text_muted, rect);
            let left = left + measure(frame, &lead);
            // 窄的时候先让标题有地方。
            let tail = ellipsize(frame, &tail, small, rect.w * 0.4);
            let right = rect.right() + 4.0 - measure(frame, &tail);
            ui_text_small(frame, app, right, rect, &tail, p.text_dim, rect);
            let room = (right - 10.0 - left).max(0.0);
            let name = ellipsize(frame, &name, app.fonts.ui, room);
            ui_text(frame, app, left, rect, &name, p.text, rect);
            hits.push((rect.intersect(body), hit));
        }
        Item::Choice(rect, label, open, hit) => {
            let rect = shift(rect, offset);
            frame.rounded(rect.inset(-1.0, -1.0), RADIUS_ROW + 1.0, p.border);
            let fill = if open || over(rect) {
                p.hover
            } else {
                p.editor_bg
            };
            frame.rounded(rect, RADIUS_ROW, p.editor_bg);
            frame.rounded(rect, RADIUS_ROW, fill);
            let room = (rect.w - 32.0).max(0.0);
            let label = ellipsize(frame, &label, app.fonts.ui, room);
            ui_text(frame, app, rect.x + 8.0, rect, &label, p.text, rect);
            let at = (rect.right() - 13.0, rect.y + rect.h / 2.0);
            let to = match open {
                true => icons::Direction::Up,
                false => icons::Direction::Down,
            };
            icons::chevron(frame, at, 7.0, to, p.text_muted, rect);
            hits.push((rect.intersect(body), hit));
        }
        Item::Tab(rect, label, ink, on, hit) => {
            let rect = shift(rect, offset);
            let fill = match (on, over(rect)) {
                (true, _) => p.selected,
                (false, true) => p.hover,
                (false, false) => p.hover.alpha(p.hover.a * 0.5),
            };
            frame.rounded(rect, RADIUS_ROW, fill);
            ui_text_small(frame, app, rect.x + 10.0, rect, &label, ink, rect);
            hits.push((rect.intersect(body), hit));
        }
        Item::Check(rect, label, on, hit) => {
            let rect = shift(rect, offset);
            draw_check_option(app, frame, rect, label, on);
            hits.push((rect.intersect(body), hit));
        }
        Item::Fill(rect) => frame.rounded(shift(rect, offset), RADIUS_ROW, p.hover),
        Item::Rule(rect) => frame.rect(shift(rect, offset), p.border),
        // 要改输入框，由 `show` 画。
        Item::Field(..) => {}
    }
}

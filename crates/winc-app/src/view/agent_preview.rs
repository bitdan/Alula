//! The toolbar belongs to the editor. Only the rectangle below it hosts web content.
use super::{
    fields::{AREA_LINE, draw_area_field, draw_form_field, wrap_area_field},
    *,
};
use crate::app::{
    Focus,
    agent::{
        AgentFocus,
        preview::{
            Hit::{self, *},
            Panel,
        },
    },
};
use alula_preview::Mode;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let shown = app.preview_shown();
    let Some(mut panel) = app.agent.preview.take() else {
        return;
    };
    panel.hits.clear();
    if shown {
        let area = app.layout.editor;
        frame.rect(area, app.palette.editor_bg);
        let mut view = Toolbar {
            app,
            frame,
            p: &mut panel,
            area,
            x: area.x + 6.,
            y: area.y + 6.,
            row: 0.,
        };
        view.header();
        let bottom = if view.p.annotating && view.p.confirm.is_none() {
            view.tools()
        } else {
            area.bottom()
        };
        let bubble = view.p.expanded
            && view.p.frozen.is_some()
            && view.p.confirm.is_none()
            && bottom - view.y >= 140.
            && area.w >= 340.;
        if view.p.confirm.is_none() && !bubble {
            view.area.h = bottom - area.y;
            view.notes();
        }
        let top = (view.y + 2.).min(bottom);
        view.frame.rect_clipped(
            Rect::new(area.x, top - 1., area.w, 1.),
            0.,
            view.app.palette.border,
            area,
        );
        let width = if view.p.width == 0 {
            area.w
        } else {
            area.w.min(view.p.width as f32)
        };
        let page = Rect::new(
            area.x + (area.w - width) / 2.,
            top,
            width,
            (bottom - top).max(0.),
        );
        if bubble {
            view.p.page.arrange([0.; 4]);
            view.bubble(page);
        } else {
            view.p.page.arrange([page.x, page.y, page.w, page.h]);
        }
    } else {
        panel.page.arrange([0.; 4]);
    }
    app.agent.preview = Some(panel);
}

struct Toolbar<'a, 'b> {
    app: &'a mut App,
    frame: &'a mut Frame<'b>,
    p: &'a mut Panel,
    area: Rect,
    x: f32,
    y: f32,
    row: f32,
}

impl Toolbar<'_, '_> {
    fn newline(&mut self) {
        if self.row > 0. {
            self.y += self.row + 5.;
            self.x = self.area.x + 6.;
            self.row = 0.;
        }
    }
    fn slot(&mut self, w: f32, h: f32) -> Rect {
        let w = w.min(self.area.w - 12.);
        if self.x + w > self.area.right() - 6. {
            self.newline();
        }
        let r = Rect::new(self.x, self.y, w, h);
        self.row = self.row.max(h);
        self.x += w + 4.;
        r
    }
    fn hovered(&self, r: Rect) -> bool {
        let (x, y) = self.app.mouse_position();
        r.contains(x, y)
    }
    fn measure(&mut self, text: &str) -> f32 {
        self.frame.measure(Font::ui(self.app.fonts.ui), text).ceil() + 18.
    }
    fn button(&mut self, hit: Hit, text: &str, active: bool) {
        let w = if text.is_empty() {
            26.
        } else {
            self.measure(text)
        };
        let r = self.slot(w, 28.);
        if r.bottom() > self.area.bottom() {
            return;
        }
        let over = self.hovered(r);
        let enabled = self.p.enabled(hit);
        if enabled {
            self.p.hits.push((r, hit));
        }
        let palette = &self.app.palette;
        if !text.is_empty() {
            let primary = matches!(hit, Save | Draft | Confirm);
            let role = if primary {
                ButtonRole::Primary
            } else {
                ButtonRole::Normal
            };
            if active {
                draw_toggle(self.frame, palette, r, r, over, true);
                ui_text(self.frame, self.app, r.x + 9., r, text, palette.accent, r);
            } else {
                draw_action_button(self.app, self.frame, r, text, role, enabled, over);
            }
            return;
        }
        draw_button(self.frame, palette, r, r, over, active);
        let color = if active {
            palette.accent
        } else if over {
            palette.text
        } else {
            palette.text_muted
        };
        let at = center(r);
        match hit {
            Back | Forward => icons::chevron(
                self.frame,
                at,
                8.,
                if hit == Back {
                    icons::Direction::Left
                } else {
                    icons::Direction::Right
                },
                color,
                r,
            ),
            More => icons::more(self.frame, at, color, r),
            Pick(kind) => {
                let icon = match kind {
                    Mode::Element => icons::Icon::Locate,
                    Mode::Pen => icons::Icon::Edit,
                    Mode::Region => icons::Icon::WindowMaximize,
                    Mode::Label => icons::Icon::Type,
                };
                icons::draw(self.frame, icon, at, 15., 1.5, color, r);
            }
            Undo => icons::draw(self.frame, icons::Icon::Undo, at, 15., 1.5, color, r),
            Clear => icons::trash(self.frame, at, color, r),
            External => icons::external(self.frame, at, color, r),
            Reload => icons::refresh(self.frame, at, color, r),
            Close => icons::close(self.frame, at, 8., color, r),
            _ => {}
        }
    }
    fn field(&mut self, r: Rect, hit: Hit) {
        if r.bottom() > self.area.bottom() {
            return;
        }
        let address = hit == Address;
        let focus = if address {
            AgentFocus::PreviewAddress
        } else {
            AgentFocus::PreviewNote
        };
        let focused = self.app.focus == Focus::Agent(focus);
        let p = &self.app.palette;
        self.frame
            .rounded(r, RADIUS_ROW, if focused { p.accent } else { p.border });
        self.frame
            .rounded(r.inset(1., 1.), RADIUS_ROW - 1., p.editor_bg);
        self.p.hits.push((r, hit));
        let inner = r.inset(8., 4.);
        let caret = if address {
            draw_form_field(
                self.app,
                self.frame,
                inner,
                &mut self.p.address,
                "http://localhost:5173",
                focused,
            )
        } else {
            let font = Font::ui(self.app.fonts.ui);
            let wrap = wrap_area_field(
                self.app,
                self.frame,
                inner.w,
                &mut self.p.text,
                focused,
                font,
            );
            draw_area_field(
                self.app,
                self.frame,
                inner,
                &mut self.p.text,
                &wrap,
                focused,
                (font, t!("agent-preview-hint"), None),
            )
        };
        if caret.is_some() {
            self.app.ime.cursor = caret;
        }
    }
    fn line(&mut self, text: &str) {
        self.newline();
        let r = self.slot(self.area.w - 12., 21.);
        let text = agent_chat::ellipsize(self.frame, Font::ui(self.app.fonts.ui_small), text, r.w);
        ui_text_small(
            self.frame,
            self.app,
            r.x,
            r,
            &text,
            self.app.palette.text_muted,
            self.area,
        );
        self.newline();
    }
    fn header(&mut self) {
        if let Some(hit) = self.p.confirm {
            self.line(match hit {
                Close | Clear => t!("agent-preview-discard"),
                Remove => t!("agent-preview-remove-confirm"),
                _ => t!("agent-preview-replace"),
            });
            self.button(Confirm, t!("agent-chat-question-confirm"), false);
            self.button(Cancel, t!("agent-pull-panel-cancel"), false);
            self.newline();
            return;
        }
        let html = t!("agent-preview-html");
        let annotate = t!("agent-preview-annotate");
        let go = t!("agent-preview-go");
        let address = self.p.file.is_none() || self.p.more;
        let mut remaining = self.area.w - 12. - 90. - self.measure(annotate) - 4.;
        if address {
            remaining -= self.measure(go) + self.measure(html) + 8.;
        }
        if remaining < 90. {
            remaining = self.area.w - 12.;
        }
        let r = self.slot(remaining, 28.);
        if address {
            self.field(r, Address);
            self.button(Go, go, false);
            self.button(OpenHtml, html, false);
        } else if let Some(path) = &self.p.file {
            let label = agent_chat::ellipsize(
                self.frame,
                Font::ui(self.app.fonts.ui),
                &path.to_string_lossy(),
                r.w - 8.,
            );
            ui_text(
                self.frame,
                self.app,
                r.x + 4.,
                r,
                &label,
                self.app.palette.text_muted,
                r,
            );
            self.p.hits.push((r, More));
        }
        self.button(Annotate, annotate, self.p.annotating);
        self.button(Reload, "", false);
        self.button(More, "", self.p.more);
        self.button(Close, "", false);
        self.newline();
        if self.p.more {
            for hit in [Back, Forward, External] {
                self.button(hit, "", false);
            }
            let width = if self.p.width == 0 {
                t!("agent-preview-fit").to_owned()
            } else {
                self.p.width.to_string()
            };
            self.button(Width, &width, self.p.widths);
            self.button(
                Expand,
                if self.app.agent_chat_shown() {
                    t!("agent-preview-wide")
                } else {
                    t!("agent-preview-chat")
                },
                false,
            );
            self.newline();
        }
        if self.p.widths {
            for (n, label) in [
                (0, t!("agent-preview-fit")),
                (390, "390"),
                (768, "768"),
                (1280, "1280"),
            ] {
                self.button(SetWidth(n), label, self.p.width == n);
            }
            self.newline();
        }
    }
    // Reserve a native strip: the untrusted child webview cannot cover the draft button.
    fn tools(&mut self) -> f32 {
        let notes = format!("{} {}", t!("agent-preview-notes"), self.p.items.len());
        let buttons = [
            (Pick(Mode::Element), ""),
            (Pick(Mode::Pen), ""),
            (Pick(Mode::Region), ""),
            (Pick(Mode::Label), ""),
            (Undo, ""),
            (Clear, ""),
            (Clip, t!("agent-preview-clip")),
            (Notes, &notes),
            (Draft, t!("agent-preview-draft")),
            (Annotate, t!("agent-preview-finish")),
        ];
        let available = self.area.w - 12.;
        let mut rows = 1;
        let mut width = 0.;
        for (_, label) in buttons {
            let w = if label.is_empty() {
                26.
            } else {
                self.measure(label)
            };
            if width + w > available {
                rows += 1;
                width = 0.;
            }
            width += w + 4.;
        }
        let top = (self.area.bottom() - rows as f32 * 33. - 8.).max(self.y);
        let prev = (self.x, self.y, self.row);
        self.x = self.area.x
            + 6.
            + if rows == 1 {
                ((available - width + 4.) / 2.).max(0.)
            } else {
                0.
            };
        self.y = top + 6.;
        self.frame.rect(
            Rect::new(self.area.x, top, self.area.w, 1.),
            self.app.palette.border,
        );
        let start = self.x;
        if rows == 1 {
            let bar = Rect::new(start - 5., top + 1., width + 6., 38.);
            self.frame.rounded(bar, 10., self.app.palette.border);
            self.frame
                .rounded(bar.inset(1., 1.), 9., self.app.palette.editor_bg);
        }
        let first = self.p.hits.len();
        for (hit, label) in buttons {
            let active = match hit {
                Pick(mode) => self.p.mode == Some(mode),
                Clip => self.p.clip,
                Notes => self.p.expanded,
                _ => false,
            };
            self.button(hit, label, active);
        }
        let tool = self.p.hits[first..]
            .iter()
            .find(|(r, _)| self.hovered(*r))
            .map(|(_, hit)| *hit)
            .or_else(|| self.p.mode.map(Pick));
        let hint = match tool {
            Some(Pick(Mode::Element)) => t!("agent-preview-pick"),
            Some(Pick(Mode::Pen)) => t!("agent-preview-pen"),
            Some(Pick(Mode::Region)) => t!("agent-preview-area"),
            Some(Pick(Mode::Label)) => t!("agent-preview-label"),
            Some(Undo) => t!("agent-preview-undo"),
            Some(Clear) => t!("agent-preview-clear"),
            _ => "",
        };
        if !hint.is_empty() && start - self.area.x > self.measure(hint) {
            let r = Rect::new(self.area.x + 6., top + 6., start - self.area.x - 12., 28.);
            ui_text_small(
                self.frame,
                self.app,
                r.x,
                r,
                hint,
                self.app.palette.text_muted,
                r,
            );
        }
        (self.x, self.y, self.row) = prev;
        top
    }

    fn bubble(&mut self, page: Rect) {
        let Some(img) = &self.p.frozen else {
            return;
        };
        self.frame
            .pixels_scaled(page, img.width(), img.height(), img.as_raw(), page);
        let [x, y, _, h] = self.p.anchor.unwrap_or_default();
        let w = (page.w - 20.).min(390.);
        let height = AREA_LINE * 2. + 74.;
        let left = (page.x + x as f32 * page.w).clamp(page.x + 8., page.right() - w - 8.);
        let below = page.y + (y + h) as f32 * page.h + 10.;
        let top = if below + height < page.bottom() {
            below
        } else {
            (page.y + y as f32 * page.h - height - 10.)
                .clamp(page.y + 6., page.bottom() - height - 6.)
        };
        let card = Rect::new(left, top, w, height);
        self.frame.rounded(card, 10., self.app.palette.accent);
        self.frame
            .rounded(card.inset(1., 1.), 9., self.app.palette.editor_bg);
        self.area = card.inset(3., 3.);
        self.x = left + 9.;
        self.y = top + 9.;
        self.row = 0.;
        let r = self.slot(w - 18., AREA_LINE * 2. + 8.);
        self.field(r, Text);
        self.newline();
        self.button(Save, t!("agent-preview-save"), false);
        self.button(Resume, t!("agent-preview-resume"), false);
        if self.p.current.image.is_some() {
            self.button(Remove, t!("agent-preview-remove"), false);
        }
        self.p.body = card;
        self.p.most = 0.;
    }
    fn notes(&mut self) {
        self.p.most = 0.;
        self.p.body = Rect::default();
        if !self.p.expanded {
            return;
        }
        let top = self.y;
        let w = self.area.w - 12.;
        if !self.p.status.is_empty() {
            self.line(self.p.status);
        }
        if !self.p.current.facts.is_empty() {
            self.line(&self.p.current.facts.clone());
        }
        let h = 2. * AREA_LINE + 8.;
        let image = self
            .p
            .current
            .image
            .as_ref()
            .and_then(|pic| pic.preview.clone());
        if !self.p.large {
            let r = self.slot(if image.is_some() { w - 84. } else { w }, h);
            self.field(r, Text);
        }
        if let Some(img) = image {
            let r = if self.p.large {
                self.slot(w, (self.area.bottom() - self.y - 42.).clamp(32., 480.))
            } else {
                self.slot(80., h)
            };
            let (iw, ih) = (img.width(), img.height());
            let scale = (r.w / iw as f32).min(r.h / ih as f32);
            let thumb = r.inset(
                (r.w - iw as f32 * scale) / 2.,
                (r.h - ih as f32 * scale) / 2.,
            );
            self.frame
                .pixels_scaled(thumb, iw, ih, img.as_raw(), self.area);
            self.p.hits.push((r.intersect(self.area), Picture));
        }
        self.newline();
        if self.p.large {
            return;
        }
        self.button(Capture, t!("agent-preview-capture"), false);
        self.button(Save, t!("agent-preview-save"), false);
        if !self.p.annotating {
            self.button(Draft, t!("agent-preview-draft"), false);
        }
        if self.p.current.image.is_some() {
            self.button(Remove, t!("agent-preview-remove"), false);
        }
        self.newline();
        let rows = ((self.area.bottom() - self.y - 4.) / 33.).clamp(0., 3.) as usize;
        self.p.most = (self.p.items.len().saturating_sub(rows) * 33) as f32;
        self.p.scroll = self.p.scroll.min(self.p.most);
        let start = (self.p.scroll / 33.).round() as usize;
        let edit = t!("agent-preview-edit");
        let delete = t!("agent-comments-delete");
        let room = w - self.measure(edit) - self.measure(delete) - 8.;
        for i in start..(start + rows).min(self.p.items.len()) {
            let item = &self.p.items[i];
            let label = format!("{}. {}", i + 1, item.text.replace('\n', " "));
            let r = self.slot(room.max(30.), 28.);
            let text =
                agent_chat::ellipsize(self.frame, Font::ui(self.app.fonts.ui_small), &label, r.w);
            ui_text_small(
                self.frame,
                self.app,
                r.x,
                r,
                &text,
                self.app.palette.text_muted,
                self.area,
            );
            self.button(Edit(i), edit, self.p.editing == Some(i));
            self.button(Delete(i), delete, false);
            self.newline();
        }
        self.p.body = Rect::new(self.area.x, top, self.area.w, self.y - top);
    }
}

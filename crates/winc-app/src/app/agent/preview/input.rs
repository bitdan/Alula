use super::{AgentFocus, App, Focus, Hit, Panel};
use crate::app::{Drag, Hover};
use winc_i18n::t;
use winit::{
    event::{KeyEvent, MouseButton},
    keyboard::{Key, NamedKey},
};

impl Panel {
    pub(super) fn dirty(&self) -> bool {
        self.current.mark != 0
            || self.current.image.is_some()
            || !self.text.text().is_empty()
            || self.editing.is_some()
    }
    fn save(&mut self) -> bool {
        if self.text.text().trim().is_empty() {
            self.message(t!("agent-preview-first"));
            return false;
        }
        if self.editing.is_none() && self.items.len() >= 12 {
            self.message(t!("agent-preview-limit"));
            return false;
        }
        let mut item = std::mem::take(&mut self.current);
        item.text = self.text.text().trim().to_owned();
        if let Some(pic) = &mut item.image {
            pic.preview = None;
        }
        if let Some(i) = self.editing {
            self.items[i] = item;
        } else {
            self.items.push(item);
        }
        self.reset();
        true
    }
    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, h)| *h)
    }
    fn pick(&mut self, mode: Option<alula_preview::Mode>) {
        self.mode = mode;
        self.expanded = false;
        self.large = false;
        if mode.is_some() {
            self.next_mark += 1;
        }
        self.page.pick(mode, self.next_mark);
    }
}

impl App {
    pub(in crate::app::agent) fn click_preview(
        &mut self,
        button: MouseButton,
        x: f32,
        y: f32,
    ) -> bool {
        if !self.over_preview(x, y) {
            return false;
        }
        let Some(p) = self.agent.preview.as_ref() else {
            return false;
        };
        let hit = match button {
            MouseButton::Left => p.hit(x, y),
            MouseButton::Back => Some(Hit::Back),
            MouseButton::Forward => Some(Hit::Forward),
            _ => None,
        };
        if let Some(hit) = hit {
            p.page.focus_editor();
            if matches!(hit, Hit::Address | Hit::Text) {
                self.set_focus(Focus::Agent(if hit == Hit::Address {
                    AgentFocus::PreviewAddress
                } else {
                    AgentFocus::PreviewNote
                }));
                self.click_field(x, y);
            } else {
                self.preview_press(hit);
            }
            self.request_redraw();
        }
        true
    }
    pub(in crate::app::agent) fn hover_preview(&mut self, from: (f32, f32)) -> bool {
        let (x, y) = self.mouse_position();
        if !self.over_preview(x, y) {
            if self.over_preview(from.0, from.1) {
                self.request_redraw();
            }
            return false;
        }
        if self.pointer.drag != Drag::None {
            return false;
        }
        self.set_hover(Hover::None);
        self.update_cursor_icon();
        self.request_redraw();
        true
    }
    pub(in crate::app::agent) fn wheel_preview(&mut self, dy: f32) -> bool {
        let (x, y) = self.mouse_position();
        if !self.over_preview(x, y) {
            return false;
        }
        if let Some(p) = &mut self.agent.preview
            && p.body.contains(x, y)
        {
            if p.confirm.is_some() {
                return true;
            }
            if p.hit(x, y) == Some(Hit::Text) && p.text.view.last_row() >= 2 {
                p.text.wheel_scroll(-dy);
            } else {
                p.scroll = (p.scroll - dy).clamp(0., p.most);
            }
            self.request_redraw();
        }
        true
    }
    pub(in crate::app::agent) fn preview_key(&mut self, event: &KeyEvent, base: &str, cmd: bool) {
        let address = self.focus == Focus::Agent(AgentFocus::PreviewAddress);
        if self
            .agent
            .preview
            .as_ref()
            .is_some_and(|p| p.confirm.is_some())
        {
            if event.logical_key == Key::Named(NamedKey::Escape) {
                self.preview_press(Hit::Cancel);
                self.request_redraw();
            }
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                if let Some(p) = &mut self.agent.preview {
                    if p.large {
                        p.large = false;
                    } else if p.widths {
                        p.widths = false;
                    } else {
                        p.pick(None);
                        self.set_focus(Focus::Agent(AgentFocus::PreviewAddress));
                    }
                }
            }
            Key::Named(NamedKey::Enter) if address => self.preview_press(Hit::Go),
            Key::Named(NamedKey::Enter) if cmd => self.preview_press(Hit::Save),
            Key::Named(NamedKey::Enter) => self.edit_field(|f| f.insert("\n")),
            Key::Named(k @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if !address && !cmd => {
                let shift = self.pointer.modifiers.shift_key();
                if let Some(p) = &mut self.agent.preview {
                    p.text.move_vertical(*k == NamedKey::ArrowDown, shift);
                }
                self.reset_blink();
            }
            Key::Named(NamedKey::Tab) => {
                if let Some(p) = &mut self.agent.preview
                    && p.mode.is_some()
                {
                    p.pick(None);
                }
                if let Some(p) = &mut self.agent.preview {
                    p.message("");
                }
                self.set_focus(Focus::Agent(if address {
                    AgentFocus::PreviewNote
                } else {
                    AgentFocus::PreviewAddress
                }));
            }
            _ => self.on_key_field(event, base, cmd),
        }
        self.request_redraw();
    }

    fn preview_press(&mut self, hit: Hit) {
        use Hit::*;
        let Some(p) = &mut self.agent.preview else {
            return;
        };
        if !p.enabled(hit) {
            return;
        }
        let confirmed = hit == Confirm;
        let Some(hit) = (if confirmed {
            p.confirm.take()
        } else {
            p.confirm = None;
            p.close_request = None;
            Some(hit)
        }) else {
            return;
        };
        if !confirmed
            && (match hit {
                Close | Clear => p.dirty() || !p.items.is_empty(),
                Edit(_) | Pick(_) => p.dirty(),
                Remove => true,
                _ => false,
            })
        {
            p.confirm = Some(hit);
            p.scroll = 0.;
            return;
        }
        if hit != Width {
            p.widths = false;
        }
        match hit {
            Close => {
                let request = p.close_request.take();
                let doc = p.doc;
                if let Some(request) = request {
                    p.items.clear();
                    p.reset();
                    self.request_close(request);
                } else if let Some(i) = doc.and_then(|id| self.tab_index(id)) {
                    if let Some(p) = &mut self.agent.preview {
                        p.items.clear();
                        p.reset();
                    }
                    self.close_tab(i);
                } else {
                    self.agent.preview = None;
                    self.set_focus(Focus::Editor);
                }
            }
            Cancel => (),
            More => p.more = !p.more,
            Expand => {
                if self.agent_chat_shown() {
                    let dock = self.aux_tab_dock(crate::app::AuxTab::Agent);
                    self.set_dock_open(dock, false);
                } else {
                    self.open_agent_chat();
                }
                self.relayout();
            }
            Annotate => {
                p.annotating = !p.annotating;
                p.more = false;
                p.pick(None);
                p.frozen = None;
                p.expanded = p.annotating && p.dirty();
                p.sync_marks();
                self.set_focus(Focus::Editor);
            }
            Resume => {
                p.frozen = None;
                p.expanded = false;
                self.set_focus(Focus::Editor);
            }
            Clear | Undo => {
                p.pick(None);
                if hit == Clear {
                    p.items.clear();
                } else if !p.dirty() {
                    p.items.pop();
                }
                p.reset();
                self.set_focus(Focus::Editor);
            }
            OpenHtml => self.pick_preview_html(),
            Go => {
                let url = p.address.text().to_owned();
                p.navigate(&url);
            }
            External => {
                if let Some(url) = p.page.url() {
                    let _ = crate::system::open_url(&url);
                }
            }
            Back | Forward => p.page.history(hit == Forward),
            Reload => p.page.reload(),
            Width => p.widths = !p.widths,
            SetWidth(w) => {
                p.width = w;
                p.more = false;
            }
            Clip => p.clip = !p.clip,
            Notes => {
                let open = !p.expanded || p.frozen.is_some();
                if p.mode.is_some() {
                    p.pick(None);
                }
                p.frozen = None;
                p.expanded = open;
                p.large = false;
                p.scroll = 0.;
                if open {
                    self.set_focus(Focus::Agent(AgentFocus::PreviewNote));
                }
            }
            Pick(_) | Capture if p.page.url().is_none() => {
                p.message(t!("agent-preview-invalid"));
                self.set_focus(Focus::Agent(AgentFocus::PreviewAddress));
            }
            Pick(kind) => {
                p.reset();
                p.pick((p.mode != Some(kind)).then_some(kind));
            }
            Capture => p.capture(super::PendingCapture::FullPage),
            Picture => {
                p.large = !p.large;
                p.scroll = 0.;
            }
            Remove => {
                p.current.image = None;
                p.large = false;
            }
            Save => {
                if p.save() && p.annotating {
                    p.expanded = false;
                    self.set_focus(Focus::Editor);
                }
            }
            Edit(i) => {
                p.reset();
                let Some(item) = p.items.get(i) else {
                    return;
                };
                p.current = item.clone();
                if let Some(pic) = &mut p.current.image {
                    pic.preview = pic.decode_preview();
                }
                p.editing = Some(i);
                p.text.set_text(&p.current.text);
                p.message("");
                self.set_focus(Focus::Agent(AgentFocus::PreviewNote));
            }
            Delete(i) if i < p.items.len() => {
                p.items.remove(i);
                p.sync_marks();
                if p.editing == Some(i) {
                    p.reset();
                } else if let Some(j) = p.editing
                    && j > i
                {
                    p.editing = Some(j - 1);
                }
            }
            Draft => {
                if !p.text.text().trim().is_empty() && !p.save() {
                    return;
                }
                if p.dirty() || p.items.is_empty() {
                    p.message(t!("agent-preview-first"));
                    return;
                }
                let labels = [
                    t!("agent-preview-instruction"),
                    t!("agent-preview-evidence"),
                    t!("agent-preview-attachment"),
                ];
                let Some((text, images)) = alula_preview::draft(&p.items, labels) else {
                    p.message(t!("agent-preview-reduce"));
                    return;
                };
                let target = p.target.clone();
                let result = self.preview_draft(&target, &text, images);
                if let Some(p) = &mut self.agent.preview {
                    if result.is_ok() {
                        p.items.clear();
                        p.reset();
                    }
                    p.message(result.unwrap_or_else(|s| s));
                }
            }
            _ => {}
        }
    }
}

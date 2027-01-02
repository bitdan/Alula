//! Shared preview controls and annotations; only page construction is platform-specific.
mod input;
use super::AgentFocus;
use crate::{
    app::{App, Focus},
    field::TextField,
};
use alula_preview::{Event, Mode, Note, Page};
use cpui_render::Rect;
use std::path::PathBuf;
use winc_i18n::t;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Back,
    Forward,
    Reload,
    Address,
    Go,
    OpenHtml,
    Annotate,
    More,
    Undo,
    Clear,
    Resume,
    Expand,
    External,
    Close,
    Width,
    SetWidth(u32),
    Clip,
    Pick(Mode),
    Notes,
    Text,
    Picture,
    Remove,
    Capture,
    Save,
    Draft,
    Edit(usize),
    Delete(usize),
    Confirm,
    Cancel,
}

enum PendingCapture {
    // The native editor needs the viewport even when the user opted out of attachments.
    Comment { attachment: Option<[f64; 4]> },
    FullPage,
}

pub(crate) struct Panel {
    id: u64,
    site: Option<alula_preview::Site>,
    target: (u64, PathBuf, PathBuf),
    pub(in crate::app) doc: Option<winc_editor::DocumentId>,
    pub(crate) file: Option<PathBuf>,
    pub(crate) annotating: bool,
    pub(crate) more: bool,
    pub(crate) frozen: Option<alula_preview::Snapshot>,
    pub(crate) anchor: Option<[f64; 4]>,
    next_mark: u64,
    close_request: Option<crate::app::CloseRequest>,
    pub(crate) page: Box<dyn Page>,
    pub(crate) address: TextField,
    pub(crate) text: TextField,
    pub(crate) current: Note,
    pub(crate) items: Vec<Note>,
    pub(crate) editing: Option<usize>,
    pub(crate) confirm: Option<Hit>,
    pub(crate) mode: Option<Mode>,
    pub(crate) clip: bool,
    pub(crate) expanded: bool,
    pub(crate) large: bool,
    pub(crate) widths: bool,
    pub(crate) width: u32,
    pub(crate) status: &'static str,
    pub(crate) hits: Vec<(Rect, Hit)>,
    pub(crate) scroll: f32,
    pub(crate) most: f32,
    pub(crate) body: Rect,
    pending: Option<PendingCapture>,
}

impl Panel {
    #[cfg(any(windows, test))]
    fn new(
        id: u64,
        target: (u64, PathBuf, PathBuf),
        doc: Option<winc_editor::DocumentId>,
        page: Box<dyn Page>,
    ) -> Self {
        Self {
            id,
            site: None,
            target,
            doc,
            file: None,
            annotating: false,
            more: false,
            frozen: None,
            anchor: None,
            next_mark: 0,
            close_request: None,
            page,
            address: TextField::default().shared(Default::default(), 4096),
            text: TextField::multiline().shared(Default::default(), 1200),
            current: Note::default(),
            items: Vec::new(),
            editing: None,
            confirm: None,
            mode: None,
            clip: false,
            expanded: false,
            large: false,
            widths: false,
            width: 0,
            status: "",
            hits: Vec::new(),
            scroll: 0.,
            most: 0.,
            body: Rect::default(),
            pending: None,
        }
    }
    fn message(&mut self, status: &'static str) {
        if !status.is_empty() {
            self.frozen = None;
        }
        self.status = status;
        self.expanded = true;
        self.large = false;
        self.scroll = 0.;
    }
    fn navigate(&mut self, url: &str) {
        if self.page.navigate(url) {
            if self.site.as_ref().is_some_and(|site| !site.owns(url)) {
                self.site = None;
                self.file = None;
            }
        } else {
            self.message(t!("agent-preview-invalid"));
        }
    }
    fn sync_marks(&self) {
        let mut ids: Vec<_> = self.items.iter().map(|n| n.mark).collect();
        if self.editing.is_none() && self.current.mark != 0 {
            ids.push(self.current.mark);
        }
        self.page.marks(&ids, self.annotating);
    }
    fn reset(&mut self) {
        self.frozen = None;
        self.anchor = None;
        self.editing = None;
        self.current = Note::default();
        self.text.set_text("");
        self.large = false;
        self.status = "";
        self.sync_marks();
    }
    fn capture(&mut self, purpose: PendingCapture) {
        self.pending = Some(purpose);
        self.page.capture();
    }
    pub(crate) fn enabled(&self, hit: Hit) -> bool {
        self.pending.is_none()
            || matches!(
                hit,
                Hit::Close
                    | Hit::Confirm
                    | Hit::Cancel
                    | Hit::Address
                    | Hit::Go
                    | Hit::External
                    | Hit::Text
            )
    }
}

impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl App {
    fn preview_target(&self) -> (u64, PathBuf, PathBuf) {
        let session = self.agent.chat.get();
        (session.id, session.dir.clone(), self.agent_cwd())
    }

    pub(super) fn drop_project_preview(&mut self) {
        self.agent.preview = None;
    }

    fn preview_root(&self) -> Option<&std::path::Path> {
        let panel = self.agent.preview.as_ref()?;
        self.editor
            .root()
            .filter(|root| !winc_backend::is_remote(root) && *root == panel.target.2)
    }

    fn pick_preview_html(&mut self) {
        use crate::app::workspace::files::Pick;
        if self.preview_root().is_none() {
            if let Some(p) = &mut self.agent.preview {
                p.message(t!("agent-preview-html-project"));
            }
        } else if let Some(p) = &self.agent.preview {
            self.pick(Pick::Agent(super::AgentPick::PreviewHtml(p.id)));
        }
    }

    #[cfg(windows)]
    pub(in crate::app::agent) fn previewable_html(&self, path: &std::path::Path) -> bool {
        self.editor
            .root()
            .is_some_and(|r| !winc_backend::is_remote(r) && path.starts_with(r))
            && path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
    }

    #[cfg(windows)]
    pub(in crate::app::agent) fn open_project_html(&mut self, path: &std::path::Path) {
        self.open_web_preview(None);
        if let Some(p) = &self.agent.preview
            && p.target == self.preview_target()
        {
            self.preview_html(p.id, path);
        }
    }

    pub(in crate::app) fn confirm_preview_close(
        &mut self,
        request: &crate::app::CloseRequest,
    ) -> bool {
        let Some(p) = &self.agent.preview else {
            return false;
        };
        let Some(id) = p.doc else {
            return false;
        };
        if let crate::app::CloseRequest::Tabs(pane, ids) = request
            && (!ids.contains(&id) || Self::tab_survives(&self.editor, *pane, id))
        {
            return false;
        }
        if !p.dirty() && p.items.is_empty() {
            return false;
        }
        let Some(index) = self.editor.documents.iter().position(|d| d.id == id) else {
            return false;
        };
        self.activate_tab(index);
        if let Some(p) = &mut self.agent.preview {
            p.close_request = Some(request.clone());
            p.confirm = Some(Hit::Close);
        }
        self.request_redraw();
        true
    }

    pub(super) fn preview_html(&mut self, id: u64, path: &std::path::Path) {
        let root = self.preview_root().map(std::path::Path::to_owned);
        let Some(p) = self.agent.preview.as_mut().filter(|p| p.id == id) else {
            return;
        };
        let Some(root) = root else {
            p.message(t!("agent-preview-html-project"));
            return;
        };
        match alula_preview::Site::open(&root, path) {
            Ok((site, url)) if p.page.navigate(&url) => {
                p.site = Some(site);
                p.file = path.strip_prefix(&root).ok().map(std::path::Path::to_owned);
                p.more = false;
                #[cfg(windows)]
                if let Some(doc) = p.doc
                    && self.editor.active().is_some_and(|d| d.id == doc)
                    && !self
                        .editor
                        .documents
                        .iter()
                        .any(|d| d.path.as_deref() == Some(path))
                {
                    self.open_path_then(path, move |app| {
                        if app.agent.preview.as_ref().is_some_and(|p| p.id == id)
                            && let Some(i) = app.tab_index(doc)
                        {
                            app.activate_tab(i);
                        }
                    });
                }
            }
            _ => p.message(t!("agent-preview-html-error")),
        }
        self.request_redraw();
    }

    #[cfg(windows)]
    pub(in crate::app) fn open_web_preview(&mut self, url: Option<&str>) {
        use super::AgentEvent;
        use crate::app::UserEvent;
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.sync_agent_folder();
        let target = self.preview_target();
        if let Some(id) = self.agent.preview.as_ref().and_then(|p| p.doc)
            && let Some(i) = self.editor.documents.iter().position(|d| d.id == id)
        {
            self.activate_tab(i);
        }
        if let Some(panel) = &mut self.agent.preview {
            if panel.target != target {
                panel.message(t!("agent-preview-target"));
                self.request_redraw();
                return;
            }
        } else {
            let (Some(window), Some(proxy)) = (self.system_window(), self.link.proxy.clone())
            else {
                return;
            };
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let result = alula_preview::Browser::new(window.as_ref(), move |event| {
                let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Preview(id, event)));
            });
            let Ok(browser) = result else {
                self.flash(t!("agent-preview-failed"));
                if let Some(url) = url {
                    let _ = crate::system::open_url(url);
                }
                return;
            };
            self.auto_save_active();
            let index = self.editor.open_page(t!("agent-preview-browser"));
            let doc = self.editor.documents[index].id;
            self.agent.preview = Some(Panel::new(id, target, Some(doc), Box::new(browser)));
            self.activate_tab(index);
        }
        if let (Some(panel), Some(url)) = (&mut self.agent.preview, url) {
            panel.navigate(url);
        }
        self.set_focus(Focus::Agent(AgentFocus::PreviewAddress));
        self.request_redraw();
    }

    // Settings animations may reuse a cached frame and skip the normal view pass.
    pub(super) fn hide_obscured_preview(&mut self) {
        if !self.preview_shown()
            && let Some(panel) = &mut self.agent.preview
        {
            panel.page.arrange([0.; 4]);
        }
    }

    pub(crate) fn is_browser_tab(&self, id: winc_editor::DocumentId) -> bool {
        self.agent
            .preview
            .as_ref()
            .is_some_and(|p| p.doc == Some(id))
    }

    pub(crate) fn preview_shown(&self) -> bool {
        if self.agent.preview.is_none()
            || self.settings.open
            || self.git.panel.full && self.git_panel_shown()
            || self.search_dialog.open
            || self.bars.find.open
            || self.bars.goto_input.is_some()
            || self.layout.editor.w < 240.
            || self.layout.editor.h < 100.
        {
            return false;
        }
        let o = &self.overlays;
        let hidden = self
            .agent
            .preview
            .as_ref()
            .is_some_and(|p| p.doc != self.editor.active().map(|d| d.id))
            || o.picker.open
            || o.project_icon_dialog.is_some()
            || o.form_dialog.is_some()
            || o.alert.is_some()
            || o.context_menu.is_some()
            || o.aside.is_some()
            || o.new_chat.is_some()
            || o.picture.is_some()
            || o.issues.is_some()
            || o.pulls.is_some()
            || o.phone.is_some()
            || o.plugin_input.is_some()
            || self.popup().is_some();
        !hidden
    }

    pub(in crate::app) fn over_preview(&self, x: f32, y: f32) -> bool {
        self.preview_shown() && self.layout.editor.contains(x, y)
    }

    pub(super) fn preview_event(&mut self, id: u64, event: Event) {
        let shown = self.preview_shown();
        let Some(p) = self.agent.preview.as_mut().filter(|p| p.id == id) else {
            return;
        };
        let epoch = p.page.epoch();
        let mut focus = false;
        match event {
            Event::Navigation(n) if n == epoch => {
                p.pending = None;
                p.frozen = None;
                p.anchor = None;
                p.mode = None;
                p.status = "";
            }
            Event::Loaded(n, url) if n == epoch => {
                if p.site.is_some() {
                    p.file = alula_preview::project_path(&url);
                }
                p.address.set_text(&url);
            }
            Event::Selection(n, detail, clip) if n == epoch && p.mode.take().is_some() => {
                if !detail.is_empty() {
                    p.current.facts = detail;
                    p.current.mark = p.next_mark;
                    p.anchor = clip.filter(|a| a.iter().all(|v| v.is_finite()));
                    p.sync_marks();
                    if let Some(rect) = p.anchor {
                        p.capture(PendingCapture::Comment {
                            attachment: p.clip.then_some(rect),
                        });
                    } else {
                        focus = true;
                    }
                }
            }
            Event::Capture(n, data) if n == epoch => {
                let Some(purpose) = p.pending.take() else {
                    return;
                };
                if let PendingCapture::Comment { attachment: clip } = purpose {
                    p.frozen = alula_preview::snapshot(&data);
                    if clip.is_some() {
                        p.current.image = alula_preview::Picture::capture(&data, clip);
                    }
                    focus = p.frozen.is_some() && (clip.is_none() || p.current.image.is_some());
                } else if let Some(image) = alula_preview::Picture::capture(&data, None) {
                    p.current.image = Some(image);
                    focus = true;
                }
                if !focus {
                    p.message(t!("agent-preview-capture-error"));
                }
            }
            _ => return,
        }
        if focus {
            p.message("");
            if shown {
                p.page.focus_editor();
                self.set_focus(Focus::Agent(AgentFocus::PreviewNote));
                self.reset_blink();
            }
        }
        self.request_redraw();
    }

    fn preview_draft(
        &mut self,
        target: &(u64, PathBuf, PathBuf),
        text: &str,
        images: Vec<Vec<u8>>,
    ) -> Result<&'static str, &'static str> {
        if &self.preview_target() != target || self.agent_wants_worktree() {
            return Err(t!("agent-preview-target"));
        }
        if !self.agent_wanted() {
            return Err(t!("agent-chat-disabled"));
        }
        if !self.agent_chat_shown() {
            self.open_agent_chat();
        }
        if &self.preview_target() != target || !self.agent_chat_shown() {
            return Err(t!("agent-preview-target"));
        }
        let mut paths = Vec::new();
        for image in images {
            let Some((_, path)) =
                alula_host::media::Library::user().and_then(|lib| lib.add(&image).ok())
            else {
                return Err(t!("agent-preview-image"));
            };
            paths.push(path);
        }
        self.append_preview_text(text);
        for path in paths {
            self.attach_path_to_agent(&path);
        }
        self.focus_agent_input();
        self.reset_blink();
        Ok(t!("agent-preview-saved"))
    }

    fn append_preview_text(&mut self, text: &str) {
        let field = &mut self.agent.view.input;
        field.move_to_edge(true, false);
        if !field.text().is_empty() {
            field.insert("\n\n");
        }
        field.insert(text);
    }
}

#[cfg(test)]
mod tests {
    use crate::app::snapshot::blank_app;
    use winc_i18n::t;

    #[test]
    fn rejects_other_sessions_and_projects() {
        let mut app = blank_app(false);
        let mut target = app.preview_target();
        target.0 = target.0.wrapping_add(1);
        assert_eq!(
            app.preview_draft(&target, "wrong session", vec![]),
            Err(t!("agent-preview-target"))
        );
        target = app.preview_target();
        target.2.push("another");
        assert_eq!(
            app.preview_draft(&target, "wrong project", vec![]),
            Err(t!("agent-preview-target"))
        );
        assert!(app.agent.view.input.text().is_empty());
    }

    #[test]
    fn appends_after_unicode_draft_without_replacing_selected_text() {
        let mut app = blank_app(false);
        app.agent.view.input.set_text("先检查 👀");
        app.agent.view.input.select_all();
        app.append_preview_text("修改按钮");
        assert_eq!(app.agent.view.input.text(), "先检查 👀\n\n修改按钮");
    }
}

#[cfg(test)]
mod controls_tests;

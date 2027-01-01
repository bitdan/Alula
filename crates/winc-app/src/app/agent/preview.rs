//! Windows child views live and die with this editor window.
use super::AgentEvent;
use crate::app::{App, UserEvent};
use alula_preview::{Action, Browser, Event};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use winc_i18n::t;

pub(super) struct Panel {
    id: u64,
    target: (u64, PathBuf, PathBuf),
    doc: Option<winc_editor::DocumentId>,
    browser: Browser,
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

    pub(in crate::app) fn open_web_preview(&mut self, url: Option<&str>) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.sync_agent_folder();
        let doc = self.editor.active().map(|d| d.id);
        let target = self.preview_target();
        if let Some(panel) = &mut self.agent.preview {
            panel.doc = doc;
            if panel.target != target {
                panel.browser.status(t!("agent-preview-target"), false);
                self.request_redraw();
                return;
            }
        } else {
            let (Some(window), Some(proxy)) = (self.system_window(), self.link.proxy.clone())
            else {
                return;
            };
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let zh = winc_i18n::active_tag().starts_with("zh");
            let result = Browser::new(window.as_ref(), zh, move |event| {
                let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Preview(id, event)));
            });
            let Ok(browser) = result else {
                self.flash(t!("agent-preview-failed"));
                if let Some(url) = url {
                    let _ = crate::system::open_url(url);
                }
                return;
            };
            self.agent.preview = Some(Panel {
                id,
                target,
                doc,
                browser,
            });
        }
        if let (Some(panel), Some(url)) = (&self.agent.preview, url) {
            panel.browser.navigate(url);
        }
        self.request_redraw();
    }

    pub(super) fn layout_web_preview(&mut self) {
        if self.agent.preview.is_none() {
            return;
        }
        let o = &self.overlays;
        let hidden = self
            .agent
            .preview
            .as_ref()
            .is_some_and(|p| p.doc != self.editor.active().map(|d| d.id))
            || o.picker.open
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
        let r = self.layout.editor;
        let area = if hidden {
            [0.; 4]
        } else {
            [r.x, r.y, r.w, r.h]
        };
        if let Some(panel) = &mut self.agent.preview {
            panel.browser.arrange(area);
        }
    }

    pub(super) fn preview_event(&mut self, id: u64, event: Event) {
        let Some(panel) = self.agent.preview.as_mut().filter(|p| p.id == id) else {
            return;
        };
        match panel.browser.handle(event) {
            Some(Action::Close) => self.agent.preview = None,
            Some(Action::External(url)) => {
                let _ = crate::system::open_url(&url);
            }
            Some(Action::Draft(text, images)) => {
                let target = panel.target.clone();
                let message = self.preview_draft(&target, &text, images);
                if let Some(p) = &self.agent.preview {
                    p.browser
                        .status(message.unwrap_or_else(|error| error), message.is_ok());
                }
            }
            None => {}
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

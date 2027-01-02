use crate::{Event, Mode, Page, local_url};
#[cfg(test)]
mod tests;
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use windows_core::w;
use winit::{
    dpi::{LogicalPosition, LogicalSize},
    window::Window,
};
use wry::{
    NewWindowResponse, Rect, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
};

type Post = Rc<dyn Fn(Event)>;

/// The Windows page renderer.
pub struct Browser {
    page: WebView,
    post: Post,
    origin: Rc<Cell<Option<url::Origin>>>,
    epoch: Rc<Cell<u64>>,
    picking: Rc<Cell<bool>>,
    loaded: Rc<Cell<bool>>,
    layout: Option<([f32; 4], bool)>,
}
fn builder(context: &mut wry::WebContext) -> WebViewBuilder<'_> {
    WebViewBuilder::new_with_web_context(context)
        .with_devtools(false)
        .with_incognito(true)
        .with_visible(false)
        .with_focused(false)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
}

impl Browser {
    /// Build the page on the UI thread.
    ///
    /// # Errors
    /// Returns the runtime error if the page cannot be created.
    pub fn new(window: &Window, post: impl Fn(Event) + 'static) -> wry::Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let profile = format!(
            "preview-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let mut context = wry::WebContext::new(
            std::env::var_os("LOCALAPPDATA")
                .map(|p| std::path::PathBuf::from(p).join("Alula/Preview")),
        );
        let post: Post = Rc::new(post);
        let origin = Rc::new(Cell::new(None::<url::Origin>));
        let epoch = Rc::new(Cell::new(0u64));
        let allowed = origin.clone();
        let generation = epoch.clone();
        let send = post.clone();
        let gate = epoch.clone();
        let deliver = post.clone();
        let loaded = post.clone();
        let ready = Rc::new(Cell::new(false));
        let shown = ready.clone();
        let token = epoch.clone();
        let picking = Rc::new(Cell::new(false));
        let armed = picking.clone();
        let source = origin.clone();
        let reset = picking.clone();
        let page = builder(&mut context)
            .with_profile_name(profile)
            .with_on_page_load_handler(move |state, url| {
                if matches!(state, wry::PageLoadEvent::Finished)
                    && let Some(mut url) = local_url(&url)
                {
                    shown.set(true);
                    url.set_query(None);
                    url.set_fragment(None);
                    loaded(Event::Loaded(token.get(), url.into()));
                }
            })
            .with_navigation_handler(move |raw| {
                let expected = allowed.take();
                let ok = local_url(&raw).is_some_and(|u| Some(u.origin()) == expected);
                allowed.set(expected);
                if ok {
                    reset.set(false);
                    generation.set(generation.get().wrapping_add(1));
                    send(Event::Navigation(generation.get()));
                }
                ok
            })
            .with_initialization_script_for_main_only(include_str!("pick.js"), true)
            .with_ipc_handler(move |req| {
                if !armed.get() || req.body().len() > 8192 {
                    return;
                }
                let expected = source.take();
                let ok = local_url(&req.uri().to_string())
                    .is_some_and(|url| Some(url.origin()) == expected);
                source.set(expected);
                if ok
                    && let Ok(mut v) = serde_json::from_str::<Value>(req.body())
                    && v["epoch"].as_u64() == Some(gate.get())
                    && let Some(detail) = v["detail"].as_str().map(str::to_owned)
                {
                    armed.set(false);
                    let clip = serde_json::from_value(v["clip"].take()).ok();
                    deliver(Event::Selection(gate.get(), detail, clip));
                }
            })
            .build_as_child(window)?;
        Ok(Self {
            page,
            origin,
            epoch,
            post,
            picking,
            loaded: ready,
            layout: None,
        })
    }
}

impl Page for Browser {
    fn arrange(&mut self, area: [f32; 4]) {
        let [x, y, w, h] = area;
        let show = w > 0. && h > 0. && self.loaded.get();
        if self.layout == Some((area, show)) {
            return;
        }
        self.layout = Some((area, show));
        if show {
            let _ = self.page.set_bounds(Rect {
                position: LogicalPosition::new(x, y).into(),
                size: LogicalSize::new(w, h).into(),
            });
        }
        let _ = self.page.set_visible(show);
    }
    fn epoch(&self) -> u64 {
        self.epoch.get()
    }
    fn url(&self) -> Option<String> {
        local_url(&self.page.url().ok()?).map(Into::into)
    }
    fn navigate(&self, raw: &str) -> bool {
        let Some(url) = local_url(raw) else {
            return false;
        };
        self.origin.set(Some(url.origin()));
        self.page.load_url(url.as_str()).is_ok()
    }
    fn reload(&self) {
        let _ = self.page.reload();
    }
    fn history(&self, forward: bool) {
        let _ = self.page.evaluate_script(if forward {
            "history.forward()"
        } else {
            "history.back()"
        });
    }
    fn focus_editor(&self) {
        let _ = self.page.focus_parent();
    }
    fn pick(&self, mode: Option<Mode>, mark: u64) {
        self.picking.set(mode.is_some());
        let kind = match mode {
            Some(Mode::Element) => "element",
            Some(Mode::Region) => "region",
            Some(Mode::Pen) => "pen",
            Some(Mode::Label) => "label",
            None => "",
        };
        let _ = self.page.evaluate_script(&format!(
            "window.__alulaPick?.({}, {}, {mark})",
            json!(kind),
            self.epoch.get()
        ));
        if mode.is_some() {
            let _ = self.page.focus();
        }
    }
    fn marks(&self, ids: &[u64], visible: bool) {
        let _ = self
            .page
            .evaluate_script(&format!("window.__alulaMarks?.({}, {visible})", json!(ids)));
    }
    #[allow(
        unsafe_code,
        reason = "The WebView2 COM capture API requires unsafe calls"
    )]
    fn capture(&self) {
        let send = self.post.clone();
        let id = self.epoch.get();
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |res, data| {
                let image = if res.is_ok() {
                    serde_json::from_str::<Value>(&data)
                        .ok()
                        .and_then(|v| v["data"].as_str().map(str::to_owned))
                } else {
                    None
                };
                send(Event::Capture(id, image.unwrap_or_default()));
                Ok(())
            }));
        // SAFETY: the controller lives on this UI thread. WebView2 retains the COM
        // callback, which only holds an event sender, never a window reference.
        let result = unsafe {
            self.page.webview().CallDevToolsProtocolMethod(
                w!("Page.captureScreenshot"),
                w!(r#"{"format":"jpeg","quality":82,"captureBeyondViewport":false}"#),
                &handler,
            )
        };
        if result.is_err() {
            (self.post)(Event::Capture(id, String::new()));
        }
    }
}

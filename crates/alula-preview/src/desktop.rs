use crate::local_url;
#[cfg(test)]
mod tests;
use base64::{Engine, engine::general_purpose::STANDARD};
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

/// UI-thread notifications from the two child views.
#[derive(Debug)]
pub enum Event {
    /// Trusted toolbar command.
    Control(String),
    /// Untrusted page evidence and navigation generation.
    Selection(u64, String),
    /// A new document is loading.
    Navigation(u64),
    /// Completed navigation.
    Loaded(u64, String),
    /// Screenshot result for one document.
    Capture(u64, String),
}

/// User requests handled by the owning editor.
pub enum Action {
    /// Destroy the panel.
    Close,
    /// Open this URL in the system browser.
    External(String),
    /// Append text and JPEGs to the input.
    Draft(String, Vec<Vec<u8>>),
}

type Post = Rc<dyn Fn(Event)>;

/// A local preview and an isolated toolbar.
pub struct Browser {
    bar: WebView,
    page: WebView,
    post: Post,
    origin: Rc<Cell<Option<url::Origin>>>,
    epoch: Rc<Cell<u64>>,
    picking: Rc<Cell<bool>>,
    with_image: bool,
    expanded: bool,
    width: u32,
    layout: Option<([f32; 4], bool, u32)>,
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
    /// Build the two child windows on the UI thread.
    ///
    /// # Errors
    /// Returns the runtime error if either view cannot be created.
    pub fn new(window: &Window, zh: bool, post: impl Fn(Event) + 'static) -> wry::Result<Self> {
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
        let send = post.clone();
        let html = include_str!("bar.html").replace("__LANG__", if zh { "zh-CN" } else { "en-US" });
        // NavigateToString reports the full data URL on NavigationStarting.
        let trusted = format!(
            "data:text/html;charset=utf-8;base64,{}",
            STANDARD.encode(&html)
        );
        let bar = builder(&mut context)
            .with_html(html)
            .with_navigation_handler(move |url| url == trusted || url == "about:blank")
            .with_ipc_handler(move |req| {
                if req.body().len() <= 12 * 1024 * 1024 {
                    send(Event::Control(req.into_body()));
                }
            })
            .build_as_child(window)?;
        let allowed = origin.clone();
        let generation = epoch.clone();
        let send = post.clone();
        let gate = epoch.clone();
        let deliver = post.clone();
        let loaded = post.clone();
        let token = epoch.clone();
        let picking = Rc::new(Cell::new(false));
        let armed = picking.clone();
        let source = origin.clone();
        let page = builder(&mut context)
            .with_profile_name(profile)
            .with_on_page_load_handler(move |state, url| {
                if matches!(state, wry::PageLoadEvent::Finished) {
                    loaded(Event::Loaded(token.get(), url));
                }
            })
            .with_navigation_handler(move |raw| {
                let expected = allowed.take();
                let ok = local_url(&raw).is_some_and(|u| Some(u.origin()) == expected);
                allowed.set(expected);
                if ok {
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
                    && serde_json::from_str::<Value>(req.body()).is_ok_and(|value| {
                        value["epoch"].as_u64() == Some(gate.get()) && value["detail"].is_string()
                    })
                {
                    armed.set(false);
                    deliver(Event::Selection(gate.get(), req.into_body()));
                }
            })
            .build_as_child(window)?;
        Ok(Self {
            bar,
            page,
            origin,
            epoch,
            post,
            picking,
            with_image: false,
            expanded: false,
            width: 0,
            layout: None,
        })
    }

    /// Fit the views to the logical editor rectangle, hiding them for an empty area.
    pub fn arrange(&mut self, area: [f32; 4]) {
        let key = (area, self.expanded, self.width);
        if self.layout == Some(key) {
            return;
        }
        self.layout = Some(key);
        let [x, y, w, h] = area;
        let header = if (410.0..680.0).contains(&w) {
            90.0
        } else {
            48.0
        };
        let top = if self.expanded {
            (h * 0.5).clamp(header + 100., header + 240.)
        } else {
            header
        };
        let width = if self.width == 0 {
            w
        } else {
            w.min(self.width as f32)
        };
        let visible = w >= 240. && h >= 100.;
        let bounds = |x, y, w, h| Rect {
            position: LogicalPosition::new(x, y).into(),
            size: LogicalSize::new(w, h).into(),
        };
        if visible {
            let _ = self.bar.set_bounds(bounds(x, y, w, top.min(h)));
            let _ = self.page.set_bounds(bounds(
                x + (w - width) / 2.,
                y + top,
                width,
                (h - top).max(1.),
            ));
        }
        let _ = self.bar.set_visible(visible);
        let _ = self.page.set_visible(
            visible
                && h > top
                && self
                    .page
                    .url()
                    .ok()
                    .is_some_and(|u| local_url(&u).is_some()),
        );
    }

    fn update(&self, name: &str, value: &str) {
        let _ = self.bar.evaluate_script(&format!(
            "window.receive?.({}, {})",
            json!(name),
            json!(value)
        ));
    }

    /// Report the result of a draft request.
    pub fn status(&self, message: &str, saved: bool) {
        if saved {
            let _ = self.bar.focus_parent();
        }
        self.update(if saved { "saved" } else { "status" }, message);
    }

    /// Bind the page to a new user-selected local origin.
    pub fn navigate(&self, raw: &str) {
        if let Some(url) = local_url(raw) {
            self.origin.set(Some(url.origin()));
            if self.page.load_url(url.as_str()).is_ok() {
                return;
            }
        }
        self.update("error", "url");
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
            self.update("error", "capture")
        }
    }

    /// Process one notification on the owning window thread.
    pub fn handle(&mut self, event: Event) -> Option<Action> {
        match event {
            Event::Loaded(id, raw) if id == self.epoch.get() => {
                self.layout = None;
                if let Some(mut url) = local_url(&raw) {
                    url.set_query(None);
                    url.set_fragment(None);
                    self.update("address", url.as_str());
                }
            }
            Event::Navigation(id) if id == self.epoch.get() => {
                self.picking.set(false);
                self.layout = None;
                self.update("navigate", "");
            }
            Event::Selection(id, body) if id == self.epoch.get() => {
                let value: Value = serde_json::from_str(&body).ok()?;
                if value["epoch"].as_u64() != Some(id) {
                    return None;
                }
                let detail = value["detail"].as_str()?;
                self.picking.set(false);
                if !detail.is_empty() && self.with_image {
                    self.update("pending", &body);
                    self.capture();
                    return None;
                }
                if !detail.is_empty() {
                    self.expanded = true;
                }
                self.update("selected", detail);
            }
            Event::Capture(id, image) if id == self.epoch.get() && !image.is_empty() => {
                self.expanded = true;
                self.update("image", &image);
            }
            Event::Capture(..) => self.update("error", "capture"),
            Event::Control(body) => {
                let msg: Value = serde_json::from_str(&body).ok()?;
                let arg = msg["value"].as_str().unwrap_or("");
                match msg["action"].as_str()? {
                    "close" => return Some(Action::Close),
                    "open" => self.navigate(arg),
                    "expand" => self.expanded = arg == "1",
                    "width" => self.width = arg.parse().unwrap_or(0),
                    "external" => {
                        return local_url(&self.page.url().ok()?)
                            .map(|url| Action::External(url.to_string()));
                    }
                    "reload" => {
                        let _ = self.page.reload();
                    }
                    "back" => {
                        let _ = self.page.evaluate_script("history.back()");
                    }
                    "forward" => {
                        let _ = self.page.evaluate_script("history.forward()");
                    }
                    "pick" if local_url(&self.page.url().ok()?).is_some() => {
                        self.picking.set(matches!(arg, "element" | "region"));
                        self.with_image = msg["capture"] == true;
                        self.expanded = false;
                        let _ = self.page.evaluate_script(&format!(
                            "window.__alulaPick?.({}, {})",
                            json!(arg),
                            self.epoch.get()
                        ));
                    }
                    "pick" => self.update("error", "url"),
                    "capture"
                        if self
                            .page
                            .url()
                            .ok()
                            .is_some_and(|url| local_url(&url).is_some()) =>
                    {
                        self.capture()
                    }
                    "capture" => self.update("error", "url"),
                    "draft" => return draft(&msg),
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }
}

fn draft(msg: &Value) -> Option<Action> {
    let text = msg["value"].as_str()?.trim();
    let pictures = msg["images"].as_array()?;
    if text.is_empty() || text.len() > 65536 || pictures.len() > 4 {
        return None;
    }
    let images = pictures
        .iter()
        .map(|p| {
            let bytes = STANDARD.decode(p.as_str()?).ok()?;
            bytes.starts_with(&[255, 216, 255]).then_some(bytes)
        })
        .collect::<Option<_>>()?;
    Some(Action::Draft(text.to_owned(), images))
}

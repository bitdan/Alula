//! 看大图：盖住整个窗口，在这段对话的全部图片里翻，能放大、另存和复制。画在 `view::agent_picture`。

mod album;
#[cfg(windows)]
mod share;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alula_host::media::{Library, Lost};
use cpui_render::Rect;
use winc_i18n::t;
use winc_preview::image::Pixels;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::pictures::{PictureAnswer, Seen, lost_text};
use super::{ChatHit, PictureState};
use crate::app::agent::AgentPick;
use crate::app::workspace::files::Pick;
use crate::app::{App, Drag, Hover};

/// 最多放大这么多倍；1 倍是正好放得下。
const MOST: f32 = 8.0;
/// 点一下放大到这么多倍。
const CLICK: f32 = 1.8;
/// 按下以后移动不到这么远的算点击，不算拖动。
const SLACK: f32 = 4.0;

/// 看图界面上能点的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewerHit {
    #[cfg(windows)]
    Share,
    SaveAlbum,
    Forward,
    Close,
    Previous,
    Next,
    Save,
    Copy,
}

/// 原图，或者为什么没有。
type Full = Result<Arc<Pixels>, Lost>;

/// 开着的看图界面。
#[derive(Debug)]
pub(crate) struct PictureViewer {
    #[cfg(windows)]
    sharing: Option<share::Sharing>,
    /// 哪段会话（本进程里的编号）、第几段的第几张。
    session: u64,
    at: (usize, usize),
    /// 放大了几倍，和离正中多远。
    pub zoom: f32,
    pub pan: (f32, f32),
    /// 按着鼠标：上次在哪里、有没有拖动过。
    press: Option<((f32, f32), bool)>,
    /// 解码好的原图和它的编号；还没好时内容为 `None`。
    full: Option<(String, Option<Full>)>,
    /// 按这一帧的大小（物理像素）缩好的。
    pub scaled: Option<Arc<Pixels>>,
    /// 说一句做成了没有。
    pub note: Option<String>,
    /// 上一帧画出的按钮、放图片的地方和图片的位置。
    pub hits: Vec<(Rect, ViewerHit)>,
    pub stage: Rect,
    pub shown: Rect,
}

/// 正在看的一张。
pub(crate) struct Viewed {
    pub state: PictureState,
    /// 第几张（从 0 起），一共几张。
    pub index: usize,
    pub album_size: usize,
    pub count: usize,
    pub picture: Seen,
}

impl PictureViewer {
    /// 换一张：回到正好放得下。
    fn turn_to(&mut self, at: (usize, usize)) {
        self.at = at;
        self.zoom = 1.0;
        self.pan = (0.0, 0.0);
        self.press = None;
        self.scaled = None;
        self.note = None;
    }

    /// 以 `point` 为中心放大到 `zoom` 倍。
    fn zoom_to(&mut self, zoom: f32, (x, y): (f32, f32)) {
        let zoom = zoom.clamp(1.0, MOST);
        let center = |from: f32, len: f32| from + len / 2.0;
        let dx = x - center(self.stage.x, self.stage.w);
        let dy = y - center(self.stage.y, self.stage.h);
        let ratio = zoom / self.zoom;
        self.pan.0 = dx - (dx - self.pan.0) * ratio;
        self.pan.1 = dy - (dy - self.pan.1) * ratio;
        self.shown.w *= ratio;
        self.shown.h *= ratio;
        self.zoom = zoom;
        self.settle_pan();
    }

    /// 图片的边不离开放它的地方；放得下时居中。
    fn settle_pan(&mut self) {
        let most = |shown: f32, stage: f32| ((shown - stage) / 2.0).max(0.0);
        let (x, y) = (
            most(self.shown.w, self.stage.w),
            most(self.shown.h, self.stage.h),
        );
        self.pan = (self.pan.0.clamp(-x, x), self.pan.1.clamp(-y, y));
    }
}

/// 另存时的名字：编号太长，只留开头。
pub(in crate::app::agent) fn save_name(path: &Path) -> String {
    let id = path.file_stem().and_then(|stem| stem.to_str());
    let short = id.and_then(|id| id.get(..8)).unwrap_or("1");
    let extension = path.extension().and_then(|ext| ext.to_str());
    format!(
        "{}-{short}.{}",
        t!("agent-picture"),
        extension.unwrap_or("png")
    )
}

impl App {
    /// 这段对话里的全部图片：第几段的第几张。
    pub(crate) fn chat_picture_places(&self) -> Vec<(usize, usize)> {
        let chat = self.agent.chat.get();
        let entries = chat.entries.iter().enumerate();
        entries
            .flat_map(|(i, entry)| (0..entry.images.len()).map(move |n| (i, n)))
            .collect()
    }

    /// 看第 `entry` 段的第 `index` 张。
    pub(super) fn open_picture(&mut self, entry: usize, index: usize) {
        let mut viewer = PictureViewer {
            #[cfg(windows)]
            sharing: None,
            session: self.agent.chat.get().id,
            at: (entry, index),
            zoom: 1.0,
            pan: (0.0, 0.0),
            press: None,
            full: None,
            scaled: None,
            note: None,
            hits: Vec::new(),
            stage: Rect::new(0.0, 0.0, 0.0, 0.0),
            shown: Rect::new(0.0, 0.0, 0.0, 0.0),
        };
        viewer.turn_to((entry, index));
        self.overlays.picture = Some(viewer);
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    fn close_picture(&mut self) {
        if self.overlays.picture.take().is_some() {
            self.pointer.drag = Drag::None;
            self.refresh_pointer_hover();
            self.request_redraw();
        }
    }

    /// 每帧画以前：现在看的是哪一张。换了会话、这一段不在了时关掉。原图还没有时在后台取，先给缩略图。
    pub(crate) fn settle_picture(&mut self) -> Option<Viewed> {
        let viewer = self.overlays.picture.as_ref()?;
        let at = viewer.at;
        let places = self.chat_picture_places();
        let index = places.iter().position(|&place| place == at);
        let Some(index) = index.filter(|_| viewer.session == self.agent.chat.get().id) else {
            self.close_picture();
            return None;
        };
        let state = self.agent.chat.get().entries[at.0].images[at.1]
            .state
            .clone();
        let thumb = self.chat_picture(&state);
        let picture = match state.stored() {
            None => thumb,
            Some(stored) => {
                let id = stored.id.clone();
                let viewer = self.overlays.picture.as_mut()?;
                if !matches!(&viewer.full, Some((open, _)) if *open == id) {
                    viewer.full = Some((id.clone(), None));
                    viewer.scaled = None;
                    self.picture_job(move |library| {
                        let full = library.map_or(Err(Lost::Gone), |all| all.pixels(&id));
                        PictureAnswer::Full(id, full)
                    });
                }
                match self.overlays.picture.as_ref()?.full.as_ref()? {
                    (_, Some(Ok(pixels))) => Seen::Ready(Arc::clone(pixels)),
                    (_, Some(Err(why))) => Seen::Lost(*why),
                    (_, None) => thumb,
                }
            }
        };
        Some(Viewed {
            state,
            index,
            album_size: self.agent.chat.get().entries[at.0].images.len(),
            count: places.len(),
            picture,
        })
    }

    /// 原图解码好了；已经翻到别的一张时不要了。
    pub(super) fn picture_opened(&mut self, id: &str, result: Result<Pixels, Lost>) {
        if let Some(viewer) = &mut self.overlays.picture
            && let Some((open, full)) = &mut viewer.full
            && open == id
        {
            *full = Some(result.map(Arc::new));
            viewer.scaled = None;
        }
    }

    /// 往后（真）或往前翻一张。
    fn turn_picture(&mut self, next: bool) {
        let places = self.chat_picture_places();
        if let Some(viewer) = &mut self.overlays.picture
            && let Some(index) = places.iter().position(|&place| place == viewer.at)
            && let Some(&to) = match next {
                true => places.get(index + 1),
                false => index.checked_sub(1).and_then(|index| places.get(index)),
            }
        {
            viewer.turn_to(to);
            self.request_redraw();
        }
    }

    /// 正在看的原图在哪里；清理了时说一声。
    fn viewed_file(&mut self) -> Option<PathBuf> {
        let (entry, index) = self.overlays.picture.as_ref()?.at;
        let found = self.chat_picture_file(entry, index);
        if found.is_none() {
            self.overlays.picture.as_mut()?.note = Some(lost_text(Lost::Gone).to_owned());
        }
        found
    }

    pub(super) fn chat_picture_file(&self, entry: usize, index: usize) -> Option<PathBuf> {
        let id = {
            let chat = self.agent.chat.get();
            let picture = chat.entries.get(entry)?.images.get(index)?;
            picture.stored()?.id.clone()
        };
        Library::user().and_then(|library| library.find(&id))
    }

    pub(super) fn press_viewer(&mut self, hit: ViewerHit) {
        match hit {
            #[cfg(windows)]
            ViewerHit::Share => self.share_picture(),
            ViewerHit::SaveAlbum => {
                if let Some(viewer) = &self.overlays.picture {
                    let chat = self.agent.chat.get();
                    let Some(entry) = chat
                        .entries
                        .get(viewer.at.0)
                        .filter(|_| chat.id == viewer.session)
                    else {
                        return;
                    };
                    let ids = entry
                        .images
                        .iter()
                        .map(|image| image.stored().map(|s| s.id.clone()))
                        .collect();
                    drop(chat);
                    self.pick(Pick::Agent(AgentPick::SaveAlbum(ids)));
                }
            }
            ViewerHit::Forward => {
                if let Some(path) = self.viewed_file() {
                    self.close_picture();
                    self.forward_chat_file(path);
                }
            }
            ViewerHit::Close => self.close_picture(),
            ViewerHit::Previous => self.turn_picture(false),
            ViewerHit::Next => self.turn_picture(true),
            ViewerHit::Save => {
                if let Some(path) = self.viewed_file() {
                    self.pick(Pick::Agent(AgentPick::SavePicture(path)));
                }
            }
            ViewerHit::Copy => {
                if let Some(path) = self.viewed_file() {
                    self.copy_image_file(path);
                }
            }
        }
        self.request_redraw();
    }

    /// 在对话框里选好了存到哪里。
    pub(in crate::app::agent) fn save_picture(&mut self, from: PathBuf, to: PathBuf) {
        self.picture_job(move |_| {
            PictureAnswer::Saved(Library::export(&from, &to).map_err(|error| error.to_string()))
        });
    }

    pub(super) fn picture_saved(&mut self, result: Result<(), String>) {
        let note = match result {
            Ok(()) => t!("agent-picture-saved").to_owned(),
            Err(error) => t!("agent-picture-save-failed", error = error),
        };
        match &mut self.overlays.picture {
            Some(viewer) => viewer.note = Some(note),
            None => self.flash(note),
        }
    }

    // ---- 鼠标和键盘 ----

    /// 看图时按下鼠标，返回是否处理了：点空的地方关掉，图片上按下以后可能是点击，也可能是拖动。
    pub(in crate::app::agent) fn click_viewer(&mut self, left: bool, x: f32, y: f32) -> bool {
        let Some(viewer) = &mut self.overlays.picture else {
            return false;
        };
        if !left {
            return true;
        }
        let hit = viewer.hits.iter().find(|(rect, _)| rect.contains(x, y));
        if let Some(&(_, hit)) = hit {
            self.press_viewer(hit);
        } else if viewer.shown.contains(x, y) {
            viewer.press = Some(((x, y), false));
            // 松开鼠标时经 `release_agent_text` 回到 `release_picture`。
            self.pointer.drag = Drag::AgentText;
        } else if viewer.stage.contains(x, y) {
            self.close_picture();
        }
        true
    }

    /// 看图时鼠标动了，返回是否处理了。
    pub(in crate::app::agent) fn hover_picture(&mut self) -> bool {
        let (x, y) = self.mouse_position();
        let Some(viewer) = &mut self.overlays.picture else {
            return false;
        };
        if let Some(((from_x, from_y), moved)) = &mut viewer.press {
            let (dx, dy) = (x - *from_x, y - *from_y);
            if *moved || dx.hypot(dy) >= SLACK {
                (*from_x, *from_y, *moved) = (x, y, true);
                viewer.pan = (viewer.pan.0 + dx, viewer.pan.1 + dy);
                viewer.settle_pan();
            }
        }
        self.set_hover(Hover::None);
        self.request_redraw();
        true
    }

    /// 看图时松开鼠标，返回是否处理了：没拖动过的是点击，放大或回到正好放得下。
    pub(super) fn release_picture(&mut self) -> bool {
        let Some(viewer) = &mut self.overlays.picture else {
            return false;
        };
        if let Some((at, false)) = viewer.press.take() {
            let zoom = if viewer.zoom > 1.0 { 1.0 } else { CLICK };
            viewer.zoom_to(zoom, at);
            self.request_redraw();
        }
        true
    }

    /// 看图时滚动，返回是否处理了：往上放大，往下缩小。
    pub(in crate::app::agent) fn wheel_picture(&mut self, dy: f32) -> bool {
        let at = self.mouse_position();
        let Some(viewer) = &mut self.overlays.picture else {
            return false;
        };
        viewer.zoom_to(viewer.zoom * (-dy / 240.0).exp(), at);
        self.request_redraw();
        true
    }

    /// 看图时的按键，返回是否处理了。
    pub(in crate::app::agent) fn picture_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) -> bool {
        let Some(viewer) = &mut self.overlays.picture else {
            return false;
        };
        let middle = |stage: Rect| (stage.x + stage.w / 2.0, stage.y + stage.h / 2.0);
        let at = middle(viewer.stage);
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => self.close_picture(),
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp | NamedKey::PageUp) => {
                self.turn_picture(false);
            }
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown | NamedKey::PageDown) => {
                self.turn_picture(true);
            }
            _ => match base {
                "c" if cmd => self.press_viewer(ViewerHit::Copy),
                "s" if cmd => self.press_viewer(ViewerHit::Save),
                "=" | "+" => viewer.zoom_to(viewer.zoom * 1.25, at),
                "-" => viewer.zoom_to(viewer.zoom / 1.25, at),
                "0" => viewer.zoom_to(1.0, at),
                _ => {}
            },
        }
        self.request_redraw();
        true
    }

    /// 点了气泡里的图片。
    pub(super) fn press_chat_picture(&mut self, hit: ChatHit) {
        if let ChatHit::Picture(entry, index) = hit {
            self.open_picture(entry, index);
        }
    }
}

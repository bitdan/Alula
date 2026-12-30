//! 对话里的图片在界面上的部分：解码好的缩略图，粘贴的图片怎么存。看大图见 [`super::viewer`]。
//!
//! 图片是哪几张由核心记着（`alula_host::chat::pictures`），这里只按编号取。读文件和解码都在后台，没好之前气泡里
//! 是同样大小的空位，所以对话不会跳动。

mod receiving;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alula_host::media::{Library, Lost};
use winc_i18n::t;
use winc_preview::image::Pixels;

use super::PictureState;
use crate::app::agent::AgentEvent;
use crate::app::{App, UserEvent};

/// 留着这么多张缩略图；再多时放掉这一帧没画的。
const KEEP: usize = 48;

/// 后台做完的一件事。
#[derive(Debug)]
pub enum PictureAnswer {
    /// 缩略图：缓存代次、编号和内容。
    Thumb(u64, String, Result<Pixels, Lost>),
    /// 看大图用的：编号和内容。
    Full(String, Result<Pixels, Lost>),
    /// 另存好了，或者没存成的原因。
    Saved(Result<(), String>),
    /// 本组已保存和未保存的张数。
    Album(usize, usize),
}

/// 一张缩略图。
#[derive(Debug)]
enum Thumb {
    Loading,
    Ready(Arc<Pixels>),
    Lost(Lost),
}

/// 一张图片现在能画什么。
#[derive(Debug, Clone)]
pub(crate) enum Seen {
    /// 还没好，先空着。
    Loading,
    /// 缩略图。
    Ready(Arc<Pixels>),
    /// 看不了。
    Lost(Lost),
}

/// 解码好的缩略图，和按气泡里的格子裁好的。
#[derive(Debug, Default)]
pub(crate) struct ChatPictures {
    generation: u64,
    thumbs: HashMap<String, Thumb>,
    /// 编号和格子的大小（物理像素）。
    tiles: HashMap<(String, u32, u32), cache::Tile>,
    /// 这一帧画了哪些。
    used: HashSet<String>,
}

impl ChatPictures {
    /// 把 `thumb` 裁成 `width` × `height` 个物理像素、四角半径 `radius` 的一格；同样的只做一次。
    pub(crate) fn tile(
        &mut self,
        id: &str,
        thumb: &Pixels,
        (width, height): (u32, u32),
        radius: f32,
    ) -> Arc<Pixels> {
        let key = (id.to_owned(), width, height);
        let tile = (self.tiles.entry(key))
            .or_insert_with(|| cache::Tile::new(cover(thumb, (width, height), radius)));
        tile.draw()
    }

    /// 画完一帧：太多时放掉没用到的。
    pub(crate) fn end_frame(&mut self) {
        let used = std::mem::take(&mut self.used);
        if self.thumbs.len() > KEEP {
            self.thumbs.retain(|id, _| used.contains(id));
        }
        self.trim_tiles(KEEP);
    }
}

/// 按比例铺满 `size`，多出来的从两边裁掉，四角变圆。
fn cover(source: &Pixels, (width, height): (u32, u32), radius: f32) -> Pixels {
    let (width, height) = (width.max(1), height.max(1));
    let scale = (width as f32 / source.width.max(1) as f32)
        .max(height as f32 / source.height.max(1) as f32);
    let grown = |edge: u32, least: u32| ((edge as f32 * scale).round() as u32).max(least);
    let (w, h) = (grown(source.width, width), grown(source.height, height));
    let (left, top) = ((w - width) / 2, (h - height) / 2);
    let mut tile = source.bilinear_region((w, h), [left, top, width, height]);
    round(&mut tile, radius);
    tile
}

/// 四角按半径 `radius` 变透明，边缘按覆盖的多少过渡。
fn round(tile: &mut Pixels, radius: f32) {
    let edge = (radius.ceil() as u32)
        .min(tile.width / 2)
        .min(tile.height / 2);
    for y in 0..edge {
        for x in 0..edge {
            let (dx, dy) = (radius - x as f32 - 0.5, radius - y as f32 - 0.5);
            let cover = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            let (right, bottom) = (tile.width - 1 - x, tile.height - 1 - y);
            for (x, y) in [(x, y), (right, y), (x, bottom), (right, bottom)] {
                let alpha = &mut tile.rgba[((y * tile.width + x) * 4 + 3) as usize];
                *alpha = (f32::from(*alpha) * cover) as u8;
            }
        }
    }
}

/// 图片看不了时写的话。
pub(crate) fn lost_text(why: Lost) -> &'static str {
    match why {
        Lost::Gone => t!("agent-picture-gone"),
        Lost::Broken => t!("agent-picture-broken"),
    }
}

/// `path` 是存在图片库里的（粘贴的），名字是编号，不用给人看。
pub(super) fn is_stored(path: &Path) -> bool {
    Library::user().is_some_and(|library| library.holds(path))
}

/// 粘贴的图片存成了文件 `path`：移进图片库，和别处来的同一张只有一份。放不进去时还用原来的。
pub(super) fn keep_pasted(path: PathBuf) -> PathBuf {
    let kept = Library::user().and_then(|library| library.take(&path).ok());
    kept.unwrap_or(path)
}

impl App {
    /// 图片 `state` 现在能画什么；缩略图还没有时在后台取。
    pub(crate) fn chat_picture(&mut self, state: &PictureState) -> Seen {
        let stored = match state {
            PictureState::Ready(stored) => stored,
            PictureState::Loading(_) => return Seen::Loading,
            PictureState::Lost(why) => return Seen::Lost(*why),
        };
        self.cached_thumb(&stored.id, |library, id| {
            library.map_or(Err(Lost::Gone), |all| all.thumb_pixels(id))
        })
    }

    pub(crate) fn transfer_thumb(&mut self, id: &str, path: &Path) -> Seen {
        let path = path.to_owned();
        self.cached_thumb(id, move |_, _| {
            #[cfg(windows)]
            if !winc_preview::image::is_image(&path) {
                return video_cover(&path).ok_or(Lost::Broken);
            }
            alula_host::media::file_thumbnail(&path)
        })
    }

    fn cached_thumb(
        &mut self,
        id: &str,
        load: impl FnOnce(Option<Library>, &str) -> Result<Pixels, Lost> + Send + 'static,
    ) -> Seen {
        let pictures = &mut self.agent.view.pictures;
        pictures.used.insert(id.to_owned());
        if !pictures.thumbs.contains_key(id) {
            pictures.thumbs.insert(id.to_owned(), Thumb::Loading);
            let generation = pictures.generation;
            let id = id.to_owned();
            self.picture_job(move |library| {
                let thumb = load(library, &id);
                PictureAnswer::Thumb(generation, id, thumb)
            });
        }
        match self.agent.view.pictures.thumbs.get(id) {
            Some(Thumb::Ready(pixels)) => Seen::Ready(Arc::clone(pixels)),
            Some(Thumb::Lost(why)) => Seen::Lost(*why),
            Some(Thumb::Loading) | None => Seen::Loading,
        }
    }

    /// 在后台线程上做 `job`，结果送回 [`App::picture_answered`]。测试里没有事件循环，就地做完。
    pub(super) fn picture_job(
        &mut self,
        job: impl FnOnce(Option<Library>) -> PictureAnswer + Send + 'static,
    ) {
        let library = Library::user();
        match self.link.proxy.clone() {
            Some(proxy) => winc_editor::background::spawn_blocking(move || {
                let answer = Box::new(job(library));
                let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Picture(answer)));
            }),
            None => {
                let answer = winc_backend::remote::allow_blocking(|| job(library));
                self.picture_answered(answer);
            }
        }
    }

    /// 后台做完了。
    pub(in crate::app::agent) fn picture_answered(&mut self, answer: PictureAnswer) {
        match answer {
            PictureAnswer::Thumb(generation, id, result) => {
                if generation != self.agent.view.pictures.generation {
                    return;
                }
                let thumb = match result {
                    Ok(pixels) => Thumb::Ready(Arc::new(pixels)),
                    Err(why) => Thumb::Lost(why),
                };
                self.agent.view.pictures.thumbs.insert(id, thumb);
            }
            PictureAnswer::Full(id, result) => self.picture_opened(&id, result),
            PictureAnswer::Album(saved, missed) => {
                let note = t!("agent-picture-album-result", saved = saved, missed = missed);
                match &mut self.overlays.picture {
                    Some(viewer) => viewer.note = Some(note),
                    None => self.flash(note),
                }
            }
            PictureAnswer::Saved(result) => self.picture_saved(result),
        }
        self.request_redraw();
    }
}

mod cache;
#[cfg(test)]
mod tests;

#[cfg(windows)]
fn video_cover(path: &Path) -> Option<Pixels> {
    use windows::Storage::{
        FileProperties::{ThumbnailMode, ThumbnailType},
        StorageFile,
        Streams::DataReader,
    };
    use windows::core::HSTRING;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
        .ok()?
        .join()
        .ok()?;
    let cover = file
        .GetThumbnailAsyncOverloadDefaultOptions(ThumbnailMode::VideosView, 480)
        .ok()?
        .join()
        .ok()?;
    if cover.Type().ok()? != ThumbnailType::Image {
        return None;
    }
    let len = u32::try_from(cover.Size().ok()?).ok()?;
    if !(1..=2 * 1024 * 1024).contains(&len) {
        return None;
    }
    let reader = DataReader::CreateDataReader(&cover.GetInputStreamAt(0).ok()?).ok()?;
    if reader.LoadAsync(len).ok()?.join().ok()? != len {
        return None;
    }
    let mut bytes = vec![0; len as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(alula_host::media::shrink(
        winc_preview::image::decode_bytes(&bytes).ok()?,
        480,
    ))
}

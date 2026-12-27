//! 提问带的图片：在对话里记着是哪几张，内容在后台存进 [`crate::media`]。
//!
//! 手机发来的和粘贴的在发出以前就存好了，马上就知道是哪一张；附上的文件和续上会话时读回来的要读完全部内容才有编号，
//! 先占着位置，后台做好一批就叫醒会话，由 [`Session::settle_pictures`] 换上。

use std::sync::{Arc, Mutex, PoisonError};

use alula_agent::chat::{Input, PastPicture};
use data_encoding::BASE64;

use super::{EntryKind, Session};
use crate::media::{self, Library, Lost, Stored};

/// 存好这么多张就先换上。
const BATCH: usize = 8;
/// 看宽高时，base64 只解开头的这么多字符；要是 4 的倍数。
const HEAD: usize = 128 * 1024;

/// 提问带的一张图片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// 在这段会话里的编号，后台做好时靠它找回来。
    key: u64,
    /// 现在怎样。
    pub state: PictureState,
}

/// 图片现在怎样。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PictureState {
    /// 还在后台存；知道宽高时先按它留位置。
    Loading(Option<(u32, u32)>),
    /// 存好了。
    Ready(Stored),
    /// 显示不了。
    Lost(Lost),
}

impl PictureState {
    /// 存好了的是哪一张。
    pub fn stored(&self) -> Option<&Stored> {
        match self {
            PictureState::Ready(stored) => Some(stored),
            _ => None,
        }
    }
}

impl Picture {
    /// 见 [`PictureState::stored`]。
    pub fn stored(&self) -> Option<&Stored> {
        self.state.stored()
    }

    /// 宽高；还不知道、显示不了时为 `None`。
    pub fn size(&self) -> Option<(u32, u32)> {
        match &self.state {
            PictureState::Loading(size) => *size,
            PictureState::Ready(stored) => Some((stored.width, stored.height)),
            PictureState::Lost(_) => None,
        }
    }
}

type Done = Arc<Mutex<Vec<(u64, PictureState)>>>;

/// 后台存图片要用的。
#[derive(Debug, Default)]
pub struct Pictures {
    next: u64,
    done: Done,
}

/// 随提问发出、能在对话里显示的图片。
pub(super) fn sent(input: &[Input]) -> Vec<PastPicture> {
    let file = |part: &Input| match part {
        Input::Image(path) if media::is_shown(path) => Some(PastPicture::File(path.clone())),
        _ => None,
    };
    input.iter().filter_map(file).collect()
}

/// 只解开头，看出宽高。
fn size(source: &PastPicture) -> Option<(u32, u32)> {
    let PastPicture::Data(data) = source else {
        // 文件可能在很慢的盘上，留给后台读。
        return None;
    };
    let head = data.as_bytes().get(..HEAD).unwrap_or(data.as_bytes());
    media::size_of(&BASE64.decode(head).ok()?)
}

/// 存下一张。要读磁盘，在后台线程上调用。
fn store(library: &Library, source: &PastPicture) -> PictureState {
    let stored = match source {
        PastPicture::File(path) => library.add_file(path),
        PastPicture::Data(data) => (BASE64.decode(data.as_bytes()))
            .map_err(|_| Lost::Broken)
            .and_then(|bytes| library.add(&bytes))
            .map(|(stored, _)| stored),
    };
    stored.map_or_else(PictureState::Lost, PictureState::Ready)
}

impl Session {
    /// 最后一段是提问时，`sources` 是它带的图片。
    pub(super) fn show_pictures(&mut self, sources: Vec<PastPicture>) {
        let asked = |e: &super::Entry| e.kind == EntryKind::User;
        if sources.is_empty() || !self.entries.last().is_some_and(asked) {
            return;
        }
        // 显示不了的格式（例如 svg）还是写上名字。
        let named = |source: &PastPicture| match source {
            PastPicture::File(path) if !media::is_shown(path) => {
                Some(winc_editor::display_name(path).into_owned())
            }
            _ => None,
        };
        let names: Vec<String> = sources.iter().filter_map(named).collect();
        if let Some(entry) = self.entries.last_mut().filter(|_| !names.is_empty()) {
            entry.text.push_str(&format!("\n\n↳ {}", names.join(" · ")));
        }
        let library = Library::user();
        let mut waiting = Vec::new();
        let mut pictures = Vec::with_capacity(sources.len());
        for source in sources.into_iter().filter(|source| named(source).is_none()) {
            let known = match (&library, &source) {
                (None, _) => Some(PictureState::Lost(Lost::Broken)),
                (Some(library), PastPicture::File(path)) => {
                    library.known(path).map(PictureState::Ready)
                }
                (Some(_), PastPicture::Data(_)) => None,
            };
            self.pictures.next += 1;
            let key = self.pictures.next;
            let state = known.unwrap_or_else(|| {
                let size = size(&source);
                waiting.push((key, source));
                PictureState::Loading(size)
            });
            pictures.push(Picture { key, state });
        }
        if let Some(entry) = self.entries.last_mut() {
            entry.images = pictures;
        }
        if let Some(library) = library.filter(|_| !waiting.is_empty()) {
            self.store_later(library, waiting);
        }
    }

    fn store_later(&mut self, library: Library, waiting: Vec<(u64, PastPicture)>) {
        let done = Arc::clone(&self.pictures.done);
        let wake = self.commands_watch.wake();
        let woken = wake.is_some();
        let job = move || {
            for batch in waiting.chunks(BATCH) {
                let ready: Vec<_> = (batch.iter())
                    .map(|(key, source)| (*key, store(&library, source)))
                    .collect();
                done.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(ready);
                if let Some(wake) = &wake {
                    wake();
                }
            }
        };
        match woken {
            true => winc_editor::background::spawn_blocking(job),
            // 没有叫醒的办法（测试）：就地做完。
            false => {
                winc_backend::remote::allow_blocking(job);
                self.settle_pictures();
            }
        }
    }

    /// 换上后台存好的图片，返回有没有变化。
    pub fn settle_pictures(&mut self) -> bool {
        let done = std::mem::take(
            &mut *(self.pictures.done.lock()).unwrap_or_else(PoisonError::into_inner),
        );
        let mut changed = false;
        for (key, state) in done {
            let found = (self.entries.iter_mut().rev())
                .find_map(|e| Some((e.images.iter().position(|p| p.key == key)?, e)));
            // 对话换过、回退过的已经不在了。
            if let Some((at, entry)) = found {
                self.next_revision += 1;
                entry.revision = self.next_revision;
                entry.images[at].state = state;
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests;

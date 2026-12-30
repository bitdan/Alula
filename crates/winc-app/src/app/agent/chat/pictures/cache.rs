//! 只清理本窗口用于绘制的像素，不操作图片库和互传文件。
use super::{App, Arc, ChatPictures, Pixels, Thumb, t};
use crate::app::agent::transfer::size_text;

#[derive(Debug)]
pub(super) struct Tile {
    pixels: Arc<Pixels>,
    drawn: bool,
}

impl Tile {
    pub(super) fn new(pixels: Pixels) -> Self {
        Self {
            pixels: Arc::new(pixels),
            drawn: false,
        }
    }

    pub(super) fn draw(&mut self) -> Arc<Pixels> {
        self.drawn = true;
        Arc::clone(&self.pixels)
    }
}

impl ChatPictures {
    // 调整窗口大小会为同一张图留下多种尺寸。只保留本帧使用的尺寸。
    pub(super) fn trim_tiles(&mut self, keep: usize) {
        let trim = self.tiles.len() > keep;
        self.tiles
            .retain(|_, tile| std::mem::take(&mut tile.drawn) || !trim);
    }

    fn pixel_bytes(&self) -> u64 {
        let thumbs = self.thumbs.values().filter_map(|thumb| match thumb {
            Thumb::Ready(pixels) => Some(pixels),
            Thumb::Loading | Thumb::Lost(_) => None,
        });
        thumbs
            .chain(self.tiles.values().map(|tile| &tile.pixels))
            .map(|pixels| pixels.rgba.len() as u64)
            .sum()
    }
}

impl App {
    pub(in crate::app) fn clear_chat_thumbnails(&mut self) {
        let pictures = &mut self.agent.view.pictures;
        let size = size_text(pictures.pixel_bytes());
        // 清理前发出的任务即使在同一张图重新请求后才完成，也不能覆盖新结果。
        *pictures = ChatPictures {
            generation: pictures.generation.wrapping_add(1),
            ..ChatPictures::default()
        };
        self.flash(t!("settings-agent-thumbnails-cleared", size = size));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{PictureAnswer, Pixels, Thumb};
    use crate::app::snapshot::blank_app;

    #[test]
    fn resizing_a_visible_picture_evicts_unused_sizes() {
        let mut pictures = super::ChatPictures::default();
        let source = Pixels {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        for width in 1..=49 {
            pictures.used.insert("photo".into());
            pictures.tile("photo", &source, (width, 1), 0.0);
            pictures.end_frame();
        }
        assert_eq!(pictures.tiles.len(), 1);
        assert_eq!(pictures.pixel_bytes(), 49 * 4);
    }

    #[test]
    fn clearing_drops_tiles_and_ignores_late_results_for_the_same_id() {
        let mut app = blank_app(false);
        let image = || Pixels {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let answer = |generation| PictureAnswer::Thumb(generation, "photo".into(), Ok(image()));
        app.picture_answered(answer(0));
        let pictures = &mut app.agent.view.pictures;
        pictures.used.insert("photo".into());
        pictures.tile("photo", &image(), (2, 2), 0.0);
        assert_eq!(pictures.pixel_bytes(), 20);
        app.clear_chat_thumbnails();
        let pictures = &mut app.agent.view.pictures;
        assert!(
            pictures.used.is_empty() && pictures.thumbs.is_empty() && pictures.tiles.is_empty()
        );
        pictures.thumbs.insert("photo".into(), Thumb::Loading);
        app.picture_answered(answer(0));
        assert!(matches!(
            app.agent.view.pictures.thumbs["photo"],
            Thumb::Loading
        ));
        app.picture_answered(answer(1));
        assert_eq!(app.agent.view.pictures.pixel_bytes(), 4);
    }
}

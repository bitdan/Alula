//! 提问气泡里的图片：一张时大一些，几张时排成两列，正好三张时第一张占一整行。
//!
//! 格子的大小只看有几张和对话多宽，不等图片读出来，所以图片好了以后对话不会跳动。

use cpui_render::{Font, Frame, Rect};

use super::{ASK_SHARE, visible, wrap};
use crate::app::App;
use crate::app::agent::chat::pictures::{Seen, lost_text};
use crate::app::agent::chat::{ChatHit, Entry};

/// 图片离气泡的边。
const PAD: f32 = 3.0;
/// 图片之间的空。
const GAP: f32 = 3.0;
/// 只有一张时的大小和四角的半径。
const ONE: (f32, f32, f32) = (230.0, 172.0, 10.0);
/// 几张时一格的边长和四角的半径。
const MANY: (f32, f32) = (130.0, 8.0);

/// 对话宽 `width` 时 `count` 张图片各在哪里（从图片的左上角算），合起来多大，四角的半径。
fn tiles(count: usize, width: f32) -> (Vec<Rect>, (f32, f32), f32) {
    let room = (width * ASK_SHARE - 2.0 * PAD).max(40.0);
    if count == 1 {
        let w = ONE.0.min(room);
        let h = (w * ONE.1 / ONE.0).round();
        return (vec![Rect::new(0.0, 0.0, w, h)], (w, h), ONE.2);
    }
    let side = MANY.0.min((room - GAP) / 2.0).floor();
    let whole = 2.0 * side + GAP;
    // 三张时第一张占一整行，后面的往后挪一格。
    let wide = count == 3;
    let place = |i: usize| {
        let cell = if wide && i > 0 { i + 1 } else { i };
        let (column, row) = ((cell % 2) as f32, (cell / 2) as f32);
        let w = if wide && i == 0 { whole } else { side };
        Rect::new(column * (side + GAP), row * (side + GAP), w, side)
    };
    let rows = (count + usize::from(wide)).div_ceil(2) as f32;
    let size = (whole, rows * (side + GAP) - GAP);
    ((0..count).map(place).collect(), size, MANY.1)
}

/// 图片占的高度，连着四周的空；没有图片时为 `None`。
pub(super) fn height(entry: &Entry, width: f32) -> Option<f32> {
    (!entry.images.is_empty()).then(|| tiles(entry.images.len(), width).1.1 + 2.0 * PAD)
}

/// 气泡的宽度：文字要 `text`，图片要多宽就多宽。
pub(super) fn bubble_width(entry: &Entry, width: f32, text: f32) -> f32 {
    if entry.images.is_empty() {
        return text;
    }
    let images = tiles(entry.images.len(), width).1.0 + 2.0 * PAD;
    match entry.text.is_empty() {
        true => images,
        false => images.max(text),
    }
}

/// 在气泡 `bubble` 的上面画第 `index` 段的图片，返回它们占的高度；没有时为 0。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    (index, entry): (usize, &Entry),
    (bubble, width): (Rect, f32),
    clip: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) -> f32 {
    if entry.images.is_empty() {
        return 0.0;
    }
    let (places, (_, tall), radius) = tiles(entry.images.len(), width);
    for (n, (picture, place)) in entry.images.iter().zip(places).enumerate() {
        let (x, y) = (bubble.x + PAD + place.x, bubble.y + PAD + place.y);
        let tile = Rect::new(x, y, place.w, place.h);
        let Some(seen) = visible(tile, clip) else {
            continue;
        };
        draw_tile(app, frame, &picture.state, tile, radius, clip);
        hits.push((seen, ChatHit::Picture(index, n)));
    }
    tall + 2.0 * PAD
}

pub(super) fn draw_tile(
    app: &mut App,
    frame: &mut Frame<'_>,
    state: &alula_host::chat::PictureState,
    tile: Rect,
    radius: f32,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let (x, y) = (tile.x, tile.y);
    match app.chat_picture(state) {
        Seen::Ready(thumb) => {
            let scale = frame.scale();
            let edge = |len: f32| ((len * scale).round() as u32).max(1);
            let size = (edge(tile.w), edge(tile.h));
            let id = state.stored().map_or("", |stored| &stored.id);
            let pictures = &mut app.agent.view.pictures;
            let pixels = pictures.tile(id, &thumb, size, radius * scale);
            frame.pixels((x, y), size.0, size.1, &pixels.rgba, clip);
        }
        Seen::Loading => frame.rect_clipped(tile, radius, p.hover, clip),
        Seen::Lost(why) => {
            frame.rect_clipped(tile, radius, p.hover, clip);
            let font = Font::ui(app.fonts.ui_small);
            let mut lines = Vec::new();
            wrap(frame, font, lost_text(why), tile.w - 16.0, &mut lines);
            let line = super::SMALL_LINE;
            let mut top = tile.y + (tile.h - lines.len() as f32 * line) / 2.0;
            for text in lines {
                let left = tile.x + (tile.w - frame.measure(font, &text)) / 2.0;
                let at = (left, super::baseline(top, line));
                frame.text(font, at, &text, p.text_muted, clip);
                top += line;
            }
        }
    }
}

//! 绘制看图界面（状态和动作见 `crate::app::agent::chat::viewer`）：深色的底盖住整个窗口，上面写第几张，中间是图片，
//! 下面是按钮。底色和主题无关，图片的颜色看起来才一样。

use std::sync::Arc;

use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;
use winc_preview::image::{Pixels, resize, size_label};

use super::*;
use crate::app::App;
use crate::app::agent::chat::pictures::{Seen, lost_text};
use crate::app::agent::chat::viewer::{PictureViewer, Viewed, ViewerHit};

/// 上面一行和下面一行的高度。
const TOP: f32 = 52.0;
const BOTTOM: f32 = 64.0;
/// 图片离窗口左右两边。
const SIDE: f32 = 16.0;
const BUTTON: f32 = 32.0;
const PAD: f32 = 14.0;

fn ink(alpha: f32) -> Color {
    Color::hex(0xff_ff_ff).alpha(alpha)
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(viewed) = app.settle_picture() else {
        return;
    };
    let Some(mut viewer) = app.overlays.picture.take() else {
        return;
    };
    let window = app.layout.window;
    frame.rect(window, Color::hex(0x0a_0a_0a).alpha(0.94));
    viewer.hits.clear();
    viewer.stage = Rect::new(
        window.x + SIDE,
        window.y + TOP,
        (window.w - 2.0 * SIDE).max(1.0),
        (window.h - TOP - BOTTOM).max(1.0),
    );
    draw_picture(app, frame, &mut viewer, &viewed);
    draw_top(app, frame, &mut viewer, &viewed, window);
    draw_buttons(app, frame, &mut viewer, &viewed, window);
    app.overlays.picture = Some(viewer);
}

fn draw_picture(app: &App, frame: &mut Frame<'_>, viewer: &mut PictureViewer, viewed: &Viewed) {
    let stage = viewer.stage;
    let pixels = match &viewed.picture {
        Seen::Ready(pixels) => pixels,
        other => {
            let text = match other {
                Seen::Lost(why) => lost_text(*why),
                _ => t!("agent-picture-loading"),
            };
            let font = Font::ui(app.fonts.ui);
            let x = stage.x + (stage.w - frame.measure(font, text)) / 2.0;
            let line = Rect::new(stage.x, stage.y + stage.h / 2.0 - 12.0, stage.w, 24.0);
            ui_text(frame, app, x, line, text, ink(0.7), stage);
            viewer.shown = Rect::new(stage.x, stage.y, 0.0, 0.0);
            return;
        }
    };
    // 缩略图只在原图好以前顶一下，位置按原图的宽高算。
    let (w, h) = (viewed.state.stored()).map_or((pixels.width, pixels.height), |stored| {
        (stored.width, stored.height)
    });
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    // 小图不放大：一个像素占一个物理像素。
    let fit = (stage.w / w).min(stage.h / h).min(1.0);
    let (w, h) = (w * fit * viewer.zoom, h * fit * viewer.zoom);
    let x = stage.x + (stage.w - w) / 2.0 + viewer.pan.0;
    let y = stage.y + (stage.h - h) / 2.0 + viewer.pan.1;
    let rect = Rect::new(x, y, w, h);
    viewer.shown = rect;
    // 透明的地方看得出来。
    editor::picture_checker(frame, &app.palette, rect, stage);
    let edge = |len: f32| ((len * frame.scale()).round() as u32).max(1);
    let size = (edge(w), edge(h));
    if size.0 < pixels.width || size.1 < pixels.height {
        let ready = (viewer.scaled.as_ref()).filter(|old| (old.width, old.height) == size);
        let scaled: Arc<Pixels> = match ready {
            Some(ready) => Arc::clone(ready),
            None => Arc::new(resize(pixels, size.0, size.1)),
        };
        frame.pixels((x, y), size.0, size.1, &scaled.rgba, stage);
        viewer.scaled = Some(scaled);
    } else {
        frame.pixels_scaled(rect, pixels.width, pixels.height, &pixels.rgba, stage);
    }
}

/// 第几张、宽高和大小，右边是关闭。
fn draw_top(
    app: &App,
    frame: &mut Frame<'_>,
    viewer: &mut PictureViewer,
    viewed: &Viewed,
    window: Rect,
) {
    let row = Rect::new(window.x, window.y, window.w, TOP);
    let mut parts = Vec::new();
    if viewed.count > 1 {
        let (at, count) = (viewed.index + 1, viewed.count);
        parts.push(t!("agent-picture-place", at = at, count = count));
    }
    if let Some(stored) = viewed.state.stored() {
        parts.push(format!("{} × {}", stored.width, stored.height));
        parts.push(size_label(stored.bytes));
    }
    let close = Rect::new(
        row.right() - SIDE - BUTTON,
        row.y + (TOP - BUTTON) / 2.0,
        BUTTON,
        BUTTON,
    );
    let mut right = close.x;
    if viewed.album_size > 1 {
        let label = t!("agent-picture-album");
        let width = frame.measure(Font::ui(app.fonts.ui), label).ceil() + 2.0 * PAD;
        let button = Rect::new(close.x - width - 8.0, close.y, width, BUTTON);
        let (mx, my) = app.mouse_position();
        frame.rounded(
            button,
            8.0,
            ink(if button.contains(mx, my) { 0.2 } else { 0.1 }),
        );
        ui_text(frame, app, button.x + PAD, button, label, ink(0.92), button);
        viewer.hits.push((button, ViewerHit::SaveAlbum));
        right = button.x;
    }
    let room = Rect::new(
        row.x + SIDE,
        row.y,
        (right - row.x - 2.0 * SIDE).max(0.0),
        TOP,
    );
    ui_text(
        frame,
        app,
        room.x,
        room,
        &parts.join(" · "),
        ink(0.85),
        room,
    );
    let (mx, my) = app.mouse_position();
    if close.contains(mx, my) {
        frame.rounded(close, 8.0, ink(0.16));
    }
    icons::close(frame, center(close), 10.0, ink(0.9), close);
    viewer.hits.push((close, ViewerHit::Close));
}

/// 上一张、保存、复制、下一张；做成了没有写在它们上面。
fn draw_buttons(
    app: &App,
    frame: &mut Frame<'_>,
    viewer: &mut PictureViewer,
    viewed: &Viewed,
    window: Rect,
) {
    let here = matches!(viewed.picture, Seen::Ready(_));
    let (first, last) = (viewed.index == 0, viewed.index + 1 == viewed.count);
    let mut buttons = vec![
        (t!("agent-picture-save"), ViewerHit::Save, here),
        (t!("agent-message-forward"), ViewerHit::Forward, here),
        #[cfg(windows)]
        (t!("agent-picture-share"), ViewerHit::Share, here),
        (t!("agent-picture-copy"), ViewerHit::Copy, here),
    ];
    if viewed.count > 1 {
        buttons.insert(
            0,
            (t!("agent-picture-previous"), ViewerHit::Previous, !first),
        );
        buttons.push((t!("agent-picture-next"), ViewerHit::Next, !last));
    }
    let font = Font::ui(app.fonts.ui);
    let widths: Vec<f32> = (buttons.iter())
        .map(|(label, ..)| frame.measure(font, label).ceil() + 2.0 * PAD)
        .collect();
    let gap = 8.0;
    let total = widths.iter().sum::<f32>() + gap * (buttons.len() - 1) as f32;
    let mut x = (window.x + (window.w - total) / 2.0).round();
    let y = window.bottom() - BOTTOM + (BOTTOM - BUTTON) / 2.0;
    let (mx, my) = app.mouse_position();
    for ((label, hit, on), w) in buttons.into_iter().zip(widths) {
        let button = Rect::new(x, y, w, BUTTON);
        let over = on && button.contains(mx, my);
        frame.rounded(button, 8.0, ink(if over { 0.2 } else { 0.1 }));
        let color = ink(if on { 0.92 } else { 0.35 });
        ui_text(frame, app, x + PAD, button, label, color, button);
        if on {
            viewer.hits.push((button, hit));
        }
        x += w + gap;
    }
    let said = app.status_text();
    if let Some(note) = viewer.note.as_deref().or(said.as_deref()) {
        let small = Font::ui(app.fonts.ui_small);
        let w = frame.measure(small, note).ceil();
        let line = Rect::new(
            (window.x + (window.w - w) / 2.0 - 10.0).max(window.x),
            y - 34.0,
            w + 20.0,
            24.0,
        );
        frame.rounded(line, 8.0, Color::hex(0x20_20_20).alpha(0.92));
        ui_text_small(frame, app, line.x + 10.0, line, note, ink(0.92), window);
    }
}

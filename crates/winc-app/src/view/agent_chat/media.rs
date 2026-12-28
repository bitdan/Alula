//! 对话的「图片与文件」：按对话顺序排列，图片沿用气泡的缩略图和看图界面。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::{BAR, COLUMN, PAD, baseline, ellipsize, pictures, visible};
use crate::app::App;
use crate::app::agent::chat::ChatHit;
use crate::app::agent::chat::refs::Reference;

const GAP: f32 = 5.;
const ROW: f32 = 34.;

pub(super) fn icon(app: &App, frame: &mut Frame<'_>, (x, y): (f32, f32), clip: Rect) {
    for dx in [-6., 1.] {
        for dy in [-6., 1.] {
            frame.rect_clipped(
                Rect::new(x + dx, y + dy, 5., 5.),
                1.,
                app.palette.text_muted,
                clip,
            );
        }
    }
}

pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    hits: &mut Vec<(Rect, ChatHit)>,
) {
    let Some(mut media) = app.agent.view.media.take() else {
        return;
    };
    let p = Arc::clone(&app.palette);
    let font = Font::ui(app.fonts.ui_small);
    let width = (area.w - 2. * PAD).clamp(1., COLUMN);
    let left = area.x + (area.w - width) / 2.;
    let top = area.y;
    let title = t!("agent-message-media");
    frame.text(font.bold(), (left, baseline(top, BAR)), title, p.text, area);
    let close = Rect::new(left + width - BAR, top, BAR, BAR);
    if let Some(rect) = visible(close, area) {
        let center = (close.x + BAR / 2., top + BAR / 2.);
        crate::icons::close(frame, center, 9., p.text_muted, rect);
        hits.push((rect, ChatHit::Media));
    }
    let clip = Rect::new(left, top + BAR, width, (area.h - BAR).max(0.));
    app.agent.view.runs.clear();
    media.refresh(&app.agent.chat.get().entries);
    let places = app.chat_picture_places();
    let columns = ((width + GAP) / 100.).floor().max(1.) as usize;
    let stride = ((width + GAP) / columns as f32).floor();
    let side = (stride - GAP).max(1.);
    let rows = places.len().div_ceil(columns);
    let grid_height = if rows == 0 {
        0.
    } else {
        BAR + rows as f32 * stride
    };
    let file_height = if media.files.is_empty() {
        0.
    } else {
        BAR + media.files.len() as f32 * ROW
    };
    let height = grid_height + file_height;
    media.scroll = media.scroll.min((height + PAD - clip.h).max(0.));
    let y = clip.y - media.scroll;
    if height == 0. {
        let text = ellipsize(frame, font, t!("agent-message-empty"), width);
        frame.text(font, (left, baseline(y, BAR)), &text, p.text_muted, clip);
    }
    if rows > 0 {
        let label = format!("{} · {}", t!("agent-message-pictures"), places.len());
        frame.text(font, (left, baseline(y, BAR)), &label, p.text_muted, clip);
        for (i, (entry, index)) in places.into_iter().enumerate() {
            let x = left + (i % columns) as f32 * stride;
            let top = y + BAR + (i / columns) as f32 * stride;
            let tile = Rect::new(x, top, side, side);
            let Some(rect) = visible(tile, clip) else {
                continue;
            };
            let state = app.agent.chat.get().entries[entry].images[index]
                .state
                .clone();
            pictures::draw_tile(app, frame, &state, tile, 6., clip);
            hits.push((rect, ChatHit::Picture(entry, index)));
        }
    }
    app.agent.view.pictures.end_frame();
    let y = y + grid_height;
    app.agent.view.seen_refs.clear();
    if !media.files.is_empty() {
        let label = format!("{} · {}", t!("agent-message-files"), media.files.len());
        frame.text(font, (left, baseline(y, BAR)), &label, p.text_muted, clip);
        let (mx, my) = app.mouse_position();
        for (i, reference) in media.files.iter().enumerate() {
            let Reference::File { path, .. } = reference.as_ref() else {
                continue;
            };
            let row = Rect::new(left, y + BAR + i as f32 * ROW, width, ROW - 2.);
            let Some(rect) = visible(row, clip) else {
                continue;
            };
            app.agent.view.seen_refs.push((rect, Arc::clone(reference)));
            let ready = app.agent.view.refs.opens(reference);
            if ready && rect.contains(mx, my) {
                frame.rect_clipped(row, 5., p.hover, clip);
            }
            let ink = if ready { p.accent } else { p.text_muted };
            let label = ellipsize(frame, font, path, (width - 12.).max(0.));
            frame.text(font, (left + 6., baseline(row.y, row.h)), &label, ink, clip);
            if ready {
                hits.push((rect, ChatHit::MediaFile(i)));
            }
        }
    }
    app.check_agent_refs();
    app.agent.view.media = Some(media);
}

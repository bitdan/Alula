//! 当前设备的附件按图片、文件分组，各组内最近的在前。只画可见行。
use super::*;
use crate::app::agent::chat::pictures::Seen;

pub(super) fn draw(pen: &mut Pen<'_, '_>, panel: &mut TransferPanel, body: Rect) {
    let p = std::sync::Arc::clone(&pen.app.palette);
    let left = body.x + PAD;
    let w = pen.chip(
        (left, body.y + 6.0),
        t!("agent-pull-panel-back"),
        TransferHit::Media,
        body,
    );
    let title = Rect::new(left + w + GAP, body.y, body.w - w - GAP - 2.0 * PAD, FOLDER);
    ui_text(
        pen.frame,
        pen.app,
        title.x,
        title,
        t!("agent-message-media"),
        p.text,
        body,
    );
    let mut top = body.y + FOLDER;
    if let Some(error) = &panel.error {
        top = pen.note(body.inset(PAD, 0.0), top, error, p.error);
    }
    let list = Rect::new(
        left,
        top,
        (body.w - 2.0 * PAD).max(0.0),
        (body.bottom() - top).max(0.0),
    );
    panel.list = list;
    let (pictures, files): (Vec<_>, Vec<_>) = panel
        .records
        .iter()
        .rev()
        .filter_map(|r| {
            let Goods::File { name, .. } = &r.goods else {
                return None;
            };
            Some((r, name))
        })
        .partition(|(r, name)| {
            r.leg == Leg::Done && r.path.is_some() && winc_preview::image::is_image(Path::new(name))
        });
    const ROW: f32 = 58.0;
    let columns = ((list.w / 100.0) as usize).max(1);
    let step = (list.w / columns as f32).max(1.0);
    let groups = [
        (t!("agent-message-pictures"), pictures, columns, step),
        (t!("agent-message-files"), files, 1, ROW),
    ];
    let height = groups
        .iter()
        .filter(|(_, rows, ..)| !rows.is_empty())
        .map(|(_, rows, cols, h)| FOLDER + h * rows.len().div_ceil(*cols) as f32)
        .sum::<f32>();
    panel.media_max = (height - list.h).max(0.0);
    panel.media_scroll = panel.media_scroll.clamp(0.0, panel.media_max);
    if height == 0.0 {
        pen.note(list, top, t!("agent-message-empty"), p.text_dim);
        return;
    }
    let now = crate::app::agent::chat::saved_now();
    let mut y = top - panel.media_scroll;
    for (group, (label, rows, cols, h)) in groups.into_iter().enumerate() {
        if rows.is_empty() {
            continue;
        }
        let heading = Rect::new(left, y, list.w, FOLDER);
        ui_text_small(
            pen.frame,
            pen.app,
            left,
            heading,
            &format!("{label} · {}", rows.len()),
            p.text_muted,
            list,
        );
        y += FOLDER;
        let start = y;
        y += h * rows.len().div_ceil(cols) as f32;
        for (index, (record, name)) in rows.into_iter().enumerate() {
            let width = list.w / cols as f32;
            let x = left + (index % cols) as f32 * width;
            let rect = Rect::new(
                x,
                start + (index / cols) as f32 * h,
                (width - 4.0).max(1.0),
                (h - 4.0).max(1.0),
            );
            if rect.bottom() <= top || rect.y >= list.bottom() {
                continue;
            }
            let shown = rect.intersect(list);
            panel.bubbles.push((shown, record.id.clone()));
            pen.frame.rect_clipped(
                rect,
                6.0,
                if pen.over(shown) {
                    p.selected_unfocused
                } else {
                    p.hover
                },
                list,
            );
            if group == 0
                && let Some(path) = &record.path
            {
                let id = format!("transfer/{:?}/{}", panel.device, record.id);
                if let Seen::Ready(thumb) = pen.app.transfer_thumb(&id, path) {
                    let scale = pen.frame.scale();
                    let edge = ((rect.w * scale).round() as u32).max(1);
                    let tile =
                        pen.app
                            .agent
                            .view
                            .pictures
                            .tile(&id, &thumb, (edge, edge), 6.0 * scale);
                    pen.frame
                        .pixels((rect.x, rect.y), edge, edge, &tile.rgba, list);
                } else {
                    let short = ellipsize(
                        pen.frame,
                        name,
                        pen.app.fonts.ui_small,
                        (rect.w - 8.0).max(0.0),
                    );
                    ui_text_small(pen.frame, pen.app, x + 4.0, rect, &short, p.text_dim, list);
                }
                if pen.over(shown) {
                    pen.chip(
                        (rect.right() - 39.0, rect.y + 4.0),
                        "⋯",
                        TransferHit::Menu(record.id.clone()),
                        list,
                    );
                }
                pen.hits.push((shown, TransferHit::Open(path.clone())));
                continue;
            }
            let x = left + 30.0;
            let width = (rect.right() - x - 44.0).max(0.0);
            draw_file_icon(pen.frame, &p, (left + 6.0, rect.y + 16.0), name, list);
            let file = ellipsize(pen.frame, name, pen.app.fonts.ui, width);
            ui_text(
                pen.frame,
                pen.app,
                x,
                Rect::new(x, rect.y + 6.0, width, LINE),
                &file,
                p.text,
                list,
            );
            let detail = format!(
                "{} · {} · {}",
                size_text(record.size()),
                state_text(record),
                crate::app::agent::chat::ago(now, record.at / 1000)
            );
            let detail = ellipsize(pen.frame, &detail, pen.app.fonts.ui_small, width);
            ui_text_small(
                pen.frame,
                pen.app,
                x,
                Rect::new(x, rect.y + 27.0, width, LINE),
                &detail,
                p.text_dim,
                list,
            );
            let menu = TransferHit::Menu(record.id.clone());
            pen.chip(
                (rect.right() - 39.0, rect.y + 14.0),
                "⋯",
                menu.clone(),
                list,
            );
            let hit = record
                .path
                .clone()
                .filter(|_| record.leg == Leg::Done)
                .map_or(menu, TransferHit::Open);
            pen.hits.push((shown, hit));
        }
    }
    pen.app.agent.view.pictures.end_frame();
}

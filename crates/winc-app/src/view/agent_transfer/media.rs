//! 当前设备的消息按媒体类型分组，各组内最近的在前。只画可见行。
use super::*;
use crate::app::agent::chat::pictures::Seen;

pub(super) fn video(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "m4v" | "mov" | "mkv" | "avi" | "webm" | "wmv" | "3gp" | "mpeg" | "mpg"
            )
        })
}

fn context<'a>(words: &'a str, query: &str) -> &'a str {
    if query.is_empty() {
        return words;
    }
    let folded = words.to_lowercase();
    let Some(at) = folded.find(query) else {
        return words;
    };
    let skip = folded[..at].chars().count().saturating_sub(16);
    let start = words.char_indices().nth(skip).map_or(0, |(i, _)| i);
    &words[start..]
}

fn classify(records: &[Record], query: &str) -> [Vec<usize>; 5] {
    let mut groups: [Vec<usize>; 5] = Default::default();
    for (index, record) in records.iter().enumerate().rev() {
        let group = match &record.goods {
            Goods::File { name, .. } => {
                if !query.is_empty() && !name.to_lowercase().contains(query) {
                    continue;
                }
                if record.as_file {
                    2
                } else if video(name) {
                    1
                } else if preview::path(record).is_some() {
                    0
                } else {
                    2
                }
            }
            Goods::Text(text) if !query.is_empty() && text.to_lowercase().contains(query) => 4,
            Goods::Text(text) if query.is_empty() && links::first(text).is_some() => 3,
            _ => continue,
        };
        groups[group].push(index);
    }
    groups
}

pub(super) fn draw(pen: &mut Pen<'_, '_>, panel: &mut TransferPanel, body: Rect) -> Option<Rect> {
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
        t!("agent-transfer-browse"),
        p.text,
        body,
    );
    let mut top = body.y + FOLDER;
    let field = Rect::new(left, top, (body.w - 2.0 * PAD).max(0.0), BUTTON);
    pen.frame.rect_clipped(field, 5.0, p.editor_bg, body);
    let focused = pen.app.focus == Focus::Agent(AgentFocus::Transfer);
    let caret = super::super::fields::draw_bar_field(
        pen.app,
        pen.frame,
        field.inset(8.0, 0.0),
        &mut panel.media_search,
        t!("agent-transfer-search"),
        focused,
    );
    top += FOLDER;
    let query = panel.media_search.text().trim().to_lowercase();
    if query != panel.media_query {
        panel.media_query = query;
        panel.media_scroll = 0.0;
        panel.media_groups = None;
    }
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
    if panel.media_groups.is_none() {
        panel.media_groups = Some(classify(&panel.records, &panel.media_query));
    }
    let [pictures, videos, files, links, messages] = panel.media_groups.as_ref()?;
    const ROW: f32 = 58.0;
    let columns = ((list.w / 100.0) as usize).max(1);
    let step = (list.w / columns as f32).max(1.0);
    let groups = [
        (
            t!("agent-message-pictures"),
            pictures.as_slice(),
            columns,
            step,
        ),
        (
            t!("agent-transfer-videos"),
            videos.as_slice(),
            if cfg!(windows) { columns } else { 1 },
            if cfg!(windows) { step } else { ROW },
        ),
        (t!("agent-message-files"), files.as_slice(), 1, ROW),
        (t!("agent-transfer-links"), links.as_slice(), 1, ROW),
        (t!("agent-transfer-matches"), messages.as_slice(), 1, ROW),
    ];
    let height = groups
        .iter()
        .filter(|(_, rows, ..)| !rows.is_empty())
        .map(|(_, rows, cols, h)| FOLDER + h * rows.len().div_ceil(*cols) as f32)
        .sum::<f32>();
    panel.media_max = (height - list.h).max(0.0);
    panel.media_scroll = panel.media_scroll.clamp(0.0, panel.media_max);
    if height == 0.0 {
        pen.note(list, top, t!("terminal-find-no-results"), p.text_dim);
        return caret;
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
        let first = (((top - start) / h).floor().max(0.0) as usize).saturating_mul(cols);
        for (index, &at) in rows.iter().enumerate().skip(first) {
            let record = &panel.records[at];
            let width = list.w / cols as f32;
            let x = left + (index % cols) as f32 * width;
            let rect = Rect::new(
                x,
                start + (index / cols) as f32 * h,
                (width - 4.0).max(1.0),
                (h - 4.0).max(1.0),
            );
            if rect.y >= list.bottom() {
                break;
            }
            let url = match &record.goods {
                Goods::Text(words) if group == 3 => links::first(words),
                _ => None,
            };
            let excerpt;
            let name = match &record.goods {
                Goods::File { name, .. } => name.as_str(),
                Goods::Text(words) => {
                    excerpt = url
                        .map(links::label)
                        .unwrap_or_else(|| context(words, &panel.media_query))
                        .chars()
                        .take(180)
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect::<String>();
                    &excerpt
                }
            };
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
            if group == 0 || (cfg!(windows) && group == 1) {
                let id = preview::key(panel, record);
                if let Some(path) = preview::path(record)
                    && let Seen::Ready(thumb) = pen.app.transfer_thumb(&id, path)
                {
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
                if record.leg == Leg::Done
                    && let Some(path) = &record.path
                {
                    pen.hits.push((shown, TransferHit::Open(path.clone())));
                }
                continue;
            }
            let x = left + if group < 3 { 30.0 } else { 8.0 };
            let width = (rect.right() - x - 44.0).max(0.0);
            if group < 3 {
                draw_file_icon(pen.frame, pen.app, (left + 6.0, rect.y + 16.0), name, list);
            }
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
            let detail = if group >= 3 {
                format!(
                    "{} · {}",
                    state_text(record),
                    crate::app::agent::chat::ago(now, record.at / 1000)
                )
            } else {
                format!(
                    "{} · {} · {}",
                    size_text(record.size()),
                    state_text(record),
                    crate::app::agent::chat::ago(now, record.at / 1000)
                )
            };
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
            let hit = if let Some(url) = url {
                TransferHit::Link(url.to_owned())
            } else {
                record
                    .path
                    .clone()
                    .filter(|_| record.leg == Leg::Done)
                    .map_or(menu, TransferHit::Open)
            };
            pen.hits.push((shown, hit));
        }
    }
    pen.app.agent.view.pictures.end_frame();
    caret
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_uses_the_last_extension_and_keeps_matching_context() {
        assert!(video("假期.MoV"));
        assert!(!video("假期.mp4.txt"));
        let text = format!("{}End", "🙂".repeat(250));
        assert_eq!(context(&text, "end"), format!("{}End", "🙂".repeat(16)));
    }
}

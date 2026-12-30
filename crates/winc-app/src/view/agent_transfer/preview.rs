//! Share the media grid's decoded thumbnail. Reserve the same space while loading.
use super::*;
use crate::app::agent::chat::pictures::Seen;

pub(super) const WIDTH: f32 = 240.0;
pub(super) const HEIGHT: f32 = 180.0;

pub(super) fn path(record: &Record) -> Option<&Path> {
    if record.as_file {
        return None;
    }
    let Goods::File { name, .. } = &record.goods else {
        return None;
    };
    record.path.as_deref().filter(|_| {
        record.leg == Leg::Done
            && (winc_preview::image::is_image(Path::new(name))
                || (cfg!(windows) && media::video(name)))
    })
}

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Finished(&'a Path),
    Sending(&'a Path),
    Receiving(usize),
}

pub(super) fn source(record: &Record) -> Option<Source<'_>> {
    if record.as_file {
        return None;
    }
    if record.leg.is_over() {
        return path(record).map(Source::Finished);
    }
    if record.incoming {
        return record.preview_bytes().map(Source::Receiving);
    }
    let Goods::File { name, .. } = &record.goods else {
        return None;
    };
    winc_preview::image::is_image(Path::new(name))
        .then_some(Source::Sending(record.path.as_deref()?))
}

pub(super) fn key(panel: &TransferPanel, record: &Record) -> String {
    format!("transfer/{:?}/{}", panel.device, record.id)
}

pub(super) fn draw(
    pen: &mut Pen<'_, '_>,
    panel: &TransferPanel,
    record: &Record,
    source: Source<'_>,
    area: Rect,
    clip: Rect,
) {
    let visible = area.intersect(clip);
    if visible.w <= 0.0 || visible.h <= 0.0 {
        return;
    }
    let id = key(panel, record);
    let (id, seen) = match source {
        Source::Receiving(count) => pen.app.receiving_thumb(&id, count, record),
        Source::Finished(path) | Source::Sending(path) => {
            let id = if matches!(source, Source::Sending(_)) {
                format!("sending/{id}")
            } else {
                id
            };
            let seen = pen.app.transfer_thumb(&id, path);
            (id, seen)
        }
    };
    match seen {
        Seen::Loading => pen
            .frame
            .rect_clipped(area, 6.0, pen.app.palette.border, clip),
        Seen::Lost(_) => {
            let label = match source {
                Source::Finished(path) => match &record.goods {
                    Goods::File { name, .. } if media::video(name) => {
                        pen.hits.push((visible, TransferHit::Open(path.to_owned())));
                        name.clone()
                    }
                    _ => t!("agent-picture-broken").to_string(),
                },
                Source::Receiving(_) => size_text(record.have),
                Source::Sending(_) => size_text(record.size()),
            };
            ui_text_small(
                pen.frame,
                pen.app,
                area.x,
                area,
                &label,
                pen.app.palette.text_dim,
                visible,
            );
        }
        Seen::Ready(thumb) => {
            let scale = pen.frame.scale();
            let fit = (area.w.min(WIDTH) / thumb.width as f32).min(area.h / thumb.height as f32);
            let pixels = |edge: u32| ((edge as f32 * fit * scale).round() as u32).max(1);
            let (w, h) = (pixels(thumb.width), pixels(thumb.height));
            let tile = pen
                .app
                .agent
                .view
                .pictures
                .tile(&id, &thumb, (w, h), 6.0 * scale);
            let x = area.x + (area.w - w as f32 / scale) * 0.5;
            let y = area.y + (area.h - h as f32 / scale) * 0.5;
            pen.frame.pixels((x, y), w, h, &tile.rgba, visible);
            if let Source::Finished(path) = source {
                pen.hits.push((visible, TransferHit::Open(path.to_owned())));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finished_local_pictures_can_open() {
        let file = |name: &str, leg, path| {
            Record::staged(
                "id",
                true,
                0,
                Goods::File {
                    name: name.into(),
                    size: 1,
                    sha256: "0".repeat(64),
                },
                (leg, 0, path),
            )
        };
        let local = Some(std::path::PathBuf::from("photo.PNG"));
        let mut outgoing = file("photo.PNG", Leg::Waiting, local.clone());
        outgoing.incoming = false;
        for leg in [Leg::Waiting, Leg::Moving] {
            outgoing.leg = leg;
            assert!(matches!(source(&outgoing), Some(Source::Sending(_))));
            assert!(path(&outgoing).is_none());
        }
        outgoing.as_file = true;
        assert!(source(&outgoing).is_none());
        outgoing.as_file = false;
        outgoing.leg = Leg::Cancelled;
        assert!(source(&outgoing).is_none());
        outgoing.leg = Leg::Done;
        assert!(matches!(source(&outgoing), Some(Source::Finished(_))));
        assert!(path(&file("photo.PNG", Leg::Done, local.clone())).is_some());
        let mut plain = file("photo.PNG", Leg::Done, local.clone());
        plain.as_file = true;
        assert!(path(&plain).is_none());
        assert_eq!(
            path(&file("clip.mp4", Leg::Done, Some("clip.mp4".into()))).is_some(),
            cfg!(windows)
        );
        assert!(path(&file("photo.PNG", Leg::Moving, local.clone())).is_none());
        assert!(path(&file("photo.PNG", Leg::Done, None)).is_none());
        assert!(path(&file("notes.txt", Leg::Done, local)).is_none());
    }

    #[test]
    fn binary_units() {
        for (bytes, expected) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KiB"),
            (1280, "1.2 KiB"),
            (1572864, "1.5 MiB"),
            (1 << 30, "1.0 GiB"),
        ] {
            assert_eq!(size_text(bytes), expected);
        }
    }
}

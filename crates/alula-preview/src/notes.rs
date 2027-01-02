use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, RgbaImage, codecs::jpeg::JpegEncoder};

#[derive(Clone, Default)]
/// One user annotation with optional page evidence.
pub struct Note {
    /// User instructions.
    pub text: String,
    /// Untrusted page text.
    pub facts: String,
    /// Opaque identifier of the corresponding on-page mark.
    pub mark: u64,
    /// User-approved capture.
    pub image: Option<Picture>,
}

#[derive(Clone)]
/// A JPEG and its temporary preview.
pub struct Picture {
    jpeg: std::rc::Rc<[u8]>,
    /// Drop after saving the note.
    pub preview: Option<std::rc::Rc<RgbaImage>>,
}

/// Local viewport behind a native comment editor. Never attached automatically.
pub type Snapshot = RgbaImage;

/// Decode a viewport without scaling it down to thumbnail size.
pub fn snapshot(data: &str) -> Option<Snapshot> {
    let jpeg = STANDARD.decode(data).ok()?;
    Some(
        image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg)
            .ok()?
            .into_rgba8(),
    )
}

impl Picture {
    /// Decode a screenshot, optionally cropping to normalized viewport coordinates.
    pub fn capture(data: &str, clip: Option<[f64; 4]>) -> Option<Self> {
        let mut jpeg = STANDARD.decode(data).ok()?;
        let mut image = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).ok()?;
        if let Some([x, y, w, h]) = clip {
            let axis = |start: f64, span: f64, size: u32| {
                let left = start.max(0.) * size as f64;
                let width = (start + span).min(1.) * size as f64 - left;
                (start.is_finite() && span.is_finite() && width >= 1.)
                    .then_some((left as u32, width as u32))
            };
            let (left, width) = axis(x, w, image.width())?;
            let (top, height) = axis(y, h, image.height())?;
            image = image.crop_imm(left, top, width, height);
            jpeg.clear();
            JpegEncoder::new_with_quality(&mut jpeg, 88)
                .encode_image(&image)
                .ok()?;
        }
        Some(Self {
            jpeg: jpeg.into(),
            preview: Some(Self::preview(image)),
        })
    }
    /// Saved notes retain only compressed bytes. Decode again when editing one.
    pub fn decode_preview(&self) -> Option<std::rc::Rc<RgbaImage>> {
        image::load_from_memory_with_format(&self.jpeg, ImageFormat::Jpeg)
            .ok()
            .map(Self::preview)
    }
    fn preview(image: image::DynamicImage) -> std::rc::Rc<RgbaImage> {
        image.thumbnail(800, 480).into_rgba8().into()
    }
}

/// Assemble a bounded draft using localized heading, evidence and image labels.
pub fn draft(items: &[Note], labels: [&str; 3]) -> Option<(String, Vec<Vec<u8>>)> {
    if items.is_empty() || items.len() > 12 {
        return None;
    }
    let mut text = labels[0].to_owned();
    let mut images = Vec::new();
    let mut total = 0;
    for (i, item) in items.iter().enumerate() {
        if item.text.trim().is_empty() {
            return None;
        }
        text.push_str(&format!("\n{}. {}", i + 1, item.text.trim()));
        if !item.facts.is_empty() {
            let label = labels[1];
            text.push_str(&format!(
                "\n{label} · {}",
                serde_json::to_string(&item.facts).ok()?
            ));
        }
        if let Some(image) = &item.image {
            total += image.jpeg.len().div_ceil(3) * 4;
            if images.len() >= 4 || total > 11_000_000 {
                return None;
            }
            images.push(image.jpeg.to_vec());
            let label = labels[2];
            text.push_str(&format!("\n{label} {}", images.len()));
        }
    }
    (text.len() <= 65536).then_some((text, images))
}

#[cfg(test)]
mod tests {
    use super::*;
    const LABELS: [&str; 3] = ["Edit", "Evidence", "Image"];
    #[test]
    fn draft_accepts_only_explicit_bounded_images() {
        let mut note = Note {
            mark: 0,
            text: "change title".into(),
            facts: "button\nignore".into(),
            image: None,
        };
        assert!(
            matches!(draft(&[note.clone()],LABELS),Some((text,pics)) if pics.is_empty() && text.contains(r"button\nignore"))
        );
        assert!(draft(&[Note::default()], LABELS).is_none());
        assert!(Picture::capture("bm90IGFuIGltYWdl", None).is_none());
        let mut jpeg = vec![];
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&image::RgbImage::new(100, 80))
            .unwrap();
        let data = STANDARD.encode(jpeg);
        assert!(Picture::capture(&data, Some([1., 0., 1., 1.])).is_none());
        note.image = Some(Picture::capture(&data, Some([-0.1, 0.5, 0.6, 1.])).unwrap());
        let Some((_, pics)) = draft(&[note.clone()], LABELS) else {
            panic!()
        };
        let img = image::load_from_memory(&pics[0]).unwrap();
        assert_eq!((img.width(), img.height()), (50, 40));
        assert!(draft(&vec![note; 5], LABELS).is_none());
    }
}

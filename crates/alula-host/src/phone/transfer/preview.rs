//! 接收中的 JPEG 只在内存里预览，不暴露临时路径。
use std::io::Read;
use std::path::Path;

use winc_preview::image::Pixels;

use super::{Goods, Leg, Record, folder, incoming};
use crate::media::{self, Lost};

impl Record {
    /// 从 32 KiB 起，每翻倍一次刷新预览，最多读 2 MiB。
    pub fn preview_bytes(&self) -> Option<usize> {
        let Goods::File { name, size, .. } = &self.goods else {
            return None;
        };
        let ext = Path::new(name).extension()?.to_str()?;
        let have = self.have.min(*size).min(2 << 20);
        if !self.as_file
            && self.incoming
            && matches!(self.leg, Leg::Waiting | Leg::Moving)
            && (ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"))
            && have >= 32 << 10
            && self.folder.is_some()
        {
            Some(1 << have.ilog2())
        } else {
            None
        }
    }

    /// 在后台从已写入的前缀生成临时缩略图。
    ///
    /// # Errors
    /// 文件已移走、数据不足或解码失败时返回错误。
    pub fn partial_thumbnail(&self) -> Result<Pixels, Lost> {
        let count = self.preview_bytes().ok_or(Lost::Gone)?;
        let stem = self.part.strip_suffix(".part").ok_or(Lost::Gone)?;
        if stem.len() != 32 || !stem.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Lost::Gone);
        }
        let dir =
            folder::pending(self.folder.as_deref().ok_or(Lost::Gone)?).map_err(|_| Lost::Gone)?;
        let mut file = incoming::plain_options()
            .read(true)
            .open(dir.join(&self.part))
            .map_err(|_| Lost::Gone)?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err(Lost::Gone);
        }
        let mut bytes = Vec::with_capacity(count + 2);
        bytes.resize(count, 0);
        file.read_exact(&mut bytes).map_err(|_| Lost::Gone)?;
        drop(file);
        if !bytes.ends_with(&[0xff, 0xd9]) {
            bytes.extend_from_slice(&[0xff, 0xd9]);
        }
        media::partial_jpeg(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_reads_only_a_bounded_jpeg_prefix() {
        let temp = tempfile::tempdir().unwrap();
        let root = winc_config::files::canonicalize(temp.path()).unwrap();
        let mut record = Record::staged(
            "id",
            true,
            0,
            Goods::File {
                name: "photo.JpEg".into(),
                size: 5 << 20,
                sha256: String::new(),
            },
            (Leg::Moving, 32767, None),
        );
        record.part = super::super::new_id().unwrap() + ".part";
        let path = folder::pending(&root).unwrap().join(&record.part);
        record.folder = Some(root);
        assert_eq!(record.preview_bytes(), None);
        record.have = 65535;
        assert_eq!(record.preview_bytes(), Some(32768));
        let mut n = 1_u32;
        let rgb: Vec<_> = (0..768 * 512 * 3)
            .map(|_| {
                n = n.wrapping_mul(1664525).wrapping_add(1013904223);
                n.to_be_bytes()[0]
            })
            .collect();
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 90)
            .encode(&rgb, 768, 512, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        std::fs::write(&path, &jpeg[..32768]).unwrap();
        let thumb = record.partial_thumbnail().unwrap();
        assert_eq!((thumb.width, thumb.height), (480, 320));
        assert_eq!(std::fs::read(&path).unwrap(), jpeg[..32768]);
        assert!(record.path.is_none());
        record.have = 65536;
        assert!(record.partial_thumbnail().is_err());
        record.have = 4 << 20;
        assert_eq!(record.preview_bytes(), Some(2 << 20));
        record.leg = Leg::Cancelled;
        assert_eq!(record.preview_bytes(), None);
    }
}

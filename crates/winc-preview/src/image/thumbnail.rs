//! 对话和互传只需要小图，缩放后再由调用方处理照片方向。
use super::{KEEP_MAX, Pixels, decode, kept_size, shrink, sniff};

/// 解码首帧，长边不超过 `edge` 和预览上限，最小为 1 像素。小图不放大。
///
/// # Errors
/// 格式不支持、尺寸超限或解码失败时返回原因。
pub fn decode_bytes(bytes: &[u8], edge: u32) -> Result<Pixels, String> {
    let format = sniff(bytes).ok_or(winc_i18n::t!("preview-image-format-unknown"))?;
    let edge = edge.clamp(1, KEEP_MAX);
    let (pixels, _) = decode(format, bytes, edge)?;
    // 特别细长的隔行 PNG 可能先按普通预览尺寸解码。
    Ok(shrink(pixels, edge))
}

// Adam7 按格累加预乘色值，单通道每个源像素最多贡献 255²。
// 普通 PNG 的逐行累加器用 u64，无须回退。
pub(super) fn png_limit(w: u32, h: u32, interlaced: bool, edge: u32) -> u32 {
    if !interlaced || edge >= KEEP_MAX {
        return edge;
    }
    let (cols, rows) = kept_size(w, h, edge);
    let area = u64::from(w.div_ceil(cols)) * u64::from(h.div_ceil(rows));
    if area > u64::from(u32::MAX) / (255 * 255) {
        KEEP_MAX
    } else {
        edge
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_large_adam7_cells_need_an_intermediate_image() {
        assert_eq!(png_limit(4000, 3000, true, 480), 480);
        assert_eq!(png_limit(320_000, 200, true, 480), KEEP_MAX);
        // 上游的 kept_size 会为竖长图保留更高分辨率，单格不再超出累加器上限。
        assert_eq!(png_limit(200, 320_000, true, 480), 480);
        assert_eq!(png_limit(320_000, 200, false, 480), 480);
        assert_eq!(
            png_limit(4000, 3000, true, super::super::FULL),
            super::super::FULL
        );
    }

    #[test]
    fn png_is_reduced_directly_with_alpha_weighting() {
        let mut data = Vec::new();
        let mut encoder = png::Encoder::new(&mut data, 3000, 2);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[255, 0, 0, 0, 0, 0, 255, 255].repeat(3000))
            .unwrap();
        writer.finish().unwrap();
        let pixels = decode_bytes(&data, 500).unwrap();
        assert_eq!((pixels.width, pixels.height), (500, 1));
        assert_eq!(pixels.rgba, [0, 0, 255, 127].repeat(500));
        assert_eq!(decode_bytes(&data, 0).unwrap().width, 1);
        assert!(decode_bytes(&data[..20], 480).is_err());
    }
}

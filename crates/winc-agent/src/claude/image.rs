//! 图片附件：读出来作为图片块随提问发送，Claude 不用再调工具去读。

use std::path::Path;

use winc_config::Json;

/// 最大的图片：接口限制 base64 以后 5 MB。更大的只给路径，让 Claude 自己读（它会缩小）。
const LIMIT: u64 = 5 * 1024 * 1024 / 4 * 3;

/// 文件 `path` 的图片块；读不了、太大或不是接口支持的格式时为 `None`。
pub(crate) fn block(path: &Path) -> Option<Json> {
    if std::fs::metadata(path).ok()?.len() > LIMIT {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let media = media_type(&bytes)?;
    let source = Json::object([
        ("type", Json::String("base64".into())),
        ("media_type", Json::String(media.into())),
        ("data", Json::String(base64(&bytes))),
    ]);
    Some(Json::object([
        ("type", Json::String("image".into())),
        ("source", source),
    ]))
}

/// 按文件头认格式，不信扩展名：两者不符时接口会拒绝整个请求。
fn media_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => None,
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let at = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let bits = (at(0) << 16) | (at(1) << 8) | at(2);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[((bits >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_the_last_group() {
        let cases = [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v")];
        for (text, wanted) in cases {
            assert_eq!(base64(text.as_bytes()), wanted);
        }
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn the_format_comes_from_the_content() {
        assert_eq!(media_type(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(media_type(b"RIFF\0\0\0\0WEBPVP8"), Some("image/webp"));
        assert_eq!(media_type(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(media_type(b"BM"), None);
    }
}

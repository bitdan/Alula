//! 图片附件：读出来作为图片块随提问发送，Claude 不用再调工具去读。

use std::path::{Path, PathBuf};

use winc_config::Json;

use super::{blocks, field};
use crate::chat::PastPicture;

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

/// 提问的文字里说明附了哪张图，见 [`note`]。
const NOTE: (&str, &str) = ("（附图：", "）");

/// 附上的图片在提问的文字里占的一段。
pub(crate) fn note(path: &Path) -> String {
    format!("{}{}{}", NOTE.0, path.display(), NOTE.1)
}

/// 会话文件里的一条提问带的图片，和去掉了 [`note`] 的文字；`text` 是 `user_text` 取出来的。
///
/// 只有图片、没有字的提问，文字是空的。
pub(super) fn past(message: &Json, text: Option<String>) -> (Option<String>, Vec<PastPicture>) {
    let flag = |key: &str| message.get(key).and_then(Json::as_bool) == Some(true);
    if field(message, "type") != "user" || flag("isMeta") || flag("isCompactSummary") {
        return (text, Vec::new());
    }
    let mut inline = (blocks(message).iter())
        .filter(|block| field(block, "type") == "image")
        .filter_map(|block| block.get("source"))
        .filter(|source| field(source, "type") == "base64")
        .map(|source| PastPicture::Data(field(source, "data").to_owned()));
    let (words, paths) = match &text {
        Some(text) => split_notes(text),
        // 有字而不算提问的（命令的输出、打断的记号），图片也不算。
        None if blocks(message).iter().any(|b| field(b, "type") != "image") => {
            return (text, Vec::new());
        }
        None => ("", Vec::new()),
    };
    // 太大的没有随提问发出，只有路径；别的按顺序和图片块一一对应。
    let mut pictures: Vec<PastPicture> = (paths.into_iter())
        .filter_map(|path| {
            let large = std::fs::metadata(&path).is_ok_and(|meta| meta.len() > LIMIT);
            match large {
                true => Some(PastPicture::File(path)),
                false => inline.next().or(Some(PastPicture::File(path))),
            }
        })
        .collect();
    pictures.extend(inline);
    match pictures.is_empty() {
        true => (text, pictures),
        false => (Some(words.to_owned()), pictures),
    }
}

/// 把末尾的各段 [`note`] 从 `text` 里分出来。
fn split_notes(text: &str) -> (&str, Vec<PathBuf>) {
    let (mut words, mut paths) = (text.trim_end(), Vec::new());
    while let Some(rest) = words.strip_suffix(NOTE.1)
        && let Some(at) = rest.rfind(NOTE.0)
        && !rest[at..].contains('\n')
        && (at == 0 || rest[..at].ends_with('\n'))
    {
        paths.push(PathBuf::from(&rest[at + NOTE.0.len()..]));
        words = rest[..at].trim_end();
    }
    paths.reverse();
    (words, paths)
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
    fn past_questions_give_back_their_pictures_without_the_notes() {
        let line = |content: &str| {
            let line = format!(r#"{{"type":"user","message":{{"content":[{content}]}}}}"#);
            Json::parse(&line).unwrap()
        };
        let read = |line: &Json| past(line, super::super::user_text(line));
        let data = |text: &str| PastPicture::Data(text.into());
        let block = |data: &str| {
            format!(
                r#"{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{data}"}}}}"#
            )
        };
        let words = |text: &str| format!(r#"{{"type":"text","text":"{text}"}}"#);
        let two = format!("{},{}", block("AA=="), block("AQ=="));
        let ours = words(
            "看图（附图：不是）\\n第二行\\n\\n（附图：/没有/a.png）\\n\\n（附图：/没有/b（1）.png）",
        );
        assert_eq!(
            read(&line(&format!("{two},{ours}"))),
            (
                Some("看图（附图：不是）\n第二行".into()),
                vec![data("AA=="), data("AQ==")]
            )
        );
        // 终端里贴的：没有路径，也可能没有字。
        assert_eq!(
            read(&line(&two)),
            (Some(String::new()), vec![data("AA=="), data("AQ==")])
        );
        // 没有随提问发出的只有路径。
        let (text, only) = read(&line(&words("看\\n\\n（附图：/没有/a.png）")));
        assert_eq!(text.as_deref(), Some("看"));
        assert_eq!(only, [PastPicture::File("/没有/a.png".into())]);
        // 工具的结果里带的图片不是提问带的。
        let result = r#"{"type":"tool_result","tool_use_id":"t","content":"x"}"#;
        assert_eq!(
            read(&line(&format!("{result},{}", block("AA==")))),
            (None, vec![])
        );
        assert_eq!(read(&line(&words("你好"))), (Some("你好".into()), vec![]));
    }

    #[test]
    fn the_format_comes_from_the_content() {
        assert_eq!(media_type(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(media_type(b"RIFF\0\0\0\0WEBPVP8"), Some("image/webp"));
        assert_eq!(media_type(b"RIFF\0\0\0\0WAVE"), None);
        assert_eq!(media_type(b"BM"), None);
    }
}

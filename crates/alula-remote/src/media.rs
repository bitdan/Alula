//! 对话里的图片（约定第 14 节）：设备按条目里列出的编号来取，走单独的连接，见 [`crate::carry`]。
//!
//! 这里只有格式。图片存在哪里、缩略图怎么来，由调用方实现 [`Gallery`]，用 [`crate::Options::gallery`] 交来。

use std::fmt::Debug;
use std::io::Read;

use winc_config::Json;

use crate::limits::ID_LEN;
use crate::message::{Failure, bad};
use crate::write::Object;

/// 条目带的一张图片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryImage {
    /// 能取的。
    Here {
        /// 编号，内容的 SHA-256，64 个小写的十六进制字符。
        id: String,
        /// 看到的宽，像素。
        width: u32,
        /// 看到的高，像素。
        height: u32,
        /// 原图的字节数。
        bytes: u64,
    },
    /// 还没准备好，好了整条重发；知道宽高时先说，好留位置。
    Coming(Option<(u32, u32)>),
    /// 取不到了。
    Missing(Missing),
}

impl EntryImage {
    pub(crate) fn json(&self) -> String {
        match self {
            EntryImage::Here {
                id,
                width,
                height,
                bytes,
            } => Object::new()
                .text("image", id)
                .number("width", u64::from(*width))
                .number("height", u64::from(*height))
                .number("bytes", *bytes),
            EntryImage::Coming(Some((width, height))) => Object::new()
                .number("width", u64::from(*width))
                .number("height", u64::from(*height)),
            EntryImage::Coming(None) => Object::new(),
            EntryImage::Missing(why) => Object::new().text("why", why.name()),
        }
        .done()
    }
}

/// 图片取不到的原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// 已经清理。
    Gone,
    /// 太大、不认识，或者内容坏了。
    Broken,
}

impl Missing {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Missing::Gone => "gone",
            Missing::Broken => "broken",
        }
    }
}

/// 要多大的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaSize {
    /// 缩略图。
    Thumb,
    /// 原图。
    Full,
}

/// 打开了的一张图片。
pub struct Shot {
    /// 一共多少字节。
    pub bytes: u64,
    /// 媒体类型，例如 `image/jpeg`。
    pub kind: &'static str,
    /// 内容，读出来的要正好是 `bytes` 个字节。
    pub body: Box<dyn Read + Send>,
}

/// 内容是用户的，`Debug` 不显示。
impl Debug for Shot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Shot({})", self.bytes)
    }
}

/// 对话里的图片存在哪里，由调用方实现。会同时在几个连接的线程上调用，可以读写磁盘、解码。
pub trait Gallery: Send + Sync + Debug {
    /// 打开编号为 `image` 的图片。已经核对过它在设备看得到的条目里。
    ///
    /// # Errors
    ///
    /// 已经清理，或者解不开时返回原因。
    fn open(&self, image: &str, size: MediaSize) -> Result<Shot, Missing>;
}

/// `media.get`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MediaAsk {
    pub(crate) session: String,
    pub(crate) chain: String,
    pub(crate) entry: String,
    pub(crate) image: String,
    pub(crate) size: MediaSize,
}

pub(crate) fn parse(args: &Json) -> Result<MediaAsk, Failure> {
    let text = |key: &str| match args.get(key).and_then(Json::as_str) {
        Some(text) if (1..=ID_LEN).contains(&text.len()) => Ok(text.to_owned()),
        _ => Err(bad(&format!("missing {key}"))),
    };
    Ok(MediaAsk {
        session: text("session")?,
        chain: text("gen")?,
        entry: text("entry")?,
        image: text("image")?,
        size: match text("size")?.as_str() {
            "thumb" => MediaSize::Thumb,
            "full" => MediaSize::Full,
            _ => return Err(bad("wrong size")),
        },
    })
}

/// `media.get` 的答复。
pub(crate) fn answer(opened: &Result<Shot, Missing>) -> String {
    let out = Object::new();
    match opened {
        Ok(shot) => out.number("bytes", shot.bytes).text("type", shot.kind),
        Err(why) => out.text("why", why.name()),
    }
    .done()
}

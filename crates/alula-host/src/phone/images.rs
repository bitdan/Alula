//! 手机随消息发来的图片：已经存成文件（见 [`crate::media`]），作为图片交给 Agent，和粘贴到输入框的一样。

use std::io::Cursor;
use std::path::PathBuf;

use alula_agent::chat::Input;
use alula_remote::{Gallery, MediaSize, Missing, Shot};

use crate::chat::phone::missing;
use crate::chat::remote::Message;
use crate::media::Library;

/// 手机看对话里的图片。
impl Gallery for Library {
    fn open(&self, image: &str, size: MediaSize) -> Result<Shot, Missing> {
        match size {
            MediaSize::Thumb => {
                let jpeg = self.thumb(image).map_err(missing)?;
                Ok(Shot {
                    bytes: jpeg.len() as u64,
                    kind: "image/jpeg",
                    body: Box::new(Cursor::new(jpeg)),
                })
            }
            MediaSize::Full => {
                let (file, bytes, kind) = self.read(image).map_err(missing)?;
                Ok(Shot {
                    bytes,
                    kind,
                    body: Box::new(file),
                })
            }
        }
    }
}

/// 手机发来的一条消息。
pub(crate) fn message(text: &str, images: Vec<PathBuf>, now: bool, sent: String) -> Message {
    let mut message = Message {
        steer: now,
        sent: Some(sent),
        ..Message::plain(text)
    };
    message.input.extend(images.into_iter().map(Input::Image));
    message
}

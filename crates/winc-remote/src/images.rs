//! App 分块传来、还没随消息发出的图片（约定第 5 节 `image.put`）。
//!
//! 只在内存里：没传完的、传完了没发的，断电或重启就没了，不会留下文件。App 送来的都不可信：大小、张数和
//! 内容都要核对，编号只用来对应，不会成为文件名。

use std::collections::VecDeque;
use std::time::Instant;

use crate::limits::{IMAGE_AGE, IMAGE_BYTES, IMAGE_CHUNK, IMAGE_COUNT, IMAGE_EDGE};
use crate::message::{Code, Failure};

/// 一块。
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub(crate) image: String,
    /// 整张的字节数。
    pub(crate) size: u64,
    /// 从第几个字节开始。
    pub(crate) at: u64,
    pub(crate) data: Vec<u8>,
}

struct Image {
    id: String,
    size: usize,
    bytes: Vec<u8>,
    touched: Instant,
}

impl Image {
    fn is_whole(&self) -> bool {
        self.bytes.len() == self.size
    }
}

/// 一台设备传来的，最早开始传的在前面。
#[derive(Default)]
pub(crate) struct Images(VecDeque<Image>);

fn bad(what: &str) -> Failure {
    Failure::new(Code::BadRequest, what)
}

impl Images {
    /// 收下一块，返回现在有这张图片开头的多少字节。
    pub(crate) fn put(&mut self, chunk: Chunk, now: Instant) -> Result<u64, Failure> {
        let size = usize::try_from(chunk.size).unwrap_or(usize::MAX);
        if size == 0 || size > IMAGE_BYTES || chunk.data.len() > IMAGE_CHUNK {
            return Err(bad("image is too large"));
        }
        let at = match self.0.iter().position(|image| image.id == chunk.image) {
            Some(at) => at,
            None => {
                if self.0.len() >= IMAGE_COUNT {
                    self.0.pop_front();
                }
                self.0.push_back(Image {
                    id: chunk.image,
                    size,
                    bytes: Vec::new(),
                    touched: now,
                });
                self.0.len() - 1
            }
        };
        let image = &mut self.0[at];
        image.touched = now;
        let checked = if image.size != size {
            Err(bad("image size changed"))
        } else if image.is_whole() || chunk.at != image.bytes.len() as u64 {
            // 重发的，或者前面的丢掉了：告诉它从哪里接着传。
            Ok(())
        } else if chunk.data.len() > size - image.bytes.len() {
            Err(bad("image is longer than it said"))
        } else {
            image.bytes.extend_from_slice(&chunk.data);
            match image.is_whole() && !is_jpeg(&image.bytes) {
                true => Err(bad("not a whole JPEG")),
                false => Ok(()),
            }
        };
        let have = image.bytes.len() as u64;
        if checked.is_err() {
            self.0.remove(at);
        }
        checked.map(|()| have)
    }

    /// 取走消息要用的几张；有一张没有或没传完就都不动。
    pub(crate) fn take(&mut self, ids: &[String]) -> Result<Vec<Vec<u8>>, Failure> {
        let whole = |id: &String| self.0.iter().any(|one| one.id == *id && one.is_whole());
        if !ids.iter().all(whole) {
            return Err(Failure::new(Code::ImageMissing, "send the images again"));
        }
        let take = |id: &String| {
            let at = self.0.iter().position(|one| one.id == *id)?;
            Some(self.0.remove(at)?.bytes)
        };
        Ok(ids.iter().filter_map(take).collect())
    }

    /// 丢掉很久没有动静的；一张也不剩时返回假。
    pub(crate) fn keep_fresh(&mut self, now: Instant) -> bool {
        (self.0).retain(|image| now.saturating_duration_since(image.touched) < IMAGE_AGE);
        !self.0.is_empty()
    }
}

/// 是不是一张完整的 JPEG，长和宽在上限以内。只看结构，不解码：解码器不该碰没核对过的数据。
fn is_jpeg(bytes: &[u8]) -> bool {
    const START: &[u8] = &[0xff, 0xd8];
    const END: &[u8] = &[0xff, 0xd9];
    let Some(mut rest) = bytes.strip_prefix(START) else {
        return false;
    };
    let mut sized = false;
    loop {
        // 每一段：`FF`、种类、两个字节的长度（算上它自己）、内容。
        let [0xff, kind, high, low, ..] = *rest else {
            return false;
        };
        let len = usize::from(u16::from_be_bytes([high, low]));
        let Some(body) = rest.get(4..2 + len) else {
            return false;
        };
        match kind {
            // 画面的大小：精度一个字节，然后是高和宽。
            0xc0..=0xcf if !matches!(kind, 0xc4 | 0xc8 | 0xcc) => {
                let [_, h1, h2, w1, w2, ..] = *body else {
                    return false;
                };
                let fits = |a, b| (1..=IMAGE_EDGE).contains(&u16::from_be_bytes([a, b]));
                if !fits(h1, h2) || !fits(w1, w2) {
                    return false;
                }
                sized = true;
            }
            // 后面是画面的数据，一直到结尾。
            0xda => return sized && rest.len() > 2 + len + END.len() && rest.ends_with(END),
            // 没有长度的和多余的开头、结尾，不该出现在这里。
            0x00 | 0x01 | 0xd0..=0xd9 | 0xff => return false,
            _ => {}
        }
        rest = &rest[2 + len..];
    }
}

/// 最小的、能通过核对的图片，画面的数据没有意义。
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn tiny_jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut out = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 1, 0xff, 0xc0, 0, 9, 8];
    out.extend(height.to_be_bytes());
    out.extend(width.to_be_bytes());
    out.extend([1, 0, 0xff, 0xda, 0, 2, 1, 2, 3, 0xff, 0xd9]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(image: &str, size: usize, at: usize, data: &[u8]) -> Chunk {
        Chunk {
            image: image.to_owned(),
            size: size as u64,
            at: at as u64,
            data: data.to_vec(),
        }
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    #[test]
    fn chunks_join_whatever_is_resent_or_skipped() {
        let (mut images, now, whole) = (Images::default(), Instant::now(), tiny_jpeg(4, 3));
        let size = whole.len();
        let mut put =
            |at: usize, end: usize| images.put(chunk("a", size, at, &whole[at..end]), now);
        assert_eq!(put(0, 10), Ok(10));
        assert_eq!(put(0, 10), Ok(10), "重发的不会接两遍");
        assert_eq!(put(12, 15), Ok(10), "跳过的不收");
        assert_eq!(put(10, 20), Ok(20));
        assert_eq!(
            images.take(&ids(&["a"])).unwrap_err().code,
            Code::ImageMissing
        );
        let last = chunk("a", size, 20, &whole[20..]);
        assert_eq!(images.put(last.clone(), now), Ok(size as u64));
        assert_eq!(images.put(last, now), Ok(size as u64));
        assert_eq!(images.take(&ids(&["a"])), Ok(vec![whole]));
        assert_eq!(
            images.take(&ids(&["a"])).unwrap_err().code,
            Code::ImageMissing
        );
    }

    #[test]
    fn what_breaks_the_limits_is_thrown_away() {
        let (mut images, now, whole) = (Images::default(), Instant::now(), tiny_jpeg(4, 3));
        let mut refused = |chunk: Chunk| {
            let why = images.put(chunk, now).unwrap_err();
            assert_eq!(why.code, Code::BadRequest);
            images.0.is_empty()
        };
        assert!(refused(chunk("a", 0, 0, &[])));
        assert!(refused(chunk("a", IMAGE_BYTES + 1, 0, &[1])));
        assert!(refused(chunk(
            "a",
            IMAGE_BYTES,
            0,
            &vec![0; IMAGE_CHUNK + 1]
        )));
        assert!(refused(chunk("a", 3, 0, &whole)), "比说的长");
        assert!(refused(chunk("a", 4, 0, b"BM12")), "不是 JPEG");
        images.put(chunk("a", 9, 0, &whole[..4]), now).unwrap();
        assert!(images.put(chunk("a", 8, 4, &whole[4..6]), now).is_err());
        assert!(images.0.is_empty());
    }

    #[test]
    fn a_device_holds_only_a_few_for_a_while() {
        let (mut images, now, whole) = (Images::default(), Instant::now(), tiny_jpeg(4, 3));
        for n in 0..=IMAGE_COUNT {
            let one = chunk(&n.to_string(), whole.len(), 0, &whole);
            images.put(one, now).unwrap();
        }
        assert_eq!(images.0.len(), IMAGE_COUNT);
        // 有一张不在了，别的也不动。
        assert!(images.take(&ids(&["1", "0"])).is_err());
        assert_eq!(images.take(&ids(&["2", "1"])).unwrap().len(), 2);
        assert!(images.keep_fresh(now + IMAGE_AGE / 2));
        assert!(!images.keep_fresh(now + IMAGE_AGE));
    }

    #[test]
    fn only_whole_pictures_of_a_sane_size_are_jpeg() {
        let good = tiny_jpeg(IMAGE_EDGE, 1);
        assert!(is_jpeg(&good));
        assert!(!is_jpeg(&tiny_jpeg(IMAGE_EDGE + 1, 1)));
        assert!(!is_jpeg(&tiny_jpeg(1, 0)));
        for end in 0..good.len() {
            assert!(!is_jpeg(&good[..end]), "截断在 {end}");
        }
        for other in [
            &b"\x89PNG\r\n\x1a\n"[..],
            b"GIF89a",
            b"\xff\xd8\xff\xd9",
            b"MZ",
        ] {
            assert!(!is_jpeg(other));
        }
        // 没说大小就到了画面的数据。
        assert!(!is_jpeg(&[0xff, 0xd8, 0xff, 0xda, 0, 2, 1, 2, 0xff, 0xd9]));
    }
}

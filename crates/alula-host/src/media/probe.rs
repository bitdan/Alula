//! 只看文件头：是哪种图片、多宽多高、照片记着的方向。不解码，内容不全也行。

use winc_preview::image::Pixels;

/// 能显示的图片格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
}

impl Kind {
    pub(super) const ALL: [Kind; 5] = [Kind::Jpeg, Kind::Png, Kind::Webp, Kind::Gif, Kind::Bmp];

    pub(super) fn extension(self) -> &'static str {
        match self {
            Kind::Png => "png",
            Kind::Jpeg => "jpg",
            Kind::Gif => "gif",
            Kind::Webp => "webp",
            Kind::Bmp => "bmp",
        }
    }

    pub(super) fn media_type(self) -> &'static str {
        match self {
            Kind::Png => "image/png",
            Kind::Jpeg => "image/jpeg",
            Kind::Gif => "image/gif",
            Kind::Webp => "image/webp",
            Kind::Bmp => "image/bmp",
        }
    }

    /// 小写的扩展名是哪一种。
    pub(super) fn of_extension(name: &str) -> Option<Self> {
        Some(match name {
            "png" | "apng" => Kind::Png,
            "jpg" | "jpeg" | "jpe" | "jfif" => Kind::Jpeg,
            "gif" => Kind::Gif,
            "webp" => Kind::Webp,
            "bmp" | "dib" => Kind::Bmp,
            _ => return None,
        })
    }
}

/// 文件头里看到的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Probe {
    pub(super) kind: Kind,
    /// 转正以后的宽高。
    pub(super) width: u32,
    pub(super) height: u32,
    /// EXIF 里的方向，1 到 8；1 是不用转。
    pub(super) turn: u8,
}

pub(super) fn probe(bytes: &[u8]) -> Option<Probe> {
    let straight = |kind, (width, height)| Probe {
        kind,
        width,
        height,
        turn: 1,
    };
    let little = |at: usize| Some(u32::from(u16::from_le_bytes(array(bytes, at)?)));
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => {
            let edge = |at| array(bytes, at).map(u32::from_be_bytes);
            Some(straight(Kind::Png, (edge(16)?, edge(20)?)))
        }
        [0xff, 0xd8, 0xff, ..] => jpeg(bytes),
        [b'G', b'I', b'F', b'8', ..] => Some(straight(Kind::Gif, (little(6)?, little(8)?))),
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
        ] => Some(straight(Kind::Webp, webp(bytes)?)),
        [b'B', b'M', ..] => {
            // 最老的那种信息头里宽高只有两个字节。高是负的时，行是从上往下排的。
            let size = match array(bytes, 14).map(u32::from_le_bytes)? {
                12 => (little(18)?, little(20)?),
                _ => {
                    let edge = |at| array(bytes, at).map(i32::from_le_bytes);
                    (edge(18)?.unsigned_abs(), edge(22)?.unsigned_abs())
                }
            };
            Some(straight(Kind::Bmp, size))
        }
        _ => None,
    }
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at + N)?.try_into().ok()
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8X" => {
            let edge = |at| {
                let [a, b, c] = array(bytes, at)?;
                Some(u32::from_le_bytes([a, b, c, 0]) + 1)
            };
            Some((edge(24)?, edge(27)?))
        }
        b"VP8L" => {
            let bits = u32::from_le_bytes(array(bytes, 21)?);
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        b"VP8 " => {
            let edge = |at| Some(u32::from(u16::from_le_bytes(array(bytes, at)?) & 0x3fff));
            Some((edge(26)?, edge(28)?))
        }
        _ => None,
    }
}

fn jpeg(bytes: &[u8]) -> Option<Probe> {
    let mut turn = 1;
    let mut rest = &bytes[2..];
    loop {
        // 段的前面可以有多余的 `FF`。
        while let [0xff, 0xff, ..] = rest {
            rest = &rest[1..];
        }
        let [0xff, kind, high, low, ..] = *rest else {
            return None;
        };
        let len = usize::from(u16::from_be_bytes([high, low]));
        let body = rest.get(4..2 + len)?;
        match kind {
            0xe1 => turn = orientation(body).unwrap_or(turn),
            0xc0..=0xcf if !matches!(kind, 0xc4 | 0xc8 | 0xcc) => {
                let edge = |at| Some(u32::from(u16::from_be_bytes(array(body, at)?)));
                let (height, width) = (edge(1)?, edge(3)?);
                let (width, height) = match turn {
                    5.. => (height, width),
                    _ => (width, height),
                };
                return Some(Probe {
                    kind: Kind::Jpeg,
                    width,
                    height,
                    turn,
                });
            }
            0xda | 0xd9 => return None,
            _ => {}
        }
        rest = &rest[2 + len..];
    }
}

/// EXIF 第一个目录里的方向。
fn orientation(body: &[u8]) -> Option<u8> {
    let tiff = body.strip_prefix(b"Exif\0\0")?;
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let short = |at| {
        let two = array(tiff, at)?;
        Some(if big {
            u16::from_be_bytes(two)
        } else {
            u16::from_le_bytes(two)
        })
    };
    let four = array(tiff, 4)?;
    let start = if big {
        u32::from_be_bytes(four)
    } else {
        u32::from_le_bytes(four)
    };
    let start = usize::try_from(start).ok().filter(|&at| at < tiff.len())?;
    let count = usize::from(short(start)?);
    let turn = (0..count)
        .map(|n| start + 2 + n * 12)
        .find(|&at| short(at) == Some(0x0112))
        .and_then(|at| short(at + 8))?;
    u8::try_from(turn)
        .ok()
        .filter(|turn| (1..=8).contains(turn))
}

/// 按 EXIF 的方向把图转正。
pub(super) fn upright(pixels: Pixels, turn: u8) -> Pixels {
    if !(2..=8).contains(&turn) {
        return pixels;
    }
    let (w, h) = (pixels.width as usize, pixels.height as usize);
    let (width, height) = if turn >= 5 { (h, w) } else { (w, h) };
    let source = pixels.rgba.as_chunks::<4>().0;
    let mut rgba = Vec::with_capacity(pixels.rgba.len());
    for y in 0..height {
        for x in 0..width {
            let (from_x, from_y) = match turn {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            rgba.extend_from_slice(&source[from_y * w + from_x]);
        }
    }
    Pixels {
        width: width as u32,
        height: height as u32,
        rgba,
    }
}

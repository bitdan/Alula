//! Per-control-connection response encoding, before segmentation and Noise.
mod stream;
#[cfg(test)]
mod tests;

use crate::write::Object;
use winc_config::Json;

pub(crate) use stream::TextAppend;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Capabilities {
    pub(crate) batch: usize,
    pub(crate) append: bool,
    zstd: bool,
}

impl Capabilities {
    pub(crate) fn negotiate(caps: Option<&Json>) -> Self {
        let field = |name| caps.and_then(|c| c.get(name));
        Self {
            batch: crate::message::whole(field(crate::wire::BATCH_CAPABILITY))
                .unwrap_or(1)
                .clamp(1, crate::batch::COUNT as u64) as usize,
            append: matches!(
                field(crate::wire::APPEND_CAPABILITY),
                Some(Json::Bool(true))
            ),
            zstd: matches!(field(crate::wire::ZSTD_CAPABILITY), Some(Json::Bool(true))),
        }
    }

    pub(crate) fn json(self) -> String {
        Object::new()
            .number(crate::wire::BATCH_CAPABILITY, self.batch as u64)
            .flag(crate::wire::APPEND_CAPABILITY, self.append)
            .flag(crate::wire::ZSTD_CAPABILITY, self.zstd)
            .done()
    }

    pub(crate) fn json_frame(self, json: &str) -> Option<Vec<u8>> {
        if !self.zstd || json.len() < 1024 {
            return None;
        }
        compress(json.as_bytes(), 2)
    }

    pub(crate) fn append_frame(self, frame: Vec<u8>) -> Vec<u8> {
        if self.zstd
            && let Some(smaller) = compress(&frame[2..], 3)
        {
            return smaller;
        }
        frame
    }
}

fn compress(data: &[u8], flags: u8) -> Option<Vec<u8>> {
    if data.len() < 1024 {
        return None;
    }
    let zipped = zstd::bulk::compress(data, 1).ok()?;
    if zipped.len() + 2 + 32 > data.len() {
        return None;
    }
    let mut frame = Vec::with_capacity(zipped.len() + 2);
    frame.extend([0xff, flags]);
    frame.extend(zipped);
    Some(frame)
}

fn integer(out: &mut Vec<u8>, tag: u8, mut value: u64) -> Option<()> {
    if value >= 1 << 53 {
        return None;
    }
    out.push(tag);
    while value >= 128 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
    Some(())
}

fn string(out: &mut Vec<u8>, tag: u8, value: &str) -> Option<()> {
    integer(out, tag, value.len() as u64)?;
    out.extend_from_slice(value.as_bytes());
    Some(())
}

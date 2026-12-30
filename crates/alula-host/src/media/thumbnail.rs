//! 读取缩略图时同时限制文件长度和实际读取量，避免检查后文件继续增长。
use super::{BYTES, File, Kind, Lost, Path, Pixels, Read, THUMB_EDGE, check, image, probe};

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, Lost> {
    let file = File::open(path).map_err(|_| Lost::Gone)?;
    let meta = file.metadata().map_err(|_| Lost::Gone)?;
    if !meta.is_file() || meta.len() > limit {
        return Err(Lost::Broken);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Lost::Gone)?;
    if bytes.len() as u64 > limit {
        return Err(Lost::Broken);
    }
    Ok(bytes)
}

pub(super) fn cached(path: &Path) -> Option<Vec<u8>> {
    let bytes = read(path, 2 << 20).ok()?;
    let found = check(bytes.len() as u64, &bytes).ok()?;
    (found.kind == Kind::Jpeg && found.width.max(found.height) <= THUMB_EDGE).then_some(bytes)
}

pub(super) fn open(path: &Path) -> Result<Pixels, Lost> {
    let bytes = read(path, BYTES)?;
    let found = check(bytes.len() as u64, &bytes)?;
    let pixels = image::thumbnail::decode_bytes(&bytes, THUMB_EDGE).map_err(|_| Lost::Broken)?;
    Ok(probe::upright(pixels, found.turn))
}

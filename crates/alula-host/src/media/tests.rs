use super::*;

/// 真的 JPEG，宽高正好；左上角是红的，其余是蓝的。
fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let red = x < width / 2 && y < height / 2;
            rgba.extend(if red {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            });
        }
    }
    encode(&Pixels {
        width,
        height,
        rgba,
    })
    .unwrap()
}

#[test]
fn file_preview_preserves_small_images_and_bounds_large_ones() {
    let jpeg = jpeg(1800, 300);
    let limit = alula_remote::FILE_TEXT;
    let preview = |bytes: &[u8]| {
        let encoded = file_preview(bytes, limit).unwrap();
        data_encoding::BASE64.decode(encoded.as_bytes()).unwrap()
    };
    assert_eq!(preview(&jpeg), jpeg);
    let mut padded = jpeg;
    padded.resize(limit + 1, 0);
    let small = preview(&padded);
    assert!(small.len() <= limit);
    assert_eq!(size_of(&small).unwrap().0, 1600);
}

/// 在 `jpeg` 开头加上记着方向的 EXIF。
fn turned(jpeg: &[u8], turn: u8) -> Vec<u8> {
    let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
    exif.extend([turn, 0, 0]);
    let mut out = vec![0xff, 0xd8, 0xff, 0xe1];
    out.extend((exif.len() as u16 + 2).to_be_bytes());
    out.extend(exif);
    out.extend(&jpeg[2..]);
    out
}

#[test]
fn transfer_preview_respects_orientation_and_leaves_the_original_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    let original = turned(&jpeg(960, 480), 6);
    std::fs::write(&path, &original).unwrap();
    let preview = file_thumbnail(&path).unwrap();
    assert_eq!((preview.width, preview.height), (240, 480));
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

fn library() -> (tempfile::TempDir, Library) {
    let base = tempfile::tempdir().unwrap();
    let library = Library::at(base.path().to_path_buf());
    (base, library)
}

fn count(library: &Library) -> usize {
    std::fs::read_dir(&library.dir).map_or(0, |dir| dir.count())
}

#[test]
fn the_same_picture_is_stored_once_wherever_it_comes_from() {
    let (base, library) = library();
    let bytes = jpeg(64, 48);
    let (one, path) = library.add(&bytes).unwrap();
    assert_eq!(
        (one.width, one.height, one.bytes),
        (64, 48, bytes.len() as u64)
    );
    let file = base.path().join("照片.png");
    std::fs::write(&file, &bytes).unwrap();
    assert_eq!(
        library.add_file(&file),
        Ok(one.clone()),
        "扩展名不对也认得出来"
    );
    assert_eq!(library.add_file(&path), Ok(one.clone()));
    assert_eq!(library.known(&path), Some(one.clone()));
    assert_eq!(library.known(&file), None);
    assert_eq!(count(&library), 1);
    assert_eq!(library.find(&one.id), Some(path));
}

#[test]
fn what_cannot_be_shown_says_why() {
    let (base, library) = library();
    assert_eq!(library.add(b"BM12").unwrap_err(), Lost::Broken);
    assert_eq!(library.add(b"%PDF-1.7").unwrap_err(), Lost::Broken);
    // 说自己有 100000 × 100000 像素。
    let mut huge = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    huge.extend([0, 1, 0x86, 0xa0, 0, 1, 0x86, 0xa0, 8, 6, 0, 0, 0]);
    assert_eq!(library.add(&huge).unwrap_err(), Lost::Broken);
    let gone = base.path().join("没有.png");
    assert_eq!(library.add_file(&gone), Err(Lost::Gone));
    let long = base.path().join("long.png");
    std::fs::File::create(&long)
        .unwrap()
        .set_len(BYTES + 1)
        .unwrap();
    assert_eq!(library.add_file(&long), Err(Lost::Broken));
    // 文件头是好的，内容坏了：只有这一张显示不了。
    let (cut, _) = library.add(&jpeg(64, 48)[..300]).unwrap();
    let (good, _) = library.add(&jpeg(64, 48)).unwrap();
    let _ = library.thumb(&cut.id);
    assert!(library.thumb(&good.id).is_ok());
    for wrong in ["", "../../secret", &"A".repeat(64), &"0".repeat(64)] {
        assert_eq!(library.find(wrong), None);
        assert_eq!(library.thumb(wrong), Err(Lost::Gone));
    }
}

#[test]
fn a_thumb_is_small_upright_and_made_once() {
    let (_base, library) = library();
    // 方向 6：要顺时针转 90 度，左上角的红色转到右上角。
    let (one, _) = library.add(&turned(&jpeg(960, 640), 6)).unwrap();
    assert_eq!((one.width, one.height), (640, 960));
    let thumb = library.thumb(&one.id).unwrap();
    assert_eq!(size_of(&thumb), Some((320, 480)));
    let Source::Raster(pixels) = image::load_bytes(&thumb).unwrap().source else {
        panic!()
    };
    let at = |x: usize, y: usize| {
        let p = &pixels.rgba[(y * 320 + x) * 4..][..3];
        p[0] > 200 && p[2] < 60
    };
    assert!(at(300, 20) && !at(20, 20) && !at(300, 460));
    assert_eq!(count(&library), 2);
    assert_eq!(library.thumb(&one.id), Ok(thumb));
    assert_eq!(library.pixels(&one.id).unwrap().height, 960);
}

#[test]
fn every_turn_maps_the_corners() {
    // 2 × 3：每个像素的值就是它的序号。
    let pixels = Pixels {
        width: 2,
        height: 3,
        rgba: (0..6).flat_map(|n| [n, n, n, 255]).collect(),
    };
    let order = |turn| {
        let turned = probe::upright(pixels.clone(), turn);
        let values = turned.rgba.as_chunks::<4>().0.iter().map(|p| p[0]);
        (turned.width, values.collect::<Vec<u8>>())
    };
    assert_eq!(order(1), (2, vec![0, 1, 2, 3, 4, 5]));
    assert_eq!(order(2), (2, vec![1, 0, 3, 2, 5, 4]));
    assert_eq!(order(3), (2, vec![5, 4, 3, 2, 1, 0]));
    assert_eq!(order(4), (2, vec![4, 5, 2, 3, 0, 1]));
    assert_eq!(order(5), (3, vec![0, 2, 4, 1, 3, 5]));
    assert_eq!(order(6), (3, vec![4, 2, 0, 5, 3, 1]));
    assert_eq!(order(7), (3, vec![5, 3, 1, 4, 2, 0]));
    assert_eq!(order(8), (3, vec![1, 3, 5, 0, 2, 4]));
}

#[test]
fn sizes_are_read_from_the_start_of_every_format() {
    let webp = |kind: &[u8], rest: &[u8]| {
        let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
        out.extend(kind);
        out.extend([0; 4]);
        out.extend(rest);
        size_of(&out)
    };
    assert_eq!(
        webp(b"VP8X", &[0, 0, 0, 0, 0x3f, 1, 0, 0xef, 0, 0]),
        Some((320, 240))
    );
    let bits: u32 = 319 | 239 << 14;
    let mut lossless = vec![0x2f];
    lossless.extend(bits.to_le_bytes());
    assert_eq!(webp(b"VP8L", &lossless), Some((320, 240)));
    let lossy = [0, 0, 0, 0x9d, 1, 0x2a, 0x40, 1, 0xf0, 0];
    assert_eq!(webp(b"VP8 ", &lossy), Some((320, 240)));
    assert_eq!(size_of(b"GIF89a\x40\x01\xf0\0"), Some((320, 240)));
    let mut bmp = b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x28\0\0\0".to_vec();
    bmp.extend(320i32.to_le_bytes());
    bmp.extend((-240i32).to_le_bytes());
    assert_eq!(size_of(&bmp), Some((320, 240)));
    let whole = turned(&jpeg(64, 48), 8);
    assert_eq!(size_of(&whole), Some((48, 64)));
    // 截在哪里都不会出错。
    for end in 0..whole.len() {
        let _ = size_of(&whole[..end]);
    }
}

#[test]
fn old_pictures_go_with_their_thumbs_and_the_total_is_limited() {
    let (_base, library) = library();
    let now = SystemTime::now();
    let day = Duration::from_secs(24 * 60 * 60);
    let put = |n: u32, age: u32| {
        let (stored, path) = library.add(&jpeg(500 + n, 40)).unwrap();
        library.thumb(&stored.id).unwrap();
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(now - day * age).unwrap();
        stored.id
    };
    let (old, new) = (put(1, 31), put(2, 29));
    // 以前的版本留下的一起算。
    std::fs::create_dir(&library.old).unwrap();
    let before = library.old.join("1700000000000-0.jpg");
    std::fs::write(&before, b"x").unwrap();
    library.clean(now, None, u64::MAX);
    assert_eq!(count(&library), 4, "一直保留");
    library.clean(now, Some(day * 30), u64::MAX);
    assert_eq!((library.find(&old), count(&library)), (None, 2));
    assert!(library.find(&new).is_some() && before.exists());
    // 又用到了：重新算保留的时间，超过总大小时先删别的。
    let path = library.find(&new).unwrap();
    library.known(&path).unwrap();
    let kept = put(3, 1);
    let size = |id: &str| {
        let thumb = library.dir.join(format!("{id}.thumb"));
        let whole = library.find(id).unwrap();
        thumb.metadata().unwrap().len() + whole.metadata().unwrap().len()
    };
    std::fs::remove_file(before).unwrap();
    library.clean(now, None, size(&new));
    assert!(library.find(&new).is_some() && library.find(&kept).is_none());
}

#[test]
fn saving_over_the_source_keeps_the_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("original.txt");
    std::fs::write(&file, "original").unwrap();
    Library::export(&file, &file).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"original");
    let link = dir.path().join("link.txt");
    std::fs::hard_link(&file, &link).unwrap();
    Library::export(&file, &link).unwrap();
    assert_eq!(std::fs::read(&link).unwrap(), b"original");
    let missing = dir.path().join("missing");
    assert!(Library::export(&missing, &file).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"original");
}

#[test]
fn oversized_cached_thumbnail_is_rebuilt_without_replacing_the_original() {
    let (_base, library) = library();
    let original = turned(&jpeg(3000, 1000), 6);
    let (stored, path) = library.add(&original).unwrap();
    let cache = library.dir.join(format!("{}.thumb", stored.id));
    std::fs::write(&cache, &original).unwrap();
    let thumb = library.thumb_pixels(&stored.id).unwrap();
    assert_eq!((thumb.width, thumb.height), (160, 480));
    assert_eq!(size_of(&std::fs::read(&cache).unwrap()), Some((160, 480)));
    assert_eq!(std::fs::read(path).unwrap(), original);
    File::create(&cache).unwrap().set_len(BYTES + 1).unwrap();
    assert!(thumbnail::cached(&cache).is_none());
    assert!(matches!(file_thumbnail(&cache), Err(Lost::Broken)));
    assert_eq!(
        size_of(&library.thumb(&stored.id).unwrap()),
        Some((160, 480))
    );
}

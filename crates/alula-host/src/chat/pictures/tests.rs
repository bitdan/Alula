use std::io::Read;

use alula_agent::chat::Past;
use alula_remote::{Conversation, EntryImage, Gallery, MediaSize, Missing};

use winc_preview::image::Pixels;

use super::*;
use crate::chat::phone::Talk;
use crate::media::use_folder_for_test;

/// 一张真的 JPEG，宽 6 高 4。
fn jpeg() -> Vec<u8> {
    let rgba = vec![200; 6 * 4 * 4];
    let (width, height) = (6, 4);
    media::encode(&Pixels {
        width,
        height,
        rgba,
    })
    .unwrap()
}

fn asked(text: &str) -> Past {
    Past::User(text.to_owned())
}

#[test]
fn past_questions_show_their_pictures_and_phones_can_fetch_them() {
    let base = tempfile::tempdir().unwrap();
    use_folder_for_test(Some(base.path().to_path_buf()));
    let file = base.path().join("shot.jpg");
    std::fs::write(&file, jpeg()).unwrap();
    let mut session = Session::default();
    session.restore(vec![
        asked("看这两张"),
        Past::Pictures(vec![
            PastPicture::Data(BASE64.encode(&jpeg())),
            PastPicture::File(file),
        ]),
        Past::Assistant("好".to_owned()),
        asked("还有"),
        Past::Pictures(vec![
            PastPicture::File(base.path().join("gone.png")),
            PastPicture::Data("不是图片".to_owned()),
            PastPicture::File(base.path().join("logo.svg")),
        ]),
    ]);
    let talk = Talk(&session);
    let images = talk.entry(0).images;
    let [
        EntryImage::Here {
            id,
            width: 6,
            height: 4,
            bytes,
        },
        second,
    ] = &images[..]
    else {
        panic!("{images:?}");
    };
    assert_eq!(&images[0], second, "同样的内容是同一张");
    let last = talk.entry(
        (session
            .entries
            .iter()
            .rposition(|e| e.kind == EntryKind::User))
        .unwrap(),
    );
    // 显示不了的格式只写名字。
    assert_eq!(last.text, "还有\n\n↳ logo.svg");
    let lost = [Missing::Gone, Missing::Broken].map(EntryImage::Missing);
    assert_eq!(last.images, lost);

    let library = Library::user().unwrap();
    let mut full = Vec::new();
    let mut shot = library.open(id, MediaSize::Full).unwrap();
    shot.body.read_to_end(&mut full).unwrap();
    assert_eq!(
        (full, shot.bytes, shot.kind),
        (jpeg(), *bytes, "image/jpeg")
    );
    assert_eq!(
        library.open(id, MediaSize::Thumb).unwrap().kind,
        "image/jpeg"
    );
    let other = "0".repeat(64);
    let why = library.open(&other, MediaSize::Full).unwrap_err();
    assert_eq!(why, Missing::Gone);
    use_folder_for_test(None);
}

#[test]
fn pictures_go_with_what_is_sent_and_others_are_left_to_the_text() {
    let input = ["a.png", "b.svg", "c.JPG"].map(|name| Input::Image(name.into()));
    let sent = sent(&input);
    let names = |one: &PastPicture| match one {
        PastPicture::File(path) => path.display().to_string(),
        PastPicture::Data(_) => String::new(),
    };
    assert_eq!(
        sent.iter().map(names).collect::<Vec<_>>(),
        ["a.png", "c.JPG"]
    );
}

#[test]
fn pictures_of_a_conversation_that_changed_are_dropped() {
    let mut session = Session::default();
    session.push(EntryKind::User, "看".to_owned());
    session.entries[0].images = vec![Picture {
        key: 7,
        state: PictureState::Loading(Some((6, 4))),
    }];
    let lost = || PictureState::Lost(Lost::Broken);
    *session.pictures.done.lock().unwrap() = vec![(7, lost()), (8, lost())];
    let before = session.entries[0].revision;
    assert!(session.settle_pictures() && !session.settle_pictures());
    assert_eq!(session.entries[0].images[0].state, lost());
    assert!(session.entries[0].revision > before, "手机才会收到");
}

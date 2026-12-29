use std::path::PathBuf;

use alula_agent::chat::{Past, PastPicture};
use alula_host::media::use_folder_for_test;
use cpui_render::Rect;

use super::*;
use crate::app::agent::chat::{ChatHit, EntryKind};
use crate::app::snapshot::{blank_app, shoot_if_asked};

/// 一张 BMP：上半边蓝、下半边是 `shade` 的渐变，中间一道白线，看得出裁剪和方向。
fn bmp(width: u32, height: u32, shade: u8) -> Vec<u8> {
    let row = (width * 3).next_multiple_of(4);
    let size = 54 + row * height;
    let mut out = b"BM".to_vec();
    for word in [
        size,
        0,
        54,
        40,
        width,
        height,
        1 | 24 << 16,
        0,
        row * height,
    ] {
        out.extend(word.to_le_bytes());
    }
    out.resize(54, 0);
    for y in 0..height {
        let start = out.len();
        for x in 0..width {
            let across = (x * 255 / width) as u8;
            out.extend(match y * 2 / height {
                _ if y.abs_diff(height / 2) < 4 => [255, 255, 255],
                0 => [shade, across, 160],
                _ => [220, 120, 40],
            });
        }
        out.resize(start + row as usize, 0);
    }
    out
}

/// 图片库在临时目录里的界面；`asks` 是每条提问的文字和图片的宽高。
struct Stage {
    dir: tempfile::TempDir,
    app: App,
}

impl Stage {
    fn new(dark: bool, width: f32, asks: &[(&str, &[(u32, u32)])]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        use_folder_for_test(Some(dir.path().join("cache")));
        let mut app = blank_app(dark);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        app.terminal.width = width;
        app.relayout();
        let mut shade = 0;
        for (text, sizes) in asks {
            let files = sizes.iter().map(|&(w, h)| {
                shade += 30;
                let path = dir.path().join(format!("{shade}.bmp"));
                std::fs::write(&path, bmp(w, h, shade)).unwrap();
                PastPicture::File(path)
            });
            let pictures = Past::Pictures(files.collect());
            let mut chat = app.agent.chat.get_mut();
            chat.restore(vec![Past::User((*text).to_owned()), pictures]);
            chat.push(EntryKind::Agent, "看到了，左边的按钮和标题没有对齐。");
        }
        Self { dir, app }
    }

    fn tiles(&self) -> Vec<(Rect, (usize, usize))> {
        let hits = self.app.agent.view.hits.iter();
        hits.filter_map(|&(rect, hit)| match hit {
            ChatHit::Picture(entry, index) => Some((rect, (entry, index))),
            _ => None,
        })
        .collect()
    }

    fn stored_files(&self) -> Vec<PathBuf> {
        let dir = std::fs::read_dir(self.dir.path().join("cache/media")).unwrap();
        dir.map(|entry| entry.unwrap().path()).collect()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        use_folder_for_test(None);
    }
}

const TALK: &[(&str, &[(u32, u32)])] = &[
    ("按这张图改", &[(640, 360)]),
    ("", &[(300, 600)]),
    ("两张对比一下，看看哪里不一样", &[(400, 300), (300, 400)]),
    ("", &[(500, 200), (300, 300), (200, 500)]),
];

#[test]
fn pictures_are_shown_in_the_bubble() {
    for (dark, width, name) in [
        (false, 480.0, "pictures"),
        (true, 480.0, "pictures-dark"),
        (false, 280.0, "pictures-narrow"),
        (true, 1000.0, "pictures-wide"),
    ] {
        let mut stage = Stage::new(dark, width, TALK);
        shoot_if_asked(&mut stage.app, name);
        let area = stage.app.agent.view.transcript;
        let tiles = stage.tiles();
        assert!(tiles.len() >= 3, "{name}");
        for (rect, _) in tiles {
            assert!(rect.x >= area.x && rect.right() <= area.right(), "{name}");
        }
        stage.app.agent.view.follow = false;
        stage.app.agent.view.scroll = 0.0;
        shoot_if_asked(&mut stage.app, &format!("{name}-top"));
        let first = stage.tiles()[0].1;
        assert_eq!(first.1, 0);
    }
}

#[test]
fn a_picture_that_arrives_or_goes_away_does_not_move_the_talk() {
    let mut stage = Stage::new(false, 480.0, &[("看", &[(640, 360), (300, 300)])]);
    shoot_if_asked(&mut stage.app, "pictures-ready");
    let before = stage.tiles();
    let entry = before[0].1.0;
    let lost = PictureState::Lost(Lost::Gone);
    for (state, name) in [
        (PictureState::Loading(None), "pictures-coming"),
        (lost, "pictures-gone"),
    ] {
        let mut chat = stage.app.agent.chat.get_mut();
        chat.entries[entry].images[0].state = state;
        drop(chat);
        shoot_if_asked(&mut stage.app, name);
        assert_eq!(stage.tiles(), before);
    }
}

#[test]
fn a_picture_opens_large_and_pages_through_the_whole_talk() {
    let mut stage = Stage::new(false, 480.0, TALK);
    shoot_if_asked(&mut stage.app, "viewer-before");
    let count: usize = TALK.iter().map(|(_, sizes)| sizes.len()).sum();
    let (rect, (entry, index)) = *stage.tiles().last().unwrap();
    let app = &mut stage.app;
    app.press_agent_chat(ChatHit::Picture(entry, index));
    shoot_if_asked(app, "viewer");
    let viewed = app.settle_picture().unwrap();
    assert_eq!(viewed.count, count);
    assert_eq!(viewed.album_size, 3);
    let ids = app.agent.chat.get().entries[entry]
        .images
        .iter()
        .map(|image| image.stored().map(|s| s.id.clone()))
        .collect::<Vec<_>>();
    let output = tempfile::tempdir().unwrap();
    app.save_album(
        vec![ids[0].clone(), None, ids[2].clone()],
        output.path().to_owned(),
    );
    let mut names = std::fs::read_dir(output.path())
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names.len(), 2);
    assert!(names[0].starts_with("01-") && names[1].starts_with("03-"));
    let mut at = viewed.index;
    while at > 0 {
        app.press_viewer(crate::app::agent::chat::viewer::ViewerHit::Previous);
        at -= 1;
        assert_eq!(app.settle_picture().unwrap().index, at);
    }
    shoot_if_asked(app, "viewer-first");

    // 点一下放大，拖动挪开，再点一下回来。
    let shown = app.overlays.picture.as_ref().unwrap().shown;
    let middle = (shown.x + shown.w / 2.0, shown.y + shown.h / 2.0);
    let click = |app: &mut App, (x, y): (f32, f32)| {
        assert!(app.click_agent_panel(true, x, y));
        app.release_agent_text();
    };
    click(app, middle);
    shoot_if_asked(app, "viewer-large");
    let viewer = app.overlays.picture.as_ref().unwrap();
    assert!(viewer.zoom > 1.0 && viewer.shown.w > shown.w);
    assert!(app.wheel_agent_panel(-240.0));
    let zoom = app.overlays.picture.as_ref().unwrap().zoom;
    assert!(app.wheel_agent_panel(-9999.0));
    assert!(app.overlays.picture.as_ref().unwrap().zoom > zoom);
    click(app, middle);
    assert_eq!(app.overlays.picture.as_ref().unwrap().zoom, 1.0);

    // 点在图片外面关掉，对话还在原来的地方。
    shoot_if_asked(app, "viewer-back");
    let stage_area = app.overlays.picture.as_ref().unwrap().stage;
    assert!(app.click_agent_panel(true, stage_area.x + 2.0, stage_area.y + 2.0));
    assert!(app.overlays.picture.is_none());
    shoot_if_asked(app, "viewer-closed");
    assert_eq!(stage.tiles().last().unwrap().0, rect);
}

#[test]
fn cleaned_pictures_say_so_and_others_can_be_saved() {
    let mut stage = Stage::new(true, 480.0, &[("", &[(640, 360)])]);
    shoot_if_asked(&mut stage.app, "cleaned-before");
    let (_, (entry, index)) = stage.tiles()[0];
    stage.app.press_agent_chat(ChatHit::Picture(entry, index));
    shoot_if_asked(&mut stage.app, "viewer-dark");
    let mut files = stage.stored_files();
    files.retain(|path| path.extension().is_some_and(|ext| ext == "bmp"));
    let [file] = &files[..] else {
        panic!("只存一份：{files:?}");
    };
    let to = stage.dir.path().join("saved.bmp");
    stage.app.save_picture(file.clone(), to.clone());
    assert_eq!(std::fs::read(&to).unwrap(), bmp(640, 360, 30));
    shoot_if_asked(&mut stage.app, "viewer-saved");

    for path in stage.stored_files() {
        std::fs::remove_file(path).unwrap();
    }
    stage.app.overlays.picture = None;
    stage.app.agent.view.pictures = ChatPictures::default();
    stage.app.press_agent_chat(ChatHit::Picture(entry, index));
    shoot_if_asked(&mut stage.app, "viewer-cleaned");
    let viewed = stage.app.settle_picture().unwrap();
    assert!(matches!(viewed.picture, Seen::Lost(Lost::Gone)));
}

#[test]
fn pasted_pictures_move_into_the_library() {
    let dir = tempfile::tempdir().unwrap();
    use_folder_for_test(Some(dir.path().join("cache")));
    let pasted = dir.path().join("1-paste.bmp");
    std::fs::write(&pasted, bmp(20, 10, 9)).unwrap();
    let kept = keep_pasted(pasted.clone());
    assert!(is_stored(&kept) && kept.is_file() && !pasted.exists());
    // 放不进去的还用原来的。
    let odd = dir.path().join("2-paste.bmp");
    std::fs::write(&odd, "不是图片").unwrap();
    assert_eq!(keep_pasted(odd.clone()), odd);
    assert!(odd.is_file() && !is_stored(&odd));
    use_folder_for_test(None);
}

#[test]
fn tiles_are_filled_and_have_round_corners() {
    let source = Pixels {
        width: 40,
        height: 10,
        rgba: [10, 20, 30, 255].repeat(400),
    };
    let tile = cover(&source, (30, 30), 8.0);
    assert_eq!(tile.rgba.len(), 30 * 30 * 4);
    let alpha = |x: usize, y: usize| tile.rgba[(y * 30 + x) * 4 + 3];
    assert_eq!((alpha(0, 0), alpha(29, 29), alpha(15, 0)), (0, 0, 255));
}

#[test]
fn media_menu_quotes_the_selected_picture_without_losing_the_draft() {
    use crate::app::agent::chat::Attachment;
    use crate::app::agent::transfer::messages::ChatTarget;
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};

    let mut stage = Stage::new(false, 280., &[("看", &[(80, 60), (60, 80)])]);
    stage.app.agent.view.input.set_text("草稿");
    stage.app.press_agent_chat(ChatHit::Media);
    shoot_if_asked(&mut stage.app, "chat-media");
    let (rect, (entry, index)) = stage.tiles()[1];
    let app = &mut stage.app;
    let target = ChatTarget::Picture(entry, index);
    let menu = app.agent_chat_context_target(rect.x + rect.w / 2., rect.y + rect.h / 2.);
    assert_eq!(menu, Some(MenuTarget::AgentChat(target.clone())));
    assert_eq!(app.agent_chat_menu(target.clone()).len(), 4);
    let path = app.chat_picture_file(entry, index).unwrap();
    app.run_agent_chat_menu(MenuCommand::QuoteToAgent, target);
    assert!(app.agent.view.media.is_none());
    assert_eq!(app.agent.view.attachments, vec![Attachment::Image(path)]);
    assert_eq!(app.agent.view.input.text(), "草稿");
}

#[test]
fn media_only_opens_files_attached_inside_the_chat_folder() {
    use crate::app::agent::transfer::messages::ChatTarget;
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    let mut stage = Stage::new(false, 480., &[]);
    let dir = stage.dir.path().join("project");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("test file.txt"), "text").unwrap();
    std::fs::write(stage.dir.path().join("outside.txt"), "secret").unwrap();
    let app = &mut stage.app;
    let mut chat = app.agent.chat.get_mut();
    chat.dir = dir;
    let heading = winc_i18n::t!("agent-chat-mentioned");
    let text =
        format!("看\n\n{heading}\n- test file.txt\n- ../outside.txt\n- test file.txt\n- folder/");
    chat.push(EntryKind::User, &text);
    chat.push(EntryKind::Agent, &text);
    drop(chat);
    app.press_agent_chat(ChatHit::Media);
    shoot_if_asked(app, "chat-media-before");
    shoot_if_asked(app, "chat-media-files");
    assert_eq!(app.agent.view.media.as_ref().unwrap().files.len(), 2);
    let files: Vec<_> = app
        .agent
        .view
        .hits
        .iter()
        .filter_map(|(rect, hit)| match hit {
            ChatHit::MediaFile(i) => Some((*rect, *i)),
            _ => None,
        })
        .collect();
    let [(rect, 0)] = files.as_slice() else {
        panic!("{files:?}")
    };
    let target = ChatTarget::File(0);
    assert_eq!(
        app.agent_chat_context_target(rect.x + 3., rect.y + 3.),
        Some(MenuTarget::AgentChat(target.clone()))
    );
    app.run_agent_chat_menu(MenuCommand::QuoteToAgent, target);
    assert_eq!(app.agent.view.attachments.len(), 1);
}

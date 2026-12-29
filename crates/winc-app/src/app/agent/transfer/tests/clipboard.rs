use super::*;
use crate::app::agent::tasks::TaskCommand;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use messages::{Action, ChatTarget};

/// 在已有的测试缓存目录里确认一次图片，避免两次并行替换 `local_paste::DIR`。
pub(super) fn confirm_image(app: &mut App, transfers: &Transfers) {
    app.edit_field(|f| f.insert("草稿"));
    app.clipboard.copied_image = Some(b"original png".to_vec());
    app.paste();
    assert!(panel(app).pasted.is_some());
    assert_eq!(transfers.records(PIXEL).len(), 2);
    app.press_transfer(TransferHit::Send);
    assert!(panel(app).pasted.is_none());
    assert_eq!(panel(app).input.text(), "草稿");
    let records = transfers.records(PIXEL);
    assert_eq!(records.len(), 3);
    let path = records[2].path.as_ref().unwrap();
    assert!(path.extension().is_some_and(|ext| ext == "png"));
    assert_eq!(fs::read(path).unwrap(), b"original png");
    assert!(app.agent.view.attachments.is_empty());
}

#[test]
fn switching_devices_discards_the_pending_image() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    app.open_device_chat(PIXEL.to_owned());
    app.clipboard.copied_image = Some(b"private".to_vec());
    app.paste();
    assert!(panel(&app).pasted.is_some());
    app.open_device_chat(TABLET.to_owned());
    assert!(panel(&app).pasted.is_none());
    app.press_transfer(TransferHit::Send);
    assert!(transfers.records(PIXEL).is_empty());
    assert!(transfers.records(TABLET).is_empty());
}

#[test]
fn saving_a_completed_picture_copies_original_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    let original = dir.path().join("camera.jpg");
    fs::write(&original, b"original with metadata").unwrap();
    transfers.stage(
        PIXEL,
        Record::staged(
            "photo",
            true,
            now(),
            file("camera.jpg", 22),
            (Leg::Done, 22, Some(original.clone())),
        ),
    );
    app.open_device_chat(PIXEL.to_owned());
    app.settle_transfer_panel();
    let target = ChatTarget::Device(PIXEL.to_owned(), "photo".to_owned());
    let menu = app.transfer_message_menu(&target).unwrap();
    assert!(menu.iter().any(|entry| matches!(
        entry,
        MenuEntry::Item(
            MenuCommand::AgentTask(TaskCommand::Message(Action::SaveOriginal)),
            true
        )
    )));
    let saved = dir.path().join("export.jpg");
    app.agent_picked(AgentPick::SaveChatFile(original), saved.clone());
    assert_eq!(fs::read(saved).unwrap(), b"original with metadata");
}

//! 设备聊天的样子和操作：宽窄、深浅各画一遍，记录是摆好的，发出去的走真的 [`Transfers`]。

use alula_host::phone::Status;
use alula_remote::{Access, Device, Via};
use winc_layout::{AgentSetting, Setting};
use winit::event::MouseButton;

use super::*;
use crate::app::agent::tasks::{Line, TaskHit};
use crate::app::snapshot::{blank_app, shoot_if_asked, shoot_sized};
use crate::app::workspace::file_drop::DropZone;

mod clipboard;

const PIXEL: &str = "pixel";
const TABLET: &str = "tablet";

fn device(id: &str, name: &str, online: bool) -> Device {
    Device {
        id: id.to_owned(),
        name: name.to_owned(),
        platform: "android".to_owned(),
        access: Access::Read,
        paired: 0,
        online,
        via: online.then_some(Via::Tailscale),
        seen: Some(1_798_012_800_000),
    }
}

/// 开着的手机远程，两台设备。
fn staged(app: &mut App, dir: &Path) -> Transfers {
    let transfers = Transfers::new(dir.join("transfers"), Some(dir.join("Downloads")));
    let mut hub = app.link.shared.agents.borrow_mut();
    hub.phone.status = Status::On;
    hub.phone.devices = vec![
        device(TABLET, "客厅里那台名字特别特别长的旧平板电脑", false),
        device(PIXEL, "Pixel 9", true),
    ];
    hub.phone.transfers = Some(transfers.clone());
    transfers
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    u64::try_from(since.as_millis()).unwrap()
}

fn text(text: &str) -> Goods {
    Goods::Text(text.to_owned())
}

fn file(name: &str, size: u64) -> Goods {
    Goods::File {
        name: name.to_owned(),
        size,
        sha256: "0".repeat(64),
    }
}

/// 各种样子的记录各一条。
fn fill(transfers: &Transfers, dir: &Path) {
    let start = now() - 3_600_000;
    let long = "一段很长的文字，手机上选了整页发过来的。".repeat(60);
    let received = dir.join("报价 (2).pdf");
    let staged: Vec<(bool, Goods, Leg, u64, Option<PathBuf>)> = vec![
        (true, text(&long), Leg::Done, 0, None),
        (false, text("https://example.com/a?b=1"), Leg::Done, 0, None),
        (true, text("第一行\n\n\t第三行"), Leg::Cancelled, 0, None),
        (false, file("旧的.zip", 5), Leg::Expired, 0, None),
        (
            true,
            file("大的.iso", 1 << 30),
            Leg::Failed(Lost::NoSpace),
            0,
            None,
        ),
        (
            false,
            file("合同.docx", 80_000),
            Leg::Failed(Lost::Changed),
            0,
            None,
        ),
        (
            true,
            file("报价.pdf", 1_258_291),
            Leg::Done,
            1_258_291,
            Some(received),
        ),
        (
            false,
            file("会议录像.mp4", 700 << 20),
            Leg::Moving,
            280 << 20,
            None,
        ),
        (
            true,
            file("IMG_2041.jpg", 4 << 20),
            Leg::Waiting,
            1 << 20,
            None,
        ),
        (false, text("会议室改到 302"), Leg::Waiting, 0, None),
    ];
    for (at, (incoming, goods, leg, have, path)) in staged.into_iter().enumerate() {
        let when = start + at as u64 * 60_000;
        let id = format!("r{at}");
        let record = Record::staged(&id, incoming, when, goods, (leg, have, path));
        transfers.stage(PIXEL, record);
    }
}

fn panel(app: &App) -> &TransferPanel {
    app.agent.transfer.as_ref().unwrap()
}

fn has(app: &App, hit: &TransferHit) -> bool {
    panel(app).hits.iter().any(|(_, h)| h == hit)
}

/// 点上一帧画出的一处。
fn press(app: &mut App, hit: &TransferHit) {
    let found = panel(app).hits.iter().find(|(_, h)| h == hit);
    let rect = found.unwrap_or_else(|| panic!("没有画出 {hit:?}")).0;
    app.pointer.mouse = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
}

#[test]
fn it_fits_wide_and_narrow_panels_in_both_themes() {
    let dir = tempfile::tempdir().unwrap();
    for (dark, size, name) in [
        (false, (1200.0, 760.0), "transfer"),
        (true, (1200.0, 760.0), "transfer-dark"),
        (false, (900.0, 600.0), "transfer-narrow"),
        (true, (900.0, 480.0), "transfer-short-dark"),
    ] {
        let mut app = blank_app(dark);
        let transfers = staged(&mut app, dir.path());
        fill(&transfers, dir.path());
        app.open_device_chat(PIXEL.to_owned());
        shoot_sized(&mut app, size, name);
        assert_eq!(panel(&app).device.as_deref(), Some(PIXEL));
        let card = app.agent.view.area;
        assert!(card.x >= 0.0 && card.right() <= size.0, "{name}: {card:?}");
        assert!(card.y >= 0.0 && card.bottom() <= size.1, "{name}: {card:?}");
        for (rect, hit) in &panel(&app).hits {
            assert!(rect.x >= card.x && rect.right() <= card.right(), "{hit:?}");
            assert!(
                rect.y >= card.y && rect.bottom() <= card.bottom(),
                "{hit:?}"
            );
        }
        assert!(
            has(&app, &TransferHit::Cancel("r9".to_owned())),
            "最新的在眼前"
        );
        app.wheel_transfer_list(-100_000.0);
        shoot_sized(&mut app, size, &format!("{name}-top"));
        assert!(panel(&app).up > 0.0, "{name}");
        assert!(!has(&app, &TransferHit::Cancel("r9".to_owned())));
    }
}

#[test]
fn reading_history_survives_new_arrivals_and_loading_an_earlier_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    let start = now();
    let add = |index: usize| {
        let id = format!("m{index}");
        transfers.stage(
            PIXEL,
            Record::staged(
                &id,
                true,
                start + index as u64,
                text(&id),
                (Leg::Done, 0, None),
            ),
        );
    };
    for index in 0..PAGE + 10 {
        add(index);
    }
    app.open_device_chat(PIXEL.to_owned());
    let draw = |app: &mut App| shoot_sized(app, (1000.0, 700.0), "transfer-history");
    draw(&mut app);
    let measured = &panel(&app).row_heights;
    assert!(measured.len() < PAGE);
    for (_, id) in &panel(&app).bubbles {
        assert!(measured.contains_key(id));
    }
    app.wheel_transfer_list(-300.0);
    draw(&mut app);
    let visible = panel(&app).bubbles.clone();
    add(PAGE + 10);
    draw(&mut app);
    assert!(panel(&app).newer);
    for ((before, id), (after, current)) in visible.iter().zip(&panel(&app).bubbles) {
        assert_eq!(id, current);
        assert!((before.y - after.y).abs() < 0.1);
    }
    app.wheel_transfer_list(-100_000.0);
    draw(&mut app);
    assert!(panel(&app).shown > PAGE);
    press(&mut app, &TransferHit::Latest);
    draw(&mut app);
    assert_eq!(panel(&app).up, 0.0);
    assert!(!panel(&app).newer);
    add(PAGE + 11);
    draw(&mut app);
    assert_eq!(
        panel(&app).bubbles.last().unwrap().1,
        format!("m{}", PAGE + 11)
    );
}

#[test]
fn wrapped_links_take_priority_over_copying_the_whole_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    let long = format!("https://example.com/{}", "abcdef".repeat(24));
    let body = text(&format!("看 {long}，还有 http://localhost:8080。"));
    transfers.stage(
        PIXEL,
        Record::staged("links", true, now(), body, (Leg::Done, 0, None)),
    );
    app.open_device_chat(PIXEL.to_owned());
    shoot_sized(&mut app, (900.0, 760.0), "transfer-links");
    let hits = &panel(&app).hits;
    assert!(has(&app, &TransferHit::Copy("links".to_owned())));
    assert!(has(
        &app,
        &TransferHit::Link("http://localhost:8080".to_owned())
    ));
    let mut rows = 0;
    for (rect, hit) in hits {
        if let TransferHit::Link(url) = hit {
            rows += usize::from(url == &long);
            let found = hit_at(hits, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            assert_eq!(found.as_ref(), Some(hit));
        }
    }
    assert!(rows > 1);
}

#[test]
fn finished_unfinished_and_received_items_offer_different_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    app.config.agent_enabled = Some(true);
    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    app.open_device_chat(PIXEL.to_owned());
    shoot_sized(&mut app, (1200.0, 3000.0), "transfer-actions");
    // 卡片最高只有那么高，一条条看。
    let received = dir.path().join("报价 (2).pdf");
    let records = panel(&app).records.clone();
    assert_eq!(records.len(), 10);
    assert_eq!(
        state_text(&records[7]),
        t!("agent-transfer-moving", percent = 40_u64)
    );
    assert_eq!(state_text(&records[4]), t!("agent-transfer-lost-no-space"));

    press(&mut app, &TransferHit::Cancel("r9".to_owned()));
    let leg = |id: &str| {
        let records = transfers.records(PIXEL);
        records.iter().find(|r| r.id == id).unwrap().leg
    };
    assert_eq!(leg("r9"), Leg::Cancelled);
    assert_eq!(leg("r8"), Leg::Waiting, "别的不动");

    app.press_transfer(TransferHit::Copy("r1".to_owned()));
    let copied = app.clipboard_text();
    assert_eq!(copied.as_deref(), Some("https://example.com/a?b=1"));
    app.press_transfer(TransferHit::Copy("r0".to_owned()));
    let copied = app.clipboard_text().unwrap();
    assert_eq!(copied.chars().count(), 60 * 20, "复制的是全文");

    // 测试里没有事件循环，对话面板打不开；附件的规则见 `chat::attach`。
    app.press_transfer(TransferHit::Hand(received));
    assert!(app.agent.transfer.is_none(), "回到对话");
}

#[test]
fn text_is_sent_kept_as_a_draft_or_turned_into_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    app.open_device_chat(PIXEL.to_owned());
    shoot_if_asked(&mut app, "transfer-empty");
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Transfer));
    assert!(!has(&app, &TransferHit::Send), "没有字时不能发");

    app.edit_field(|f| f.insert("会议室改到 302"));
    app.open_device_chat(TABLET.to_owned());
    assert_eq!(panel(&app).input.text(), "", "不会发错设备");
    app.open_device_chat(PIXEL.to_owned());
    assert_eq!(panel(&app).input.text(), "会议室改到 302");
    shoot_if_asked(&mut app, "transfer-draft");
    // 回到会话，没发的留着，焦点也跟着过去。
    app.press_transfer(TransferHit::Close);
    assert!(app.agent.transfer.is_none() && app.agent_chat_shown());
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Input));
    app.open_device_chat(PIXEL.to_owned());
    assert_eq!(panel(&app).input.text(), "会议室改到 302");
    app.press_transfer(TransferHit::Send);
    assert_eq!(panel(&app).input.text(), "");
    let records = transfers.records(PIXEL);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].goods, text("会议室改到 302"));
    assert!(transfers.records(TABLET).is_empty());

    let paste = dir.path().join("cache").join("paste");
    let old = crate::app::terminal::local_paste::DIR
        .lock()
        .unwrap()
        .replace(paste);
    let long = "长".repeat(TRANSFER_TEXT / 3 + 1);
    app.edit_field(|f| f.insert(&long));
    app.press_transfer(TransferHit::Send);
    clipboard::confirm_image(&mut app, &transfers);
    *crate::app::terminal::local_paste::DIR.lock().unwrap() = old;
    assert_eq!(panel(&app).error, None);
    let records = transfers.records(PIXEL);
    let path = records[1].path.clone().expect("当文件发");
    assert_eq!(fs::read_to_string(path).unwrap(), long);
}

#[test]
fn dropped_files_go_to_the_shown_device_and_problems_are_said() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    let good = dir.path().join("a.txt");
    fs::write(&good, b"hello").unwrap();
    app.open_device_chat(PIXEL.to_owned());
    shoot_if_asked(&mut app, "transfer-drop");
    let area = app.agent.view.area;
    let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    assert_eq!(app.drop_zone(x, y), DropZone::Agent);
    assert_ne!(app.drop_zone(area.x - 20.0, y), DropZone::Agent);
    app.drop_file_at(&good, x, y);
    assert!(app.agent.view.attachments.is_empty(), "只发给设备");
    assert_eq!(transfers.records(PIXEL).len(), 1);
    assert_eq!(panel(&app).error, None);
    app.drop_file_at(dir.path(), x, y);
    assert_eq!(transfers.records(PIXEL).len(), 1);
    let error = panel(&app).error.clone().expect("文件夹发不了");
    assert!(
        error.contains(t!("agent-transfer-unsent-not-file")),
        "{error}"
    );
    shoot_if_asked(&mut app, "transfer-unsent");
}

#[test]
fn the_folder_can_be_changed_here_and_in_settings_and_says_what_is_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    app.open_device_chat(PIXEL.to_owned());
    shoot_if_asked(&mut app, "transfer-folder");
    let default = dir.path().join("Downloads").join("Alula");
    assert_eq!(panel(&app).folder, Some(Ok(default)));

    let chosen = dir.path().join("收到的");
    app.agent_picked(AgentPick::TransferFolder, chosen.clone());
    assert!(chosen.is_dir(), "没有就建好");
    let written = chosen.to_string_lossy().into_owned();
    assert_eq!(app.config.agent.transfer_folder.as_ref(), Some(&written));
    assert_eq!(panel(&app).folder, Some(Ok(chosen.clone())));
    assert_eq!(transfers.folder(), Ok(chosen.clone()));

    // 选了用不了的：说明原因，还用原来的。
    let taken = dir.path().join("taken");
    fs::write(&taken, b"").unwrap();
    app.agent_picked(AgentPick::TransferFolder, taken.clone());
    assert!(panel(&app).error.is_some());
    assert_eq!(app.config.agent.transfer_folder.as_ref(), Some(&written));

    // 盘拔掉了：马上看得到。
    std::fs::remove_dir(&chosen).unwrap();
    app.look_at_transfer_folder();
    shoot_if_asked(&mut app, "transfer-folder-gone");
    let problem = panel(&app).folder.clone().unwrap().unwrap_err();
    assert!(problem.contains(&written), "{problem}");
    assert!(has(&app, &TransferHit::ChooseFolder));
    assert!(!has(&app, &TransferHit::OpenFolder));
    app.press_transfer(TransferHit::Close);

    app.config.agent_enabled = Some(true);
    app.open_settings();
    app.settings_show_page(winc_layout::SettingsPage::Agent);
    let setting = Setting::Agent(AgentSetting::TransferFolder);
    let mut write = |text: &str| {
        app.settings_start_editing(setting);
        app.settings.editing.as_mut().unwrap().1.set_text(text);
        app.settings_commit_field();
        let said = app.settings.error.is_some();
        app.settings_cancel_field();
        (app.config.agent.transfer_folder.clone(), said)
    };
    let kept = Some(written);
    assert_eq!(write("Downloads"), (kept.clone(), true), "要写完整的路径");
    assert_eq!(write(&taken.to_string_lossy()), (kept, true));
    let other = dir.path().join("另一个").to_string_lossy().into_owned();
    assert_eq!(write(&other), (Some(other.clone()), false));
    assert_eq!(write(""), (None, false), "清空就是默认的");
}

#[test]
fn the_sidebar_lists_devices_and_marks_what_was_not_seen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    app.config.agent_enabled = Some(true);
    app.agent.chat.get_mut().saved_loaded = true;
    app.panels.sidebar.visible = true;
    app.show_agent_tasks();
    app.settle_animations();
    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    let new = |app: &App| -> Vec<(String, usize)> {
        let lines = app.agent_session_lines().into_iter();
        lines
            .filter_map(|line| match line {
                Line::Device(device) => Some((device.id, device.new)),
                _ => None,
            })
            .collect()
    };
    let named = |pixel| vec![(PIXEL.to_owned(), pixel), (TABLET.to_owned(), 0)];
    assert_eq!(
        new(&app),
        named(0),
        "最近收发过的在前，启动时已经有的不算新的"
    );
    let last = app.device_lines().into_iter().find(|d| d.id == PIXEL);
    let said = t!("agent-chats-you", text = "会议室改到 302");
    assert_eq!(last.unwrap().text, said);

    let record = |id: &str| {
        let goods = text("新的");
        Record::staged(id, true, now(), goods, (Leg::Done, 0, None))
    };
    transfers.stage(PIXEL, record("new"));
    transfers.stage(TABLET, record("other"));
    shoot_if_asked(&mut app, "transfer-entry-new");
    assert_eq!(new(&app).iter().map(|(_, n)| n).sum::<usize>(), 2);
    let entry = (app.agent.tasks.hits.iter())
        .find(|(_, hit)| matches!(hit, TaskHit::Line(Line::Device(d)) if d.id == PIXEL));
    let rect = entry.expect("侧栏上有设备").0;
    assert!(app.click_agent_tasks(rect.x + 30.0, rect.y + 10.0));
    shoot_if_asked(&mut app, "transfer-opened");
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Transfer));
    let left: Vec<_> = new(&app).into_iter().filter(|(_, n)| *n > 0).collect();
    assert_eq!(left, [(TABLET.to_owned(), 1)], "只有打开的算看过了");
    app.press_transfer(TransferHit::Close);
    assert!(app.agent_chat_shown());

    // 手机远程关掉了：能直接再打开。
    app.open_device_chat(PIXEL.to_owned());
    app.link.shared.agents.borrow_mut().phone.status = Status::Off;
    shoot_if_asked(&mut app, "transfer-off");
    press(&mut app, &TransferHit::TurnOn);
    assert_eq!(app.config.agent.phone, Some(true));
}

#[test]
fn a_revoked_device_leaves_the_panel_to_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    app.agent.chat.get_mut().saved_loaded = true;
    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    app.open_device_chat(PIXEL.to_owned());
    shoot_if_asked(&mut app, "transfer-before-revoke");
    let revoke = |app: &mut App| {
        let mut hub = app.link.shared.agents.borrow_mut();
        hub.phone.devices.retain(|d| d.id != PIXEL);
    };
    revoke(&mut app);
    shoot_if_asked(&mut app, "transfer-revoked");
    assert!(app.agent.transfer.is_none() && app.agent_chat_shown());
}

#[test]
fn message_actions_keep_drafts_and_follow_the_original_device() {
    use crate::app::agent::tasks::TaskCommand;
    use crate::app::input::context_menu::MenuCommand;
    use messages::{Action, ChatTarget};
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    app.open_device_chat(TABLET.to_owned());
    app.agent
        .transfer
        .as_mut()
        .unwrap()
        .input
        .set_text("tablet draft");
    app.open_device_chat(PIXEL.to_owned());
    app.agent
        .transfer
        .as_mut()
        .unwrap()
        .input
        .set_text("pixel draft");
    shoot_sized(&mut app, (1200.0, 760.0), "transfer-menu");
    let source = ChatTarget::Device(PIXEL.to_owned(), "r1".to_owned());
    let command = |a| MenuCommand::AgentTask(TaskCommand::Message(a));
    app.run_transfer_message(&source, command(Action::Quote));
    let draft = "pixel draft\n\n> https://example.com/a?b=1\n\n";
    assert_eq!(panel(&app).input.text(), draft);
    app.run_transfer_message(&source, command(Action::Forward));
    app.run_transfer_message(&ChatTarget::Forward, command(Action::Send(0)));
    assert_eq!(panel(&app).input.text(), "tablet draft");
    assert_eq!(
        transfers.records(TABLET)[0].goods,
        text("https://example.com/a?b=1")
    );
    app.run_transfer_message(&source, command(Action::Quote));
    assert_eq!(panel(&app).input.text(), "tablet draft");
    app.open_device_chat(PIXEL.to_owned());
    assert_eq!(panel(&app).input.text(), draft);

    // 选目标期间平板被撤销，原来的第一项不能改投到 Agent。
    shoot_sized(&mut app, (1200.0, 760.0), "transfer-forward");
    app.agent.view.input.set_text("agent draft");
    app.run_transfer_message(&source, command(Action::Forward));
    {
        let mut hub = app.link.shared.agents.borrow_mut();
        hub.phone.devices.retain(|d| d.id != TABLET);
    }
    app.run_transfer_message(&ChatTarget::Forward, command(Action::Send(0)));
    assert_eq!(panel(&app).input.text(), draft);
    assert_eq!(app.agent.view.input.text(), "agent draft");

    let entries = app.agent.chat.get().entries.len();
    app.run_transfer_message(&source, command(Action::Forward));
    app.run_transfer_message(&ChatTarget::Forward, command(Action::Send(0)));
    assert_eq!(app.agent.chat.get().entries.len(), entries);
    assert_eq!(
        app.agent.view.input.text(),
        "agent draft\n\nhttps://example.com/a?b=1"
    );
}

#[test]
fn media_is_per_device_and_only_finished_files_can_be_saved() {
    use crate::app::agent::tasks::TaskCommand;
    use crate::app::input::context_menu::{MenuCommand, MenuEntry};
    use messages::Action;
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(true);
    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    app.open_device_chat(PIXEL.to_owned());
    shoot_sized(&mut app, (1200.0, 900.0), "transfer-before-media");
    press(&mut app, &TransferHit::Media);
    shoot_sized(&mut app, (1200.0, 900.0), "transfer-media");
    assert!(panel(&app).media);
    assert!(has(
        &app,
        &TransferHit::Link("https://example.com/a?b=1".to_owned())
    ));
    assert!(!has(&app, &TransferHit::Menu("r0".to_owned())));
    for (id, done) in [("r8", false), ("r6", true)] {
        let (rect, _) = panel(&app).bubbles.iter().find(|(_, s)| s == id).unwrap();
        let target = app
            .transfer_context_target(rect.x + 2.0, rect.y + 2.0)
            .unwrap();
        let menu = app.transfer_message_menu(&target).unwrap();
        let save = menu.iter().any(|e| {
            matches!(
                e,
                MenuEntry::Item(
                    MenuCommand::AgentTask(TaskCommand::Message(Action::Save)),
                    true
                )
            )
        });
        assert_eq!(save, done);
    }
    let current = app.agent.transfer.as_mut().unwrap();
    current.input.set_text("draft");
    current.media_search.set_text("  第三行 ");
    shoot_sized(&mut app, (1200.0, 900.0), "transfer-search-text");
    assert_eq!(panel(&app).bubbles.len(), 1);
    assert_eq!(panel(&app).bubbles[0].1, "r2");
    app.agent
        .transfer
        .as_mut()
        .unwrap()
        .media_search
        .set_text(".PDF");
    shoot_sized(&mut app, (1200.0, 900.0), "transfer-search-file");
    assert_eq!(panel(&app).bubbles.len(), 1);
    assert_eq!(panel(&app).bubbles[0].1, "r6");
    assert_eq!(panel(&app).input.text(), "draft");
    app.open_device_chat(TABLET.to_owned());
    assert!(panel(&app).media_search.text().is_empty());
    assert!(!panel(&app).media);
    assert!(panel(&app).bubbles.is_empty());
}

#[test]
fn inline_picture_opens_the_original_only_after_decoding() {
    use crate::app::agent::chat::pictures::PictureAnswer;
    use winc_preview::image::Pixels;

    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    let path = dir.path().join("photo.png");
    transfers.stage(
        PIXEL,
        Record::staged(
            "photo",
            true,
            now(),
            file("photo.png", 100),
            (Leg::Done, 100, Some(path.clone())),
        ),
    );
    app.open_device_chat(PIXEL.to_owned());
    let key = format!("transfer/{:?}/photo", panel(&app).device);
    let open = TransferHit::Open(path);
    let size = (900.0, 600.0);
    app.picture_answered(PictureAnswer::Thumb(
        0,
        key.clone(),
        Err(alula_host::media::Lost::Broken),
    ));
    shoot_sized(&mut app, size, "transfer-broken-image");
    assert!(!has(&app, &open));
    let before = panel(&app).most;
    let image = Pixels {
        width: 1,
        height: 480,
        rgba: vec![255; 480 * 4],
    };
    app.picture_answered(PictureAnswer::Thumb(0, key, Ok(image)));
    shoot_sized(&mut app, size, "transfer-tall-image");
    assert!(has(&app, &open));
    assert_eq!(panel(&app).most, before);
}

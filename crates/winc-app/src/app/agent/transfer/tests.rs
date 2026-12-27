//! 「互传」卡片的样子和操作：宽窄、深浅各画一遍，记录是摆好的，发出去的走真的 [`Transfers`]。

use alula_host::phone::Status;
use alula_remote::{Access, Device, Via};
use winc_layout::{AgentSetting, Setting};
use winit::event::MouseButton;

use super::*;
use crate::app::agent::tasks::TaskHit;
use crate::app::snapshot::{blank_app, shoot_if_asked, shoot_sized};
use crate::app::workspace::file_drop::DropZone;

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
    app.overlays.transfer.as_ref().unwrap()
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
fn the_card_fits_wide_and_narrow_windows_in_both_themes() {
    let dir = tempfile::tempdir().unwrap();
    for (dark, size, name) in [
        (false, (1200.0, 760.0), "transfer"),
        (true, (1200.0, 760.0), "transfer-dark"),
        (false, (400.0, 600.0), "transfer-narrow"),
        (true, (400.0, 420.0), "transfer-short-dark"),
    ] {
        let mut app = blank_app(dark);
        let transfers = staged(&mut app, dir.path());
        fill(&transfers, dir.path());
        app.open_transfer_panel();
        shoot_sized(&mut app, size, name);
        assert_eq!(panel(&app).device.as_deref(), Some(PIXEL), "先看在线的");
        let card = panel(&app).card;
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
fn finished_unfinished_and_received_items_offer_different_actions() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    app.config.agent_enabled = Some(true);
    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    app.open_transfer_panel();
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
    assert!(app.overlays.transfer.is_none(), "回到对话");
}

#[test]
fn text_is_sent_kept_as_a_draft_or_turned_into_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    app.open_transfer_panel();
    shoot_if_asked(&mut app, "transfer-empty");
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Transfer));
    assert!(!has(&app, &TransferHit::Send), "没有字时不能发");

    app.edit_field(|f| f.insert("会议室改到 302"));
    app.press_transfer(TransferHit::Device(TABLET.to_owned()));
    assert_eq!(panel(&app).input.text(), "", "不会发错设备");
    app.press_transfer(TransferHit::Device(PIXEL.to_owned()));
    assert_eq!(panel(&app).input.text(), "会议室改到 302");
    shoot_if_asked(&mut app, "transfer-draft");
    // 点外面关掉，没发的留着。
    app.pointer.mouse = (2.0, 2.0);
    app.on_mouse_down(MouseButton::Left);
    assert!(app.overlays.transfer.is_none());
    app.open_transfer_panel();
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
    assert_ne!(app.drop_zone(10.0, 10.0), DropZone::Agent);
    app.open_transfer_panel();
    assert_eq!(app.drop_zone(10.0, 10.0), DropZone::Agent, "盖住了整个窗口");
    app.drop_file_at(&good, 10.0, 10.0);
    assert_eq!(transfers.records(PIXEL).len(), 1);
    assert_eq!(panel(&app).error, None);
    app.drop_file_at(dir.path(), 10.0, 10.0);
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
    app.open_transfer_panel();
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
fn the_sidebar_leads_here_and_marks_what_was_not_seen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    app.config.agent_enabled = Some(true);
    app.panels.sidebar.visible = true;
    app.show_agent_tasks();
    app.settle_animations();
    shoot_if_asked(&mut app, "transfer-entry-off");
    let entry = |app: &App| {
        let hits = &app.agent.tasks.hits;
        let found = hits.iter().find(|(_, hit)| *hit == TaskHit::Transfer);
        found.expect("侧栏上有「互传」").0
    };
    let rect = entry(&app);
    assert!(app.click_agent_tasks(rect.x + 30.0, rect.y + 10.0));
    shoot_if_asked(&mut app, "transfer-off");
    assert!(has(&app, &TransferHit::TurnOn), "没开时能直接开");
    press(&mut app, &TransferHit::TurnOn);
    assert_eq!(app.config.agent.phone, Some(true));
    app.press_transfer(TransferHit::Close);

    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    assert_eq!(app.transfer_entry(), (3, false), "启动时已经有的不算新的");
    let at = now();
    let record = Record::staged("new", true, at, text("新的"), (Leg::Done, 0, None));
    transfers.stage(PIXEL, record);
    assert_eq!(app.transfer_entry(), (3, true));
    shoot_if_asked(&mut app, "transfer-entry-new");
    app.open_transfer_panel();
    assert_eq!(app.transfer_entry(), (3, false));
    app.press_transfer(TransferHit::Close);
    assert_eq!(app.transfer_entry(), (3, false), "看过了");
}

#[test]
fn without_devices_it_offers_to_pair_and_a_revoked_one_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    let transfers = staged(&mut app, dir.path());
    fill(&transfers, dir.path());
    app.open_transfer_panel();
    shoot_if_asked(&mut app, "transfer-before-revoke");
    let phone = |app: &mut App, change: &dyn Fn(&mut Vec<Device>)| {
        change(&mut app.link.shared.agents.borrow_mut().phone.devices);
    };
    phone(&mut app, &|devices| devices.retain(|d| d.id != PIXEL));
    shoot_if_asked(&mut app, "transfer-revoked");
    assert_eq!(panel(&app).device.as_deref(), Some(TABLET));
    assert!(panel(&app).records.is_empty());
    phone(&mut app, &Vec::clear);
    shoot_if_asked(&mut app, "transfer-no-devices");
    assert_eq!(panel(&app).device, None);
    press(&mut app, &TransferHit::Pair);
    assert!(app.phone_panel_open());
    assert!(app.overlays.transfer.is_none());
}

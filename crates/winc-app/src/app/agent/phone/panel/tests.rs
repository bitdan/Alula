//! 卡片、设置页和状态栏的样子：宽窄、深浅各画一遍，顺带查能点的地方。

use std::sync::Arc;

use alula_remote::{Device, Options, Server, Via};

use super::*;
use crate::app::StatusItem;
use crate::app::agent::phone::Offer;
use crate::app::agent::phone::address::{LocalAddress, NoAddress};
use crate::app::agent::phone::store::Store;
use crate::app::snapshot::{blank_app, shoot_if_asked, shoot_sized};
use crate::winc::Winc;

fn device(name: &str, access: Access, online: bool) -> Device {
    Device {
        id: name.to_owned(),
        name: name.to_owned(),
        platform: "android".to_owned(),
        access,
        paired: 0,
        online,
        via: online.then_some(Via::Tailscale),
        seen: Some(1_798_012_800_000),
    }
}

/// 开着的服务、两台设备；`pairing` 时亮着二维码。
fn staged(app: &mut App, dir: &std::path::Path, pairing: bool) {
    let options = Options {
        port: 0,
        loopback: true,
        name: "PC".to_owned(),
        version: "0".to_owned(),
        too_large_text: String::new(),
        courier: None,
        gallery: None,
    };
    let store = Arc::new(Store::at(dir.to_path_buf()));
    let server = Server::start(options, store, || {}).unwrap();
    let addresses: Vec<String> = ["192.168.1.20:27866", "100.101.2.3:27866"]
        .map(str::to_owned)
        .to_vec();
    let link = server.begin_pairing(&addresses, Access::Operate).unwrap();
    let ecc = qrcodegen::QrCodeEcc::Medium;
    let offer = Offer {
        code: qrcodegen::QrCode::encode_text(link.as_str(), ecc).unwrap(),
        link,
        addresses,
        until: std::time::Instant::now() + server.pairing().unwrap(),
        known: 2,
    };
    let mut hub = app.link.shared.agents.borrow_mut();
    let phone = &mut hub.phone;
    phone.status = Status::On;
    phone.server = Some(Arc::new(server));
    phone.devices = vec![
        device("Pixel 9", Access::Operate, true),
        device(
            "客厅里那台名字特别特别长的旧平板电脑",
            Access::FullAuto,
            false,
        ),
    ];
    let address = |text: &str, via, manual| LocalAddress {
        text: text.to_owned(),
        via,
        manual,
    };
    phone.addresses = Some(Ok(vec![
        address("192.168.1.20:27866", Via::Lan, false),
        address("100.101.2.3:27866", Via::Tailscale, true),
        address(LONG, Via::Tailscale, false),
    ]));
    phone.raised.insert("Pixel 9".to_owned(), 2);
    if pairing {
        phone.pairing = Pairing::Waiting(Box::new(offer));
    }
}

/// 最长的一种地址。
const LONG: &str = "[fd7a:115c:a1e0:ab12:4843:cd96:6265:e618]:27866";

fn hits(app: &App) -> Vec<(Rect, PhoneHit)> {
    app.overlays.phone.as_ref().unwrap().hits.clone()
}

#[test]
fn the_card_fits_wide_and_narrow_windows_in_both_themes() {
    let dir = tempfile::tempdir().unwrap();
    for (dark, size, name) in [
        (false, (900.0, 760.0), "phone"),
        (true, (900.0, 760.0), "phone-dark"),
        (false, (380.0, 700.0), "phone-narrow"),
        (true, (380.0, 420.0), "phone-short-dark"),
    ] {
        let mut app = blank_app(dark);
        staged(&mut app, dir.path(), true);
        app.open_phone_panel(false);
        shoot_sized(&mut app, size, name);
        let panel = app.overlays.phone.as_ref().unwrap();
        let card = panel.card;
        assert!(card.x >= 0.0 && card.right() <= size.0, "{name}: {card:?}");
        assert!(card.y >= 0.0 && card.bottom() <= size.1, "{name}: {card:?}");
        for (rect, hit) in &panel.hits {
            assert!(rect.x >= card.x && rect.right() <= card.right(), "{hit:?}");
        }
        // 滚到底以后，最后一台设备的撤销按钮看得见。
        app.wheel_phone_panel(10_000.0);
        shoot_sized(&mut app, size, &format!("{name}-end"));
        let last = (hits(&app).into_iter()).find(|(_, hit)| *hit == PhoneHit::Revoke(1));
        assert!(last.unwrap().0.h > 0.0, "{name}");
    }
}

#[test]
fn addresses_can_be_copied_or_say_why_there_are_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    staged(&mut app, dir.path(), false);
    app.open_phone_panel(false);
    let copy = PhoneHit::CopyAddress(LONG.to_owned());
    shoot_sized(&mut app, (900.0, 900.0), "phone-addresses");
    assert!(hits(&app).iter().any(|(_, hit)| *hit == copy));
    app.press_phone(copy);
    assert_eq!(app.clipboard_text().as_deref(), Some(LONG));
    app.link.shared.agents.borrow_mut().phone.addresses = Some(Err(NoAddress::Offline));
    shoot_sized(&mut app, (900.0, 900.0), "phone-no-address");
    let copies = |hit: &PhoneHit| matches!(hit, PhoneHit::CopyAddress(_));
    assert!(!hits(&app).iter().any(|(_, hit)| copies(hit)));
}

#[test]
fn a_new_device_may_do_everything_and_a_new_code_follows_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    staged(&mut app, dir.path(), true);
    app.open_phone_panel(true);
    let actions =
        |app: &App| std::mem::take(&mut app.link.shared.agents.borrow_mut().phone_actions);
    let pair = PhoneAction::Pair;
    assert_eq!(actions(&app), [pair(Access::FullAuto)]);
    app.press_phone(PhoneHit::PairAccess(Access::Operate));
    assert_eq!(actions(&app), [pair(Access::Operate)], "旧的二维码不能再用");
    app.press_phone(PhoneHit::PairAccess(Access::Operate));
    assert_eq!(actions(&app), []);
    app.phone_panel_key(&Key::Named(NamedKey::Escape));
    assert_eq!(actions(&app), [PhoneAction::StopPairing]);
    // 再打开时又是默认的。
    app.open_phone_panel(true);
    assert_eq!(actions(&app), [pair(Access::FullAuto)]);
}

#[test]
fn revoking_asks_first_and_access_changes_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    staged(&mut app, dir.path(), false);
    app.open_phone_panel(false);
    let actions =
        |app: &App| std::mem::take(&mut app.link.shared.agents.borrow_mut().phone_actions);
    assert_eq!(actions(&app), [PhoneAction::Look]);
    app.press_phone(PhoneHit::Revoke(0));
    assert_eq!(actions(&app), [], "还没确认");
    shoot_if_asked(&mut app, "phone-revoke");
    app.press_alert_for_test(t!("agent-phone-revoke"));
    let revoke = PhoneAction::Revoke("Pixel 9".to_owned());
    assert_eq!(actions(&app), [revoke]);

    // 已经由它开启的全自动降了权限也不变，卡片上有说明。
    app.press_phone(PhoneHit::DeviceAccess(0, Access::Operate));
    assert_eq!(actions(&app), [], "本来就是");
    app.press_phone(PhoneHit::DeviceAccess(0, Access::Read));
    let change = PhoneAction::Access("Pixel 9".to_owned(), Access::Read);
    assert_eq!(actions(&app), [change]);
}

#[test]
fn settings_and_the_status_bar_lead_to_the_card() {
    let dir = tempfile::tempdir().unwrap();
    for (dark, name) in [(false, "phone-settings"), (true, "phone-settings-dark")] {
        let mut app = blank_app(dark);
        app.config.agent_enabled = Some(true);
        shoot_if_asked(&mut app, "phone-status-off");
        let on_bar = |app: &App| {
            (app.hits.status.iter())
                .find(|(_, item)| *item == StatusItem::Agent)
                .map(|(rect, _)| *rect)
        };
        assert_eq!(on_bar(&app), None, "默认关着，不占地方");
        staged(&mut app, dir.path(), false);
        shoot_if_asked(
            &mut app,
            if dark {
                "phone-status-dark"
            } else {
                "phone-status"
            },
        );
        assert!(on_bar(&app).is_some());
        app.open_status_menu(StatusItem::Agent);
        assert!(app.phone_panel_open());
        app.phone_panel_key(&Key::Named(NamedKey::Escape));

        app.open_settings();
        app.settings_show_page(winc_layout::SettingsPage::Agent);
        let phone = Setting::Agent(AgentSetting::Phone);
        assert!(!app.switch_on(phone), "默认关");
        app.settings_toggle(phone);
        assert_eq!(app.config.agent.phone, Some(true));
        assert_eq!(app.config.agent_enabled, Some(true), "没碰别的开关");
        let port = Setting::Agent(AgentSetting::PhonePort);
        assert_eq!(app.setting_value(port).0, "27866");
        app.settings_adjust(port, true);
        assert_eq!(app.config.agent.phone_port, Some(27867));
        app.settings_adjust(port, false);
        assert_eq!(app.config.agent.phone_port, None, "回到默认的不写");
        let tailscale = Setting::Agent(AgentSetting::PhoneTailscale);
        let mut write = |text: &str| {
            app.settings_start_editing(tailscale);
            app.settings.editing.as_mut().unwrap().1.set_text(text);
            app.settings_commit_field();
            let shown = app.settings.error.is_some();
            app.settings_cancel_field();
            (app.config.agent.phone_tailscale.clone(), shown)
        };
        let written = Some("100.101.2.3".to_owned());
        assert_eq!(write(" 100.101.2.3 "), (written.clone(), false));
        assert_eq!(write("192.168.1.2"), (written, true), "不对时不改");
        assert_eq!(write(""), (None, false), "清空就是不填");
        shoot_if_asked(&mut app, name);
        for setting in [AgentSetting::PhonePair, AgentSetting::PhoneDevices] {
            app.settings_open_menu(Setting::Agent(setting));
            assert!(app.phone_panel_open(), "{setting:?}");
            app.phone_panel_key(&Key::Named(NamedKey::Escape));
        }
    }
}

/// 状态栏上的手机图标：各种状态、深浅两套主题都画一遍，悬停时有提示，窄窗口里放不下就不画。
#[test]
fn the_status_icon_tells_the_states_apart() {
    use crate::app::Hover;
    use crate::app::agent::phone::Problem;

    let dir = tempfile::tempdir().unwrap();
    let on_bar = |app: &App| {
        (app.hits.status.iter())
            .find(|(_, item)| *item == StatusItem::Agent)
            .map(|(rect, _)| *rect)
    };
    for dark in [false, true] {
        let theme = if dark { "-dark" } else { "" };
        let mut app = blank_app(dark);
        staged(&mut app, dir.path(), false);
        let names = ["Pixel 9", "客厅里那台名字特别特别长的旧平板电脑"];
        for (state, light, said) in [
            ("idle", PhoneLight::Idle, vec![]),
            ("online", PhoneLight::Online, vec!["2", names[0], names[1]]),
            ("failed", PhoneLight::Failed, vec!["27866"]),
        ] {
            {
                let mut hub = app.link.shared.agents.borrow_mut();
                let phone = &mut hub.phone;
                for device in &mut phone.devices {
                    device.online = light == PhoneLight::Online;
                }
                if light == PhoneLight::Failed {
                    phone.status = Status::Failed(Problem::PortInUse);
                    phone.tried = Some(27866);
                }
            }
            assert_eq!(app.phone_status(), Some(light));
            app.pointer.hover = Hover::None;
            shoot_if_asked(&mut app, &format!("phone-status-{state}{theme}"));
            let rect = on_bar(&app).unwrap();
            app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            assert_eq!(app.pointer.hover, Hover::Status(StatusItem::Agent));
            assert!(app.pointer.hover.has_tooltip());
            let tip = app.phone_status_tip();
            assert!(said.iter().all(|part| tip.contains(part)), "{tip}");
            app.overlays.tooltip.since =
                std::time::Instant::now().checked_sub(std::time::Duration::from_secs(5));
            shoot_if_asked(&mut app, &format!("phone-status-{state}-tip{theme}"));
        }
        // 从宽到窄，都不越出状态栏，也不和别的按钮叠在一起。
        app.pointer.hover = Hover::None;
        for width in [500.0, 380.0, 200.0, 60.0] {
            shoot_sized(
                &mut app,
                (width, 420.0),
                &format!("phone-status-w{width}{theme}"),
            );
            let Some(rect) = on_bar(&app) else {
                continue;
            };
            assert!(rect.x >= app.layout.status.x, "{width}: {rect:?}");
            let others = (app.hits.status.iter())
                .filter(|(_, item)| *item != StatusItem::Agent)
                .map(|(rect, _)| *rect)
                .chain(app.hits.status_buttons.iter().map(|hit| hit.0));
            for other in others {
                let apart = other.right() <= rect.x || other.x >= rect.right();
                assert!(apart, "{width}: {rect:?} {other:?}");
            }
        }
    }
}

/// 二维码盖在设置页上面也点得到，点卡片外面就关掉，下面的设置不动。
#[test]
fn the_card_is_modal() {
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(blank_app(false));
    let app = winc.app(key);
    app.open_settings();
    app.open_phone_panel(false);
    shoot_if_asked(app, "phone-off");
    let card = app.overlays.phone.as_ref().unwrap().card;
    let on = (hits(app).into_iter()).find(|(_, hit)| *hit == PhoneHit::TurnOn);
    let (rect, _) = on.expect("关着时能直接开启");
    app.pointer.mouse = (rect.x + 4.0, rect.y + 4.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.config.agent.phone, Some(true));
    app.pointer.mouse = (card.x - 30.0, card.y + 30.0);
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert!(!app.phone_panel_open());
    assert!(app.settings.open, "只关掉卡片");
}

#[test]
fn a_click_beside_the_card_does_not_waste_the_code() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = blank_app(false);
    staged(&mut app, dir.path(), true);
    app.open_phone_panel(false);
    shoot_if_asked(&mut app, "phone-pairing-click");
    let card = app.overlays.phone.as_ref().unwrap().card;
    let (x, y) = (card.x - 30.0, card.y + 30.0);
    assert!(app.click_phone_panel(true, x, y));
    assert!(app.phone_panel_open());
    app.phone_panel_key(&Key::Named(NamedKey::Escape));
    assert!(!app.phone_panel_open());
}

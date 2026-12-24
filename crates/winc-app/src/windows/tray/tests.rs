use std::cell::RefCell;

use windows_sys::Win32::UI::WindowsAndMessaging::{
    GW_OWNER, GetWindow, IsWindow, IsWindowVisible, SC_MINIMIZE, SendMessageW,
};

use super::*;

/// 建好消息窗口，不放图标：CI 上没有托盘。
fn window() -> (TrayIcon, Rc<RefCell<Vec<TrayAction>>>) {
    let done = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&done);
    let state = State {
        tip: "Winc".to_owned(),
        open: "打开",
        quit: "退出",
        act: Box::new(move |action| log.borrow_mut().push(action)),
    };
    (TrayIcon::window(state).unwrap(), done)
}

fn send(icon: &TrayIcon, message: u32, lparam: LPARAM) {
    // SAFETY: 窗口在当前线程上，消息的参数不含指针。
    unsafe { SendMessageW(icon.window, message, 0, lparam) };
}

#[test]
fn clicking_the_icon_or_its_notification_opens_and_an_installer_quits() {
    let (icon, done) = window();
    let id = 1 << 16;
    send(&icon, NOTIFY, id | NIN_SELECT as LPARAM);
    send(&icon, NOTIFY, id | NIN_BALLOONUSERCLICK as LPARAM);
    // 鼠标经过不算。
    send(&icon, NOTIFY, id | 0x0200);
    assert_eq!(*done.borrow(), [TrayAction::Open, TrayAction::Open]);
    done.borrow_mut().clear();

    // 安装程序找的是可见、没有拥有者的窗口，对它发 `WM_CLOSE`；窗口仍由图标管。
    let hwnd = icon.window;
    // SAFETY: 只查询当前线程上的窗口。
    unsafe {
        assert!(IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null());
    }
    send(&icon, WM_CLOSE, 0);
    assert_eq!(*done.borrow(), [TrayAction::Quit]);
    // SAFETY: 同上。
    assert!(unsafe { IsWindow(hwnd) } != 0);

    drop(icon);
    // SAFETY: 同上。
    assert!(unsafe { IsWindow(hwnd) } == 0);
    assert_eq!(Rc::strong_count(&done), 1, "窗口的内容随它释放");
}

#[test]
fn only_a_close_command_counts_as_the_user_closing() {
    note_command(WM_SYSCOMMAND, SC_MINIMIZE as usize);
    note_command(WM_CLOSE, SC_CLOSE as usize);
    assert!(!take_closed_by_user());
    // 低 4 位由系统使用。
    note_command(WM_SYSCOMMAND, SC_CLOSE as usize | 3);
    assert!(take_closed_by_user());
    assert!(!take_closed_by_user(), "只算一次");
}

#[test]
fn long_text_is_cut_between_characters() {
    let mut to = [1; 4];
    fill(&mut to, "ab😀");
    assert_eq!(to, [97, 98, 0, 0]);
    fill(&mut to, "a😀b");
    assert_eq!(to, [97, 0xD83D, 0xDE00, 0]);
}

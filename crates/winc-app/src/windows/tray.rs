//! 系统托盘图标：窗口都关掉、应用还在运行时，由它重新打开窗口或退出（见 `crate::app::agent::tray`）。
//!
//! 图标的消息由一个没有大小的工具窗口接收。它设为可见（用户看不到，任务栏和 Alt+Tab 里也没有）：
//! 安装程序按「可见的主窗口」请正在运行的程序退出，隐藏的窗口它找不到。

#![allow(unsafe_code, reason = "托盘和弹出菜单只有 C 接口")]

use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_NONE, NIIF_RESPECT_QUIET_TIME,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NINF_KEY,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetSystemMetrics, GetWindowLongPtrW,
    HICON, IDI_APPLICATION, IMAGE_ICON, LR_SHARED, LoadIconW, LoadImageW, MF_STRING, MSGFLT_ALLOW,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SC_CLOSE, SM_CXSMICON, SM_CYSMICON,
    SM_MENUDROPALIGNMENT, SW_SHOWNOACTIVATE, SetForegroundWindow, SetMenuDefaultItem,
    SetWindowLongPtrW, ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTALIGN,
    TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_NCDESTROY, WM_NULL,
    WM_SYSCOMMAND, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows_sys::w;

use crate::app::agent::tray::TrayAction;

/// 图标通知窗口用的消息。
const NOTIFY: u32 = WM_APP + 1;
/// 应用图标在可执行文件中的资源编号，由构建脚本嵌入。
const APP_ICON: usize = 1;
/// 菜单项的编号；0 表示没有选。
const OPEN: usize = 1;
const QUIT: usize = 2;

thread_local! {
    /// 最近一次关闭窗口的请求来自用户（Alt+F4、窗口菜单、任务栏），还没有处理。
    static CLOSED_BY_USER: Cell<bool> = const { Cell::new(false) };
}

/// 窗口收到系统命令 `WM_SYSCOMMAND`（参数为 `command`）时调用：是「关闭」时记下。
///
/// 用户关窗口时系统先发这条命令；安装程序、`taskkill` 直接发 `WM_CLOSE`，那是要程序退出。
pub(super) fn note_command(message: u32, command: WPARAM) {
    // 低 4 位由系统使用。
    if message == WM_SYSCOMMAND && command as u32 & 0xFFF0 == SC_CLOSE {
        CLOSED_BY_USER.set(true);
    }
}

/// 这次关闭窗口的请求是不是用户发起的；只能取一次。
pub fn take_closed_by_user() -> bool {
    CLOSED_BY_USER.take()
}

/// 消息窗口的内容。
struct State {
    tip: String,
    open: &'static str,
    quit: &'static str,
    act: Box<dyn Fn(TrayAction)>,
}

/// 托盘里的图标，丢弃时去掉。
#[derive(Debug)]
pub struct TrayIcon {
    window: HWND,
}

impl TrayIcon {
    /// 放上图标：提示文字为 `tip`，右键菜单的两项为 `open` 和 `quit`。托盘不可用时返回 `None`。
    ///
    /// 在有消息循环的线程上调用；`act` 在同一个线程上执行，不能阻塞。
    pub fn new(
        tip: &str,
        open: &'static str,
        quit: &'static str,
        act: Box<dyn Fn(TrayAction)>,
    ) -> Option<Self> {
        let icon = Self::window(State {
            tip: tip.to_owned(),
            open,
            quit,
            act,
        })?;
        // 失败时随 `icon` 丢弃窗口。
        add(icon.window, tip).then_some(icon)
    }

    /// 建好接收消息的窗口，还没有图标。
    fn window(state: State) -> Option<Self> {
        static CLASS: OnceLock<u16> = OnceLock::new();
        let class = w!("WincTray");
        // SAFETY: 参数为空时返回本程序的模块句柄。
        let module = unsafe { GetModuleHandleW(null()) };
        CLASS.get_or_init(|| {
            // SAFETY: `WNDCLASSW` 全零有效；类名是静态字符串，回调函数一直存在。
            unsafe {
                let mut info: WNDCLASSW = std::mem::zeroed();
                info.lpfnWndProc = Some(window_proc);
                info.hInstance = module;
                info.lpszClassName = class;
                RegisterClassW(&info)
            }
        });
        let title = wide(&state.tip);
        // SAFETY: 类已注册（没有注册上时创建失败，返回空），字符串在调用期间有效。
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class,
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            )
        };
        if window.is_null() {
            return None;
        }
        let state = Rc::into_raw(Rc::new(state));
        // SAFETY: 窗口刚建好，属于当前线程；它持有 `state` 的一份引用，在 `WM_NCDESTROY` 时释放。
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, state as isize);
            // 以管理员身份运行时，默认收不到资源管理器的广播。
            ChangeWindowMessageFilterEx(window, taskbar_created(), MSGFLT_ALLOW, null_mut());
            ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        Some(Self { window })
    }

    /// 在托盘旁弹出一条通知；系统开着免打扰时不弹。
    pub fn notify(&self, title: &str, text: &str) {
        let mut data = icon_data(self.window);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_NONE | NIIF_RESPECT_QUIET_TIME;
        fill(&mut data.szInfoTitle, title);
        fill(&mut data.szInfo, text);
        // SAFETY: `data` 已按版本填好，调用期间有效。
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        let data = icon_data(self.window);
        // SAFETY: 窗口由本结构创建，在同一个线程上销毁，之后不再使用。
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data);
            DestroyWindow(self.window);
        }
    }
}

/// 资源管理器重新启动后广播的消息：图标都没了，要重新放上。
fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: 参数是静态的以 0 结尾的字符串。
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// 把 `text` 写进定长的 `to`，放不下时截断，总是以 0 结尾。
fn fill(to: &mut [u16], text: &str) {
    to.fill(0);
    let room = to.len().saturating_sub(1);
    let mut at = 0;
    for c in text.chars() {
        let mut units = [0; 2];
        let units = c.encode_utf16(&mut units);
        if at + units.len() > room {
            break;
        }
        to[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
}

/// 窗口 `window` 的图标的数据，只填好了标识。
fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    // SAFETY: 只含整数和指针，全零是有效值。
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    data
}

/// 本程序的图标，没有嵌入时用系统默认的。
fn app_icon() -> HICON {
    // SAFETY: 资源编号按系统约定以指针传入；共享的图标由系统管理，不用释放。
    unsafe {
        let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let module = GetModuleHandleW(null());
        let name = APP_ICON as *const u16;
        let icon = LoadImageW(module, name, IMAGE_ICON, width, height, LR_SHARED);
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        }
    }
}

/// 为窗口 `window` 放上图标，返回是否成功。
fn add(window: HWND, tip: &str) -> bool {
    let mut data = icon_data(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = NOTIFY;
    data.hIcon = app_icon();
    fill(&mut data.szTip, tip);
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: `data` 已填好，调用期间有效。
    unsafe {
        Shell_NotifyIconW(NIM_ADD, &data) != 0 && Shell_NotifyIconW(NIM_SETVERSION, &data) != 0
    }
}

/// 在光标处弹出菜单，返回选中的事。
fn pick(window: HWND, state: &State) -> Option<TrayAction> {
    let (open, quit) = (wide(state.open), wide(state.quit));
    // SAFETY: 菜单在这里创建和销毁，字符串在调用期间有效。弹出期间窗口可能已被销毁，其后只再向
    // 它投递一条消息，窗口不在时调用失败，没有影响。
    let picked = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        AppendMenuW(menu, MF_STRING, OPEN, open.as_ptr());
        AppendMenuW(menu, MF_STRING, QUIT, quit.as_ptr());
        SetMenuDefaultItem(menu, OPEN as u32, 0);
        let align = if GetSystemMetrics(SM_MENUDROPALIGNMENT) == 0 {
            TPM_LEFTALIGN
        } else {
            TPM_RIGHTALIGN
        };
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // 不先切到前台的话，点别处菜单不会收起；之后补发的空消息也是系统要求的。
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | align;
        let picked = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        picked
    };
    match picked as usize {
        OPEN => Some(TrayAction::Open),
        QUIT => Some(TrayAction::Quit),
        _ => None,
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: 该位置只由 `TrayIcon::window` 写入，为空或是有效的 `Rc` 指针。
    let state = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const State;
    if !state.is_null() {
        if message == WM_NCDESTROY {
            // SAFETY: 收回窗口持有的那份引用；先清空，之后不会再用到。
            unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Rc::from_raw(state));
            }
        } else {
            // 弹出菜单期间窗口可能被销毁：自己留一份引用。
            // SAFETY: 窗口还持有一份引用，指针有效。
            let state = unsafe {
                Rc::increment_strong_count(state);
                Rc::from_raw(state)
            };
            if message == taskbar_created() {
                add(window, &state.tip);
                return 0;
            }
            match message {
                NOTIFY => {
                    // 低 16 位是发生的事，高 16 位是图标的编号。
                    let action = match lparam as u32 & 0xFFFF {
                        WM_CONTEXTMENU => pick(window, &state),
                        NIN_SELECT | NIN_BALLOONUSERCLICK => Some(TrayAction::Open),
                        event if event == NIN_SELECT | NINF_KEY => Some(TrayAction::Open),
                        _ => None,
                    };
                    if let Some(action) = action {
                        (state.act)(action);
                    }
                    return 0;
                }
                // 安装程序请程序退出；窗口随图标一起销毁，不在这里。
                WM_CLOSE => {
                    (state.act)(TrayAction::Quit);
                    return 0;
                }
                _ => {}
            }
        }
    }
    // SAFETY: 参数原样来自系统传给当前回调的消息。
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

#[cfg(test)]
mod tests;

//! 系统时区变化时唤醒空闲的窗口。每次布局使用同一份动态夏令时规则。

#![allow(unsafe_code)]

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::Time::{
    DYNAMIC_TIME_ZONE_INFORMATION, GetDynamicTimeZoneInformation, TIME_ZONE_ID_INVALID,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_SETTINGCHANGE, WM_TIMECHANGE};

pub(super) fn refresh_on_change(hwnd: HWND, message: u32) {
    if matches!(message, WM_TIMECHANGE | WM_SETTINGCHANGE) {
        // SAFETY: 来自窗口自身的子类回调，只标记客户区待重画，不在回调中同步绘制。
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
}

pub(crate) fn snapshot() -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut zone = std::mem::MaybeUninit::zeroed();
    // SAFETY: Windows 写入完整的时区结构，失败时不读取内容。
    unsafe {
        (GetDynamicTimeZoneInformation(zone.as_mut_ptr()) != TIME_ZONE_ID_INVALID)
            .then(|| zone.assume_init())
    }
}

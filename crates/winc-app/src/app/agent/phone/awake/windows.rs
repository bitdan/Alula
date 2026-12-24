//! 用电源请求（`powercfg /requests` 里能看到）。

#![allow(unsafe_code, reason = "电源请求只有 C 接口")]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Power::{
    PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
};
use windows_sys::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION;
use windows_sys::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

/// 句柄关闭时系统撤回请求。
#[derive(Debug)]
pub(super) struct Request(#[allow(dead_code, reason = "只为了丢弃时关闭")] OwnedHandle);

impl Request {
    pub(super) fn new() -> Option<Self> {
        let mut reason: Vec<u16> = "Agent sessions are running".encode_utf16().collect();
        reason.push(0);
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: reason.as_mut_ptr(),
            },
        };
        // SAFETY: `context` 和它指向的以 0 结尾的字符串在调用期间有效，系统会复制一份。
        let handle = unsafe { PowerCreateRequest(&context) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            return None;
        }
        // SAFETY: 刚创建的有效句柄，只归这里所有。
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        // SAFETY: 句柄有效。
        let set = unsafe { PowerSetRequest(handle.as_raw_handle(), PowerRequestSystemRequired) };
        (set != 0).then_some(Self(handle))
    }
}

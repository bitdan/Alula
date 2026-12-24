//! 不让电脑自动休眠：开着手机远程、有会话没做完时，电脑一睡，手机连不上，Agent 也停了。
//!
//! 只管闲置后的自动休眠：屏幕照常熄灭，用户自己选休眠、合上盖子也照常。做不到时不报错，
//! 电脑照原来的设置休眠。

#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(unix, not(target_os = "macos")))]
mod portal;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "macos")]
use macos::Request;
#[cfg(all(unix, not(target_os = "macos")))]
use portal::Request;
#[cfg(windows)]
use windows::Request;

use crate::app::agent::chat::Session;
use crate::app::agent::tasks::TaskState;

/// 向系统提的请求，丢弃时撤回。系统没接受时也留着，免得每个事件都再试一次。
#[derive(Debug)]
pub(crate) struct Awake {
    _request: Option<Request>,
}

impl Awake {
    pub(crate) fn new() -> Self {
        Self {
            _request: Request::new(),
        }
    }
}

/// 会话 `session` 没做完：在回答、在准备工作树，或者等用户答复（用户可能正要在手机上答）。
pub(crate) fn needs(session: &Session) -> bool {
    matches!(
        session.task_state(),
        TaskState::Running | TaskState::Preparing | TaskState::Asking
    )
}

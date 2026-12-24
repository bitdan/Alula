//! 叫醒主线程的办法。
//!
//! 会话和后台的活不知道主线程是什么样的：桌面上是窗口的事件循环（见 `crate::winc::agents`），没有
//! 界面时可以是别的。它们只拿着 [`Waker`]，按会话的编号要一个 [`Wake`]。

use std::sync::Arc;

/// 有事件时唤醒主线程。
pub(crate) type Wake = Box<dyn Fn() + Send + Sync>;

/// 告诉主线程哪一段会话来了事件。
#[derive(Clone)]
pub(crate) struct Waker(Arc<dyn Fn(u64) + Send + Sync>);

impl Waker {
    /// `wake` 收到会话的编号，可能在任何线程上被调用。
    pub(crate) fn new(wake: impl Fn(u64) + Send + Sync + 'static) -> Self {
        Self(Arc::new(wake))
    }

    /// 会话 `id` 有事件时叫的函数。
    pub(crate) fn session(&self, id: u64) -> Wake {
        let wake = Arc::clone(&self.0);
        Box::new(move || wake(id))
    }
}

//! 手机远程在窗口里的一侧：设置里的「连接新设备」「管理」打开的卡片和状态栏。
//!
//! 状态、服务和请求的处理在 `alula_host::phone`，这里只读它的状态，要做的事用 [`PhoneAction`] 交过去。

pub(crate) mod panel;

pub(crate) use alula_host::phone::*;

#[cfg(test)]
mod tests;

//! 远程控制：手机和平板（bitdan/alula-mobile）查看 Agent 会话、答审批、继续提问。
//!
//! 通信约定在 `protocol/README.md`，示例消息在 `protocol/examples/`，两个仓库的测试共用。

/// 支持的协议版本。
pub const PROTOCOL: u32 = 1;

#[cfg(test)]
mod tests;

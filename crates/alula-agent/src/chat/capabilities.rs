//! 界面按操作判断支持情况；由握手决定的选项另见 `SessionOptions`。
use super::Backend;

/// 不必启动进程就能确定的能力。
#[derive(Clone, Copy, Debug)]
pub enum Capability {
    /// 等到会话建立后才发送首条消息。
    WaitForReady,
    /// 能调用应用提供的工具。
    HostTools,
    /// 只读、不留记录的追问会话。
    ReadOnlySession,
    /// 把补充内容并入当前轮。
    Steer,
    /// 本轮结束或打断时撤走同步请求。
    TurnRequests,
    /// 支持执行和修改计划稿。
    Proposal,
    /// 模式菜单可显式恢复配置文件的设置。
    ConfiguredMode,
    /// 审查未提交的更改：Codex 有内置的，其余两家发一条提问。
    Review,
    /// 压缩上下文。
    Compact,
    /// 能把会话交出去，换另一个 Agent 继续。
    CarrySource,
    /// 能接过另一个 Agent 的会话，写成自己的新会话。
    CarryTarget,
    /// 从会话动态取得选项。
    SessionOptions,
    /// 会话的名字和归档能告诉 Agent，见 [`crate::sessions::change`]。
    SyncSession,
    /// 能从某条提问处分叉，只带走它之前的历史。
    ForkAtQuestion,
    /// 能从某条回答处分叉，带走它和它之前的历史。没有这一项的，靠下一条提问的编号。
    ForkAtAnswer,
    /// 能回退到某条提问之前；还要看会话（[`super::Event::CanRevert`]）。
    Revert,
    /// 有正式的办法永久删除一段会话，见 [`crate::sessions::delete`]。
    DeleteSession,
}

impl Backend {
    /// 是否提供这项能力。
    pub fn supports(self, capability: Capability) -> bool {
        use Capability::*;
        match capability {
            HostTools | ForkAtAnswer => self == Self::Claude,
            Steer | Review => true,
            WaitForReady | TurnRequests => matches!(self, Self::Codex | Self::Antigravity),
            // Claude 的 `claude rm` 保留对话，agy 的 ACP 没有删除，两家都只能从列表里移除。
            ConfiguredMode | DeleteSession | SyncSession | ForkAtQuestion | Revert => {
                self == Self::Codex
            }
            // Claude 的计划停在轮次中间等批准，走审批卡片。
            Proposal => matches!(self, Self::Codex | Self::Antigravity),
            Compact => true,
            CarryTarget => matches!(self, Self::Claude | Self::Codex),
            CarrySource => true,
            // Windows 上还需在建立追问会话前核实 Codex 已配置原生沙箱。
            ReadOnlySession => {
                self == Self::Claude
                    || (self == Self::Codex
                        && cfg!(any(windows, target_os = "linux", target_os = "macos")))
            }
            SessionOptions => self == Self::Antigravity,
        }
    }

    /// 用户配置和会话记录使用的键。
    pub fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }
}

//! 当前上下文的占用量。分类和明细只在 Agent 提供时才有。

use winc_config::Json;

/// 一次用量快照。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContextUsage {
    /// 已占用的 token 数。
    pub used: u64,
    /// 上下文窗口大小。
    pub max: Option<u64>,
    /// 已使用的百分比；窗口大小未知时为空。
    pub percent: Option<u8>,
    /// 触发自动压缩的 token 数；关闭或未知时为空。
    pub auto_compact_at: Option<u64>,
    /// 各类占用，延迟加载的排在最后。
    pub categories: Vec<Category>,
    /// 各组明细。
    pub details: Vec<Details>,
}

/// 一类上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    /// 名称由界面翻译。
    pub name: CategoryName,
    /// token 数。
    pub tokens: u64,
    /// 是否占用窗口。
    pub kind: Kind,
}

/// 分类名称。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CategoryName {
    /// 系统提示。
    SystemPrompt,
    /// 内置工具。
    SystemTools,
    /// MCP 工具。
    McpTools,
    /// MCP 服务器说明。
    McpInstructions,
    /// 自定义智能体。
    CustomAgents,
    /// 记忆文件。
    MemoryFiles,
    /// 技能。
    Skills,
    /// 消息。
    Messages,
    /// 自动压缩预留。
    Buffer,
    /// 剩余空间。
    Free,
    /// Agent 提供的其他名称。
    Other(String),
}

/// 这部分 token 怎么算进窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 已用。
    Used,
    /// 需要时才加载，不计入用量。
    Deferred,
    /// 预留。
    Buffer,
    /// 空闲。
    Free,
}

/// 可展开的一组明细。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    /// 对应的分类。
    pub name: CategoryName,
    /// 名称和 token 数，按用量从多到少。
    pub items: Vec<(String, u64)>,
}

pub(crate) fn count(json: &Json, key: &str) -> Option<u64> {
    let n = json.get(key)?.as_number()?;
    (n >= 0.0 && n.fract() == 0.0).then_some(n as u64)
}

impl ContextUsage {
    pub(crate) fn new(used: u64, max: Option<u64>) -> Self {
        let max = max.filter(|&n| n > 0);
        Self {
            used,
            max,
            percent: max.map(|n| (100.0 * used as f64 / n as f64).round().min(100.0) as u8),
            ..Self::default()
        }
    }

    pub(crate) fn codex(params: &Json) -> Option<Self> {
        let usage = params.get("tokenUsage")?;
        // total 是历次请求累计量，只有 last 反映当前占用。
        let used = count(usage.get("last")?, "totalTokens")?;
        Some(Self::new(used, count(usage, "modelContextWindow")))
    }
}

#[cfg(test)]
mod tests;

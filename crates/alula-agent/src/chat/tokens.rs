//! 一轮回答用掉的 token：每轮结束时在回答下面和用时写在一起。
//!
//! - Claude：`result` 消息的 `usage` 只算这一轮（`total_cost_usd` 才是整个会话累计的）；
//! - Codex：`thread/tokenUsage/updated` 的 `total` 是整个会话累计的，一轮的用量是结束时的累计
//!   减去这一轮第一次请求之前的累计（第一份通知的 `total - last`），续上的会话也对；
//! - ACP：提问答复里的 `usage`（还不是稳定的字段，没有时不显示）。

use winc_config::Json;

use super::context::count;

/// 一轮用掉的 token。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TurnUsage {
    /// 送进模型的，含命中缓存和写入缓存的：一轮里每次请求都算一遍。
    pub input: u64,
    /// 模型生成的，含思考。
    pub output: u64,
}

impl TurnUsage {
    /// 一个都没用（打断得早、出错时可能是这样），不用显示。
    pub fn is_empty(self) -> bool {
        self.input == 0 && self.output == 0
    }

    /// Anthropic 消息格式的 `usage`：`input_tokens` 只是没命中缓存的部分。
    pub(crate) fn anthropic(usage: &Json) -> Option<Self> {
        let n = |key: &str| count(usage, key).unwrap_or(0);
        let input = count(usage, "input_tokens")?
            + n("cache_creation_input_tokens")
            + n("cache_read_input_tokens");
        Some(Self {
            input,
            output: n("output_tokens"),
        })
    }

    /// Codex 的一份用量（`total` 或 `last`）：`inputTokens` 已经含命中缓存的。
    fn codex(breakdown: &Json) -> Option<Self> {
        Some(Self {
            input: count(breakdown, "inputTokens")?,
            output: count(breakdown, "outputTokens").unwrap_or(0),
        })
    }

    /// ACP 提问答复里的 `usage`。
    pub(crate) fn acp(usage: &Json) -> Option<Self> {
        Some(Self {
            input: count(usage, "inputTokens")?,
            output: count(usage, "outputTokens").unwrap_or(0),
        })
    }

    fn minus(self, before: Self) -> Self {
        Self {
            input: self.input.saturating_sub(before.input),
            output: self.output.saturating_sub(before.output),
        }
    }
}

/// Codex 一轮里的累计用量。
#[derive(Debug, Default)]
pub(crate) struct CodexTurn {
    /// 这一轮第一次请求之前的累计。
    before: Option<TurnUsage>,
    /// 最近一次通知的累计。
    now: Option<TurnUsage>,
}

impl CodexTurn {
    /// 一轮开始：忘掉上一轮的。
    pub(crate) fn start(&mut self) {
        *self = Self::default();
    }

    /// `thread/tokenUsage/updated` 的参数。
    pub(crate) fn update(&mut self, params: &Json) {
        let Some(usage) = params.get("tokenUsage") else {
            return;
        };
        let Some(total) = usage.get("total").and_then(TurnUsage::codex) else {
            return;
        };
        if self.before.is_none() {
            let last = (usage.get("last"))
                .and_then(TurnUsage::codex)
                .unwrap_or_default();
            self.before = Some(total.minus(last));
        }
        self.now = Some(total);
    }

    /// 一轮结束：这一轮的用量，没收到通知时为 `None`。
    pub(crate) fn finish(&mut self) -> Option<TurnUsage> {
        let turn = std::mem::take(self);
        Some(turn.now?.minus(turn.before?)).filter(|u| !u.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(text: &str) -> Json {
        Json::parse(text).unwrap()
    }

    #[test]
    fn claude_counts_cached_input() {
        let usage = json(
            r#"{"input_tokens":2,"cache_creation_input_tokens":2427,"cache_read_input_tokens":27226,"output_tokens":3}"#,
        );
        assert_eq!(
            TurnUsage::anthropic(&usage),
            Some(TurnUsage {
                input: 29_655,
                output: 3
            })
        );
        assert_eq!(TurnUsage::anthropic(&json("{}")), None);
    }

    #[test]
    fn codex_turn_is_the_growth_of_the_total() {
        let update = |total: u64, last: u64, out: u64| {
            json(&format!(
                r#"{{"tokenUsage":{{"total":{{"inputTokens":{total},"outputTokens":{out}}},"last":{{"inputTokens":{last},"outputTokens":5}}}}}}"#
            ))
        };
        let mut turn = CodexTurn::default();
        turn.start();
        // 续上的会话：之前已经累计了 1000。
        turn.update(&update(1_300, 300, 25));
        turn.update(&update(1_700, 400, 40));
        assert_eq!(
            turn.finish(),
            Some(TurnUsage {
                input: 700,
                output: 20
            })
        );
        // 没有通知的一轮不显示。
        turn.start();
        assert_eq!(turn.finish(), None);
    }
}

//! Antigravity 把接口的错误写成一段回答，再照常结束这一轮。开头还像错误时先留着不发，确定不是
//! 才放出去；一直到这一轮结束都没有别的内容，它就是出错的原因。

use crate::failure::ANTIGRAVITY;

/// 一条回答开头留着的文字。
#[derive(Default)]
pub(super) struct Held {
    text: String,
    /// 已经确定这一条不是错误。
    plain: bool,
}

impl Held {
    /// 又来了一段；返回现在能发出去的文字。
    pub(super) fn push(&mut self, value: &str) -> Option<String> {
        if self.plain {
            return Some(value.into());
        }
        self.text.push_str(value);
        // 实际的错误前面有一个换行。
        let text = self.text.trim_start();
        if (ANTIGRAVITY.iter()).any(|start| start.starts_with(text) || text.starts_with(start)) {
            return None;
        }
        self.plain = true;
        self.release()
    }

    /// 后面还有别的内容，不是出错结束的：把留着的文字放出去。
    pub(super) fn release(&mut self) -> Option<String> {
        Some(std::mem::take(&mut self.text)).filter(|text| !text.is_empty())
    }

    /// 这一轮结束：留着的是错误时取出它，去掉开头的标记。
    pub(super) fn error(&mut self) -> Option<String> {
        let text = self.text.trim_start();
        if !ANTIGRAVITY.iter().any(|start| text.starts_with(start)) {
            return None;
        }
        let text = std::mem::take(&mut self.text);
        Some(text.trim().trim_start_matches('⚠').trim().to_owned())
    }
}

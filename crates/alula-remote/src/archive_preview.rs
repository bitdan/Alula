//! 已归档对话的只读文本预览。

use crate::write::{Object, clip};

/// 按对话顺序排列；不含工具和思考内容。
#[derive(Clone, PartialEq, Eq)]
pub struct ArchivePreview {
    /// 每条的第一项表示是否来自用户，第二项为正文。
    pub messages: Vec<(bool, String)>,
    /// 来源已省略部分记录。
    pub more: bool,
}

impl std::fmt::Debug for ArchivePreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArchivePreview")
            .field("count", &self.messages.len())
            .finish_non_exhaustive()
    }
}

impl ArchivePreview {
    pub(crate) fn json(&self) -> String {
        let mut remaining = 64 * 1024;
        let mut more = self.more;
        let mut rows = Vec::new();
        for (user, text) in self.messages.iter().rev() {
            if text.trim().is_empty() {
                continue;
            }
            if rows.len() == 100 || remaining == 0 {
                more = true;
                break;
            }
            let part = clip(text, remaining);
            if !part.trim().is_empty() {
                rows.push(
                    Object::new()
                        .text("role", if *user { "user" } else { "agent" })
                        .text("text", part)
                        .done(),
                );
            }
            if part.len() < text.len() {
                more = true;
                break;
            }
            remaining -= part.len();
        }
        Object::new()
            .list("messages", rows.into_iter().rev())
            .flag("more", more)
            .done()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_keep_recent_messages_in_order() {
        let mut preview = ArchivePreview {
            messages: vec![
                (true, "old".into()),
                (false, " \n".into()),
                (false, "新".into()),
            ],
            more: false,
        };
        assert_eq!(
            preview.json(),
            r#"{"messages":[{"role":"user","text":"old"},{"role":"agent","text":"新"}],"more":false}"#
        );
        assert!(!format!("{preview:?}").contains("old"));
        preview.messages.extend(vec![(true, "x".into()); 99]);
        let json = preview.json();
        assert!(!json.contains("old"));
        assert!(json.contains("新"));
        assert!(json.contains(r#""more":true"#));
        preview.messages = vec![(true, "中".repeat(30_000)), (false, "ok".into())];
        let json = preview.json();
        assert_eq!(json.matches('中').count(), (65536 - 2) / 3);
        assert!(json.contains("ok"));
        assert!(json.contains(r#""more":true"#));
    }
}

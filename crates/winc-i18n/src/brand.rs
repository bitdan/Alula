//! 把语言包里的产品名换成本产品的名字。
//!
//! 语言包沿用上游的写法（`Winc`、命令 `winc`），解析前统一替换：文案不必逐条改写，合并上游时也
//! 不会处处冲突。需要提到上游本身的文案用参数代入名字，参数不受替换影响。

use std::borrow::Cow;

use winc_version::product::{COMMAND, NAME, UPSTREAM_DIR, UPSTREAM_NAME};

/// 返回替换了产品名的语言包 `source`。
pub(crate) fn apply(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        out.push_str(&line_of(line));
    }
    out
}

/// 替换一行中的产品名；命令用法中命令开头的行，把说明一列移回原来的位置。
fn line_of(line: &str) -> Cow<'_, str> {
    if !line.contains(UPSTREAM_NAME) && !line.contains(UPSTREAM_DIR) {
        return Cow::Borrowed(line);
    }
    let text = words(&line.replace(UPSTREAM_NAME, NAME));
    let wider = COMMAND.len().saturating_sub(UPSTREAM_DIR.len());
    let indent = text.len() - text.trim_start().len();
    if line.trim_start().starts_with(UPSTREAM_DIR)
        && let Some(gap) = text[indent..].find(&" ".repeat(wider + 2))
    {
        let at = indent + gap;
        return Cow::Owned(format!("{}{}", &text[..at], &text[at + wider..]));
    }
    Cow::Owned(text)
}

/// 把单独成词的命令名 `winc` 换成本产品的命令名。
///
/// 消息 id 和参数名（`…-requires-winc`、`$winc`）、`.winc` 目录、`winc-plugin` 标签、`winc:run`
/// 图标都不是命令，原样保留；链接的前缀 `winc://` 要换。
fn words(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(UPSTREAM_DIR) {
        let (before, after) = (&rest[..at], &rest[at + UPSTREAM_DIR.len()..]);
        out.push_str(before);
        let part = |c: char| c.is_ascii_alphanumeric() || "-_.$/".contains(c);
        let starts = !before.ends_with(part);
        let ends = !after.starts_with(|c: char| c.is_ascii_alphanumeric() || "-_.".contains(c))
            && (!after.starts_with(':') || after.starts_with("://"));
        out.push_str(if starts && ends {
            COMMAND
        } else {
            UPSTREAM_DIR
        });
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 界面文字和命令换名，标识、目录和图标不变。
    #[test]
    fn names_and_commands_change_but_identifiers_stay() {
        let same = |text: &str| assert_eq!(apply(text), text);
        assert_eq!(apply("a = 重启 Winc 后生效\n"), "a = 重启 Alula 后生效\n");
        assert_eq!(apply("a = 安装 winc 命令…"), "a = 安装 alula 命令…");
        assert_eq!(
            apply("a = 应为 winc://file/ 加"),
            "a = 应为 alula://file/ 加"
        );
        assert_eq!(apply("a = \"winc -w\"）"), "a = \"alula -w\"）");
        same("a = 来自 .winc/run.json，~/.winc-server");
        same("a = 例如 \"winc:run\"，标签 winc-plugin");
        same("settings-theme-name-winc-day = 晴昼");
        assert_eq!(
            apply("settings-plugin-requires-winc = 需要 Winc { $winc }"),
            "settings-plugin-requires-winc = 需要 Alula { $winc }"
        );
    }

    /// 用法说明中各行的说明仍对齐在同一列。
    #[test]
    fn usage_columns_stay_aligned() {
        assert_eq!(
            apply("      winc .                打开当前目录\n"),
            "      alula .               打开当前目录\n"
        );
    }
}

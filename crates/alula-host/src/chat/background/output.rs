//! 后台任务输出的末尾：从文件里读，或者从送来的内容里取，整理成能直接显示的文字。

#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：输出文件由本机的 Agent 写在本机"
)]

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// 最多读文件末尾这么多字节。
const BYTES: u64 = 64 * 1024;
/// 最多留这么多行。
const LINES: usize = 200;
/// 最多留这么多字符：一行可能很长。
const CHARS: usize = 20_000;

/// 输出的末尾。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tail {
    /// 文字，没有控制字符。
    pub text: String,
    /// 前面还有，没有留下。
    pub cut: bool,
}

impl Tail {
    /// 整理 `raw`；`cut` 是它前面已经去掉过一截。
    pub(super) fn new(raw: &str, cut: bool) -> Self {
        let clean = plain(raw);
        let lines: Vec<&str> = clean.trim_end().lines().map(last_state).collect();
        let from = lines.len().saturating_sub(LINES);
        let text = lines[from..].join("\n");
        let start = (text.char_indices().rev().nth(CHARS)).map(|(at, c)| at + c.len_utf8());
        Self {
            cut: cut || from > 0 || start.is_some() || raw.len() as u64 >= BYTES,
            text: start.map_or_else(|| text.clone(), |at| text[at..].to_owned()),
        }
    }
}

/// 进度条用回车重写同一行：只留最后写的样子。
fn last_state(line: &str) -> &str {
    let line = line.trim_end_matches('\r');
    line.rsplit('\r').next().unwrap_or(line)
}

/// 去掉颜色、光标移动等转义序列和别的控制字符。
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                Some(']') => {
                    // 到响铃或 `ESC \` 为止。
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\n' | '\r' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// 送来的内容只留末尾。
pub(super) fn keep_end(raw: &mut String) {
    let limit = BYTES as usize;
    // 多攒一倍再去掉，免得每来一段都搬一次。
    if raw.len() > 2 * limit {
        let at = (raw.len() - limit..raw.len()).find(|&at| raw.is_char_boundary(at));
        raw.drain(..at.unwrap_or(0));
    }
}

/// 读 `path` 的末尾，不管它有多大。只在后台线程上调用。
pub(super) fn read(path: &Path) -> io::Result<Tail> {
    // 先看是不是普通文件：打开管道、设备会一直等。
    if !std::fs::metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let from = len.saturating_sub(BYTES);
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(BYTES).read_to_end(&mut bytes)?;
    let mut part = &bytes[..];
    // 从半行、半个字开始的那一行不要。
    if from > 0
        && let Some(at) = part.iter().position(|b| *b == b'\n')
    {
        part = &part[at + 1..];
    }
    Ok(Tail::new(&String::from_utf8_lossy(part), from > 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_end_of_a_big_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b1.output");
        std::fs::write(&path, "一\n二\n").unwrap();
        let tail = Tail {
            text: "一\n二".into(),
            cut: false,
        };
        assert_eq!(read(&path).unwrap(), tail);

        let big: String = (0..200_000).map(|i| format!("第 {i} 行\n")).collect();
        std::fs::write(&path, big).unwrap();
        let tail = read(&path).unwrap();
        assert!(tail.cut && tail.text.ends_with("第 199999 行"));
        assert_eq!(tail.text.lines().count(), LINES);
        assert!(!tail.text.contains('\u{fffd}'));

        assert!(read(&dir.path().join("none")).is_err());
        assert!(read(dir.path()).is_err(), "不是文件");
    }

    #[test]
    fn colours_and_rewritten_lines_do_not_show() {
        let raw = "\u{1b}[32mok\u{1b}[0m\r\n 10%\r 50%\r100%\n\u{1b}]0;title\u{7}end\u{8}\n\n";
        assert_eq!(Tail::new(raw, false).text, "ok\n100%\nend");
    }

    #[test]
    fn one_endless_line_is_cut_too() {
        let tail = Tail::new(&format!("头{}", "x".repeat(CHARS)), false);
        assert!(tail.cut && tail.text.chars().count() == CHARS && !tail.text.contains('头'));
        let mut raw = "字".repeat(BYTES as usize);
        keep_end(&mut raw);
        assert!(raw.len() <= BYTES as usize && raw.starts_with('字'));
    }
}

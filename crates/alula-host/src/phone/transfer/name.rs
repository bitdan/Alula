//! 别处来的文件名变成能放心用的：只剩一个普通的名字，指不到接收文件夹外面，也不是设备。
//!
//! 各个系统用同一套规则：收下的文件可能再拷到 Windows 上。

use crate::inside::is_device;
use crate::pulls::handoff::hidden;

/// 名字最长这么多字节，给编号留了地方。文件系统的上限是 255。
const LONGEST: usize = 200;
/// 扩展名不超过这么多字节时，截短名字也留着它。
const EXTENSION: usize = 20;
/// 放没收完的文件的目录，也不能用作文件名。
pub(super) const PENDING: &str = ".pending";

/// 能用的名字。
pub(super) fn clean(given: &str) -> String {
    let blank = |c: char| c == '.' || c.is_whitespace();
    let last = (given.rsplit(['/', '\\']))
        .find(|part| !part.trim_matches(blank).is_empty())
        .unwrap_or_default();
    let last = match last.as_bytes() {
        [drive, b':', ..] if drive.is_ascii_alphabetic() => &last[2..],
        _ => last,
    };
    let name: String = (shown(last).chars())
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c => c,
        })
        .collect();
    let name = clip(name.trim_start()).trim_end_matches(blank).to_owned();
    if name.is_empty() {
        return "file".to_owned();
    }
    let taken = [PENDING, "desktop.ini"];
    match is_device(&name) || taken.iter().any(|one| name.eq_ignore_ascii_case(one)) {
        true => format!("_{name}"),
        false => name,
    }
}

/// 去掉看不见的字符，其中有改变文字方向的。
pub(super) fn shown(name: &str) -> String {
    let seen = |c: &char| !c.is_control() && !hidden(*c);
    name.chars().filter(seen).collect()
}

/// 名字和扩展名，扩展名带着点。
fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

fn clip(name: &str) -> String {
    if name.len() <= LONGEST {
        return name.to_owned();
    }
    let (stem, extension) = match split(name) {
        (_, long) if long.len() > EXTENSION => (name, ""),
        parts => parts,
    };
    let mut end = stem.len().min(LONGEST - extension.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", stem[..end].trim_end())
}

/// 已经有同名的时的第 `n` 个名字；0 是原来的。
pub(super) fn numbered(name: &str, n: usize) -> String {
    if n == 0 {
        return name.to_owned();
    }
    let (stem, extension) = split(name);
    format!("{stem} ({n}){extension}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_name_is_left() {
        for (given, name) in [
            ("报价 单.pdf", "报价 单.pdf"),
            ("../../etc/passwd", "passwd"),
            (r"..\..\Windows\win.ini", "win.ini"),
            (r"C:\Windows\win.ini", "win.ini"),
            ("C:evil.exe", "evil.exe"),
            (r"\\server\share\a.txt", "a.txt"),
            (r"\\?\C:\a.txt", "a.txt"),
            (r"\\.\pipe\x", "x"),
            ("a.txt:evil.exe", "a.txt_evil.exe"),
            ("a.txt::$DATA", "a.txt__$DATA"),
            ("会议 10:30.m4a", "会议 10_30.m4a"),
            ("a<b>|?*\".txt", "a_b_____.txt"),
            ("NUL", "_NUL"),
            ("con.txt", "_con.txt"),
            ("COM1 .log", "_COM1 .log"),
            ("LPT¹", "_LPT¹"),
            ("CONIN$", "_CONIN$"),
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            ("a\0b\r\n\tc.txt", "abc.txt"),
            ("evil.exe. . .", "evil.exe"),
            ("  a.txt", "a.txt"),
            ("photos/", "photos"),
            ("photos/..", "photos"),
            ("..", "file"),
            (".", "file"),
            ("", "file"),
            ("/", "file"),
            ("\u{200b}", "file"),
            ("C:", "file"),
            (".pending", "_.pending"),
            (".PENDING", "_.PENDING"),
            ("Desktop.ini", "_Desktop.ini"),
            (".bashrc", ".bashrc"),
        ] {
            assert_eq!(clean(given), name, "{given:?}");
        }
    }

    #[test]
    fn long_names_keep_their_extension_and_whole_characters() {
        let long = clean(&format!("{}.tar.gz", "字".repeat(300)));
        assert!(long.len() <= LONGEST && long.ends_with(".gz") && long.starts_with('字'));
        let odd = clean(&format!("a.{}", "x".repeat(400)));
        assert_eq!(odd.len(), LONGEST);
        // 截完以后末尾也不能是点或空格。
        let blank = clean(&format!("{}{}", "a".repeat(LONGEST - 1), "  b".repeat(9)));
        assert_eq!(blank, "a".repeat(LONGEST - 1));
    }

    #[test]
    fn the_same_name_gets_a_number() {
        assert_eq!(numbered("a.txt", 0), "a.txt");
        assert_eq!(numbered("a.txt", 2), "a (2).txt");
        assert_eq!(numbered(".bashrc", 1), ".bashrc (1)");
        assert_eq!(numbered("photos", 1), "photos (1)");
    }
}

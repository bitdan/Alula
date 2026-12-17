//! 对话里能点的引用：`src/a.rs`、`src/a.rs:12`、`src/a.rs:12-30`，以及 Markdown 链接。
//!
//! 排版时只认写法（[`parse_file`]、[`words`]），把可能的引用记在文字上；真的存在、又在会话目录之内的
//! 才画成链接、点得动。查文件在后台做，每个写法只查一次，结果记在 [`Refs`]：这一轮改过文件或结束
//! 以后，原来不存在的再查一遍。

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use cpui_render::Rect;

use crate::app::App;

/// 写法最长多少字节：再长的不是路径。
const PATH_LIMIT: usize = 300;
/// 记住的查询结果最多这么多条，满了重新来过。
const KNOWN_LIMIT: usize = 4_000;

/// 引用指向哪里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reference {
    /// 网址，交给系统打开。
    Url(String),
    /// 文件，`lines` 是首末行（从 1 起）；路径照原文，可能并不存在。
    File {
        path: String,
        lines: Option<(usize, usize)>,
    },
}

/// 上一帧画出来的一处引用。
pub(crate) type SeenRef = (Rect, Arc<Reference>);

/// 一批查完的结果：写法 → 文件；不能打开的为 `None`。
type Found = Vec<(String, Option<PathBuf>)>;

/// 查过的文件引用。
#[derive(Debug, Default)]
pub(crate) struct Refs {
    /// 在哪个目录里查的：会话换了目录（工作树）就不作数了。
    dir: PathBuf,
    known: HashMap<String, Option<PathBuf>>,
    /// 后台正在查的一批。
    checking: Option<Receiver<Found>>,
}

impl Refs {
    /// 点得动：网址，或查到了的文件。
    pub(crate) fn opens(&self, reference: &Reference) -> bool {
        match reference {
            Reference::Url(_) => true,
            Reference::File { path, .. } => self.file(path).is_some(),
        }
    }

    fn file(&self, path: &str) -> Option<&Path> {
        self.known.get(path)?.as_deref()
    }

    /// 原来不存在的可能有了：忘掉它们，画到时再查。
    pub(super) fn forget_missing(&mut self) {
        self.known.retain(|_, found| found.is_some());
    }
}

/// 把 `text` 整个当作文件引用解析；写法不像路径时为 `None`。
pub(crate) fn parse_file(text: &str) -> Option<Reference> {
    let text = text.trim();
    if text.is_empty() || text.len() > PATH_LIMIT || text.contains("://") {
        return None;
    }
    let (path, lines) = split_lines(text);
    // 盘符以外的冒号、通配符、括号都不是路径，多半是代码。
    let body = match path.as_bytes() {
        [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic() => &path[2..],
        _ => path,
    };
    let odd =
        |c: char| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|' | '`');
    if body.is_empty() || body.contains(odd) || body.starts_with('-') {
        return None;
    }
    let name = body.rsplit(['/', '\\']).next().unwrap_or_default();
    // 扩展名里要有字母：`1.5`、`v2.0` 不是文件。
    let extension = (name.rsplit_once('.'))
        .is_some_and(|(_, ext)| ext.chars().any(char::is_alphabetic) && ext.len() <= 16);
    let nested = body.len() > name.len() && !name.is_empty();
    (extension || nested || lines.is_some() && !name.is_empty()).then(|| Reference::File {
        path: path.to_owned(),
        lines,
    })
}

/// 拆下末尾的行号：`:12`、`:12-30`、`:12:5`（行、列）、`#L12`、`#L12-L30`。
fn split_lines(text: &str) -> (&str, Option<(usize, usize)>) {
    if let Some((path, tail)) = text.rsplit_once("#L")
        && let Some(lines) = line_range(tail)
    {
        return (path, Some(lines));
    }
    let Some((head, tail)) = text.rsplit_once(':') else {
        return (text, None);
    };
    let Some(lines) = line_range(tail) else {
        return (text, None);
    };
    // `a.rs:12:5`：前面还有一个数时，后面的是列。
    if let Some((path, line)) = head.rsplit_once(':')
        && let Some(line) = number(line)
    {
        return (path, Some((line, line)));
    }
    (head, Some(lines))
}

fn number(text: &str) -> Option<usize> {
    let digits = !text.is_empty() && text.len() <= 8 && text.bytes().all(|b| b.is_ascii_digit());
    digits
        .then(|| text.parse().ok())
        .flatten()
        .filter(|n| *n > 0)
}

fn line_range(text: &str) -> Option<(usize, usize)> {
    match text.split_once(['-', '–']) {
        Some((a, b)) => {
            let (a, b) = (number(a)?, number(b.strip_prefix('L').unwrap_or(b))?);
            Some((a.min(b), a.max(b)))
        }
        None => number(text).map(|n| (n, n)),
    }
}

/// Markdown 链接的地址指向哪里。
pub(crate) fn parse_link(url: &str) -> Option<Reference> {
    let url = url.trim().trim_matches(['<', '>']);
    if crate::system::openable_url(url) {
        return Some(Reference::Url(url.to_owned()));
    }
    let path = crate::app::preview::markdown::percent_decode(url);
    parse_file(path.strip_prefix("./").unwrap_or(&path))
}

/// 把正文切成一段段，像引用的词带上它指向哪里。各段连起来就是原文。
pub(crate) fn words(text: &str) -> Vec<(&str, Option<Reference>)> {
    let mut out = Vec::new();
    // 还没送出去的普通文字从哪里开始。
    let mut plain = 0;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        if !word_char(c) {
            at += c.len_utf8();
            continue;
        }
        let len = text[at..]
            .find(|c| !word_char(c))
            .unwrap_or(text.len() - at);
        let word = &text[at..at + len];
        let start = at + word.len() - word.trim_start_matches(['(', '[', '{', '\'', '"']).len();
        let end = at
            + word
                .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"'])
                .len();
        at += len;
        if start >= end {
            continue;
        }
        let word = &text[start..end];
        let found = if word.starts_with("http://") || word.starts_with("https://") {
            Some(Reference::Url(word.to_owned()))
        } else {
            parse_file(word)
        };
        if let Some(found) = found {
            if plain < start {
                out.push((&text[plain..start], None));
            }
            out.push((word, Some(found)));
            plain = end;
        }
    }
    if plain < text.len() {
        out.push((&text[plain..], None));
    }
    out
}

/// 正文里一个引用能包含的字：中文和全角标点把词隔开（`见 a.rs，然后`）。
fn word_char(c: char) -> bool {
    !c.is_whitespace() && (c.is_ascii() || c == '–')
}

/// 会话目录 `dir` 里的文件 `path`；不存在、不是文件、在目录之外时为 `None`。
///
/// 先只按写法判断是否在目录之内，再去碰磁盘：回答里的 `\\server\share` 不能让本机去连它。
fn resolve(dir: &Path, path: &str) -> Option<PathBuf> {
    if winc_backend::is_remote(dir) {
        return None;
    }
    let dir = lexical(dir)?;
    let full = lexical(&dir.join(path))?;
    let inside = within(&full, &dir) && winc_backend::fs::is_file(&full);
    if !inside {
        return None;
    }
    // 符号链接不能指到目录外面去。
    let real = |p: &Path| winc_config::files::canonicalize(p).ok();
    within(&real(&full)?, &real(&dir)?).then_some(full)
}

/// 去掉 `.` 和 `..`，不访问磁盘；退到根以上时为 `None`。
fn lexical(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    return None;
                }
                out.pop();
            }
            part => out.push(part),
        }
    }
    Some(out)
}

/// `path` 在目录 `dir` 里；Windows 上不分大小写。
fn within(path: &Path, dir: &Path) -> bool {
    let mut parts = path.components();
    dir.components().all(|want| {
        parts.next().is_some_and(|got| {
            got == want
                || cfg!(windows)
                    && got.as_os_str().to_string_lossy().to_lowercase()
                        == want.as_os_str().to_string_lossy().to_lowercase()
        })
    }) && parts.next().is_some()
}

impl App {
    /// 每帧绘制前：取走后台查到的结果。
    pub(super) fn poll_agent_refs(&mut self) {
        let refs = &mut self.agent.view.refs;
        let Some(checking) = &refs.checking else {
            return;
        };
        match checking.try_recv() {
            Ok(found) => {
                refs.known.extend(found);
                refs.checking = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => refs.checking = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    /// 绘制之后：画出来的引用里还没查过的文件，交给后台查。
    pub(crate) fn check_agent_refs(&mut self) {
        let dir = self.agent.chat.dir.clone();
        let view = &mut self.agent.view;
        if view.refs.dir != dir {
            view.refs = Refs {
                dir: dir.clone(),
                ..Refs::default()
            };
        }
        if view.refs.checking.is_some() || dir.as_os_str().is_empty() {
            return;
        }
        if view.refs.known.len() > KNOWN_LIMIT {
            view.refs.known.clear();
        }
        let mut wanted: Vec<String> = (view.seen_refs.iter())
            .filter_map(|(_, reference)| match &**reference {
                Reference::File { path, .. } if !view.refs.known.contains_key(path) => {
                    Some(path.clone())
                }
                _ => None,
            })
            .collect();
        wanted.sort();
        wanted.dedup();
        if wanted.is_empty() {
            return;
        }
        let find = move || -> Found {
            (wanted.into_iter())
                .map(|path| {
                    let found = resolve(&dir, &path);
                    (path, found)
                })
                .collect()
        };
        // 测试里没有事件循环，当场查。
        let Some(proxy) = self.link.proxy.clone() else {
            let found = find();
            self.agent.view.refs.known.extend(found);
            return;
        };
        let wake = crate::app::agent::tasks::wake_session(proxy, self.agent.chat.id);
        let (sender, receiver) = mpsc::channel();
        self.agent.view.refs.checking = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(find());
            wake();
        });
    }

    /// 鼠标下点得动的引用。
    pub(in crate::app) fn agent_ref_at(&self, x: f32, y: f32) -> Option<&Reference> {
        let view = &self.agent.view;
        if view.menu.is_some()
            || !self.agent_chat_shown()
            || !view.transcript.contains(x, y)
            || self.agent_chat_hit(x, y).is_some()
        {
            return None;
        }
        (view.seen_refs.iter())
            .find(|(rect, reference)| rect.contains(x, y) && view.refs.opens(reference))
            .map(|(_, reference)| &**reference)
    }

    /// 在对话的字上松开左键：没有拖选时打开鼠标下的引用。
    pub(in crate::app) fn release_agent_text(&mut self) {
        let (x, y) = self.pointer.mouse;
        let still = self.agent.view.sel.is_some_and(|(a, b)| a == b);
        if still && let Some(reference) = self.agent_ref_at(x, y).cloned() {
            self.open_agent_ref(&reference);
        }
    }

    fn open_agent_ref(&mut self, reference: &Reference) {
        let (path, lines) = match reference {
            Reference::Url(url) => return self.open_link(url),
            Reference::File { path, lines } => (path, *lines),
        };
        let Some(file) = self.agent.view.refs.file(path).map(Path::to_path_buf) else {
            return;
        };
        self.open_path_then(&file, move |app| {
            if let Some(lines) = lines {
                app.select_agent_lines(lines);
            }
        });
    }

    /// 在当前文件里选中第 `first` 到 `last` 行（从 1 起），只有一行时只把光标放过去；文件没有那么长
    /// 时停在最后一行。
    pub(super) fn select_agent_lines(&mut self, (first, last): (usize, usize)) {
        let Some(rope) = self.editor.active().and_then(|d| d.text().rope()) else {
            return;
        };
        let end = rope.len_lines().saturating_sub(1);
        let (from, to) = ((first - 1).min(end), (last - 1).min(end));
        let len = if from == to {
            0
        } else {
            let start = rope.line_to_char(from);
            let line = rope.line(to);
            let text = line.chars().take_while(|c| !matches!(c, '\n' | '\r'));
            rope.line_to_char(to) + text.count() - start
        };
        self.jump_to(from, 0, len);
    }
}

#[cfg(test)]
mod tests;

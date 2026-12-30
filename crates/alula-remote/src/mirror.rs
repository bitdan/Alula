//! 对话的副本（约定第 8 节）：和调用方给的比较，算出哪些条目变了、每个连接还差什么。
//!
//! 每次比较只看各条目的 [`Conversation::stamp`]，变了的才读内容；流式回答只复制新增的部分。副本里
//! 存的是截断后的，全文要用时再向调用方要。

mod history;
pub(crate) mod journal;
mod resume;
mod stream;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::limits::{
    ENTRIES_PER_MESSAGE, ENTRY_DETAIL, ENTRY_TEXT, FULL_TEXT, LINE, MESSAGE_BUDGET,
};
use crate::media::EntryImage;
use crate::message::Since;
use crate::write::{Object, clip, clip_line, clip_quoted, if_so, quoted_len};

/// 每个连接最多记着这么多个还在增长的条目，好只发新增的部分。
const GROWING: usize = 8;
/// 条目里除了长文字以外的，写成 JSON 大约这么多字节。
const ENTRY_OVERHEAD: usize = 512;
/// 条目里的一张图片写成 JSON 大约这么多字节。
const IMAGE_OVERHEAD: usize = 160;

/// 一段对话现在的样子，由调用方实现，通常只是借用界面里的会话。
pub trait Conversation {
    /// 有多少个条目。
    fn len(&self) -> usize;

    /// 一个条目也没有。
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 第 `at` 个条目的版本。
    ///
    /// 新增条目或内容变了时，要换成这段会话里从来没用过的、更大的数。每次比较都会把所有条目问一遍，
    /// 所以要快。
    fn stamp(&self, at: usize) -> u64;

    /// 第 `at` 个条目，不用截断。只有版本变了，或 App 要看全文时才会问。
    fn entry(&self, at: usize) -> Entry<'_>;
}

/// 对话里的一个条目。
#[derive(Clone, PartialEq, Eq)]
pub struct Entry<'a> {
    /// 哪一种。
    pub kind: EntryKind,
    /// 文字。
    pub text: Cow<'a, str>,
    /// 从 App 发来的提问，是 [`crate::Call::Send`] 里的 `sent`。
    pub sent: Option<Cow<'a, str>>,
    /// 工具块。
    pub tool: Option<Tool<'a>>,
    /// 这一轮用的时间，毫秒；只在一轮的最后一条上有。
    pub took: Option<u64>,
    /// 这一轮用掉的 token：输入、输出。
    pub tokens: Option<(u64, u64)>,
    /// 是一轮的最后一段回答：答完的时间，Unix 毫秒，不知道时是 0。
    pub ended: Option<u64>,
    /// 是能退到它之前的提问，见 [`crate::Finish::Revert`]。
    pub revert: bool,
    /// 提问带的图片。
    pub images: Vec<EntryImage>,
}

/// 工具块。
#[derive(Clone, PartialEq, Eq)]
pub struct Tool<'a> {
    /// 标题。
    pub title: Cow<'a, str>,
    /// 结果的一行说明。
    pub result: Cow<'a, str>,
    /// 做得怎么样。
    pub state: ToolState,
    /// 点开看到的内容。
    pub detail: Cow<'a, str>,
    /// `detail` 是什么。
    pub format: Format,
    /// 改的是哪个文件，能用 [`crate::Call::File`] 看；不是改文件的，或者看不了时为 `None`。
    pub file: Option<Cow<'a, str>>,
}

/// 内容是对话，`Debug` 只显示种类。
impl std::fmt::Debug for Entry<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Entry")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// 内容是对话，`Debug` 只显示状态。
impl std::fmt::Debug for Tool<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tool")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// 条目的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// 用户的提问。
    User,
    /// Agent 的回答。
    Agent,
    /// 计划。
    Plan,
    /// 过程说明。
    Note,
    /// 工具块。
    Tool,
    /// 出错。
    Error,
}

impl EntryKind {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            EntryKind::User => "user",
            EntryKind::Agent => "agent",
            EntryKind::Plan => "plan",
            EntryKind::Note => "note",
            EntryKind::Tool => "tool",
            EntryKind::Error => "error",
        }
    }
}

/// 工具做得怎么样。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    /// 正在做。
    Running,
    /// 做完了。
    Ok,
    /// 没成功。
    Failed,
}

impl ToolState {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            ToolState::Running => "running",
            ToolState::Ok => "ok",
            ToolState::Failed => "failed",
        }
    }
}

/// 工具块的内容是什么。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// 输出。
    Output,
    /// 差异。
    Diff,
    /// 思考过程。
    Thinking,
}

impl Format {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            Format::Output => "output",
            Format::Diff => "diff",
            Format::Thinking => "thinking",
        }
    }
}

/// 截断后的一段文字。
#[derive(Clone, Default, PartialEq, Eq)]
struct Clipped {
    text: String,
    /// 原来的字节数。
    whole: usize,
}

impl Clipped {
    fn new(text: &str, limit: usize) -> Self {
        Self {
            text: clip(text, limit).to_owned(),
            whole: text.len(),
        }
    }

    fn cut(&self) -> Option<u64> {
        (self.text.len() < self.whole).then_some(self.whole as u64)
    }

    /// `text` 是不是只在这一段后面加了东西。被截断的部分有没有变看不出来，也不影响显示。
    fn grows_to(&self, text: &str) -> bool {
        text.len() >= self.whole && text.as_bytes().starts_with(self.text.as_bytes())
    }

    /// 换成 `text`，只复制新增的部分；返回写成 JSON 多了几个字节。
    fn grow(&mut self, text: &str, limit: usize) -> usize {
        let shown = clip(text, limit);
        let more = shown.get(self.text.len()..).unwrap_or_default();
        self.text.push_str(more);
        self.whole = text.len();
        quoted_len(more)
    }
}

/// 存着的条目：截断后的。
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    kind: EntryKind,
    text: Clipped,
    sent: Option<String>,
    tool: Option<ShownTool>,
    took: Option<u64>,
    tokens: Option<(u64, u64)>,
    ended: Option<u64>,
    revert: bool,
    images: Vec<EntryImage>,
    /// 写成 JSON 大约多少字节。
    weight: usize,
}

#[derive(Clone, PartialEq, Eq)]
struct ShownTool {
    title: String,
    result: String,
    state: ToolState,
    detail: Clipped,
    format: Format,
    file: Option<String>,
}

impl Shown {
    fn new(entry: &Entry<'_>) -> Self {
        let text = Clipped::new(&entry.text, ENTRY_TEXT);
        let tool = entry.tool.as_ref().map(|tool| ShownTool {
            title: clip_line(&tool.title, LINE).into_owned(),
            result: clip_line(&tool.result, LINE).into_owned(),
            state: tool.state,
            detail: Clipped::new(&tool.detail, ENTRY_DETAIL),
            format: tool.format,
            file: tool.file.as_deref().map(str::to_owned),
        });
        let tool_weight = tool.as_ref().map_or(0, |tool| {
            quoted_len(&tool.title) + quoted_len(&tool.result) + quoted_len(&tool.detail.text)
        });
        Self {
            weight: ENTRY_OVERHEAD
                + quoted_len(&text.text)
                + tool_weight
                + entry.images.len() * IMAGE_OVERHEAD,
            kind: entry.kind,
            text,
            sent: entry.sent.as_deref().map(str::to_owned),
            tool,
            took: entry.took,
            tokens: entry.tokens,
            ended: entry.ended,
            revert: entry.revert,
            images: entry.images.clone(),
        }
    }

    /// `entry` 是不是只在 `text` 或 `tool.detail` 后面加了东西。
    fn grows_to(&self, entry: &Entry<'_>) -> bool {
        let tool = match (&self.tool, &entry.tool) {
            (None, None) => true,
            (Some(old), Some(new)) => {
                old.title == clip_line(&new.title, LINE)
                    && old.result == clip_line(&new.result, LINE)
                    && (old.state, old.format) == (new.state, new.format)
                    && old.file.as_deref() == new.file.as_deref()
                    && old.detail.grows_to(&new.detail)
            }
            _ => false,
        };
        tool && self.kind == entry.kind
            && self.sent.as_deref() == entry.sent.as_deref()
            && (self.took, self.tokens, self.ended) == (entry.took, entry.tokens, entry.ended)
            && self.revert == entry.revert
            && self.images == entry.images
            && self.text.grows_to(&entry.text)
    }

    fn grow(&mut self, entry: &Entry<'_>) {
        self.weight += self.text.grow(&entry.text, ENTRY_TEXT);
        if let (Some(old), Some(new)) = (&mut self.tool, &entry.tool) {
            self.weight += old.detail.grow(&new.detail, ENTRY_DETAIL);
        }
    }

    fn detail(&self) -> Option<&Clipped> {
        self.tool.as_ref().map(|tool| &tool.detail)
    }
}

/// 工具块写成 JSON 要的。
struct WrittenTool<'a> {
    title: &'a str,
    result: &'a str,
    state: ToolState,
    detail: (&'a str, Option<u64>),
    format: Format,
    file: Option<&'a str>,
}

/// 一个条目写成 JSON 要的。文字后面的数是截断以前的字节数。
struct Written<'a> {
    at: usize,
    rev: u64,
    kind: EntryKind,
    text: (&'a str, Option<u64>),
    sent: Option<&'a str>,
    tool: Option<WrittenTool<'a>>,
    took: Option<u64>,
    tokens: Option<(u64, u64)>,
    ended: Option<u64>,
    revert: bool,
    images: &'a [EntryImage],
}

impl Written<'_> {
    fn json(self) -> String {
        let tool = self.tool.map(|tool| {
            Object::new()
                .text("title", tool.title)
                .text("result", tool.result)
                .text("state", tool.state.name())
                .text("detail", tool.detail.0)
                .text("format", tool.format.name())
                .maybe_text("file", tool.file)
                .maybe_number("cut", tool.detail.1)
                .done()
        });
        let out = Object::new()
            .text("id", &entry_id(self.at))
            .number("at", self.at as u64)
            .number("rev", self.rev)
            .text("kind", self.kind.name())
            .text("text", self.text.0)
            .maybe_number("cut", self.text.1)
            .maybe_text("sent", self.sent);
        let out = match self.images {
            [] => out,
            images => out.list("images", images.iter().map(EntryImage::json)),
        };
        let out = match tool {
            Some(tool) => out.raw("tool", &tool),
            None => out,
        };
        let out = if_so(out, "revert", self.revert);
        let out = (out.maybe_number("took", self.took)).maybe_number("ended", self.ended);
        match self.tokens {
            Some((input, output)) => {
                let tokens = Object::new()
                    .number("input", input)
                    .number("output", output);
                out.raw("tokens", &tokens.done())
            }
            None => out,
        }
        .done()
    }
}

/// 条目的编号就是它在这一串里的位置。
fn entry_id(at: usize) -> String {
    format!("e{at}")
}

/// 编号对应的位置。
pub(crate) fn entry_at(id: &str) -> Option<usize> {
    let at = id.strip_prefix('e')?.parse().ok()?;
    (entry_id(at) == id).then_some(at)
}

/// 一次要送出的一个条目。
pub(crate) struct Item {
    at: usize,
    rev: u64,
    shown: Arc<Shown>,
}

impl Item {
    pub(crate) fn json(&self) -> String {
        let shown = &*self.shown;
        Written {
            at: self.at,
            rev: self.rev,
            kind: shown.kind,
            text: (&shown.text.text, shown.text.cut()),
            sent: shown.sent.as_deref(),
            tool: shown.tool.as_ref().map(|tool| WrittenTool {
                title: &tool.title,
                result: &tool.result,
                state: tool.state,
                detail: (&tool.detail.text, tool.detail.cut()),
                format: tool.format,
                file: tool.file.as_deref(),
            }),
            took: shown.took,
            tokens: shown.tokens,
            ended: shown.ended,
            revert: shown.revert,
            images: &shown.images,
        }
        .json()
    }
}

/// 只在后面加了东西的条目：从哪里接起。
struct Append {
    item: Item,
    base: u64,
    text: usize,
    detail: usize,
}

impl Append {
    fn json(&self) -> String {
        let shown = &*self.item.shown;
        let rest = |clipped: &Clipped, from: usize| {
            clipped.text.get(from..).unwrap_or_default().to_owned()
        };
        let out = Object::new()
            .text("id", &entry_id(self.item.at))
            .number("base", self.base)
            .number("rev", self.item.rev)
            .text("text", &rest(&shown.text, self.text))
            .maybe_number("cut", shown.text.cut());
        match shown.detail() {
            Some(detail) => out
                .text("detail", &rest(detail, self.detail))
                .maybe_number("detail_cut", detail.cut()),
            None => out,
        }
        .done()
    }
}

/// 一次要送给一个连接的变化。内容是共用的，写成 JSON 时不用占着锁。
pub(crate) struct Batch {
    chain: Arc<str>,
    rev: u64,
    reset: bool,
    entries: Vec<Item>,
    append: Vec<Append>,
}

impl Batch {
    fn common(&self, out: Object) -> Object {
        // 第一条不是整串的第一条，前面就还有。
        let more = self.entries.first().is_some_and(|item| item.at > 0);
        let out = out
            .text("gen", &self.chain)
            .number("rev", self.rev)
            .flag("reset", self.reset);
        match self.reset {
            true => out.flag("more", more),
            false => out,
        }
        .list("entries", self.entries.iter().map(Item::json))
    }

    /// `session.open` 的答复。
    pub(crate) fn opened(&self) -> String {
        let out = self.common(Object::new());
        if self.append.is_empty() {
            return out.done();
        }
        out.list("append", self.append.iter().map(Append::json))
            .done()
    }

    /// `entries` 事件。
    pub(crate) fn event(&self, session: &str) -> String {
        self.common(Object::new().text("session", session))
            .list("append", self.append.iter().map(Append::json))
            .done()
    }
}

/// 往前翻的结果。
pub(crate) struct Page {
    pub(crate) entries: Vec<Item>,
    pub(crate) more: bool,
}

impl Page {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .list("entries", self.entries.iter().map(Item::json))
            .flag("more", self.more)
            .done()
    }
}

/// 一个连接手里的副本到哪里了。
pub(crate) struct Cursor {
    chain: Arc<str>,
    rev: u64,
    /// 送出过的、可能还会增长的条目：位置、当时的 `rev`、`text` 和 `tool.detail` 的长度。
    growing: Vec<(usize, u64, usize, usize)>,
}

impl Cursor {
    fn sent(&mut self, item: &Item) {
        let detail = item.shown.detail().map_or(0, |d| d.text.len());
        self.growing.retain(|g| g.0 != item.at);
        self.growing
            .push((item.at, item.rev, item.shown.text.text.len(), detail));
        self.growing.sort_unstable();
        let extra = self.growing.len().saturating_sub(GROWING);
        self.growing.drain(..extra);
    }

    /// 另外送过这些条目（往前翻、取全文），App 手里的可能比记着的新：下次整条发。
    pub(crate) fn forget(&mut self, page: &Page) {
        self.growing
            .retain(|g| page.entries.iter().all(|item| item.at != g.0));
    }
}

struct Slot {
    stamp: u64,
    rev: u64,
    /// 最近一次不只是在后面加东西的改动。
    rewritten: u64,
    shown: Arc<Shown>,
}

/// 一段对话的副本。
pub(crate) struct Mirror {
    /// 约定里的 `gen`（在 Rust 里是关键字）。
    chain: Arc<str>,
    /// 这一代首次同步完成后的版本。生成快照过程中的中间版本没有交给过客户端。
    first_rev: Option<u64>,
    rev: u64,
    slots: Vec<Slot>,
    /// 从 `rev` 找到条目：每次改动的 `rev` 都不同，所以一一对应。
    by_rev: BTreeMap<u64, usize>,
    /// 见过的最大的版本。
    newest: u64,
    history: Option<history::History>,
    resume: resume::Recent,
}

impl Mirror {
    pub(crate) fn new(chain: String) -> Self {
        Self {
            chain: chain.into(),
            first_rev: None,
            rev: 0,
            slots: Vec::new(),
            by_rev: BTreeMap::new(),
            newest: 0,
            history: None,
            resume: resume::Recent::default(),
        }
    }

    /// 和 `now` 对上，返回有没有变化。不只是末尾新增或原地改动时，换成 `next_chain` 给的新的一串。
    pub(crate) fn sync(
        &mut self,
        now: &dyn Conversation,
        next_chain: impl FnOnce() -> String,
    ) -> bool {
        let before = self.rev;
        let len = now.len();
        // 改动会得到更大的版本；变成了见过的，说明条目挪了位置。
        let moved = len < self.slots.len()
            || (self.slots.iter().enumerate()).any(|(at, slot)| {
                let stamp = now.stamp(at);
                stamp != slot.stamp && stamp <= self.newest
            });
        if moved {
            self.history = None;
            self.resume = resume::Recent::default();
            self.chain = next_chain().into();
            self.rev += 1;
            self.slots.clear();
            self.by_rev.clear();
        }
        let mut newest = self.newest;
        for at in 0..len {
            let stamp = now.stamp(at);
            newest = newest.max(stamp);
            match self.slots.get(at) {
                Some(slot) if slot.stamp == stamp => {}
                Some(_) => self.change(at, stamp, &now.entry(at)),
                None => {
                    self.rev = self.next_rev();
                    self.by_rev.insert(self.rev, at);
                    self.slots.push(Slot {
                        stamp,
                        rev: self.rev,
                        rewritten: self.rev,
                        shown: Arc::new(Shown::new(&now.entry(at))),
                    });
                }
            }
        }
        self.newest = newest;
        if moved || self.first_rev.is_none() {
            self.first_rev = Some(self.rev);
        }
        self.rev != before
    }

    fn change(&mut self, at: usize, stamp: u64, entry: &Entry<'_>) {
        let rev = self.next_rev();
        let slot = &mut self.slots[at];
        slot.stamp = stamp;

        if slot.shown.grows_to(entry) {
            let same = slot.shown.text.whole == entry.text.len()
                && slot.shown.detail().map(|d| d.whole)
                    == entry.tool.as_ref().map(|t| t.detail.len());
            if same {
                return;
            }
            self.resume.record(at, slot, rev);
            Arc::make_mut(&mut slot.shown).grow(entry);
        } else {
            slot.shown = Arc::new(Shown::new(entry));
            slot.rewritten = rev;
        }
        self.rev = rev;
        self.by_rev.remove(&slot.rev);
        self.by_rev.insert(rev, at);
        slot.rev = rev;
    }

    fn item(&self, at: usize) -> Item {
        let slot = &self.slots[at];
        Item {
            at,
            rev: slot.rev,
            shown: slot.shown.clone(),
        }
    }

    /// `end` 之前的最后几条，至少一条，总大小有限。
    fn tail(&self, end: usize) -> Vec<Item> {
        let mut size = 0;
        let first = (0..end)
            .rev()
            .take(ENTRIES_PER_MESSAGE)
            .take_while(|&at| {
                size += self.slots[at].shown.weight;
                size <= MESSAGE_BUDGET || at + 1 == end
            })
            .last()
            .unwrap_or(end);
        (first..end).map(|at| self.item(at)).collect()
    }

    /// 打开：App 手里有副本时只补变过的。
    pub(crate) fn open(&self, since: Option<&Since>) -> (Batch, Cursor) {
        let mut cursor = Cursor {
            chain: self.chain.clone(),
            rev: 0,
            growing: Vec::new(),
        };
        let known = since.filter(|s| {
            *s.chain == *self.chain
                && (self.first_rev.unwrap_or(0)..=self.rev).contains(&s.rev)
                && self.history.as_ref().is_none_or(|h| h.accepts(s.rev))
        });
        let batch = match known {
            Some(since) => {
                cursor.rev = since.rev;
                self.resume.restore(&mut cursor);
                self.changes(&mut cursor)
            }
            None => self.reset(&mut cursor),
        };
        (batch, cursor)
    }

    /// 比 `cursor` 新的变化；没有时返回 `None`。
    pub(crate) fn since(&self, cursor: &mut Cursor) -> Option<Batch> {
        if *cursor.chain != *self.chain {
            return Some(self.reset(cursor));
        }
        (cursor.rev != self.rev).then(|| self.changes(cursor))
    }

    fn reset(&self, cursor: &mut Cursor) -> Batch {
        let entries = self.tail(self.slots.len());
        cursor.chain = self.chain.clone();
        cursor.rev = self.rev;
        cursor.growing.clear();
        for item in &entries {
            cursor.sent(item);
        }
        Batch {
            chain: self.chain.clone(),
            rev: self.rev,
            reset: true,
            entries,
            append: Vec::new(),
        }
    }

    fn changes(&self, cursor: &mut Cursor) -> Batch {
        let mut at: Vec<usize> = (self.by_rev.range(cursor.rev + 1..))
            .take(ENTRIES_PER_MESSAGE + 1)
            .map(|(_, &at)| at)
            .collect();
        at.sort_unstable();
        let (mut entries, mut append, mut size) = (Vec::new(), Vec::new(), 0);
        for &at in &at {
            let slot = &self.slots[at];
            let item = self.item(at);
            let held = (cursor.growing.iter())
                .find(|g| g.0 == at && g.1 >= slot.rewritten)
                .copied();
            match held {
                Some((_, base, text, detail)) => {
                    let had = text + detail;
                    let has = slot.shown.text.text.len()
                        + slot.shown.detail().map_or(0, |d| d.text.len());
                    // 转义以后最多是原来的 6 倍。
                    size += ENTRY_OVERHEAD + (has - had) * 6;
                    append.push(Append {
                        item,
                        base,
                        text,
                        detail,
                    });
                }
                None => {
                    size += slot.shown.weight;
                    entries.push(item);
                }
            }
        }
        if at.len() > ENTRIES_PER_MESSAGE || size > MESSAGE_BUDGET {
            return self.reset(cursor);
        }
        for item in entries.iter().chain(append.iter().map(|a| &a.item)) {
            cursor.sent(item);
        }
        cursor.rev = self.rev;
        Batch {
            chain: self.chain.clone(),
            rev: self.rev,
            reset: false,
            entries,
            append,
        }
    }

    /// `before` 前面的几条；这一串或这个条目不在了时返回 `None`。
    pub(crate) fn before(&self, chain: &str, before: &str) -> Option<Page> {
        let end = self.find(chain, before)?;
        let entries = self.tail(end);
        let more = entries.first().is_some_and(|item| item.at > 0);
        Some(Page { entries, more })
    }

    /// 条目在这一串里的位置；这一串或这个条目不在了时返回 `None`。
    pub(crate) fn find(&self, chain: &str, entry: &str) -> Option<usize> {
        entry_at(entry).filter(|&at| *self.chain == *chain && at < self.slots.len())
    }

    /// 图片 `image` 是不是列在这个条目里。
    pub(crate) fn shows(&self, chain: &str, entry: &str, image: &str) -> bool {
        self.find(chain, entry).is_some_and(|at| {
            let listed =
                |one: &EntryImage| matches!(one, EntryImage::Here { id, .. } if id == image);
            self.slots[at].shown.images.iter().any(listed)
        })
    }

    /// 第 `at` 个条目的全文，写成 JSON。要在 [`Mirror::sync`] 之后马上调用。
    pub(crate) fn full(&self, at: usize, entry: &Entry<'_>) -> String {
        let cut =
            |shown: &str, whole: &str| (shown.len() < whole.len()).then_some(whole.len() as u64);
        let text = clip_quoted(&entry.text, FULL_TEXT);
        let mut left = FULL_TEXT - quoted_len(text);
        let mut take = |text: &'_ str| {
            let len = clip_quoted(text, left).len();
            left -= quoted_len(&text[..len]);
            len
        };
        let tool = entry.tool.as_ref().map(|tool| {
            let title = &tool.title[..take(&tool.title)];
            let result = &tool.result[..take(&tool.result)];
            let detail = &tool.detail[..take(&tool.detail)];
            WrittenTool {
                title,
                result,
                state: tool.state,
                detail: (detail, cut(detail, &tool.detail)),
                format: tool.format,
                file: tool.file.as_deref(),
            }
        });
        Written {
            at,
            rev: self.slots[at].rev,
            kind: entry.kind,
            text: (text, cut(text, &entry.text)),
            sent: entry.sent.as_deref(),
            tool,
            took: entry.took,
            tokens: entry.tokens,
            ended: entry.ended,
            revert: entry.revert,
            images: &entry.images,
        }
        .json()
    }
}

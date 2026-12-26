//! 「会话」视图里从上到下的各行：开着的和聊过的会话放在一起，按项目分组。
//!
//! ```text
//! 等你处理 1
//! ● 装依赖                            ↗
//!   Claude · site
//! 已收藏                              1
//! ★ 修复登录超时                  2 分钟前
//!   Codex · app
//! ⌄ app                               2
//! ● 跑测试
//!   Claude · 运行中
//!     更新 README                   3 天前
//!     Codex
//! › site                              1
//! ● 查看构建结果
//!   Claude · 已完成
//! › 已归档 5
//! ```
//!
//! - 等你处理的排最前，其次是各项目收藏的会话。每段只列一次，不再计入项目个数。
//! - 项目按 Git 仓库算：子目录和链接的工作树都归在主工作树下，不在仓库里的目录自成一个。
//!   仓库在后台查，查到之前先按目录分。本窗口的项目排最前、默认展开，别的项目默认收起。
//!   展开列出全部未归档会话；收起仍列出准备中、运行中、出错、答完没看和手动未读的。
//! - 搜索不受折叠影响，按标题、项目和分支找。归档里也有匹配时，点末行带着搜索词过去。
//! - 归档页按项目列出所有已归档会话。命令行页按 Agent 列出本项目还没接入的会话，
//!   已归档的也不重复列。两页都只搜索本页，点顶部的页名返回。

use std::path::{Path, PathBuf};

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::{TaskRow, TaskState, TermRow, WindowId};
use crate::chat::Record;
use crate::chat::records::Records;
use crate::pulls::Pull;

/// 「会话」视图的哪一页。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// 各项目未归档的会话。
    #[default]
    Sessions,
    /// 各项目已归档的会话。
    Archived,
    /// 当前项目可以接入的命令行会话。
    Cli,
}

/// 视图里的一行。
#[derive(Debug, Clone, PartialEq)]
#[allow(missing_docs, reason = "各字段是什么写在每一项的说明里")]
pub enum Line {
    /// 「等你处理」的标题和个数。
    Asking(usize),
    /// 项目的标题：点了展开或收起。
    Project {
        key: String,
        name: String,
        /// 会话的个数。
        count: usize,
        open: bool,
    },
    /// 开着的会话。
    Live(LiveLine),
    /// 终端里的 Agent。
    Terminal { row: TermRow, away: bool },
    /// 只有记录的会话。
    Saved(SavedLine),
    /// 「已收藏」的标题和个数。
    Pinned(usize),
    /// 命令行页的 Agent 名称和读取情况。
    Agent { backend: Backend, note: String },
    /// 归档入口和个数，布尔值为真时只统计匹配搜索词的会话。
    Archived(usize, bool),
    /// 当前页的名称，点整行返回会话列表。
    Back(&'static str),
    /// 命令行页顶上的说明，放不下时折行。
    Hint(&'static str),
    /// 没有会话时的一句话。
    Empty(&'static str),
}

/// 开着的会话那一行。
#[derive(Debug, Clone, PartialEq)]
pub struct LiveLine {
    /// 会话。
    pub row: TaskRow,
    /// 本窗口正在看它。
    pub current: bool,
    /// 指挥会话在同一节里，缩进一层。
    pub nested: bool,
    /// 收藏了，标题前有星标。
    pub pinned: bool,
    /// 开过的 PR。
    pub pulls: Vec<Pull>,
    /// 点了在别的窗口打开。
    pub away: bool,
    /// 不在自己的项目下面时写上项目名。
    pub project: Option<String>,
}

/// 只有记录的会话那一行。
#[derive(Debug, Clone, PartialEq)]
pub struct SavedLine {
    /// 记录。
    pub record: Record,
    /// 不在自己的项目下面时写上项目名。
    pub project: Option<String>,
    /// 标题：名字、第一个问题，都没有时是「新会话」。
    pub title: String,
    /// 本窗口正在看它。
    pub current: bool,
    /// 指挥会话在同一节里，缩进一层。
    pub nested: bool,
    /// 点了在别的窗口打开。
    pub away: bool,
    /// 正在永久删除，点不开。
    pub deleting: bool,
}

impl SavedLine {
    /// 标题下面的一句：正在删除、任务的状态，或项目名。
    pub fn detail_label(&self) -> Option<&str> {
        if self.deleting {
            return Some(t!("agent-session-deleting"));
        }
        if self.nested {
            return self.record.worker.as_ref().map(|w| w.state_label());
        }
        self.project.as_deref()
    }
}

/// 认一行用的：列表变了以后键盘还停在同一段会话上。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LineKey {
    /// 项目的标题，按目录认。
    Project(String),
    /// 开着的会话，按本进程里的编号。
    Live(u64),
    /// 终端里的 Agent，按窗口和标签的编号。
    Terminal(WindowId, u16),
    /// 只有记录的会话。
    Saved(Backend, String),
    /// 归档入口。
    Archived,
    /// 返回会话列表的那一行。
    Back,
}

impl Line {
    /// 能点的行是哪一行；标题和说明为 `None`。
    pub fn key(&self) -> Option<LineKey> {
        Some(match self {
            Line::Asking(_) | Line::Hint(_) | Line::Empty(_) => return None,
            Line::Project { key, .. } => LineKey::Project(key.clone()),
            Line::Live(live) => LineKey::Live(live.row.id),
            Line::Terminal { row, .. } => LineKey::Terminal(row.window, row.tab),
            Line::Saved(s) => LineKey::Saved(s.record.backend, s.record.session.clone()),
            Line::Archived(..) => LineKey::Archived,
            Line::Back(_) => LineKey::Back,
            Line::Pinned(_) | Line::Agent { .. } => return None,
        })
    }

    /// 是一段会话或终端，不是标题之类。
    pub fn is_session(&self) -> bool {
        matches!(self, Line::Live(_) | Line::Terminal { .. } | Line::Saved(_))
    }

    /// 会话开过的 PR，最早的在前。
    pub fn pulls(&self) -> &[Pull] {
        match self {
            Line::Live(live) => &live.pulls,
            Line::Saved(saved) => &saved.record.pulls,
            _ => &[],
        }
    }

    /// 点了会切到哪个目录的窗口；就在本窗口打开时为 `None`。
    pub fn elsewhere(&self) -> Option<PathBuf> {
        match self {
            Line::Live(live) if live.away => Some(live.row.dir.clone()),
            Line::Terminal { row, away: true } => Some(row.dir.clone()),
            Line::Saved(s) if s.away => Some(PathBuf::from(&s.record.dir)),
            _ => None,
        }
    }
}

/// 搜索词：不区分大小写，空格隔开的几个词都要出现。
#[derive(Debug, Default)]
pub struct Words(Vec<String>);

impl Words {
    /// 把搜索框里的 `query` 拆成词，不分大小写。
    pub fn new(query: &str) -> Self {
        Words(query.split_whitespace().map(str::to_lowercase).collect())
    }

    /// 没有在搜索。
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 每个词都在 `text` 里。
    pub fn all_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.0.iter().all(|w| text.contains(w.as_str()))
    }
}

/// 认目录用的写法：只比字面，不访问磁盘（每帧都要算）。
pub fn folder_key(dir: &Path) -> String {
    let text = dir.to_string_lossy();
    let text = text.trim_end_matches(['/', '\\']);
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.to_owned()
    }
}

/// 一个项目下面的会话。
pub struct Group {
    /// 认项目用的写法，见 [`folder_key`]。
    pub key: String,
    /// 项目名。
    pub name: String,
    /// 开着的会话。
    pub live: Vec<LiveLine>,
    /// 终端里的 Agent，和是不是在别的窗口。
    pub terminals: Vec<(TermRow, bool)>,
    /// 只有记录的会话。
    pub saved: Vec<SavedLine>,
}

/// 正在分的组。
pub struct Groups<'a> {
    /// 工作树任务的目录属于哪个仓库：工作树已经不在时也认得。
    pub homes: Vec<(String, PathBuf)>,
    /// 记录。
    pub records: &'a Records,
    /// 分好的各组。
    pub list: Vec<Group>,
}

impl Groups<'_> {
    /// 目录 `dir` 所在的组，没有时加上。
    pub fn of(&mut self, dir: &Path) -> &mut Group {
        let folder = folder_key(dir);
        let task = (self.homes.iter()).find(|(d, _)| *d == folder);
        let repo = task.map(|(_, repo)| repo).or(self.records.project(&folder));
        let home = repo.map_or_else(|| dir.to_path_buf(), PathBuf::clone);
        let key = folder_key(&home);
        let at = self.list.iter().position(|g| g.key == key);
        let at = at.unwrap_or_else(|| {
            self.list.push(Group {
                key,
                name: winc_editor::git::repo_name(&home),
                live: Vec::new(),
                terminals: Vec::new(),
                saved: Vec::new(),
            });
            self.list.len() - 1
        });
        &mut self.list[at]
    }
}

/// 过滤、折叠和计数完成后，只在同一标题下面移动执行者。
pub fn nest_workers(lines: &mut [Line]) {
    for section in lines.split_mut(|l| !l.is_session()) {
        let mut leads = std::collections::HashMap::new();
        for (i, line) in section.iter().enumerate() {
            let id = match line {
                Line::Live(l) if l.row.backend == Backend::Claude => l.row.session.as_ref(),
                Line::Saved(s) if s.record.backend == Backend::Claude => Some(&s.record.session),
                _ => None,
            };
            if let Some(id) = id {
                leads.insert(id.clone(), i);
            }
        }
        if leads.is_empty() {
            continue;
        }
        let mut order = std::collections::HashMap::new();
        for (i, line) in section.iter_mut().enumerate() {
            let parent = match line {
                Line::Live(l) => l.row.worker.as_ref(),
                Line::Saved(s) => s.record.worker.as_ref(),
                _ => None,
            }
            .and_then(|w| leads.get(&w.lead))
            .copied();
            if parent.is_some() {
                match line {
                    Line::Live(l) => {
                        l.nested = true;
                        l.project = None;
                    }
                    Line::Saved(s) => {
                        s.nested = true;
                        s.project = None;
                    }
                    _ => {}
                }
            }
            order.insert(line.key(), (parent.unwrap_or(i), parent.is_some()));
        }
        section.sort_by_cached_key(|line| order[&line.key()]);
    }
}

// 等待和收藏的会话先计数，跟随的执行者只占行。
fn follow_leads(groups: &mut Groups<'_>, rows: &mut Vec<Line>) {
    let leads: std::collections::HashSet<_> = rows
        .iter()
        .filter_map(|line| match line {
            Line::Live(l) if l.row.backend == Backend::Claude => l.row.session.clone(),
            Line::Saved(s) if s.record.backend == Backend::Claude => Some(s.record.session.clone()),
            _ => None,
        })
        .collect();
    let records = &groups.records.list;
    for g in &mut groups.list {
        for mut l in g.live.extract_if(.., |l| {
            l.row
                .worker
                .as_ref()
                .is_some_and(|w| leads.contains(&w.lead))
                && !records.iter().any(|r| r.pinned && l.row.matches(r))
        }) {
            l.project = Some(g.name.clone());
            rows.push(Line::Live(l));
        }
        for mut s in g.saved.extract_if(.., |s| {
            !s.record.pinned
                && s.record
                    .worker
                    .as_ref()
                    .is_some_and(|w| leads.contains(&w.lead))
        }) {
            s.project = Some(g.name.clone());
            rows.push(Line::Saved(s));
        }
    }
}

/// 等你处理的从各组里拿出来，放在最上面。
pub fn push_asking(groups: &mut Groups<'_>, lines: &mut Vec<Line>) {
    let mut asking = Vec::new();
    for group in &mut groups.list {
        let waiting = |l: &mut LiveLine| l.row.state == TaskState::Asking;
        for mut live in group.live.extract_if(.., waiting) {
            live.project = Some(group.name.clone());
            asking.push(Line::Live(live));
        }
        let waiting = |t: &mut (TermRow, bool)| t.0.state == TaskState::Asking;
        for (row, away) in group.terminals.extract_if(.., waiting) {
            asking.push(Line::Terminal { row, away });
        }
    }
    if !asking.is_empty() {
        lines.push(Line::Asking(asking.len()));
        follow_leads(groups, &mut asking);
        lines.append(&mut asking);
    }
}

/// 等你处理的已取走，收藏的也只列一次。
pub fn push_pinned(groups: &mut Groups<'_>, lines: &mut Vec<Line>) {
    let mut pinned = Vec::new();
    for g in &mut groups.list {
        for mut live in g.live.extract_if(.., |l| l.pinned) {
            live.project = Some(g.name.clone());
            pinned.push(Line::Live(live));
        }
        for mut line in g.saved.extract_if(.., |s| s.record.pinned) {
            line.project = Some(g.name.clone());
            pinned.push(Line::Saved(line));
        }
    }
    if !pinned.is_empty() {
        lines.push(Line::Pinned(pinned.len()));
        follow_leads(groups, &mut pinned);
        lines.extend(pinned);
    }
}

impl Words {
    /// 每个词都能在标题、项目名或分支名里找到。
    pub fn found(&self, name: &str, title: &str, branch: Option<&str>) -> bool {
        self.all_in(&format!("{title} {name} {}", branch.unwrap_or_default()))
    }
}

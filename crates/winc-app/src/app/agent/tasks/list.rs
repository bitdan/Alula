//! 「会话」视图里从上到下的各行：开着的和聊过的会话放在一起，按项目分组。
//!
//! ```text
//! 等你处理 1
//! ● 装依赖                          ↗
//!   Claude · site
//! ⌄ app                             4
//! ● 修复登录超时                2 分钟前
//!   Codex · 运行中
//!   README 末尾加一行           3 天前
//!   Claude
//!   显示更多
//! › site                            2
//! ```
//!
//! - 等你处理的不管在哪个项目都放在最上面，不随项目收起；
//! - 工作树任务归在它的仓库下面；本窗口的项目总在第一个、默认展开，别的项目默认收着，收着时仍列出
//!   在跑的、出错的和答完没看的；
//! - 聊过的只列最近几段，其余的和各 Agent 自己的记录在「显示更多」里；
//! - 搜索时不管收着的和「显示更多」，在全部项目里找。

use std::path::{Path, PathBuf};

use winc_agent::chat::Backend;
use winc_i18n::t;

use super::{TaskRow, TaskState, TermRow};
use crate::app::App;
use crate::app::agent::chat::Record;
use crate::app::agent::chat::records::Own;
use crate::winc::WindowKey;

/// 一个项目里先列这么多段聊过的会话。
const RECENT: usize = 6;

/// 视图里的一行。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Line {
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
    /// 一个 Agent 自己的记录：点了去读；`note` 是读的情况。
    Own {
        backend: Backend,
        open: bool,
        note: String,
    },
    /// 项目的「显示更多」，值是项目的 `key`。
    More(String),
    /// 没有会话时的一句话。
    Empty(&'static str),
}

/// 开着的会话那一行。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LiveLine {
    pub row: TaskRow,
    /// 本窗口正在看它。
    pub current: bool,
    /// 点了在别的窗口打开。
    pub away: bool,
    /// 不在自己的项目下面时写上项目名。
    pub project: Option<String>,
}

/// 只有记录的会话那一行。
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SavedLine {
    pub record: Record,
    /// 标题：名字、第一个问题，都没有时是「新会话」。
    pub title: String,
    pub current: bool,
    pub away: bool,
}

/// 认一行用的：列表变了以后键盘还停在同一段会话上。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LineKey {
    Project(String),
    Live(u64),
    Terminal(WindowKey, u16),
    Saved(Backend, String),
    Own(Backend),
    More(String),
}

impl Line {
    /// 能点的行是哪一行；标题和说明为 `None`。
    pub(crate) fn key(&self) -> Option<LineKey> {
        Some(match self {
            Line::Asking(_) | Line::Empty(_) => return None,
            Line::Project { key, .. } => LineKey::Project(key.clone()),
            Line::Live(live) => LineKey::Live(live.row.id),
            Line::Terminal { row, .. } => LineKey::Terminal(row.window, row.tab),
            Line::Saved(s) => LineKey::Saved(s.record.backend, s.record.session.clone()),
            Line::Own { backend, .. } => LineKey::Own(*backend),
            Line::More(key) => LineKey::More(key.clone()),
        })
    }

    /// 是一段会话或终端，不是标题之类。
    pub(crate) fn is_session(&self) -> bool {
        matches!(self, Line::Live(_) | Line::Terminal { .. } | Line::Saved(_))
    }

    /// 点了会切到哪个目录的窗口；就在本窗口打开时为 `None`。
    pub(crate) fn elsewhere(&self) -> Option<PathBuf> {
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
struct Words(Vec<String>);

impl Words {
    fn new(query: &str) -> Self {
        Words(query.split_whitespace().map(str::to_lowercase).collect())
    }

    /// 没有在搜索。
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 每个词都在 `text` 里。
    fn all_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.0.iter().all(|w| text.contains(w.as_str()))
    }
}

/// 认目录用的写法：只比字面，不访问磁盘（每帧都要算）。
fn folder_key(dir: &Path) -> String {
    let text = dir.to_string_lossy();
    let text = text.trim_end_matches(['/', '\\']);
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text.to_owned()
    }
}

/// 一个项目下面的会话。
struct Group {
    key: String,
    name: String,
    live: Vec<LiveLine>,
    terminals: Vec<(TermRow, bool)>,
    saved: Vec<SavedLine>,
    /// 拿到最上面「等你处理」里的个数。
    asked: usize,
}

/// 正在分的组。
struct Groups {
    /// 工作树的目录属于哪个仓库。
    homes: Vec<(String, PathBuf)>,
    list: Vec<Group>,
}

impl Groups {
    /// 目录 `dir` 所在的组，没有时加上。
    fn of(&mut self, dir: &Path) -> &mut Group {
        let folder = folder_key(dir);
        let repo = (self.homes.iter()).find(|(d, _)| *d == folder);
        let home = repo.map_or_else(|| dir.to_path_buf(), |(_, repo)| repo.clone());
        let key = folder_key(&home);
        let at = self.list.iter().position(|g| g.key == key);
        let at = at.unwrap_or_else(|| {
            self.list.push(Group {
                key,
                name: winc_editor::display_name(&home).into_owned(),
                live: Vec::new(),
                terminals: Vec::new(),
                saved: Vec::new(),
                asked: 0,
            });
            self.list.len() - 1
        });
        &mut self.list[at]
    }
}

impl App {
    /// 「会话」视图的各行。记录先由 [`App::refresh_agent_records`] 读好。
    pub(crate) fn agent_session_lines(&self) -> Vec<Line> {
        let tasks = &self.agent.tasks;
        let words = Words::new(tasks.search.text());
        let cwd = self.agent_cwd();
        let here = folder_key(&cwd);
        let hub = self.link.shared.agents.borrow();
        let overview = hub.overview();
        let records = &tasks.records;

        let homes = (overview.sessions.iter())
            .filter_map(|r| Some((folder_key(&r.dir), r.repo.clone()?)))
            .chain((records.list.iter()).filter_map(|r| {
                let task = r.task.as_ref()?;
                Some((folder_key(Path::new(&r.dir)), task.repo.clone()))
            }))
            .collect();
        let mut groups = Groups {
            homes,
            list: Vec::new(),
        };
        // 本窗口的项目总在，也总在第一个。
        groups.of(&cwd);

        // 追问不在总览里，只在自己的窗口里列。
        let chat = &self.agent.chat;
        let side = if chat.side {
            Some(chat.row(self.link.key))
        } else {
            (self.agent.review.parked_side(&hub)).map(|s| s.row(None))
        };
        for row in side.iter().chain(&overview.sessions) {
            let current = row.id == chat.id;
            let away = !current && (row.window.is_some() || folder_key(&row.dir) != here);
            groups.of(&row.dir).live.push(LiveLine {
                row: row.clone(),
                current,
                away,
                project: None,
            });
        }
        for row in &overview.terminals {
            let away = Some(row.window) != self.link.key;
            (groups.of(&row.dir).terminals).push((row.clone(), away));
        }
        let open = |record: &Record| {
            let same = |r: &TaskRow| {
                r.backend == record.backend && r.session.as_ref() == Some(&record.session)
            };
            overview.sessions.iter().any(same)
        };
        let saved = |record: &Record| SavedLine {
            title: (record.name.as_ref().into_iter().chain([&record.title]))
                .find(|t| !t.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| t!("agent-chat-title-new").to_owned()),
            // 刚选了、对话还没读回来的那段不在总览里。
            current: chat.backend == record.backend && chat.record_id() == Some(&record.session),
            away: folder_key(Path::new(&record.dir)) != here,
            record: record.clone(),
        };
        for record in records.list.iter().filter(|r| !open(r)) {
            groups.of(Path::new(&record.dir)).saved.push(saved(record));
        }

        let mut lines = Vec::new();
        if words.is_empty() {
            push_asking(&mut groups, &mut lines);
        }
        let first = groups.list[0].key.clone();
        let own = |backend: Backend| -> Vec<SavedLine> {
            let list = records.own_sessions(backend);
            list.iter().filter(|r| !open(r)).map(saved).collect()
        };
        for group in groups.list {
            let here = group.key == first;
            if words.is_empty() {
                self.push_group(group, here, &own, &mut lines);
            } else {
                push_found(group, here, &words, &own, &mut lines);
            }
        }
        if lines.is_empty() {
            lines.push(Line::Empty(t!("agent-chat-no-matching-sessions")));
        }
        lines
    }

    /// 一个项目：标题，展开时是它的会话，收着时只留有动静的。
    fn push_group(
        &self,
        group: Group,
        here: bool,
        own: &dyn Fn(Backend) -> Vec<SavedLine>,
        lines: &mut Vec<Line>,
    ) {
        let count = group.asked + group.live.len() + group.terminals.len() + group.saved.len();
        if count == 0 && !here {
            return;
        }
        let tasks = &self.agent.tasks;
        let fold = tasks.folds.iter().find(|(key, _)| *key == group.key);
        let open = fold.map_or(here, |(_, open)| *open);
        lines.push(Line::Project {
            key: group.key.clone(),
            name: group.name,
            count,
            open,
        });
        let shown = |state: TaskState| open || state != TaskState::Idle;
        let live = group.live.into_iter().filter(|l| shown(l.row.state));
        lines.extend(live.map(Line::Live));
        let terminals = group.terminals.into_iter().filter(|(r, _)| shown(r.state));
        lines.extend(terminals.map(|(row, away)| Line::Terminal { row, away }));
        if !open {
            return;
        }
        if count == 0 {
            lines.push(Line::Empty(t!("agent-tasks-empty")));
        }
        let more = tasks.more.contains(&group.key);
        let left = group.saved.len() > RECENT;
        let limit = if more { usize::MAX } else { RECENT };
        lines.extend(group.saved.into_iter().take(limit).map(Line::Saved));
        if !more {
            // 各 Agent 自己的记录按目录读，只有本窗口的项目有。
            if left || here {
                lines.push(Line::More(group.key));
            }
        } else if here {
            for backend in Backend::ALL {
                let listed = own(backend);
                lines.push(self.own_line(backend, listed.is_empty()));
                lines.extend(listed.into_iter().map(Line::Saved));
            }
        }
    }

    /// `backend` 自己的记录那一行；`none` 是没有这里没聊过的。
    fn own_line(&self, backend: Backend, none: bool) -> Line {
        let own = self.agent.tasks.records.own(backend);
        let note = match own {
            None => String::new(),
            Some(Own::Loading) => t!("agent-sessions-loading").to_owned(),
            Some(Own::Listed(_)) if none => t!("agent-sessions-none").to_owned(),
            Some(Own::Listed(_)) => String::new(),
            Some(Own::Failed(std::io::ErrorKind::NotFound)) => {
                t!("agent-sessions-missing", program = backend.program())
            }
            Some(Own::Failed(std::io::ErrorKind::PermissionDenied)) => {
                t!("agent-sessions-login").to_owned()
            }
            Some(Own::Failed(_)) => t!("agent-sessions-failed").to_owned(),
        };
        Line::Own {
            backend,
            open: own.is_some(),
            note,
        }
    }
}

/// 等你处理的从各组里拿出来，放在最上面。
fn push_asking(groups: &mut Groups, lines: &mut Vec<Line>) {
    let mut asking = Vec::new();
    for group in &mut groups.list {
        let before = asking.len();
        let waiting = |l: &mut LiveLine| l.row.state == TaskState::Asking;
        for mut live in group.live.extract_if(.., waiting) {
            live.project = Some(group.name.clone());
            asking.push(Line::Live(live));
        }
        let waiting = |t: &mut (TermRow, bool)| t.0.state == TaskState::Asking;
        for (row, away) in group.terminals.extract_if(.., waiting) {
            asking.push(Line::Terminal { row, away });
        }
        group.asked = asking.len() - before;
    }
    if !asking.is_empty() {
        lines.push(Line::Asking(asking.len()));
        lines.append(&mut asking);
    }
}

/// 搜索时的一个项目：只有找到的会话；一段也没有时不列。项目名和分支里有这些词的也算。
fn push_found(
    group: Group,
    here: bool,
    words: &Words,
    own: &dyn Fn(Backend) -> Vec<SavedLine>,
    lines: &mut Vec<Line>,
) {
    let name = &group.name;
    let found = |title: &str, branch: Option<&str>| {
        words.all_in(&format!("{title} {name} {}", branch.unwrap_or_default()))
    };
    let mut rows = Vec::new();
    let live = (group.live.into_iter()).filter(|l| found(&l.row.title, l.row.branch.as_deref()));
    rows.extend(live.map(Line::Live));
    let terminals = (group.terminals.into_iter()).filter(|(r, _)| found(&r.title, None));
    rows.extend(terminals.map(|(row, away)| Line::Terminal { row, away }));
    let listed = (Backend::ALL.into_iter()).filter(|_| here).flat_map(own);
    let saved = (group.saved.into_iter().chain(listed)).filter(|s| {
        let branch = s.record.task.as_ref().map(|t| t.branch.as_str());
        found(&s.title, branch)
    });
    rows.extend(saved.map(Line::Saved));
    if !rows.is_empty() {
        lines.push(Line::Project {
            count: rows.len(),
            key: group.key,
            name: group.name,
            open: true,
        });
        lines.append(&mut rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_appear_in_the_title() {
        let titles = [
            "看看上游项目 Winc 有更新吗",
            "Fix the build",
            "winc 的终端滚动",
        ];
        let found = |query: &str| -> Vec<usize> {
            let words = Words::new(query);
            (titles.iter().enumerate())
                .filter(|(_, t)| words.all_in(t))
                .map(|(i, _)| i)
                .collect()
        };
        assert_eq!(found(""), [0, 1, 2]);
        assert_eq!(found("WINC"), [0, 2]);
        assert_eq!(found("winc 终端"), [2]);
        assert!(found("nothing").is_empty());
    }
}

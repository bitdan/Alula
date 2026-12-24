//! 命令改的文件也算进本轮改动：每一轮开始和结束时各看一次目录，比较出编辑工具没有报过的变化。
//!
//! 三家 Agent 共用，不看它们的协议，只看磁盘（[`FolderState`]）。本程序里用户的保存、别的会话的
//! 编辑另有记录（[`writes`]），说得通的不算；剩下的多半是命令改的，但也可能是用户在别的程序里
//! 改的，分不清，所以一律标成「可能由命令改动」，丢弃时另有规矩（见 `chat::tools::commands`）。
//!
//! 每一轮用一个后台线程：先记下开始时的样子，等这一轮结束再比较。没有用过工具的一轮不比较；记下
//! 样子之前就用了工具的（仓库太大），这一轮照旧只有编辑工具的改动。

use std::sync::{Arc, mpsc};
use std::time::{Instant, SystemTime};

use alula_agent::chat::Event;
use winc_editor::folder_state::{Changed, FileState, FolderState};
use winc_editor::git::Git;
use winc_editor::writes::{Watch, same_file};

use super::*;
use crate::app::agent::tasks::Wake;

/// 在后台取得 `git`，没有时为 `None`。
type FindGit = Arc<dyn Fn() -> Option<Git> + Send + Sync>;

/// 各会话共用：停放着的会话没有窗口，也要用窗口的 `git`（设置的路径、对仓库的信任都在里面）。
static GIT: Mutex<Option<FindGit>> = Mutex::new(None);

/// 差多少行以内算同一个文件改了名：没变的行至少占一半。
const RENAME_KEEP: usize = 2;
/// 按内容相近配对改名时，新建和删除的文件相乘最多这么多对。
const RENAME_PAIRS: usize = 100;

/// 一个文件里有没有来历不明的改动。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Guess {
    /// 都是编辑工具报的。
    #[default]
    None,
    /// 编辑工具改过，另外还有别的变化。
    Part,
    /// 编辑工具没有报过。
    Whole,
}

/// 命令可能改过的一个文件。
#[derive(Debug)]
pub(in crate::app::agent) struct Found {
    pub change: Changed,
    /// 这一轮里编辑工具也改过它。
    pub own: bool,
    /// 用户或者别的会话这期间也写过它，或者别的会话同时在这个目录里跑：分不开。
    pub mixed: bool,
}

/// 第几轮找到的文件。
type Report = (u64, Vec<Found>);

/// 正在跑的一轮。
#[derive(Debug)]
struct Running {
    turn: u64,
    /// 这一轮结束时告诉后台比较；没发就放掉时后台直接收工。
    end: mpsc::Sender<()>,
    /// 后台记好开始时的样子的时刻。
    ready: mpsc::Receiver<Instant>,
    /// 第一次用工具的时刻。
    first: Option<Instant>,
}

/// 一段会话找命令改动的状态。
#[derive(Default)]
pub(crate) struct CommandWatch {
    /// 唤醒主线程；会话的进程启动时留下。
    wake: Option<Arc<Wake>>,
    /// 和 `wake` 一起留下的 [`GIT`]。
    git: Option<FindGit>,
    running: Option<Running>,
    /// 还在比较的各轮的结果，先开始的在前。
    reports: Vec<mpsc::Receiver<Report>>,
}

impl std::fmt::Debug for CommandWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandWatch")
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

/// 这个事件说明 Agent 用了可能改文件的工具。Claude 的工具只在用完以后报来。
fn uses_tool(event: &Event) -> bool {
    match event {
        Event::ToolActivity { .. }
        | Event::CommandDone { .. }
        | Event::CommandDelta { .. }
        | Event::SubAgent { .. }
        | Event::Files(_) => true,
        Event::Step { text, .. } => {
            let name = text.split_whitespace().next().unwrap_or_default();
            let reads = [
                "Read",
                "Grep",
                "Glob",
                "LS",
                "WebFetch",
                "WebSearch",
                "ToolSearch",
            ];
            !reads.contains(&name)
        }
        _ => false,
    }
}

impl CommandWatch {
    /// 会话的进程用 `wake` 唤醒主线程；比较完也用它。
    pub(in crate::app::agent) fn share(&mut self, wake: Wake) -> Wake {
        let wake = Arc::new(wake);
        self.wake = Some(Arc::clone(&wake));
        self.git = GIT.lock().unwrap_or_else(PoisonError::into_inner).clone();
        Box::new(move || wake())
    }

    /// 换了对话：正在比较的不要了。
    pub(in crate::app::agent) fn reset(&mut self) {
        self.running = None;
        self.reports.clear();
    }

    /// Agent 来了事件。
    pub(in crate::app::agent) fn saw(&mut self, event: &Event) {
        if let Some(running) = &mut self.running
            && uses_tool(event)
        {
            running.first.get_or_insert_with(Instant::now);
        }
    }

    /// 这一轮结束了。没用过工具的不用比较；样子还没记完就用了工具的，说不清哪些是原来的，不比较。
    pub(in crate::app::agent) fn end(&mut self) {
        if let Some(running) = self.running.take()
            && let Some(first) = running.first
            && running.ready.try_recv().is_ok_and(|ready| ready <= first)
        {
            let _ = running.end.send(());
        }
    }
}

/// 一轮从头到尾在后台做的事：记下样子，等结束，比较。
fn follow(
    watch: &Watch,
    git: Option<&Git>,
    dir: &Path,
    since: SystemTime,
    (ready, end): (&mpsc::Sender<Instant>, &mpsc::Receiver<()>),
) -> Option<Vec<Found>> {
    watch.at(&FolderState::root_of(dir));
    let state = FolderState::capture(git, dir, since)?;
    ready.send(Instant::now()).ok()?;
    end.recv().ok()?;
    let changes = state.changes()?;
    let shared = watch.shared();
    let found = changes.into_iter().filter_map(|change| {
        let origin = watch.explain(&change.path, change.before.as_ref(), &change.after);
        (!origin.explained).then_some(Found {
            own: origin.own,
            mixed: origin.others || shared,
            change,
        })
    });
    Some(found.collect())
}

fn text_of(state: &FileState) -> &str {
    match state {
        FileState::Text(text) => text,
        FileState::Missing | FileState::Other => "",
    }
}

/// `old` 改名成 `new` 了：内容一样，或者大半的行没变。
fn renamed(old: &str, new: &str) -> bool {
    let hunks = line_hunks(old, new);
    let total = old.lines().count().max(new.lines().count());
    let changed: usize = hunks.iter().map(|h| h.old.len().max(h.new.len())).sum();
    !old.trim().is_empty() && (total - changed.min(total)) * RENAME_KEEP >= total
}

impl Session {
    /// 开始看这一轮；已经在看时什么也不做。追问只读，不看。
    pub(in crate::app::agent) fn watch_turn(&mut self) {
        let turn = self.flow.turn();
        let watch = &mut self.commands_watch;
        if self.side || watch.running.as_ref().is_some_and(|r| r.turn == turn) {
            return;
        }
        // 没有进程（测试里直接送事件）就没有命令。
        let Some(wake) = watch.wake.clone() else {
            return;
        };
        let since = SystemTime::now();
        let journal = Watch::start(self.id);
        let (end, ended) = mpsc::channel();
        let (captured, ready) = mpsc::channel();
        let (send, report) = mpsc::channel();
        let dir = self.dir.clone();
        let find = watch.git.clone();
        let work = move || {
            let git = find.and_then(|find| find());
            let found = follow(&journal, git.as_ref(), &dir, since, (&captured, &ended));
            drop(journal);
            if let Some(found) = found.filter(|found| !found.is_empty()) {
                let _ = send.send((turn, found));
                wake();
            }
        };
        let thread = std::thread::Builder::new().name("agent-turn-files".to_owned());
        if thread.spawn(work).is_ok() {
            watch.running = Some(Running {
                turn,
                end,
                ready,
                first: None,
            });
            watch.reports.push(report);
        }
    }

    /// 收下比较好的结果，返回改动有没有变。
    pub(in crate::app::agent) fn take_command_edits(&mut self) -> bool {
        let mut reports = Vec::new();
        self.commands_watch
            .reports
            .retain(|report| match report.try_recv() {
                Ok(found) => {
                    reports.push(found);
                    false
                }
                Err(e) => e == mpsc::TryRecvError::Empty,
            });
        let changed = !reports.is_empty();
        for (turn, found) in reports {
            for file in &found {
                self.record_command_change(turn, file);
            }
            self.record_command_turn(turn, found);
        }
        changed
    }

    /// 记进第 `serial` 轮的改动；已经在记更新的一轮时不管。
    fn record_command_turn(&mut self, serial: u64, found: Vec<Found>) {
        let turn = &mut self.turn;
        if turn.serial > serial {
            return;
        }
        if turn.serial < serial {
            turn.serial = serial;
            turn.files.clear();
        }
        turn.revision += 1;
        let mut fresh = Vec::new();
        for file in found {
            let Changed {
                path,
                before,
                after,
                ..
            } = file.change;
            let at = turn.files.iter().position(|f| same_file(&f.path, &path));
            let mut new = TurnFile {
                path,
                original: before.as_ref().map(|b| text_of(b).to_owned()),
                created: before == Some(FileState::Missing),
                deleted: after == FileState::Missing,
                text: None,
                lines: Vec::new(),
                cuts: Vec::new(),
                guess: Guess::Whole,
                from: None,
            };
            if let Some(before) = &before {
                new.write(text_of(before), text_of(&after));
            }
            let Some(at) = at else {
                fresh.push(new);
                continue;
            };
            let old = &mut turn.files[at];
            // 用户也改过的，原文和标出的行仍按编辑工具报的，不把用户改的算进去。
            if file.mixed || new.original.is_none() {
                old.deleted = new.deleted;
                old.guess = Guess::Part;
                continue;
            }
            new.path.clone_from(&old.path);
            new.guess = Guess::Part;
            *old = new;
        }
        pair_renames(&mut fresh);
        turn.files.append(&mut fresh);
    }
}

/// 删掉的和新建的内容相近时并成一个改了名的文件，差异里只看真正变了的行。
fn pair_renames(files: &mut Vec<TurnFile>) {
    let count = |which: fn(&TurnFile) -> bool| files.iter().filter(|f| which(f)).count();
    let near = count(|f| f.created) * count(|f| f.deleted) <= RENAME_PAIRS;
    let mut at = 0;
    while at < files.len() {
        let new = files[at].text.clone().filter(|_| files[at].created);
        let old = new.as_ref().and_then(|new| {
            let gone = |f: &TurnFile| f.original.clone().filter(|_| f.deleted);
            (files.iter())
                .position(|f| gone(f).is_some_and(|old| !old.is_empty() && old == *new))
                .or_else(|| {
                    let close = |f: &TurnFile| gone(f).is_some_and(|old| renamed(&old, new));
                    files.iter().position(close).filter(|_| near)
                })
        });
        if let (Some(old), Some(new)) = (old, new) {
            let gone = files.remove(old);
            at -= usize::from(old < at);
            let file = &mut files[at];
            file.created = false;
            file.text = None;
            file.lines.clear();
            file.cuts.clear();
            if let Some(original) = &gone.original {
                file.write(original, &new);
            }
            file.original = gone.original;
            file.from = Some(gone.path);
        }
        at += 1;
    }
}

impl TurnFile {
    /// 差异的段头上写的说明。
    pub(super) fn note(&self) -> Option<String> {
        let guess = match self.guess {
            Guess::None => return None,
            Guess::Part => t!("agent-turn-guess-part"),
            Guess::Whole => t!("agent-turn-guess"),
        };
        Some(match &self.from {
            Some(from) => {
                let name = winc_editor::display_name(from).into_owned();
                t!("agent-turn-renamed", name = name.as_str(), guess = guess)
            }
            None => guess.to_owned(),
        })
    }
}

impl App {
    /// 让各会话用本窗口的 `git`，见 [`GIT`]。
    pub(in crate::app::agent) fn lend_git(&self) {
        let (tool, shell) = (self.git.tool.clone(), self.format.formatter.shell().clone());
        let program = self.config.git_path.clone();
        let trust_all = self.config.git_trust_all_repositories == Some(true);
        let find: FindGit = Arc::new(move || {
            let git = tool.resolve(&shell, program.as_deref()).ok()?;
            git.trust_all(trust_all);
            Some(git)
        });
        *GIT.lock().unwrap_or_else(PoisonError::into_inner) = Some(find);
    }

    /// 本轮改动的差异里 `path` 那一段的说明：可能由命令改动、原来叫什么。
    pub(crate) fn agent_turn_note(&self, path: &Path) -> Option<&str> {
        self.combined_turn()?;
        self.agent.review.turn_notes.get(path).map(String::as_str)
    }

    /// 文档 `id` 里标出的行可能是命令改的。
    pub(crate) fn agent_marks_guessed(&self, id: DocumentId) -> bool {
        self.agent.review.turn_marks.guessed.contains(&id)
    }
}

#[cfg(test)]
mod tests;

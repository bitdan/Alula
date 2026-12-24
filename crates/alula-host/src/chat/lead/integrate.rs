//! 并入由执行者持有。调用撤回后，已经开始的写入仍要收尾。
use super::*;
use crate::hub::Notice;
use crate::{Tools, Waker, tools};
use std::{
    path::Path,
    sync::{Arc, OnceLock, Weak, mpsc},
};
use winc_editor::git::{self, Integration as GitIntegration, PreparedIntegration, SnapshotCleanup};

type Answer = Result<String, String>;
/// 并入的结果写到哪里，由等着答复的调用持有。
pub type Reply = Arc<OnceLock<Answer>>;
/// 一次并入。
#[derive(Debug)]
pub struct Job {
    target: PathBuf,
    root: PathBuf,
    dir: PathBuf,
    reply: Option<Weak<OnceLock<Answer>>>,
    phase: Phase,
    message: String,
}

/// 并入进行到哪一步。
#[derive(Debug)]
pub enum Phase {
    /// 还没开始。
    New,
    /// 在后台算要写的内容。
    Preparing(mpsc::Receiver<Result<PreparedIntegration, String>>),
    /// 在后台写进目标目录。
    Writing(mpsc::Receiver<Result<GitIntegration, String>>),
    /// 在后台清理工作树。
    Cleaning(mpsc::Receiver<Result<(), String>>),
}

/// `path` 是 `root` 或在它里面。
pub(crate) fn inside(path: &Path, root: &Path) -> bool {
    path.starts_with(root)
        || (!winc_backend::is_remote(path)
            && winc_editor::canonical_path(path).starts_with(winc_editor::canonical_path(root)))
}

pub(super) fn locks(live: &[&mut Session], added: &[Session]) -> Vec<PathBuf> {
    live.iter()
        .map(|s| &**s)
        .chain(added)
        .filter_map(|s| s.links.integration.as_ref())
        .flat_map(|j| [j.target.clone(), j.root.clone()])
        .collect()
}
fn belongs(dir: &Path, root: &Path) -> bool {
    !winc_backend::is_remote(dir)
        && git::find_root(dir).is_some_and(|p| winc_editor::same_folder(&p, root))
}

pub(super) fn locked(locks: &[PathBuf], dir: &Path) -> bool {
    locks.iter().any(|root| belongs(dir, root))
}

/// 列出文件名，最多 40 个。
pub fn names(files: &[PathBuf]) -> String {
    files
        .iter()
        .take(40)
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}
impl Worker {
    pub(super) fn leftover(&self) -> String {
        self.cleanup
            .as_ref()
            .map(|c| format!(" Cleanup pending for {}.", c.remaining().display()))
            .unwrap_or_default()
    }
}

impl Session {
    pub(crate) fn integration_idle(&self) -> bool {
        self.prep.is_none() && !self.active() && self.flow.waiting.is_empty() && !self.flow.opening
    }

    /// 正在并入或清理。
    pub fn integrating(&self) -> bool {
        self.links.integration.is_some()
    }

    /// 同一目录前面还有并入时，下次再试。
    ///
    /// # Errors
    ///
    /// 现在不能并入时返回原因。
    pub fn begin_integration(
        &mut self,
        lead: Option<&Path>,
        running: &[(PathBuf, bool)],
        locks: &[PathBuf],
        reply: Option<&Reply>,
        consent: Option<&Consent>,
    ) -> Result<bool, String> {
        if self.integrating() {
            return Ok(false);
        }
        let reason = |tool: &str, user: &str| {
            if reply.is_some() {
                tool.to_owned()
            } else {
                user.to_owned()
            }
        };
        let invalid = |tool: &str| reason(tool, t!("git-snapshot-invalid"));
        self.check_tree().map_err(|e| invalid(&e))?;
        let w = self
            .links
            .worker
            .as_ref()
            .ok_or_else(|| invalid("Unknown task"))?;
        if w.integrated {
            return Err(reason(
                "Task already integrated",
                t!("agent-task-integrated"),
            ));
        }
        let tree = w
            .tree
            .as_ref()
            .ok_or_else(|| invalid("This is a here task, not a worktree task"))?;
        let decision = tree.decision_files();
        if !decision.is_empty() && (reply.is_some() || tree.consent().as_ref() != consent) {
            let notice = t!("agent-task-markerless-refused", files = names(decision));
            return Err(reason(
                &format!(
                    "Unresolved conflict files without markers: {}. The worktree holds only one side. Use follow_up to resolve them, or resolve them by hand and confirm the current versions in the sidebar.",
                    names(decision)
                ),
                &notice,
            ));
        }
        if tree.task.base.is_empty() {
            return Err(invalid("Unknown worktree base"));
        }
        if !self.integration_idle() {
            return Err(reason(
                "Worker is running, waiting for an answer or has queued input",
                t!("agent-task-busy"),
            ));
        }
        let target = tree
            .target
            .clone()
            .or_else(|| lead.and_then(git::find_root))
            .or_else(|| {
                saved::Saved::load()
                    .sessions
                    .into_iter()
                    .find(|r| r.backend == Backend::Claude && r.session == w.lead)
                    .and_then(|r| git::find_root(Path::new(&r.dir)))
            })
            .filter(|p| git::is_repository(p))
            .ok_or_else(|| reason("Cannot locate the lead checkout", t!("agent-task-target")))?;
        if locked(locks, &target) || locked(locks, &tree.root) {
            return Ok(false);
        }
        if running
            .iter()
            .any(|(d, _)| belongs(d, &target) || belongs(d, &tree.root))
        {
            return Err(reason(
                "A worker is running in the target checkout or worktree",
                t!("agent-task-busy"),
            ));
        }
        let subdir = tree
            .dir
            .strip_prefix(&tree.root)
            .map_err(|_| invalid("Unknown worktree subfolder"))?;
        let dir = if let Some(dir) = lead.filter(|d| belongs(d, &target)) {
            dir.to_owned()
        } else if subdir.as_os_str().is_empty() {
            target.clone()
        } else {
            target.join(subdir)
        };
        self.links.integration = Some(Box::new(Job {
            target,
            dir,
            root: tree.root.clone(),
            reply: reply.map(Arc::downgrade),
            phase: Phase::New,
            message: String::new(),
        }));
        Ok(true)
    }

    fn save_integration(&self) -> bool {
        let Some(id) = self.record_id() else {
            self.persist_worker();
            return saved::Saved::load()
                .sessions
                .iter()
                .flat_map(|r| &r.unopened)
                .any(|w| Some(w) == self.links.worker.as_deref());
        };
        let dir = saved::dir_key(&self.dir);
        self.persist_worker();
        saved::Saved::load().sessions.iter().any(|r| {
            r.backend == self.backend
                && r.session == id
                && r.dir == dir
                && r.worker == self.links.worker
                && r.task == self.task
        })
    }
}

/// 要在后台用 `git` 做的事，和它是哪段会话的：做完叫醒那段会话。
type Work = (u64, Box<dyn FnOnce(Result<git::Git, String>) + Send>);

/// 一次处理里，各窗口占着什么、要在后台做什么、要告诉用户什么。前两项由外壳填，没有窗口时是空的。
#[derive(Default)]
pub struct Windows {
    /// 各窗口里没保存的文件。
    pub dirty: Vec<PathBuf>,
    /// 各窗口和终端正开着的目录。
    pub open: Vec<PathBuf>,
    /// 要用 `Git` 在后台做的事。
    jobs: Vec<Work>,
    /// 要告诉用户的话。
    pub notices: Vec<Notice>,
    /// 目标目录变了，各窗口要刷新。
    pub refresh: bool,
}

impl Windows {
    /// 侧栏请求也在所有窗口汇合时检查占用。
    pub fn request(
        &mut self,
        live: &mut [&mut Session],
        id: u64,
        cleanup: bool,
        consent: Option<&Consent>,
    ) {
        let locks = locks(live, &[]);
        let running = running_workers(live, &[]);
        let Some(s) = live.iter_mut().find(|s| s.id == id) else {
            return;
        };
        let busy = t!("agent-task-busy").to_owned();
        let result = if !s.integration_idle() {
            Err(busy)
        } else if cleanup {
            let Some(c) = s.links.worker.as_ref().and_then(|w| w.cleanup.clone()) else {
                return;
            };
            let root = c.remaining().to_owned();
            if let Some(phase) = self.clean(id, c) {
                s.links.integration = Some(Box::new(Job {
                    target: root.clone(),
                    root,
                    dir: s.dir.clone(),
                    phase,
                    reply: None,
                    message: String::new(),
                }));
                Ok(())
            } else {
                Err(t!(
                    "agent-task-remains",
                    path = root.display().to_string(),
                    reason = t!("agent-task-open")
                ))
            }
        } else {
            match s.begin_integration(None, &running, &locks, None, consent) {
                Ok(true) => Ok(()),
                Ok(false) => Err(busy),
                Err(reason) => Err(reason),
            }
        };
        if let Err(e) = result {
            self.notices.push((NoticeKind::Warning, e));
        }
    }

    fn run<T: Send + 'static>(
        &mut self,
        id: u64,
        f: impl FnOnce(Result<git::Git, String>) -> T + Send + 'static,
    ) -> mpsc::Receiver<T> {
        let (tx, rx) = mpsc::channel();
        self.jobs.push((
            id,
            Box::new(move |git| {
                let _ = tx.send(f(git));
            }),
        ));
        rx
    }

    /// 在后台做排好的事；没有 `waker`（测试）时就地做完。
    pub fn dispatch(self, tools: &Tools, waker: Option<&Waker>) {
        for (id, job) in self.jobs {
            let tools = tools.clone();
            tools::spawn(waker.cloned(), id, move || job(tools.git()));
        }
    }

    /// 会话 `s` 刚排上的并入从这里开始。
    pub fn start(&mut self, s: &mut Session) {
        if let Some(j) = &mut s.links.integration
            && matches!(j.phase, Phase::New)
            && let Some(tree) = s.links.worker.as_ref().and_then(|w| w.tree.clone())
        {
            let target = j.target.clone();
            j.phase = Phase::Preparing(self.run(s.id, move |git| {
                let plan = git?.prepare_integration(
                    &target,
                    &tree.root,
                    &tree.task.base,
                    &tree.conflicts,
                    &Default::default(),
                )?;
                if plan.branch() != tree.task.branch {
                    return Err(t!("git-snapshot-changed").to_owned());
                }
                Ok(plan)
            }));
        }
    }

    /// 推进会话 `s` 的并入；`enabled` 是 Agent 开着，`quit` 是应用正在退出。
    pub fn advance(&mut self, s: &mut Session, enabled: bool, quit: bool) {
        let Some(mut j) = s.links.integration.take() else {
            return;
        };
        let reply = j.reply.as_ref().and_then(Weak::upgrade);
        if matches!(j.phase, Phase::New | Phase::Preparing(_))
            && j.reply.is_some()
            && (!enabled || reply.is_none())
        {
            return;
        }
        match self.poll(s, &mut j, quit) {
            None => s.links.integration = Some(j),
            Some(result) => {
                if let Some(reply) = reply {
                    let _ = reply.set(result.map_err(diagnostic));
                } else if j.reply.is_none() {
                    self.notices.push(match result {
                        Ok(msg) => (NoticeKind::Done, msg),
                        Err(msg) => (NoticeKind::Warning, msg),
                    });
                }
            }
        }
    }

    fn poll(&mut self, s: &mut Session, j: &mut Job, quit: bool) -> Option<Answer> {
        match &j.phase {
            Phase::New => return None,
            Phase::Preparing(rx) => {
                let plan = match receive(rx, false)? {
                    Ok(p) => p,
                    Err(e) => return Some(Err(e)),
                };
                if let Some(path) = self.dirty.iter().find(|p| {
                    inside(p, &j.root)
                        || (!winc_backend::is_remote(p) && {
                            let path = winc_editor::canonical_path(p);
                            plan.files()
                                .any(|file| file == *p || winc_editor::canonical_path(file) == path)
                        })
                }) {
                    return Some(Err(if j.reply.is_none() {
                        t!("agent-task-dirty", path = path.display().to_string())
                    } else {
                        format!("Unsaved editor changes in {}", path.display())
                    }));
                }
                let call = j.reply.clone();
                j.phase = Phase::Writing(self.run(s.id, move |git| {
                    if call.is_some_and(|r| r.upgrade().is_none()) {
                        return Err("Call cancelled".into());
                    }
                    git?.apply_integration(plan, &Default::default())
                }));
                return None;
            }
            Phase::Writing(rx) => {
                let result = match receive(rx, quit)? {
                    Ok(r) => r,
                    Err(e) => return Some(Err(e)),
                };
                self.refresh = true;
                let w = s.links.worker.as_mut()?;
                // 并入后更新进度，返工仍按 interrupted 征求同意。
                w.state = Progress::Done;
                match result {
                    GitIntegration::Conflicts {
                        files,
                        base,
                        worker,
                        markerless,
                    } => {
                        let tree = w.tree.as_mut()?;
                        tree.task.base = base;
                        tree.target = Some(j.target.clone());
                        s.task = Some(tree.task.clone());
                        let marked: Vec<_> = files
                            .iter()
                            .filter(|p| !markerless.contains(p))
                            .cloned()
                            .collect();
                        let marked_part = (!marked.is_empty()).then(|| {
                            format!(
                                "Conflict markers in the worktree ({} files): {}.",
                                marked.len(),
                                names(&marked)
                            )
                        });
                        let markerless_part = (!markerless.is_empty()).then(|| {
                            let commands = super::place::git_show_commands(&j.root, &markerless, Some(&worker));
                            format!(
                                "Files without conflict markers: {}. The worktree holds only one side.{} If the command fails, the worker deleted that file.",
                                names(&markerless),
                                if commands.is_empty() { String::new() } else { format!(" Use {commands} to choose a version.") }
                            )
                        });
                        let mut sentences = vec!["Target unchanged.".to_owned()];
                        if let Some(part) = marked_part {
                            sentences.push(part);
                        }
                        if let Some(part) = markerless_part {
                            sentences.push(part);
                        }
                        sentences.push("Use follow_up to have Codex resolve them preserving both sides' intent.".to_owned());
                        sentences.push("Review again and call integrate.".to_owned());
                        let message = sentences.join(" ");
                        let count = files.len();
                        let mut note = t!(
                            "agent-task-resolve",
                            files = files
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        );
                        if !markerless.is_empty() {
                            note.push(' ');
                            note.push_str(&t!(
                                "agent-task-markerless-note",
                                files = names(&markerless)
                            ));
                        }
                        tree.conflicts = files;
                        tree.markerless = Some(markerless);
                        tree.original = Some(worker);
                        tree.reworked = false;
                        s.push(super::super::EntryKind::Note, note);
                        let saved = s.save_integration();
                        if j.reply.is_none() {
                            let mut msg = t!("agent-task-conflicts", count = count);
                            if !saved {
                                msg.push(' ');
                                msg.push_str(t!("agent-task-unsaved"));
                            }
                            return Some(Err(msg));
                        }
                        if !saved {
                            return Some(Ok(format!("{message} Could not save conflict state.")));
                        }
                        return Some(Ok(message));
                    }
                    GitIntegration::Integrated { files, cleanup } => {
                        w.tree = None;
                        w.integrated = true;
                        w.cleanup = Some(cleanup);
                        s.task = None;
                        s.dir.clone_from(&j.dir);
                        let automatic = s.flow.automatic();
                        s.release();
                        if automatic {
                            s.flow.deliver();
                        }
                        let changes = if files.is_empty() {
                            "No changes.".to_owned()
                        } else {
                            format!("{} changed files: {}.", files.len(), names(&files))
                        };
                        j.message = format!(
                            "Integrated. {changes} Return with cd \"{}\" and run checks again there.",
                            s.dir.display()
                        );
                        if j.reply.is_none() {
                            j.message = if files.is_empty() {
                                t!("agent-task-empty").to_owned()
                            } else {
                                t!("agent-task-written", count = files.len())
                            };
                        }
                        if !s.save_integration() {
                            if j.reply.is_none() {
                                return Some(Err(format!(
                                    "{} {}",
                                    j.message,
                                    t!("agent-task-unsaved")
                                )));
                            }
                            j.message.push_str(" Could not save the new state.");
                        } else if !quit
                            && let Some(phase) =
                                self.clean(s.id, s.links.worker.as_ref()?.cleanup.clone()?)
                        {
                            j.phase = phase;
                            return None;
                        }
                    }
                }
            }
            Phase::Cleaning(rx) => {
                let result = receive(rx, false)?;
                self.refresh = true;
                match result {
                    Ok(()) => {
                        s.links.worker.as_mut()?.cleanup = None;
                        if !s.save_integration() && j.reply.is_none() {
                            return Some(Err(t!("agent-task-unsaved").to_owned()));
                        }
                        if j.message.is_empty() {
                            j.message = t!("agent-task-cleaned").to_owned();
                        }
                    }
                    Err(reason) if j.reply.is_none() => return Some(Err(j.remaining(s, &reason))),
                    Err(_) => {}
                }
            }
        }
        if j.reply.is_none() {
            if s.links.worker.as_ref()?.cleanup.is_some() {
                return Some(Err(j.remaining(s, t!("agent-task-open"))));
            }
            return Some(Ok(j.message.clone()));
        }
        Some(Ok(format!(
            "{}{}",
            j.message,
            s.links.worker.as_ref()?.leftover()
        )))
    }

    /// 首次清理和按记录重试都要检查当前窗口。
    pub fn clean(&mut self, id: u64, mut cleanup: SnapshotCleanup) -> Option<Phase> {
        if self
            .open
            .iter()
            .chain(&self.dirty)
            .any(|p| inside(p, cleanup.remaining()))
        {
            return None;
        }
        Some(Phase::Cleaning(self.run(id, move |git| {
            let git = git?;
            let mut result = git.cleanup_snapshot(&mut cleanup, &Default::default());
            for pause in [150, 350, 700, 1200] {
                if result
                    .as_ref()
                    .err()
                    .is_none_or(|e| e == t!("git-snapshot-changed"))
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(pause));
                result = git.cleanup_snapshot(&mut cleanup, &Default::default());
            }
            result
        })))
    }
}

impl Job {
    fn remaining(&self, s: &Session, reason: &str) -> String {
        let path = s
            .links
            .worker
            .as_ref()
            .and_then(|w| w.cleanup.as_ref())
            .map_or(self.root.as_path(), |c| c.remaining());
        let left = t!(
            "agent-task-remains",
            path = path.display().to_string(),
            reason = reason
        );
        format!("{} {left}", self.message).trim().to_owned()
    }
}

// 工具说明用英文，保留 Git 自己的诊断。
fn diagnostic(reason: String) -> String {
    if let Some(files) = reason.strip_prefix(&t!("git-snapshot-markers", path = "")) {
        format!("Conflict markers remain in the worktree: {files}")
    } else if reason == t!("git-snapshot-busy") {
        "Finish the current Git operation (merge or rebase) and resolve conflicts first.".into()
    } else if reason == t!("git-snapshot-changed") {
        "Files or branches changed. Review again before integrating.".into()
    } else if reason == t!("git-snapshot-invalid") {
        "Expected a repository with a commit and a valid snapshot worktree.".into()
    } else {
        reason
    }
}

fn receive<T>(rx: &mpsc::Receiver<Result<T, String>>, wait: bool) -> Option<Result<T, String>> {
    if wait {
        if let Ok(r) = rx.recv() {
            return Some(r);
        }
    } else {
        match rx.try_recv() {
            Ok(r) => return Some(r),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }
    Some(Err(t!("agent-task-ended").to_owned()))
}

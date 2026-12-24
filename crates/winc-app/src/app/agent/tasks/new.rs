//! 新建任务：在新工作树里让 Agent 干活。
//!
//! 输入框下面的「当前目录 / 新工作树」选了新工作树时，发出第一个问题不直接交给 Agent，而是：
//!
//! 1. 从问题里取个分支名（`agent/fix-login`，取不出来时 `agent/task`），目录按
//!    `git.worktreeRoot` 放；
//! 2. 后台 `git worktree add -b <分支> <目录> <当前分支>`，再按 `git.worktreeCopy` 复制被忽略的文件；
//! 3. 仓库有准备命令时在新工作树里运行（见 `setup`）；
//! 4. 在那个目录启动 Agent，发出问题。
//!
//! 准备期间会话是「准备中」，问题排在队里。会话可以停放（换目录、关窗口），工作树建好时由它现在的
//! 主人（窗口或 `AgentHub`）接着启动。建工作树失败时不留目录，问题放回输入框。不自动打开新窗口，
//! 也不自动删已经建好的工作树。

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use crate::app::agent::AgentEvent;
use crate::app::terminal::run::AgentSetup;
use alula_agent::chat::Chat;
use winc_editor::format::Cancel;
use winc_i18n::t;

use super::super::chat::{EntryKind, Session};
use super::setup::{Step, Stop, run_setup, sending};
use crate::app::App;
use crate::app::UserEvent;
use crate::winc::WindowProxy;

/// 会话是在哪个仓库的哪个分支上的工作树任务。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskInfo {
    /// 主工作树的目录。
    pub repo: PathBuf,
    /// 新建的分支。
    pub branch: String,
    /// 从哪个分支（或提交）建的。
    pub base: String,
}

/// 有事件时唤醒主线程。
pub(crate) type Wake = Box<dyn Fn() + Send + Sync>;

/// 发 `AgentEvent::Session(id)` 唤醒主线程。
pub(crate) fn wake_session(proxy: WindowProxy, id: u64) -> Wake {
    let proxy = std::sync::Mutex::new(proxy);
    Box::new(move || {
        if let Ok(proxy) = proxy.lock() {
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Session(id)));
        }
    })
}

/// 正在准备的工作树。
pub(crate) struct Prep {
    /// 后台做完一步送来一步。
    pub(super) steps: mpsc::Receiver<Step>,
    /// 启动 Agent 时交给它：有事件时唤醒主线程。
    pub(super) wake: Wake,
    pub(super) program: Option<PathBuf>,
    /// 失败时放回输入框的问题。
    pub(super) prompt: String,
    /// 工作树已经建好了。
    pub(super) made: bool,
    /// 正在运行的准备命令。
    pub(super) command: Option<String>,
    /// 准备命令失败了，等用户选。
    pub(super) stuck: bool,
    /// 用户不等准备命令了：它结束后照样启动 Agent。
    pub(super) skip: bool,
    /// 本轮已报告中断，继续收取建树结果，不再启动 Agent。
    pub(super) stopping: bool,
    pub(super) stop: Stop,
}

impl Prep {
    /// 还在做，不是等用户选。
    pub(crate) fn working(&self) -> bool {
        !self.stuck
    }

    /// 终止正在运行的准备命令。
    pub(super) fn interrupt(&self) {
        if self.command.is_some() {
            self.stop.0.cancel();
        }
    }
}

impl std::fmt::Debug for Prep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prep")
            .field("prompt", &self.prompt)
            .finish()
    }
}

/// 准备的结果。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Prepared {
    /// 还在做。
    Not,
    /// 建好了，Agent 启动了（或启动失败，已写在对话里）。
    Ready,
    /// 失败了：问题要放回输入框。
    Failed(String),
    /// 准备命令失败了，等用户选重试还是跳过；问题还排着。
    Stuck,
}

/// 从问题 `prompt` 取分支名：英文和数字的前几个词，用 `-` 连起来，放在 `agent/` 下；取不出来时
/// （例如全是中文）用 `task`。和 `taken` 里的重名时加序号。
pub(crate) fn branch_name(prompt: &str, taken: impl Fn(&str) -> bool) -> String {
    let words: Vec<String> = (prompt.split(|c: char| !c.is_ascii_alphanumeric()))
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .take(5)
        .collect();
    let mut slug = String::new();
    for word in &words {
        if !slug.is_empty() && slug.len() + 1 + word.len() > 32 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word[..word.len().min(32)]);
    }
    if slug.is_empty() {
        slug = "task".to_owned();
    }
    let base = format!("agent/{slug}");
    let mut name = base.clone();
    let mut n = 2;
    while taken(&name) {
        name = format!("{base}-{n}");
        n += 1;
    }
    name
}

pub(super) struct TreeJob {
    id: u64,
    task: TaskInfo,
    dir: PathBuf,
    snapshot: Option<(PathBuf, PathBuf)>,
    /// 手机上要的：分支名和基准到后台再定。
    pub(super) phone: Option<super::new_by_phone::Place>,
    setup: Option<AgentSetup>,
    sender: mpsc::Sender<Step>,
    wake: Wake,
    cancel: Cancel,
}

impl TreeJob {
    fn create(
        &mut self,
        git: &winc_editor::git::Git,
        target: &str,
        globs: &[String],
    ) -> Result<String, String> {
        let mut target = target.to_owned();
        if let Some(place) = self.phone.take() {
            (self.task, self.dir) = place.settle(git, &self.task, &self.cancel)?;
            let TaskInfo { branch, base, .. } = self.task.clone();
            let _ = (self.sender).send(Step::Snapshot(branch, base, self.dir.clone()));
            (self.wake)();
            // 只用于本机的仓库，不用换算路径。
            target = self.dir.display().to_string();
        }
        let TaskInfo { repo, branch, base } = &self.task;
        let dir = &self.dir;
        let source = if let Some((root, subdir)) = &self.snapshot {
            if !git.supports_snapshots(root, &self.cancel) {
                return Err(t!("agent-lead-git-version").into());
            }
            let base = git.snapshot(root, &self.cancel).map_err(|error| {
                if git.known_untrusted(root).is_none()
                    && git
                        .status(root, &self.cancel)
                        .is_ok_and(|status| status.oid.is_none())
                {
                    t!("git-snapshot-invalid").to_owned()
                } else {
                    error
                }
            })?;
            let branches = git.branches(root, &self.cancel)?;
            let mut name = branch.clone();
            let mut n = 2;
            while branches
                .iter()
                .any(|b| !b.remote && b.name.eq_ignore_ascii_case(&name))
            {
                name = format!("{branch}-alt{n}");
                n += 1;
            }
            if self.cancel.is_cancelled() {
                return Err(t!("agent-chat-interrupted").into());
            }
            // 不在 Git 登记工作树的中途杀进程。停止后保留已经建好的树。
            if let Err(error) =
                git.add_snapshot_worktree(root, dir, &name, &base, &Cancel::default())
            {
                // Git 可能已建分支才发现目录无法写入。只删除仍指向本次快照的引用。
                if !winc_editor::git::is_repository(dir) {
                    let _ = git.operate(
                        root,
                        &["update-ref", "-d", &format!("refs/heads/{name}"), &base],
                    );
                }
                return Err(error);
            }
            let cwd = dir.join(subdir);
            let cwd = if winc_backend::fs::is_dir(&cwd) {
                cwd
            } else {
                dir.clone()
            };
            let _ = self.sender.send(Step::Snapshot(name, base, cwd));
            (self.wake)();
            root
        } else {
            git.operate(
                repo,
                &[
                    "worktree",
                    "add",
                    "-b",
                    branch,
                    "--end-of-options",
                    &target,
                    base,
                ],
            )?;
            repo
        };
        Ok(match git.copy_ignored(source, dir, globs, &self.cancel) {
            Ok(0) => String::new(),
            Ok(n) => t!("git-worktree-copied-ignored", count = n),
            Err(e) => e,
        })
    }
}

impl Session {
    pub(super) fn prepare_tree(
        &mut self,
        proxy: Option<WindowProxy>,
        program: Option<PathBuf>,
        prompt: &str,
        dir: PathBuf,
        setup: Option<AgentSetup>,
        snapshot: Option<(PathBuf, PathBuf)>,
    ) -> TreeJob {
        let (sender, steps) = mpsc::channel();
        let wake = || -> Wake {
            match proxy.clone() {
                Some(p) => wake_session(p, self.id),
                None => Box::new(|| {}),
            }
        };
        let stop = Stop::default();
        let cancel = stop.0.clone();
        self.prep = Some(Prep {
            steps,
            wake: wake(),
            program,
            prompt: prompt.to_owned(),
            made: false,
            command: None,
            stuck: false,
            skip: false,
            stopping: false,
            stop,
        });
        TreeJob {
            id: self.id,
            task: self.task.clone().unwrap(),
            dir,
            snapshot,
            phone: None,
            setup,
            sender,
            wake: wake(),
            cancel,
        }
    }

    #[cfg(test)]
    pub(in crate::app::agent) fn manual_prep(&mut self) -> (mpsc::Sender<Step>, Cancel) {
        let dir = self.dir.clone();
        let job = self.prepare_tree(None, Some(dir.join("missing-codex")), "", dir, None, None);
        (job.sender, job.cancel)
    }

    /// 处理后台送来的进展；准备好了就启动 Agent，排着的问题发出去。
    pub(crate) fn poll_prep(&mut self) -> Prepared {
        loop {
            let Some(prep) = self.prep.as_ref().filter(|p| !p.stuck) else {
                return Prepared::Not;
            };
            let step = match prep.steps.try_recv() {
                Ok(step) => step,
                Err(mpsc::TryRecvError::Empty) => return Prepared::Not,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let lost = t!("agent-task-lost").to_owned();
                    if prep.made {
                        Step::Done(alula_agent::chat::ToolOutcome {
                            exit: None,
                            status: "failed".into(),
                            output: lost,
                        })
                    } else {
                        Step::Failed(lost)
                    }
                }
            };
            self.touched = Some(std::time::Instant::now());
            if let Some(result) = self.prep_step(step) {
                return result;
            }
        }
    }

    /// 在 `self.dir` 启动选中的 Agent，`resume` 是要续上的历史会话。失败时写进对话，返回要提示的话。
    pub(in crate::app::agent) fn launch(
        &mut self,
        wake: Wake,
        program: Option<PathBuf>,
        resume: Option<&str>,
    ) -> Result<(), String> {
        use alula_agent::chat::Capability;

        let wake = self.commands_watch.share(wake);
        let backend = self.backend;
        // 对话还在（会话停下了）：续上同一个会话，Agent 才记得前面说过什么。
        // 追问没有会话文件，续不上。
        let continued = self.restart_id().map(str::to_owned);
        let resume = resume.or(continued.as_deref());
        if let Some(id) = resume
            && self.name.is_none()
        {
            self.name = crate::app::agent::chat::saved_name(backend, id);
        }
        self.flow.resume = resume.map(str::to_owned);
        // 上次启动已经读回来的历史还在对话里，不再接一遍。
        let blank =
            (self.entries.iter()).all(|e| matches!(e.kind, EntryKind::Note | EntryKind::Error));
        self.flow.restore_history = (self.pending_fork().is_some() && self.no_talk())
            || (resume.is_some() && self.session.is_none() && blank);
        let settings = self.settings();
        let program = program.as_deref();
        let started = if self.side {
            self.note_side_restart();
            Chat::start_read_only(backend, &self.dir, &settings, program, wake)
        } else if let Some(source) = self.pending_fork() {
            let before = self.flow.fork_before.as_deref();
            Chat::fork(backend, &self.dir, &settings, source, before, program, wake)
        } else if self.can_lead() && self.links.leads {
            Chat::start_with_tools(
                backend,
                &self.dir,
                &settings,
                resume,
                program,
                crate::app::agent::chat::lead::tools(),
                self.links.parent.as_deref(),
                wake,
            )
        } else {
            Chat::start(backend, &self.dir, &settings, resume, program, wake)
        };
        match started {
            Ok(chat) => {
                self.flow.opening = backend.supports(Capability::WaitForReady);
                self.flow.failed = false;
                self.login_required = false;
                self.fault_launched();
                self.chat = Some(chat);
                self.links.stopped = false;
                Ok(())
            }
            Err(e) => {
                self.flow.failed = backend.supports(Capability::WaitForReady);
                let message = self.open_error(crate::app::agent::oneshot::start_error(backend, &e));
                self.push(EntryKind::Error, message.clone());
                self.start_fault(&e);
                Err(message)
            }
        }
    }
}

impl App {
    /// 输入框下面能选「新工作树」：Agent 开着、本机目录在 Git 仓库里、这段会话还什么都没问过
    /// （打开面板时预先启动的 Agent 不算；建工作树失败后留下的说明也不算，这样再发一次还是去建）。
    pub(crate) fn agent_task_place_shown(&self) -> bool {
        let chat = &self.agent.chat;
        self.agent_wanted()
            && self
                .git
                .root
                .as_deref()
                .is_some_and(|r| !winc_backend::is_remote(r))
            && (chat.entries.iter()).all(|e| matches!(e.kind, EntryKind::Note | EntryKind::Error))
            && !chat.busy()
            && chat.prep.is_none()
            && chat.pending_fork().is_none()
            && chat.task.is_none()
            && !chat.side
            && chat.links.worker.is_none()
    }

    /// 选了「新工作树」，发出问题时建工作树（见本模块）。
    pub(crate) fn agent_wants_worktree(&self) -> bool {
        self.agent.view.new_worktree && self.agent_task_place_shown()
    }

    /// 主目录有没提交的改动：新工作树里看不到它们，菜单里写明。
    pub(crate) fn agent_task_dirty(&self) -> bool {
        self.git
            .status
            .as_ref()
            .is_some_and(|s| !s.entries.is_empty())
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "只用于本机目录：远端仓库不显示「新工作树」"
    )]
    /// 把第一个问题 `prompt`（界面上显示 `shown`，发给 Agent 的是 `input`）变成工作树任务：
    /// 后台建工作树，建好后启动 Agent 发出去。返回是否开始了。
    pub(in crate::app::agent) fn start_agent_task(
        &mut self,
        prompt: &str,
        shown: String,
        input: Vec<alula_agent::chat::Input>,
    ) -> bool {
        let Some(proxy) = self.link.proxy.clone() else {
            return false;
        };
        let Some(repo) = self.worktree_main_path().map(Path::to_path_buf) else {
            return false;
        };
        // 基准：当前分支；分离的 `HEAD` 或还不知道时用 `HEAD`。
        let base = match self.git.status.as_ref().and_then(|s| s.head.as_ref()) {
            Some(winc_editor::git::Head::Branch(name)) => name.clone(),
            _ => "HEAD".to_owned(),
        };
        let branches: Vec<String> = (self.git.branches.iter())
            .filter(|b| !b.remote)
            .map(|b| b.name.clone())
            .collect();
        let branch = branch_name(prompt, |name| {
            branches.iter().any(|b| b == name)
                || self.new_worktree_dir(name).is_some_and(|d| d.exists())
        });
        let Some(dir) = self.new_worktree_dir(&branch) else {
            return false;
        };
        let program = self.agent_program(self.agent.chat.backend);
        // 只运行同意过的；没同意过的在这之前已经问过了。
        let setup = (!self.agent.view.skip_setup)
            .then(|| self.approved_agent_setup(&repo))
            .flatten();
        let chat = &mut self.agent.chat;
        // 打开面板时在主目录预先启动的 Agent 不要了：建好工作树后在那里另起。
        if chat.chat.take().is_some()
            && let Some(id) = chat.session.take()
        {
            crate::app::agent::chat::forget(chat.backend, &id);
        }
        chat.flow.opening = false;
        chat.flow.failed = false;
        chat.flow.resume = None;
        chat.dir.clone_from(&dir);
        chat.task = Some(TaskInfo {
            repo: repo.clone(),
            branch: branch.clone(),
            base: base.clone(),
        });
        let job = chat.prepare_tree(Some(proxy), program, prompt, dir, setup, None);
        chat.saved_title = prompt.lines().next().map(str::to_owned);
        chat.push(
            EntryKind::Note,
            t!(
                "agent-task-creating",
                branch = branch.as_str(),
                base = base.as_str()
            ),
        );
        chat.flow.enqueue(shown, input);
        self.agent.view.new_worktree = false;

        self.spawn_tree(job);
        true
    }

    pub(in crate::app::agent) fn prepare_worker_tree(
        &mut self,
        s: &mut Session,
        plan: super::super::chat::lead::Plan,
        proxy: Option<WindowProxy>,
    ) {
        let dir = s
            .links
            .worker
            .as_ref()
            .unwrap()
            .tree_root()
            .unwrap()
            .to_owned();
        let job = s.prepare_tree(
            proxy,
            self.agent_program(s.backend),
            "",
            dir,
            plan.setup,
            Some((plan.root, plan.subdir)),
        );
        self.spawn_tree(job);
    }

    pub(super) fn spawn_tree(&mut self, mut job: TreeJob) {
        let shell = self.format.formatter.shell().clone();
        let globs = self.config.git_worktree_copy.clone();
        let target = self.git_path_arg(&job.dir);
        self.spawn_git(UserEvent::Agent(AgentEvent::Session(job.id)), move |git| {
            let result = git
                .map_err(|e| crate::app::git::unusable(&e))
                .and_then(|git| job.create(&git, &target, &globs));
            let send = sending(job.sender, job.wake);
            match result {
                Ok(summary) => send(Step::Made(summary)),
                Err(error) => return send(Step::Failed(error)),
            }
            if job.cancel.is_cancelled() {
                return;
            }
            match job.setup {
                Some(setup) => run_setup(&shell, &setup, &job.dir, &job.cancel, send),
                None => send(Step::Ready),
            }
        });
    }

    /// 本窗口的会话准备好了没有；失败时把问题放回输入框（输入框空着时）。
    pub(in crate::app::agent) fn poll_agent_prep(&mut self) {
        let prepared = self.agent.chat.poll_prep();
        if let Prepared::Failed(prompt) = prepared
            && self.agent.view.input.text().trim().is_empty()
        {
            self.agent.view.input.set_text(&prompt);
            let end = self.agent.view.input.text().chars().count();
            self.agent.view.input.set_caret(end, false);
            self.agent.view.new_worktree = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::hub::tests::fake_claude;
    use crate::app::agent::tasks::TaskState;

    /// 一段在 `dir` 准备工作树的会话，问题已经排好；返回送进展的一端。
    fn preparing(dir: &Path) -> (Session, mpsc::Sender<Step>) {
        let (sender, steps) = mpsc::channel();
        let mut session = Session::default();
        session.dir = dir.to_path_buf();
        session.task = Some(TaskInfo {
            repo: dir.to_path_buf(),
            branch: "agent/fix".into(),
            base: "dev".into(),
        });
        session.prep = Some(Prep {
            steps,
            wake: Box::new(|| {}),
            program: Some(fake_claude(dir)),
            prompt: "fix it".into(),
            made: false,
            command: None,
            stuck: false,
            skip: false,
            stopping: false,
            stop: Stop::default(),
        });
        session.queue_for_test("fix it");
        (session, sender)
    }

    #[test]
    fn the_agent_starts_in_the_worktree_once_it_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, sender) = preparing(dir.path());
        assert_eq!(session.task_state(), TaskState::Preparing);
        assert_eq!(session.poll_prep(), Prepared::Not);
        sender.send(Step::Made("copied 2 files".into())).unwrap();
        assert_eq!(session.poll_prep(), Prepared::Not);
        sender.send(Step::Ready).unwrap();
        assert_eq!(session.poll_prep(), Prepared::Ready);
        assert!(session.prep.is_none() && session.chat.is_some());
        assert!(session.task.is_some(), "还是工作树任务");
        let kinds: Vec<EntryKind> = session.entries.iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [EntryKind::Note, EntryKind::User],
            "说了建好了，问题发出去了"
        );
        assert!(session.entries[0].text.contains("copied 2 files"));
        assert_eq!(session.task_state(), TaskState::Running);
    }

    #[test]
    fn a_failed_worktree_gives_the_prompt_back() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, sender) = preparing(dir.path());
        sender.send(Step::Failed("branch exists".into())).unwrap();
        assert_eq!(session.poll_prep(), Prepared::Failed("fix it".into()));
        assert!(session.chat.is_none() && session.task.is_none());
        assert_eq!(session.task_state(), TaskState::Failed);
        assert!(!session.send_waiting(), "排着的问题丢掉了");
        assert!(session.entries.iter().any(|e| e.kind == EntryKind::Error));

        // 准备的线程没了也算失败。
        let (mut session, sender) = preparing(dir.path());
        drop(sender);
        assert!(matches!(session.poll_prep(), Prepared::Failed(_)));
    }

    fn setup_done(exit: Option<i64>, status: &str) -> Step {
        Step::Done(alula_agent::chat::ToolOutcome {
            exit,
            status: status.into(),
            output: String::new(),
        })
    }

    #[test]
    fn a_failed_setup_command_waits_and_can_be_skipped() {
        use crate::app::agent::tasks::SetupState;

        let dir = tempfile::tempdir().unwrap();
        let (mut session, sender) = preparing(dir.path());
        assert_eq!(session.setup_state(), None, "还在建工作树");
        for step in [
            Step::Made(String::new()),
            Step::Command("npm install".into()),
            Step::Output("added 3".into()),
        ] {
            sender.send(step).unwrap();
        }
        assert_eq!(session.poll_prep(), Prepared::Not);
        assert_eq!(session.setup_state(), Some(SetupState::Running));
        assert_eq!(session.task_state(), TaskState::Preparing);
        sender.send(setup_done(Some(1), "completed")).unwrap();
        assert_eq!(session.poll_prep(), Prepared::Stuck);
        assert_eq!(session.setup_state(), Some(SetupState::Stuck));
        session.unseen = None;
        assert_eq!(session.task_state(), TaskState::Failed, "看过也还是出错");
        let tool = session.entries[1].tool.as_ref().unwrap();
        assert!(!tool.ok && tool.detail.contains("added 3"), "{tool:?}");
        assert!(session.chat.is_none() && session.task.is_some());

        session.skip_setup();
        assert!(session.prep.is_none() && session.chat.is_some());
        assert_eq!(session.task_state(), TaskState::Running, "问题发出去了");
    }

    #[test]
    fn skipping_a_running_setup_stops_it_first() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, sender) = preparing(dir.path());
        sender.send(Step::Made(String::new())).unwrap();
        sender.send(Step::Command("sleep".into())).unwrap();
        session.poll_prep();
        let cancel = session.prep.as_ref().unwrap().stop.0.clone();
        session.skip_setup();
        assert!(cancel.is_cancelled());
        assert!(session.chat.is_none(), "等它结束");
        sender.send(setup_done(None, "interrupted")).unwrap();
        assert_eq!(session.poll_prep(), Prepared::Ready);
        assert!(session.chat.is_some());

        // 移除任务、退出时先终止命令，停下来等用户选，不启动 Agent。
        let (mut session, sender) = preparing(dir.path());
        assert!(session.active(), "退出前要问");
        sender.send(Step::Made(String::new())).unwrap();
        sender.send(Step::Command("sleep".into())).unwrap();
        session.poll_prep();
        session.release();
        assert!(session.prep.as_ref().unwrap().stop.0.is_cancelled());
        sender.send(setup_done(None, "interrupted")).unwrap();
        assert_eq!(session.poll_prep(), Prepared::Stuck);
        assert!(session.chat.is_none() && !session.active());

        // 会话不要了：正在运行的命令跟着终止。
        let (session, _sender) = preparing(dir.path());
        let cancel = session.prep.as_ref().unwrap().stop.0.clone();
        drop(session);
        assert!(cancel.is_cancelled());
    }

    #[test]
    fn the_branch_comes_from_the_words_of_the_prompt() {
        let none = |_: &str| false;
        assert_eq!(
            branch_name("Fix the login timeout, please!", none),
            "agent/fix-the-login-timeout-please"
        );
        assert_eq!(branch_name("修复 login 超时 bug", none), "agent/login-bug");
        assert_eq!(branch_name("修复登录超时", none), "agent/task");
        let taken = |n: &str| n == "agent/task" || n == "agent/task-2";
        assert_eq!(branch_name("修", taken), "agent/task-3");
        let long = "aaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbb cc";
        assert_eq!(branch_name(long, none), "agent/aaaaaaaaaaaaaaaaaaaa");
    }
}

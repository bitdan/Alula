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

use std::path::PathBuf;
use std::sync::mpsc;

use crate::tools::{self, Tools};
use crate::{AgentSettings, Wake, Waker};
use alula_agent::chat::Chat;
use winc_editor::format::Cancel;
use winc_editor::git::Git;
use winc_i18n::t;

use super::super::chat::{EntryKind, Session};
use super::setup::{Setup, Step, Stop, run_setup, sending};

/// 会话是在哪个仓库的哪个分支上的工作树任务。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskInfo {
    /// 主工作树的目录。
    pub repo: PathBuf,
    /// 新建的分支。
    pub branch: String,
    /// 从哪个分支（或提交）建的。
    pub base: String,
}

/// 正在准备的工作树。
pub struct Prep {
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
    /// 准备命令没人同意过，还在问；这时什么都没开始。
    pub(super) consent: Option<super::consent::Consent>,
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
pub enum Prepared {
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
pub fn branch_name(prompt: &str, taken: impl Fn(&str) -> bool) -> String {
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

/// 要在后台建的工作树，见 [`TreeJob::run`]。
pub struct TreeJob {
    /// 哪段会话的。
    pub id: u64,
    task: TaskInfo,
    /// 工作树要建在哪里。
    pub dir: PathBuf,
    snapshot: Option<(PathBuf, PathBuf)>,
    /// 手机上要的：分支名和基准到后台再定。
    pub(super) phone: Option<super::new_by_phone::Place>,
    setup: Option<Setup>,
    sender: mpsc::Sender<Step>,
    wake: Wake,
    cancel: Cancel,
}

impl TreeJob {
    /// 在后台建工作树，进展送给会话；没有 `waker`（测试）时就地做完。
    pub fn spawn(self, settings: &AgentSettings, waker: Option<Waker>) {
        let tools = settings.tools.clone();
        tools::spawn(waker, self.id, move || self.run(&tools));
    }

    /// 建工作树，再在里面运行准备命令。
    fn run(mut self, tools: &Tools) {
        let result = (tools.git()).and_then(|git| self.create(&git, tools.worktree_copy()));
        let send = sending(self.sender, self.wake);
        match result {
            Ok(summary) => send(Step::Made(summary)),
            Err(error) => return send(Step::Failed(error)),
        }
        if self.cancel.is_cancelled() {
            return;
        }
        match self.setup {
            Some(setup) => run_setup(&tools.shell, &setup, &self.dir, &self.cancel, send),
            None => send(Step::Ready),
        }
    }

    fn create(&mut self, git: &Git, globs: &[String]) -> Result<String, String> {
        if let Some(place) = self.phone.take() {
            (self.task, self.dir) = place.settle(git, &self.task, &self.cancel)?;
            let TaskInfo { branch, base, .. } = self.task.clone();
            let _ = (self.sender).send(Step::Snapshot(branch, base, self.dir.clone()));
            (self.wake)();
        } else if self.snapshot.is_none()
            && let Some(base) = git.task_base(&self.task.repo)
        {
            self.task.base.clone_from(&base);
            let _ = self.sender.send(Step::Snapshot(
                self.task.branch.clone(),
                base,
                self.dir.clone(),
            ));
            (self.wake)();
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
            let target = tools::path_arg(repo, dir);
            git.operate(
                repo,
                &[
                    "worktree",
                    "add",
                    "--no-track",
                    "-b",
                    branch,
                    "--end-of-options",
                    &target,
                    base,
                ],
            )?;
            repo
        };
        let mut note = match git.copy_ignored(source, dir, globs, &self.cancel) {
            Ok(0) => String::new(),
            Ok(n) => t!("git-worktree-copied-ignored", count = n),
            Err(e) => e,
        };
        if self.snapshot.is_none()
            && !crate::data::testing()
            && alula_workspace::Snapshot::capture(git, dir)
                .and_then(|s| s.save(dir, branch).map_err(|e| e.to_string()))
                .is_err()
        {
            if !note.is_empty() {
                note.push(' ');
            }
            note.push_str(t!("workspace-no-snapshot"));
        }
        Ok(note)
    }
}

impl Session {
    /// 普通会话和指挥派下的快照工作由各自的启动流程管理。
    pub fn workspace_valid(&self) -> bool {
        self.workspace_start
            .as_ref()
            .is_none_or(|(root, start)| self.dir.starts_with(root) && start.still_here(root))
            && self.task.as_ref().is_none_or(|task| {
                self.links.worker.is_some()
                    || alula_workspace::matches_task(&task.repo, &self.dir, &task.branch)
            })
    }

    pub(super) fn prepare_tree(
        &mut self,
        waker: Option<Waker>,
        settings: &AgentSettings,
        prompt: &str,
        dir: PathBuf,
        setup: Option<Setup>,
        snapshot: Option<(PathBuf, PathBuf)>,
    ) -> TreeJob {
        let (sender, steps) = mpsc::channel();
        let wake = || -> Wake {
            match &waker {
                Some(waker) => waker.session(self.id),
                None => Box::new(|| {}),
            }
        };
        let stop = Stop::default();
        let cancel = stop.0.clone();
        self.commands_watch.use_tools(&settings.tools);
        self.prep = Some(Prep {
            steps,
            wake: wake(),
            program: settings.program(self.backend),
            prompt: prompt.to_owned(),
            made: false,
            command: None,
            stuck: false,
            skip: false,
            stopping: false,
            stop,
            consent: None,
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

    /// 变成工作树任务 `task`，返回要在后台建的工作树；第一个问题由调用方接着排上。
    pub fn begin_tree_task(
        &mut self,
        waker: Option<Waker>,
        settings: &AgentSettings,
        prompt: &str,
        task: TaskInfo,
        dir: PathBuf,
        setup: Option<Setup>,
    ) -> TreeJob {
        // 打开面板时在主目录预先启动的 Agent 不要了：建好工作树后在那里另起。
        if self.chat.take().is_some()
            && let Some(id) = self.session.take()
        {
            crate::chat::forget(self.backend, &id);
        }
        self.flow.opening = false;
        self.flow.failed = false;
        self.flow.resume = None;
        self.workspace_isolate = None;
        self.existing_tree = None;
        self.workspace_start = None;
        self.dir.clone_from(&dir);
        let creating = t!("agent-task-creating", branch = task.branch.as_str());
        self.task = Some(task);
        let job = self.prepare_tree(waker, settings, prompt, dir, setup, None);
        self.saved_title = prompt.lines().next().map(str::to_owned);
        self.push(EntryKind::Note, creating);
        job
    }

    /// 按 `plan` 为派下来的活准备工作树。
    pub(crate) fn prepare_worker_tree(
        &mut self,
        plan: super::super::chat::lead::Plan,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) -> TreeJob {
        let dir = self
            .links
            .worker
            .as_ref()
            .unwrap()
            .tree_root()
            .unwrap()
            .to_owned();
        self.prepare_tree(
            waker,
            settings,
            "",
            dir,
            plan.setup,
            Some((plan.root, plan.subdir)),
        )
    }

    /// 测试用：进展由测试送来，不真的建工作树。
    #[cfg(any(test, feature = "test-support"))]
    pub fn manual_prep(&mut self) -> (mpsc::Sender<Step>, Cancel) {
        let dir = self.dir.clone();
        let settings = AgentSettings::with_program(self.backend, dir.join("missing-codex"));
        let job = self.prepare_tree(None, &settings, "", dir, None, None);
        (job.sender, job.cancel)
    }

    /// 处理后台送来的进展；准备好了就启动 Agent，排着的问题发出去。
    pub fn poll_prep(&mut self) -> Prepared {
        loop {
            let Some(prep) = self
                .prep
                .as_ref()
                .filter(|p| !p.stuck && p.consent.is_none())
            else {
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
            self.touched = Some(crate::chat::saved_now());
            if let Some(result) = self.prep_step(step) {
                return result;
            }
        }
    }

    /// 在 `self.dir` 启动选中的 Agent，`resume` 是要续上的历史会话。失败时写进对话，返回要提示的话。
    ///
    /// # Errors
    ///
    /// 启动不了时返回错误。
    pub fn launch(
        &mut self,
        wake: Wake,
        program: Option<PathBuf>,
        resume: Option<&str>,
    ) -> Result<(), String> {
        self.launch_chat(wake, program, resume, false)
    }

    pub(crate) fn launch_chat(
        &mut self,
        wake: Wake,
        program: Option<PathBuf>,
        resume: Option<&str>,
        suggestions: bool,
    ) -> Result<(), String> {
        use alula_agent::chat::Capability;

        if !self.workspace_valid() {
            let message = t!("workspace-mismatch");
            self.flow.failed = true;
            self.flow.resume = resume.map(str::to_owned);
            self.push(EntryKind::Error, message);
            return Err(message.to_owned());
        }
        let wake = self.commands_watch.share(wake);
        let backend = self.backend;
        // 对话还在（会话停下了）：续上同一个会话，Agent 才记得前面说过什么。
        // 追问没有会话文件，续不上。
        let continued = self.restart_id().map(str::to_owned);
        let resume = resume.or(continued.as_deref());
        if let Some(id) = resume
            && self.name.is_none()
        {
            self.name = crate::chat::saved_name(backend, id);
        }
        self.flow.resume = resume.map(str::to_owned);
        // 上次启动已经读回来的历史还在对话里，不再接一遍。
        let blank =
            (self.entries.iter()).all(|e| matches!(e.kind, EntryKind::Note | EntryKind::Error));
        self.flow.restore_history = (self.pending_fork().is_some() && self.no_talk())
            || (resume.is_some() && self.session.is_none() && blank);
        let settings = self.launch_settings(resume);
        let program = program.as_deref();
        let started = if self.side {
            self.note_side_restart();
            Chat::start_read_only(backend, &self.dir, &settings, program, wake)
        } else if let Some(source) = self.pending_fork() {
            let cut = self.flow.fork_cut.as_ref();
            Chat::fork(backend, &self.dir, &settings, source, cut, program, wake)
        } else {
            let lead = self.can_lead() && self.links.leads;
            Chat::start_with_tools(
                backend,
                &self.dir,
                &settings,
                resume,
                program,
                if lead {
                    crate::chat::lead::tools()
                } else {
                    Vec::new()
                },
                self.links.parent.as_deref().filter(|_| lead),
                suggestions,
                wake,
            )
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
                let message = self.open_error(crate::oneshot::start_error(backend, &e));
                self.push(EntryKind::Error, message.clone());
                self.start_fault(&e);
                Err(message)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::hub::test_support::fake_claude;
    use crate::tasks::TaskState;

    /// 一段在 `dir` 准备工作树的会话，问题已经排好；返回送进展的一端。
    fn preparing(dir: &Path) -> (Session, mpsc::Sender<Step>) {
        let (sender, steps) = mpsc::channel();
        let mut session = Session::default();
        session.dir = dir.to_path_buf();
        let repo = dir.join("fixture");
        let admin = repo.join(".git/worktrees/task");
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::write(dir.join(".git"), "gitdir: fixture/.git/worktrees/task").unwrap();
        std::fs::write(admin.join("HEAD"), "ref: refs/heads/agent/fix").unwrap();
        std::fs::write(admin.join("commondir"), "../..").unwrap();
        std::fs::write(admin.join("gitdir"), dir.join(".git").to_str().unwrap()).unwrap();
        session.task = Some(TaskInfo {
            repo,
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
            consent: None,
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
    fn switched_branch_blocks_launch_and_keeps_the_first_question() {
        let dir = tempfile::tempdir().unwrap();
        let (mut session, sender) = preparing(dir.path());
        std::fs::write(
            dir.path().join("fixture/.git/worktrees/task/HEAD"),
            "ref: refs/heads/other",
        )
        .unwrap();
        sender.send(Step::Ready).unwrap();
        session.poll_prep();
        assert!(session.chat.is_none());
        assert!(session.flow.failed);
        assert!(session.flow.next_label().is_some());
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
        use crate::tasks::SetupState;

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

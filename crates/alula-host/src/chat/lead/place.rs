//! 派活前核对仓库和准备命令，接受后由后台建树。
use super::*;
use crate::hub::Seat;
use crate::tasks::{Setup, SetupApprovals, TaskInfo, TreeJob};
use crate::{AgentSettings, Waker};
use std::path::Path;
use winc_editor::git;

/// 派活要用的新工作树：从哪里建、放在哪里。
#[derive(Clone, Debug)]
pub struct Plan {
    /// 派活的会话所在的工作树。
    pub root: PathBuf,
    repo: PathBuf,
    /// 新工作树放在这个目录下。
    pub parent: PathBuf,
    /// 建好后运行的准备命令。
    pub setup: Option<Setup>,
    /// 准备命令还没同意过时，问用户要写明的内容。
    pub detail: Option<String>,
    pub(crate) subdir: PathBuf,
}

fn local(dir: &Path) -> bool {
    !winc_backend::is_remote(dir) && winc_editor::wsl::locate_here(dir).is_none()
}

impl Plan {
    pub(super) fn unapproved(&self) -> Option<&winc_config::RunConfig> {
        self.detail.as_ref()?;
        Some(self.setup.as_ref()?.config())
    }
}

impl Session {
    /// 指挥会话启动前算出新工作树放在哪；`folder` 是设置里的目录，`home` 是用户目录。
    pub(crate) fn configure_lead(&mut self, folder: Option<&str>, home: Option<&Path>) {
        if self.links.leads && local(&self.dir) {
            self.links.parent = git::project_root(&self.dir)
                .map(|repo| git::worktree_parent(&git::worktree_anchor(&repo), folder, home));
        }
    }

    /// 本会话派的活要在新工作树里做时，从哪里建、放在哪里、运行什么准备命令。
    ///
    /// # Errors
    ///
    /// 这个目录不能用工作树时返回原因。
    pub fn tree_plan(
        &self,
        settings: &AgentSettings,
        approvals: &impl SetupApprovals,
    ) -> Result<Plan, String> {
        if !local(&self.dir) {
            return Err("Remote and WSL folders cannot use worktrees. Use here.".into());
        }
        let missing = "Not a local Git repository. Use here.";
        let root = git::find_root(&self.dir).ok_or(missing)?;
        let repo = git::project_root(&root).ok_or(missing)?;
        let parent = self.links.parent.clone().unwrap_or_else(|| {
            git::worktree_parent(
                &git::worktree_anchor(&repo),
                settings.worktree_root.as_deref(),
                settings.home.as_deref(),
            )
        });
        if !local(&parent) {
            return Err("Worktrees require a local destination. Use here.".into());
        }
        let (setup, detail) = if let Some((setup, detail)) = approvals.unapproved(&repo) {
            (Some(setup), Some(detail))
        } else {
            (approvals.approved(&repo), None)
        };
        let subdir = self
            .dir
            .strip_prefix(&root)
            .map_err(|_| missing)?
            .to_path_buf();
        Ok(Plan {
            root,
            repo,
            parent,
            setup,
            detail,
            subdir,
        })
    }

    /// 有要在新工作树里做的活等着派时，先算好放在哪里。
    fn prepare_calls(&mut self, settings: &AgentSettings, approvals: &impl SetupApprovals) {
        if self.needs_plan() {
            self.links.plan = Some(self.tree_plan(settings, approvals));
        }
    }

    /// 派下来的活接受了：返回要在后台建的工作树。没同意过的准备命令写在派活的审批里，接受就是同意。
    pub fn start_delegated_tree(
        &mut self,
        settings: &AgentSettings,
        waker: Option<Waker>,
        approvals: &mut impl SetupApprovals,
    ) -> Option<TreeJob> {
        let plan = self.links.pending.take()?;
        if !self.worker_running() {
            return None;
        }
        if let Some(config) = plan.unapproved() {
            approvals.approve(&plan.repo, config);
        }
        Some(self.prepare_worker_tree(plan, settings, waker))
    }
}

/// 执行者的工作树。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// 工作树的根目录。
    pub root: PathBuf,
    /// 并入到哪里；还没并入过时为 `None`。
    pub target: Option<PathBuf>,
    /// 上次并入时冲突的文件。
    pub conflicts: Vec<PathBuf>,
    /// 冲突的文件里没有冲突标记的；没查过时为 `None`。
    pub markerless: Option<Vec<PathBuf>>,
    /// 冲突时执行者那一边的提交号。
    pub original: Option<String>,
    /// 冲突后已完成一轮，仍保留文件名供并入时检查标记。
    pub reworked: bool,
    /// 执行者工作的目录，可能是根目录下面的一层。
    pub dir: PathBuf,
    /// 仓库、分支和基准。
    pub task: TaskInfo,
}

/// 记录用户确认过的冲突文件版本。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Consent {
    /// 要用户确认的文件。
    pub files: Vec<PathBuf>,
    /// 见 [`Tree::original`]。
    pub original: Option<String>,
    /// 基准快照的提交号。
    pub base: String,
}

/// 生成用户手动选择冲突文件版本所需的命令。
pub(super) fn git_show_commands(root: &Path, files: &[PathBuf], commit: Option<&str>) -> String {
    let Some(commit) = commit else {
        return String::new();
    };
    files
        .iter()
        .filter_map(|p| {
            let rel = p
                .strip_prefix(root)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            Some(format!("git show \"{commit}:{rel}\""))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Tree {
    /// 写进记录的样子。
    pub fn json(&self) -> Json {
        Json::object([
            ("root", Json::String(self.root.display().to_string())),
            (
                "target",
                self.target
                    .as_ref()
                    .map_or(Json::Null, |p| Json::String(p.display().to_string())),
            ),
            (
                "conflicts",
                Json::Array(
                    self.conflicts
                        .iter()
                        .map(|p| Json::String(p.display().to_string()))
                        .collect(),
                ),
            ),
            ("reworked", Json::Bool(self.reworked)),
            (
                "original",
                self.original
                    .as_ref()
                    .map_or(Json::Null, |s| Json::String(s.clone())),
            ),
            (
                "markerless",
                self.markerless.as_ref().map_or(Json::Null, |files| {
                    Json::Array(
                        files
                            .iter()
                            .map(|p| Json::String(p.display().to_string()))
                            .collect(),
                    )
                }),
            ),
            ("dir", Json::String(self.dir.display().to_string())),
            ("repo", Json::String(self.task.repo.display().to_string())),
            ("branch", Json::String(self.task.branch.clone())),
            ("base", Json::String(self.task.base.clone())),
        ])
    }
    /// 从记录里读；缺了必要的内容时为 `None`。
    pub fn parse(j: &Json) -> Option<Self> {
        let text = |k: &str| j.get(k)?.as_str().map(str::to_owned);
        Some(Self {
            root: text("root")?.into(),
            target: text("target").map(PathBuf::from),
            reworked: j
                .get("reworked")
                .and_then(Json::as_bool)
                .unwrap_or_default(),
            conflicts: j
                .get("conflicts")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(|p| p.as_str().map(PathBuf::from))
                .collect(),
            markerless: j.get("markerless").and_then(Json::as_array).map(|a| {
                a.iter()
                    .filter_map(|p| p.as_str().map(PathBuf::from))
                    .collect()
            }),
            original: j
                .get("original")
                .and_then(Json::as_str)
                .filter(|s| git::is_commit_hash(s))
                .map(str::to_owned),
            dir: text("dir")?.into(),
            task: TaskInfo {
                repo: text("repo")?.into(),
                branch: text("branch")?,
                base: text("base")?,
            },
        })
    }

    /// 返回仍需用户决定的冲突文件。
    pub fn decision_files(&self) -> &[PathBuf] {
        if self.reworked {
            &[]
        } else {
            self.markerless.as_deref().unwrap_or(&self.conflicts)
        }
    }
    /// 并入前要用户确认的文件；不用确认时为 `None`。
    pub fn consent(&self) -> Option<Consent> {
        let files = self.decision_files();
        (!files.is_empty()).then(|| Consent {
            files: files.to_vec(),
            original: self.original.clone(),
            base: self.task.base.clone(),
        })
    }
}

impl Worker {
    /// 测试用：在工作树 `root` 里做完了任务 `task` 的执行者。
    ///
    /// # Panics
    ///
    /// 内容写死在这里，不会读不出来。
    #[cfg(any(test, feature = "test-support"))]
    pub fn in_tree_for_test(root: &Path, task: &TaskInfo) -> Self {
        let text = |s: &str| Json::String(s.to_owned());
        let path = |p: &Path| text(&p.display().to_string());
        let tree = Json::object([
            ("root", path(root)),
            ("dir", path(root)),
            ("repo", path(&task.repo)),
            ("branch", text(&task.branch)),
            ("base", text(&task.base)),
        ]);
        Self::parse(&Json::object([
            ("lead", text("lead")),
            ("id", Json::Number(1.0)),
            ("title", text("task")),
            ("state", text("completed")),
            ("tree", tree),
        ]))
        .unwrap()
    }

    /// 见 [`Tree::consent`]。
    pub fn consent(&self) -> Option<Consent> {
        self.tree.as_ref()?.consent()
    }
    /// 工作树的根目录；不在新工作树里做的为 `None`。
    pub fn tree_root(&self) -> Option<&Path> {
        self.tree.as_ref().map(|t| t.root.as_path())
    }
    pub(super) fn review(&self) -> String {
        if self.integrated {
            return format!(
                "\nIntegrated. Work continues in the lead's folder. Do not edit it while Codex works there.{}",
                self.leftover()
            );
        }
        let Some(tree) = &self.tree else {
            return String::new();
        };
        let folder = tree.root.display();
        let TaskInfo { branch, base, .. } = &tree.task;
        if base.is_empty() {
            if !self.running {
                return String::new();
            }
            return format!(
                "\nWorktree target: {folder}, branch: {branch}. Base unavailable. Do not edit this folder."
            );
        }
        let unresolved = tree.decision_files();
        let state = if self.running {
            "Wait for the report before reviewing.".to_owned()
        } else if self.state != Progress::Done {
            "Work may be incomplete. Do not integrate unless the user explicitly asks.".to_owned()
        } else if tree.conflicts.is_empty() {
            "Call integrate after reviewing the diff.".to_owned()
        } else if tree.reworked {
            format!(
                "Review the conflict resolution in {} and call integrate again.",
                integrate::names(&tree.conflicts)
            )
        } else {
            format!(
                "Conflict files: {}. Use follow_up to resolve, then review and call integrate again.",
                integrate::names(&tree.conflicts)
            )
        };
        let markerless = if unresolved.is_empty() {
            String::new()
        } else {
            let commands = git_show_commands(&tree.root, unresolved, tree.original.as_deref());
            format!(
                " Files without conflict markers (the worktree holds only one side): {}.{}",
                integrate::names(unresolved),
                if commands.is_empty() {
                    String::new()
                } else {
                    format!(
                        " Choose a version with {commands}. If the command fails, the worker deleted that file."
                    )
                }
            )
        };
        format!(
            "\n{state}{markerless} Changes are still in the worktree: {folder}. Branch: {branch}. Base: {base}. Do not edit this folder. Review with separate commands:\ncd \"{folder}\"\ngit status\ngit diff {base}"
        )
    }
}

impl Session {
    /// 有派活的调用要用新工作树，要先算位置。
    pub fn needs_plan(&self) -> bool {
        self.links.calls.iter().any(|c| {
            !c.waiting && matches!(c.request(), Ok(Request::Delegate { worktree: true, .. }))
        })
    }
    /// 是在新工作树里做的执行者。
    pub fn in_tree(&self) -> bool {
        self.links.worker.as_ref().is_some_and(|w| w.tree.is_some())
    }
    /// 未建成的任务只保留编号和结果，列表归回原仓库。
    pub(crate) fn clear_unmade_tree(&mut self) {
        if let Some(w) = &mut self.links.worker
            && let Some(tree) = w.tree.take()
        {
            self.task = None;
            self.dir = tree.task.repo;
            w.tree_failed = true;
        }
    }

    /// 它的工作树还能接着用。
    ///
    /// # Errors
    ///
    /// 不能时返回要告诉 Claude 的原因。
    pub fn check_tree(&self) -> Result<(), String> {
        if self.links.pending.is_some() || self.prep.as_ref().is_some_and(|p| p.working()) {
            return Err("Worktree preparation has not finished yet. Wait for it to finish before requesting a follow-up.".into());
        }
        if self.links.worker.as_ref().is_some_and(|w| w.tree_failed) {
            return Err("The task worktree was never created. Delegate a new task instead.".into());
        }
        if let Some(root) = self.links.worker.as_ref().and_then(|w| w.tree_root())
            && (!local(root) || !git::is_repository(root) || !winc_backend::fs::is_dir(&self.dir))
        {
            return Err(
                "The task worktree or its working folder is gone. Use here for a new task.".into(),
            );
        }
        if self.in_tree() && self.task.as_ref().is_none_or(|t| t.base.is_empty()) {
            return Err("The worktree base is unknown. Delegate a new task instead.".into());
        }
        Ok(())
    }

    pub(super) fn reserve_tree(&mut self, plan: Plan, title: String, input: String) {
        // 同批任务还没建目录，用会话编号区分。
        let slug = crate::tasks::branch_name(&title, |_| false);
        let branch = format!("{slug}-s{}", self.id);
        let root = git::unique_dir(&plan.parent, &branch);
        let task = TaskInfo {
            repo: plan.repo.clone(),
            branch,
            base: String::new(),
        };
        self.dir = root.join(&plan.subdir);
        self.task = Some(task.clone());
        self.links.worker.as_mut().unwrap().tree = Some(Tree {
            target: Some(plan.root.clone()),
            conflicts: Vec::new(),
            markerless: Some(Vec::new()),
            original: None,
            reworked: false,
            root,
            task,
            dir: self.dir.clone(),
        });
        self.links.pending = Some(plan);
        self.flow.deliver();
        self.flow.enqueue(title, vec![Input::Text(input)]);
        self.begin_worker();
    }

    pub(crate) fn snapshot_ready(&mut self, branch: String, base: String, dir: PathBuf) {
        self.dir = dir;
        if let Some(task) = &mut self.task {
            task.branch.clone_from(&branch);
            task.base.clone_from(&base);
        }
        if let Some(tree) = self.links.worker.as_mut().and_then(|w| w.tree.as_mut()) {
            tree.task.branch = branch;
            tree.task.base = base;
            tree.dir.clone_from(&self.dir);
        }
        self.persist_worker();
    }
}

impl AgentHub {
    /// 停放着的会话要派活时，先算好新工作树放在哪里。
    pub fn prepare_calls(&mut self, settings: &AgentSettings, approvals: &impl SetupApprovals) {
        for s in &mut self.parked {
            s.prepare_calls(settings, approvals);
        }
    }

    /// 接受了的活在后台建工作树，建好后由会话自己接着启动。
    pub fn start_delegated_trees(
        &mut self,
        settings: &AgentSettings,
        waker: Option<&Waker>,
        approvals: &mut impl SetupApprovals,
    ) {
        for s in &mut self.parked {
            if let Some(job) = s.start_delegated_tree(settings, waker.cloned(), approvals) {
                job.spawn(settings, waker.cloned());
            }
        }
    }

    /// 没拿到 Codex 编号就退出的工作树也能打开和移除，不自动发问。选项照座位
    /// `seat` 上的那段。
    pub fn restore_unopened_trees(&mut self, seat: &Seat) {
        for record in saved::Saved::load().sessions {
            for w in record.unopened {
                if w.cleanup.is_some() {
                    let worker = self.seated(seat).unopened_worker(w, &record.dir);
                    self.hold(worker);
                } else if w
                    .tree_root()
                    .is_some_and(|root| local(root) && git::is_repository(root))
                {
                    let mut worker = self.seated(seat).unopened_worker(w, &record.dir);
                    worker.unseen = Some(true);
                    self.hold(worker);
                }
            }
        }
    }
}

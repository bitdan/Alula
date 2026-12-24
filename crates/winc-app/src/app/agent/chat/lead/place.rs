//! 派活前核对仓库和准备命令，接受后由后台建树。
use super::*;
use crate::app::agent::tasks::TaskInfo;
use crate::app::agent::{AgentSettings, Waker};
use crate::app::terminal::run::AgentSetup;
use std::path::Path;
use winc_editor::git;

#[derive(Clone, Debug)]
pub(in crate::app::agent) struct Plan {
    pub root: PathBuf,
    repo: PathBuf,
    pub parent: PathBuf,
    pub setup: Option<AgentSetup>,
    pub detail: Option<String>,
    pub subdir: PathBuf,
}

fn local(dir: &Path) -> bool {
    !winc_backend::is_remote(dir) && winc_editor::wsl::locate_here(dir).is_none()
}

impl Plan {
    pub(super) fn unapproved(&self) -> Option<&winc_config::RunConfig> {
        self.detail.as_ref()?;
        Some(&self.setup.as_ref()?.config)
    }
}

impl Session {
    /// 指挥会话启动前算出新工作树放在哪；`folder` 是设置里的目录，`home` 是用户目录。
    pub(in crate::app::agent) fn configure_lead(
        &mut self,
        folder: Option<&str>,
        home: Option<&Path>,
    ) {
        if self.links.leads && local(&self.dir) {
            self.links.parent = git::project_root(&self.dir)
                .map(|repo| git::worktree_parent(&git::worktree_anchor(&repo), folder, home));
        }
    }
}

impl App {
    pub(super) fn tree_plan(&self, s: &Session, settings: &AgentSettings) -> Result<Plan, String> {
        if !local(&s.dir) {
            return Err("Remote and WSL folders cannot use worktrees. Use here.".into());
        }
        let missing = "Not a local Git repository. Use here.";
        let root = git::find_root(&s.dir).ok_or(missing)?;
        let repo = git::project_root(&root).ok_or(missing)?;
        let parent = s.links.parent.clone().unwrap_or_else(|| {
            git::worktree_parent(
                &git::worktree_anchor(&repo),
                settings.worktree_root.as_deref(),
                settings.home.as_deref(),
            )
        });
        if !local(&parent) {
            return Err("Worktrees require a local destination. Use here.".into());
        }
        let (setup, detail) = if let Some((config, detail)) = self.unapproved_agent_setup(&repo) {
            (
                Some(AgentSetup {
                    config,
                    shell: self.config.terminal_shell.clone(),
                }),
                Some(detail),
            )
        } else {
            (self.approved_agent_setup(&repo), None)
        };
        let subdir = s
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

    pub(crate) fn prepare_lead_calls(&mut self) {
        if self.agent.chat.needs_plan() {
            self.agent.chat.links.plan =
                Some(self.tree_plan(&self.agent.chat, &self.agent_settings()));
        }
    }

    // 先取出待办会话，启动后台工作时不借用会话表。
    pub(crate) fn prepare_parked_calls(&self, settings: &AgentSettings) {
        let plans: Vec<_> = self
            .link
            .shared
            .agents
            .borrow()
            .parked()
            .filter(|s| s.needs_plan())
            .map(|s| (s.id, self.tree_plan(s, settings)))
            .collect();
        if !plans.is_empty() {
            let mut hub = self.link.shared.agents.borrow_mut();
            for (id, plan) in plans {
                if let Some(s) = hub.parked_mut().find(|s| s.id == id) {
                    s.links.plan = Some(plan);
                }
            }
        }
    }

    pub(crate) fn start_delegated_trees(&mut self, settings: &AgentSettings, waker: Option<Waker>) {
        let mut pending: Vec<_> = self
            .link
            .shared
            .agents
            .borrow_mut()
            .parked
            .extract_if(.., |s| s.links.pending.is_some())
            .collect();
        for s in &mut pending {
            self.start_delegated_tree(s, settings, waker.clone());
        }
        self.link.shared.agents.borrow_mut().parked.extend(pending);
    }

    pub(super) fn start_delegated_tree(
        &mut self,
        s: &mut Session,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) {
        let Some(plan) = s.links.pending.take() else {
            return;
        };
        if !s.worker_running() {
            return;
        }
        if let Some(config) = plan.unapproved() {
            self.approve_agent_setup(&plan.repo, config);
        }
        self.prepare_worker_tree(s, plan, settings, waker);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Tree {
    pub root: PathBuf,
    pub target: Option<PathBuf>,
    pub conflicts: Vec<PathBuf>,
    pub markerless: Option<Vec<PathBuf>>,
    pub original: Option<String>,
    /// 冲突后已完成一轮，仍保留文件名供并入时检查标记。
    pub reworked: bool,
    pub dir: PathBuf,
    pub task: TaskInfo,
}

/// 记录用户确认过的冲突文件版本。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Consent {
    pub files: Vec<PathBuf>,
    pub original: Option<String>,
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
    pub(super) fn json(&self) -> Json {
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
    pub(super) fn parse(j: &Json) -> Option<Self> {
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
    pub(super) fn decision_files(&self) -> &[PathBuf] {
        if self.reworked {
            &[]
        } else {
            self.markerless.as_deref().unwrap_or(&self.conflicts)
        }
    }
    pub(super) fn consent(&self) -> Option<Consent> {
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
    #[cfg(test)]
    pub(in crate::app::agent) fn in_tree_for_test(root: &Path, task: &TaskInfo) -> Self {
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

    pub(crate) fn consent(&self) -> Option<Consent> {
        self.tree.as_ref()?.consent()
    }
    pub(in crate::app::agent) fn tree_root(&self) -> Option<&Path> {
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
    fn needs_plan(&self) -> bool {
        self.links.calls.iter().any(|c| {
            !c.waiting && matches!(c.request(), Ok(Request::Delegate { worktree: true, .. }))
        })
    }
    pub(in crate::app::agent) fn in_tree(&self) -> bool {
        self.links.worker.as_ref().is_some_and(|w| w.tree.is_some())
    }
    /// 未建成的任务只保留编号和结果，列表归回原仓库。
    pub(in crate::app::agent) fn clear_unmade_tree(&mut self) {
        if let Some(w) = &mut self.links.worker
            && let Some(tree) = w.tree.take()
        {
            self.task = None;
            self.dir = tree.task.repo;
            w.tree_failed = true;
        }
    }

    pub(super) fn check_tree(&self) -> Result<(), String> {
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
        let slug = crate::app::agent::tasks::branch_name(&title, |_| false);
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

    pub(in crate::app::agent) fn snapshot_ready(
        &mut self,
        branch: String,
        base: String,
        dir: PathBuf,
    ) {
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
    /// 没拿到 Codex 编号就退出的工作树也能打开和移除，不自动发问。
    pub(in crate::app::agent) fn restore_unopened_trees(&mut self, session: &Session) {
        for record in saved::Saved::load().sessions {
            for w in record.unopened {
                if w.cleanup.is_some() {
                    self.hold(session.unopened_worker(w, &record.dir));
                } else if w
                    .tree_root()
                    .is_some_and(|root| local(root) && git::is_repository(root))
                {
                    let mut worker = session.unopened_worker(w, &record.dir);
                    worker.unseen = Some(true);
                    self.hold(worker);
                }
            }
        }
    }
}

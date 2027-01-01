//! 移除并行任务的工作树：分支查好以后的确认框，和接进窗口「移除工作树」流程的两处。

use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use winc_editor::format::Cancel;
use winc_editor::git::{SnapshotBranch, WorktreeCheck};
use winc_i18n::t;

use super::{Removing, removable, retried};
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::Session;
use crate::app::agent::tasks::{TaskAction, TaskRow};
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, NoticeKind, UserEvent};

pub(crate) fn removal_warnings(
    app: &App,
    path: &Path,
    check: &WorktreeCheck,
    detail: &mut String,
) -> bool {
    use alula_host::tasks::list::folder_key;
    let key = folder_key(path);
    let hub = app.link.shared.agents.borrow();
    let live: Vec<_> = hub
        .overview()
        .sessions
        .iter()
        .filter(|s| folder_key(&s.dir) == key)
        .collect();
    let saved = alula_host::chat::saved::Saved::load();
    let count = live.len()
        + saved
            .sessions
            .iter()
            .filter(|r| folder_key(Path::new(&r.dir)) == key && !live.iter().any(|s| s.matches(r)))
            .count();
    let mut risk = count > 0;
    if risk {
        detail.push_str("\n\n");
        detail.push_str(&t!("workspace-linked-chats", count = count));
    }
    if check.ignored > 0 {
        risk = true;
        detail.push_str("\n\n");
        detail.push_str(&t!("workspace-ignored", count = check.ignored));
    }
    if check.hidden > 0 {
        risk = true;
        detail.push_str("\n\n");
        detail.push_str(&t!("workspace-hidden", count = check.hidden));
    }
    if check.local_only > 0 {
        risk = true;
        detail.push_str("\n\n");
        detail.push_str(&t!("workspace-local-only", count = check.local_only));
    }
    risk
}

/// 移除进行到哪一步。
#[derive(Debug, Default)]
pub(crate) struct Removal {
    /// 刚请求移除的工作树和任务记录的分支，等移除前的检查。
    asked: Option<(PathBuf, String)>,
    checking: Option<Checking>,
    /// 要移除的工作树和它的任务：用户确认以后结束里面的 Agent。
    task: Option<(PathBuf, TaskRow)>,
    /// 用户确认要删的分支，交给紧接着的移除操作。
    delete: Option<SnapshotBranch>,
}

/// 检查完工作树，正在后台查分支。
#[derive(Debug)]
struct Checking {
    root: PathBuf,
    path: PathBuf,
    branch: String,
    check: WorktreeCheck,
    found: mpsc::Receiver<Result<SnapshotBranch, String>>,
}

impl Removal {
    /// 要移除任务 `row` 的工作树了。
    pub(in crate::app::agent::tasks) fn expect(&mut self, row: &TaskRow) {
        let root = row.worker.as_ref().and_then(|w| w.tree_root());
        self.asked = root.map(Path::to_owned).zip(row.branch.clone());
        let root = root.unwrap_or(&row.dir).to_owned();
        self.task = Some((root, row.clone()));
    }
}

impl App {
    /// 移除工作树 `path` 前的检查做完了。是并行任务的就接过来：查好分支后弹自己的确认框，返回真。
    pub(in crate::app) fn confirm_remove_agent_tree(
        &mut self,
        path: &Path,
        check: WorktreeCheck,
    ) -> bool {
        let asked = self.agent.tasks.removal.asked.take();
        let Some((dir, branch)) = asked.filter(|(dir, _)| winc_editor::same_folder(dir, path))
        else {
            return false;
        };
        let Some(root) = self.git.root.clone() else {
            return false;
        };
        let (sender, found) = mpsc::channel();
        self.agent.tasks.removal.checking = Some(Checking {
            root: root.clone(),
            path: path.to_owned(),
            branch: branch.clone(),
            check,
            found,
        });
        self.spawn_git(UserEvent::Agent(AgentEvent::TreeChecked), move |git| {
            let _ = sender.send(match git {
                Ok(git) => git.snapshot_branch(&root, &dir, &branch, &Cancel::default()),
                Err(e) => Err(crate::app::git::unusable(&e)),
            });
        });
        true
    }

    /// 分支查好了：弹出确认框。
    pub(in crate::app) fn agent_tree_checked(&mut self) {
        let checking = &mut self.agent.tasks.removal.checking;
        let Some(found) = checking.as_ref().and_then(|c| c.found.try_recv().ok()) else {
            return;
        };
        let Some(c) = checking.take() else {
            return;
        };
        // 查的时候换了目录：不再移除。
        if self.git.root.as_ref() != Some(&c.root) {
            return;
        }
        let name = winc_editor::git::repo_name(&c.path);
        let mut detail = t!("git-worktree-remove-confirm-detail").to_owned();
        let risks = removal_warnings(self, &c.path, &c.check, &mut detail);
        let mut add = |text: &str| {
            detail.push_str("\n\n");
            detail.push_str(text);
        };
        let (changed, untracked) = (c.check.changed, c.check.untracked);
        let mut files = Vec::new();
        if changed > 0 {
            files.push(t!("git-worktree-modified-files", count = changed));
        }
        if untracked > 0 {
            files.push(t!("git-worktree-untracked-files", count = untracked));
        }
        if !files.is_empty() {
            let files = files.join(t!("git-worktree-files-separator"));
            add(&t!("git-worktree-remove-uncommitted", files = files));
        }
        if c.check.unreachable > 0 {
            let count = c.check.unreachable;
            add(&t!("git-worktree-remove-unreachable", count = count));
        }
        let shown = c.branch.as_str();
        match &found {
            Err(e) => {
                add(&t!(
                    "agent-task-remove-branch-kept",
                    branch = shown,
                    reason = e.as_str()
                ));
            }
            Ok(_) if c.check.merged => add(&t!("agent-task-remove-branch", branch = shown)),
            Ok(_) => add(&t!("agent-task-remove-unmerged", branch = shown)),
        }
        let danger = |title| AlertButton {
            destructive: true,
            ..AlertButton::new(title)
        };
        // 第一个按钮绑 ↩：保留分支。有没提交的改动时「取消」在最前面，没有默认按钮。
        let cancel = AlertButton::cancel(t!("common-cancel"));
        let mut buttons = vec![danger(t!("agent-task-remove-keep-branch"))];
        let branch = found.ok();
        if branch.is_some() {
            buttons.push(danger(t!("agent-task-remove-with-branch")));
        }
        let dirty = risks || changed + untracked + c.check.unreachable > 0;
        buttons.insert(if dirty { 0 } else { buttons.len() }, cancel);
        let first = usize::from(dirty);
        let message = t!("git-worktree-remove-confirm", name = name.as_str());
        let path = c.path;
        let shown = self.present_alert(&message, &detail, buttons, None, move |i, _| {
            let branch = match i.checked_sub(first)? {
                0 => None,
                1 => Some(branch.clone()?),
                _ => return None,
            };
            let event = AgentEvent::RemoveTree(path.clone(), branch);
            Some(UserEvent::Agent(event))
        });
        if !shown {
            self.flash(t!("git-worktree-close-dialog-first"));
        }
    }

    /// 确认了：移除工作树 `path`，成功后再删 `branch`。
    pub(in crate::app::agent) fn remove_agent_tree(
        &mut self,
        path: &Path,
        branch: Option<SnapshotBranch>,
    ) {
        self.agent.tasks.removal.delete = branch;
        self.remove_worktree_now(path, None);
        // 没有开始移除（例如移到废纸篓失败）时不留给下一次。
        self.agent.tasks.removal.delete = None;
    }

    /// 用户确认了、马上要移走工作树 `path`：是任务的就先结束里面的 Agent。返回能不能接着移除。
    ///
    /// 有会话正在别的窗口里看着时，要等外壳结束它，随后由 [`TaskAction::RemoveTree`] 再来一次。
    pub(in crate::app) fn end_agents_in_tree(
        &mut self,
        path: &Path,
        branch: Option<&String>,
    ) -> bool {
        let task = self.agent.tasks.removal.task.take();
        let Some((root, row)) = task.filter(|(root, _)| winc_editor::same_folder(root, path))
        else {
            return true;
        };
        // 确认框弹着的时候可能又开始回答了。
        let row = self.agent_task_by_id(row.id).unwrap_or(row);
        if let (Some(repo), Some(expected)) = (&row.repo, &row.branch)
            && !alula_workspace::matches_task(repo, &root, expected)
        {
            self.notify(NoticeKind::Warning, t!("workspace-mismatch").to_owned());
            return false;
        }
        let found = removable(
            &row,
            &root,
            &self.git.worktrees,
            self.git.current_worktree(),
            &self.link.shared.agents.borrow().overview().sessions,
        );
        let Ok((_, related)) = found else {
            self.notify(NoticeKind::Warning, t!("agent-task-stop-first").to_owned());
            return false;
        };
        let mut elsewhere = false;
        let here = self.agent.chat.get().id;
        for row in related {
            let mut hub = self.link.shared.agents.borrow_mut();
            hub.removing.push(Removing {
                id: row.id,
                dir: root.clone(),
                since: Instant::now(),
            });
            if here == row.id {
                drop(hub);
                self.stop_agent_session();
            } else if hub.parked().any(|s| s.id == row.id) {
                hub.with_parked(row.id, Session::release);
            } else if row.window.is_some() {
                hub.push_action(TaskAction::Release { id: row.id });
                elsewhere = true;
            }
        }
        let Some(window) = self.agent_window().filter(|_| elsewhere) else {
            return true;
        };
        let action = TaskAction::RemoveTree {
            window,
            dir: path.to_owned(),
            branch: branch.cloned(),
            snapshot: self.agent.tasks.removal.delete.take(),
        };
        self.link.shared.agents.borrow_mut().push_action(action);
        false
    }

    /// 别的窗口里的会话也结束了：接着移除，见 [`Self::end_agents_in_tree`]。
    pub(crate) fn remove_ended_tree(
        &mut self,
        path: &Path,
        branch: Option<String>,
        snapshot: Option<SnapshotBranch>,
    ) {
        self.agent.tasks.removal.delete = snapshot;
        self.remove_worktree_now(path, branch);
        self.agent.tasks.removal.delete = None;
        self.keep_agents_of(path);
    }

    /// 把工作树 `path` 移到废纸篓。刚结束的 Agent 可能还占着目录，没成就隔一会儿再试；到底没成时那些会话接着能用。
    pub(in crate::app) fn trash_worktree(&mut self, path: &Path) -> io::Result<()> {
        let ended = (self.link.shared.agents.borrow().removing.iter())
            .any(|r| winc_editor::same_folder(&r.dir, path));
        if !ended {
            return (self.trash)(path);
        }
        let done = retried(path, || (self.trash)(path));
        if done.is_err() {
            self.keep_agents_of(path);
        }
        done
    }

    /// 工作树 `path` 还在：里面的会话不用去掉。
    fn keep_agents_of(&mut self, path: &Path) {
        if winc_backend::fs::is_dir(path) {
            let mut hub = self.link.shared.agents.borrow_mut();
            (hub.removing).retain(|r| !winc_editor::same_folder(&r.dir, path));
        }
    }

    /// 移除工作树后要一起删的快照分支。
    pub(in crate::app) fn take_agent_tree_branch(&mut self) -> Option<SnapshotBranch> {
        self.agent.tasks.removal.delete.take()
    }
}

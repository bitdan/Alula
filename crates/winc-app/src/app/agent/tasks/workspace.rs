//! 侧栏只读缓存。Git 查询和文件指纹都在后台计算。
use super::{
    Line, TaskState,
    list::{Words, folder_key},
};
use crate::app::{App, UserEvent, agent::AgentEvent};
use alula_workspace::{Snapshot, Tree};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use winc_i18n::t;

#[derive(Debug, Default)]
pub(super) struct Scan {
    root: PathBuf,
    trees: Vec<Tree>,
    pending: bool,
    failed: bool,
    next: Option<Instant>,
}

#[derive(Debug)]
pub(super) struct Pending {
    id: u64,
    text: String,
    attachments: Vec<crate::app::agent::chat::Attachment>,
    steer: bool,
}

impl App {
    /// 先完成快照再发首问。期间切换会话、工作环境或编辑草稿都会取消这次发送。
    pub(in crate::app::agent) fn prepare_current_workspace(&mut self, steer: bool) -> bool {
        if !self.agent_task_place_shown()
            || self.workspace_selected()
            || self.agent.chat.get().workspace_start.is_some()
        {
            return false;
        }
        let (Some(proxy), Some(root)) = (self.link.proxy.clone(), self.git.root.clone()) else {
            return false;
        };
        let id = self.agent.chat.get().id;
        if self
            .agent
            .tasks
            .starting
            .as_ref()
            .is_some_and(|p| p.id == id)
        {
            return true;
        }
        self.agent.tasks.starting = Some(Pending {
            id,
            text: self.agent.view.input.text().to_owned(),
            attachments: self.agent_attachments_to_send(),
            steer,
        });
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let result = tools
                .git()
                .and_then(|git| Snapshot::capture(&git, &root))
                .map(Box::new);
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::WorkspaceStart(
                id, root, result,
            )));
        });
        true
    }

    pub(in crate::app::agent) fn workspace_started(
        &mut self,
        id: u64,
        root: PathBuf,
        result: Result<Box<Snapshot>, String>,
    ) {
        if self
            .agent
            .tasks
            .starting
            .as_ref()
            .is_none_or(|p| p.id != id)
        {
            return;
        }
        let Some(p) = self.agent.tasks.starting.take() else {
            return;
        };
        if self.agent.chat.get().id != id
            || self.git.root.as_ref() != Some(&root)
            || self.workspace_selected()
            || !self.agent_task_place_shown()
            || self.agent.view.input.text() != p.text
            || self.agent_attachments_to_send() != p.attachments
        {
            return;
        }
        let Ok(start) = result else {
            self.flash(t!("workspace-unavailable"));
            return;
        };
        let cwd = self.agent_cwd();
        let mut chat = self.agent.chat.get_mut();
        if !cwd.starts_with(&root)
            || (chat.chat.is_some() && chat.dir != cwd)
            || chat.existing_tree.as_ref().is_some_and(|(path, branch)| {
                path != &root || start.branch.as_ref() != Some(branch)
            })
        {
            drop(chat);
            self.flash(t!("workspace-mismatch"));
            return;
        }
        chat.existing_tree = None;
        chat.dir = cwd;
        chat.workspace_start = Some((root, start.into()));
        drop(chat);
        self.send_agent_input(p.steer);
    }

    pub(crate) fn workspace_selected(&self) -> bool {
        let view = &self.agent.view;
        if view.place_session == Some(self.agent.chat.get().id) {
            view.new_worktree
        } else if self.agent.chat.get().existing_tree.is_some() {
            false
        } else {
            self.config.agent.isolate != Some(false)
        }
    }

    pub(in crate::app::agent) fn scan_workspaces(&mut self) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let Some(root) = self
            .git
            .root
            .clone()
            .filter(|r| !winc_backend::is_remote(r))
        else {
            self.agent.tasks.workspaces = Scan::default();
            return;
        };
        let scan = &mut self.agent.tasks.workspaces;
        if scan.root != root {
            *scan = Scan {
                root: root.clone(),
                ..Default::default()
            };
        }
        if scan.pending {
            return;
        }
        if let Some(next) = scan.next.filter(|n| *n > Instant::now()) {
            self.agent.elapsed_at = Some(self.agent.elapsed_at.map_or(next, |at| at.min(next)));
            return;
        }
        scan.pending = true;
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let result = tools
                .git()
                .and_then(|git| alula_workspace::discover(&git, &root));
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Workspaces(root, result)));
        });
    }

    pub(in crate::app::agent) fn workspaces_found(
        &mut self,
        root: PathBuf,
        result: Result<Vec<Tree>, String>,
    ) {
        let scan = &mut self.agent.tasks.workspaces;
        if scan.root != root {
            return;
        }
        scan.pending = false;
        scan.failed = result.is_err();
        scan.trees = result.unwrap_or_default();
        scan.next = Some(Instant::now() + Duration::from_secs(15));
        self.request_redraw();
    }

    pub(super) fn workspace_lines(&self, words: &Words, lines: &mut Vec<Line>) {
        let scan = &self.agent.tasks.workspaces;
        if self.git.root.as_ref() != Some(&scan.root) {
            return;
        }
        if scan.failed {
            lines.push(Line::Hint(t!("workspace-unavailable")));
            return;
        }
        let hub = self.link.shared.agents.borrow();
        let mut heading = false;
        for tree in &scan.trees {
            let key = folder_key(&tree.path);
            let live = hub
                .overview()
                .sessions
                .iter()
                .filter(|r| folder_key(&r.dir) == key)
                .max_by_key(|r| r.touched);
            let saved = self
                .agent
                .tasks
                .records
                .list
                .iter()
                .find(|r| !r.archived && folder_key(Path::new(&r.dir)) == key);
            let title = live
                .map(|r| format!("{} · {}", r.backend.name(), r.title))
                .or_else(|| {
                    saved.map(|r| {
                        format!(
                            "{} · {}",
                            r.backend.name(),
                            r.name.as_ref().unwrap_or(&r.title)
                        )
                    })
                })
                .unwrap_or_else(|| winc_editor::git::repo_name(&tree.path));
            let status = match tree.changes {
                _ if tree.missing => t!("workspace-missing").to_owned(),
                Some(0) => t!("workspace-clean").to_owned(),
                Some(n) => t!("workspace-count", count = n),
                None => t!("workspace-unavailable").to_owned(),
            };
            let records = &self.agent.tasks.records;
            let pulls = match live {
                Some(row) if row.branch.as_ref() == Some(&tree.branch) => records.pulls(row),
                Some(_) => &[],
                None => saved
                    .filter(|r| r.task.as_ref().is_some_and(|t| t.branch == tree.branch))
                    .map_or(&[][..], |r| r.pulls.as_slice()),
            };
            let mut detail = format!("{status} · {}", tree.branch);
            if let Some(pr) = crate::app::agent::pulls::current(pulls).or_else(|| pulls.last()) {
                let label = if pr.state() == Some(alula_host::pulls::PullState::Merged) {
                    if tree.changes == Some(0) {
                        t!("workspace-pr-review")
                    } else {
                        t!("workspace-pr-check")
                    }
                } else {
                    ""
                };
                detail = format!("PR #{} {label} · {detail}", pr.link.number());
            }
            if !words.all_in(&format!("{title} {detail} {}", tree.path.display())) {
                continue;
            }
            if !heading {
                lines.push(Line::Section(t!("workspace-heading")));
                heading = true;
            }
            lines.push(Line::Workspace {
                path: tree.path.clone(),
                title,
                detail,
                missing: tree.missing,
            });
        }
    }

    pub(super) fn open_workspace(&mut self, path: &Path, missing: bool) {
        if missing || !self.session_dir_exists(path) {
            self.flash(t!("workspace-missing"));
            return;
        }
        let key = folder_key(path);
        let live = self
            .link
            .shared
            .agents
            .borrow()
            .overview()
            .sessions
            .iter()
            .filter(|r| folder_key(&r.dir) == key)
            .max_by_key(|r| r.touched)
            .cloned();
        if let Some(row) = live {
            self.open_agent_task(&row);
        } else if let Some(record) = self
            .agent
            .tasks
            .records
            .list
            .iter()
            .find(|r| !r.archived && folder_key(Path::new(&r.dir)) == key)
            .cloned()
        {
            self.open_saved_session(&record);
        } else if let Some(i) = self
            .git
            .worktrees
            .iter()
            .position(|w| folder_key(&w.path) == key)
        {
            self.open_worktree_asking(i);
        } else {
            self.open_in_new_window(path);
        }
    }

    pub(in crate::app::agent) fn workspace_blocked(&mut self) -> bool {
        if self.agent_wants_worktree() {
            return false;
        }
        let chat = self.agent.chat.get();
        if chat.prep.is_some() || chat.side || chat.links.worker.is_some() {
            return false;
        }
        let dir = if chat.task.is_some() {
            chat.dir.clone()
        } else {
            self.agent_cwd()
        };
        if winc_backend::is_remote(&dir) {
            return false;
        }
        let moved = chat
            .workspace_start
            .as_ref()
            .is_some_and(|(root, _)| self.git.root.as_ref() != Some(root));
        let message = if chat.existing_tree.is_some() && !self.agent_task_place_shown() {
            t!("workspace-unavailable")
        } else if moved || !chat.workspace_valid() {
            t!("workspace-mismatch")
        } else if (chat.task.is_some()
            || chat.workspace_start.is_some()
            || self.agent_task_place_shown())
            && self
                .link
                .shared
                .agents
                .borrow()
                .overview()
                .sessions
                .iter()
                .any(|r| {
                    r.id != chat.id
                        && folder_key(&r.dir) == folder_key(&dir)
                        && matches!(
                            r.state,
                            TaskState::Running | TaskState::Preparing | TaskState::Asking
                        )
                })
        {
            t!("workspace-busy")
        } else if self.workspace_selected()
            && chat.task.is_none()
            && self.git.root.is_none()
            && (self.agent.view.place_session == Some(chat.id)
                || (self.blank_workspace_chat() && winc_editor::git::find_root(&dir).is_some()))
        {
            t!("workspace-unavailable")
        } else {
            return false;
        };
        drop(chat);
        self.flash(message);
        true
    }

    pub(in crate::app::agent) fn finish_workspace_turn(&mut self) {
        self.agent.tasks.workspaces.next = None;
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let chat = self.agent.chat.get();
        if chat.links.worker.is_some() {
            return;
        }
        let id = chat.id;
        let task = chat.task.clone();
        let current = chat.workspace_start.clone();
        if task.is_none() && current.is_none() {
            return;
        }
        let dir = chat.dir.clone();
        drop(chat);
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let (dir, start) = match (task, current) {
                (Some(task), _) => {
                    let start = Snapshot::load(&dir, &task.branch).map(std::sync::Arc::new);
                    (dir, start)
                }
                (_, Some((root, start))) => (root, Some(start)),
                _ => return,
            };
            let text = if start.as_ref().is_some_and(|s| !s.still_here(&dir)) {
                t!("workspace-mismatch").to_owned()
            } else if let Some(before) = start
                && let Ok(after) = tools.git().and_then(|g| Snapshot::capture(&g, &dir))
            {
                let d = before.compare(&after);
                let mut text = t!(
                    "workspace-report",
                    before = d.before,
                    added = d.added,
                    modified = d.modified,
                    overlap = d.overlap,
                    remaining = d.remaining
                );
                if d.head_changed {
                    text.push(' ');
                    text.push_str(t!("workspace-head"));
                }
                text
            } else {
                t!("workspace-no-snapshot").to_owned()
            };
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::WorkspaceReport(id, text)));
        });
    }

    pub(in crate::app::agent) fn workspace_report(&mut self, id: u64, text: String) {
        if self.agent.chat.get().id == id {
            self.agent
                .chat
                .get_mut()
                .push(crate::app::agent::chat::EntryKind::Note, text);
            self.request_redraw();
        }
    }
}

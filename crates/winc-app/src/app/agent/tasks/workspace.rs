//! 新聊天卡片按选中的项目发现工作树。Git 查询和文件指纹都在后台计算。
use super::{TaskInfo, TaskState, list::folder_key};
use crate::app::agent::new_chat::ProjectTrees;
use crate::app::{App, UserEvent, agent::AgentEvent};
use alula_workspace::{Snapshot, Tree};
use std::path::{Path, PathBuf};
use winc_i18n::t;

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
        let existing = self.agent.chat.get().existing_tree.clone();
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let result = tools
                .git()
                .and_then(|git| Snapshot::capture(&git, &root))
                .map(|start| {
                    let task = existing
                        .as_ref()
                        .and_then(|(dir, branch)| alula_host::tasks::recorded_tree(dir, branch));
                    Box::new((start, task))
                });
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
        result: Result<Box<(Snapshot, Option<TaskInfo>)>, String>,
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
        if self.agent.chat.get().existing_tree.is_some()
            && !self.link.shared.agents.borrow().tree_available(&root)
        {
            self.flash(t!("workspace-busy"));
            return;
        }
        let (start, task) = *start;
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
        if chat.existing_tree.is_some() {
            chat.task = task;
        }
        chat.existing_tree = None;
        chat.workspace_isolate = None;
        chat.dir = cwd;
        chat.workspace_start = Some((root, start.into()));
        drop(chat);
        self.send_agent_input(p.steer);
    }

    pub(crate) fn chat_workspace_branch(&self) -> Option<String> {
        let chat = self.agent.chat.get();
        chat.task
            .as_ref()
            .map(|task| task.branch.clone())
            .or_else(|| {
                chat.existing_tree
                    .as_ref()
                    .map(|(_, branch)| branch.clone())
            })
            .or_else(|| {
                chat.workspace_start
                    .as_ref()
                    .and_then(|(_, start)| start.branch.clone())
            })
    }

    pub(crate) fn chat_workspace_has_menu(&self, id: u64) -> bool {
        self.link
            .shared
            .agents
            .borrow()
            .overview()
            .sessions
            .iter()
            .any(|r| r.id == id)
    }

    pub(crate) fn workspace_selected(&self) -> bool {
        let view = &self.agent.view;
        if view.place_session == Some(self.agent.chat.get().id) {
            view.new_worktree
        } else if self.agent.chat.get().existing_tree.is_some()
            || self.agent.chat.get().workspace_start.is_some()
        {
            false
        } else {
            self.agent
                .chat
                .get()
                .workspace_isolate
                .or(self.config.agent.isolate)
                != Some(false)
        }
    }

    pub(in crate::app::agent) fn scan_workspaces(&mut self, project: PathBuf) {
        let Some(proxy) = self
            .link
            .proxy
            .clone()
            .filter(|_| !winc_backend::is_remote(&project))
        else {
            self.workspaces_found(project, ProjectTrees::Folder);
            return;
        };
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let result = match winc_editor::git::find_root(&project) {
                None => ProjectTrees::Folder,
                Some(root) => tools
                    .git()
                    .and_then(|git| {
                        let mut trees = alula_workspace::discover(&git, &root)?;
                        // 游离 HEAD 没有可在首问时校验的分支。
                        trees.retain(|tree| {
                            tree.missing
                                || winc_editor::git::task_workspace::admin(&tree.path)
                                    .and_then(|dir| {
                                        winc_backend::fs::read_to_string(dir.join("HEAD")).ok()
                                    })
                                    .is_some_and(|head| {
                                        head.trim() == format!("ref: refs/heads/{}", tree.branch)
                                    })
                        });
                        Ok(trees)
                    })
                    .map_or(ProjectTrees::Failed, ProjectTrees::Git),
            };
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Workspaces(project, result)));
        });
    }

    pub(in crate::app::agent) fn workspaces_found(
        &mut self,
        project: PathBuf,
        result: ProjectTrees,
    ) {
        if let Some(panel) = &mut self.overlays.new_chat
            && panel.project == project
        {
            panel.trees = result;
            self.request_redraw();
        }
    }

    pub(crate) fn workspace_detail(&self, tree: &Tree) -> (Option<String>, String) {
        let hub = self.link.shared.agents.borrow();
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
            });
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
        let mut detail = status;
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
        (title, detail)
    }

    pub(in crate::app::agent) fn open_workspace(&mut self, path: &Path, missing: bool) {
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

    fn workspace_busy(&self, dir: &Path, except: u64) -> bool {
        let hub = self.link.shared.agents.borrow();
        let key = folder_key(dir);
        hub.removing.iter().any(|r| folder_key(&r.dir) == key)
            || hub.overview().sessions.iter().any(|r| {
                r.id != except
                    && folder_key(&r.dir) == key
                    && (r.integrating
                        || matches!(
                            r.state,
                            TaskState::Running | TaskState::Preparing | TaskState::Asking
                        ))
            })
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
            && self.workspace_busy(&dir, chat.id)
        {
            t!("workspace-busy")
        } else if self.workspace_selected()
            && chat.task.is_none()
            && self.git.root.is_none()
            && (chat.workspace_isolate == Some(true)
                || self.agent.view.place_session == Some(chat.id)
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

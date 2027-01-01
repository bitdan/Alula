//! 「新聊天」卡片：选 Agent 和项目，或者选一台设备；还能从 Issue 新建、接入命令行里的会话、打开别的文件夹、
//! 连接新设备。从侧栏的「＋」打开，是模态的。绘制在 `crate::view::agent_new_chat`。

use std::path::{Path, PathBuf};

use alula_agent::chat::Backend;
use cpui_render::Rect;
use winit::keyboard::{Key, NamedKey};

use super::AgentPick;
use super::pane::hit_at;
use super::tasks::TaskAction;
use super::tasks::list::folder_key;
use crate::app::App;
use crate::app::workspace::files::Pick;

/// 最多列几个项目，再早的从「打开别的文件夹」进。
const PROJECTS: usize = 8;

/// 卡片上能点的地方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NewChatHit {
    Close,
    Agent(Backend),
    Select(PathBuf),
    NewTree(PathBuf),
    Resume(PathBuf),
    Existing(PathBuf, String),
    Project(PathBuf),
    Folder,
    Issue,
    Cli,
    Device(String),
    Pair,
}

/// 没有可复用分支的 Git 项目仍然可以创建新工作树。
#[derive(Debug)]
pub enum ProjectTrees {
    Loading,
    Folder,
    Git(Vec<alula_workspace::Tree>),
    Failed,
}

/// 开着的卡片。
#[derive(Debug)]
pub(crate) struct NewChat {
    /// 选中的 Agent，先是上次用的。
    pub backend: Backend,
    /// 名字和目录，本窗口的在前，其余最近用过的在前。
    pub projects: Vec<(String, PathBuf)>,
    pub project: PathBuf,
    pub trees: ProjectTrees,
    /// 上一帧画出的能点的地方。
    pub hits: Vec<(Rect, NewChatHit)>,
    /// 上一帧卡片的位置。
    pub card: Rect,
    pub scroll: f32,
    pub most: f32,
}

impl App {
    /// 打开卡片。
    pub(crate) fn open_new_chat(&mut self) {
        self.agent.tasks.pull_card = None;
        self.refresh_agent_records();
        let backend = self.agent.chat.get().backend;
        self.show_new_chat_at(self.agent_cwd(), backend);
    }

    pub(in crate::app::agent) fn show_new_chat_at(&mut self, project: PathBuf, backend: Backend) {
        self.overlays.new_chat = Some(NewChat {
            project: project.clone(),
            trees: ProjectTrees::Loading,
            backend,
            projects: self.agent_projects(),
            hits: Vec::new(),
            card: Rect::default(),
            scroll: 0.0,
            most: 0.0,
        });
        self.scan_workspaces(project);
        self.request_redraw();
    }

    fn close_new_chat(&mut self) {
        self.overlays.new_chat = None;
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    /// 有过会话的项目：本窗口的在前，其余最近用过的在前。
    fn agent_projects(&self) -> Vec<(String, PathBuf)> {
        let records = &self.agent.tasks.records;
        let home = |dir: &Path, repo: Option<&PathBuf>| {
            let known = repo.or_else(|| records.project(&folder_key(dir)));
            known.map_or_else(|| dir.to_path_buf(), PathBuf::clone)
        };
        let hub = self.link.shared.agents.borrow();
        let live = hub.overview().sessions.iter().map(|row| {
            (
                row.touched.unwrap_or_default(),
                home(&row.dir, row.repo.as_ref()),
            )
        });
        let saved = records.list.iter().filter(|r| !r.archived).map(|r| {
            let repo = r.task.as_ref().map(|task| &task.repo);
            (r.updated, home(Path::new(&r.dir), repo))
        });
        let mut rest: Vec<(u64, PathBuf)> = live.chain(saved).collect();
        rest.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let cwd = self.agent_cwd();
        let mut seen = vec![folder_key(&home(&cwd, None))];
        let mut projects = vec![(winc_editor::git::repo_name(&home(&cwd, None)), cwd)];
        for (_, dir) in rest {
            let key = folder_key(&dir);
            if projects.len() < PROJECTS && !seen.contains(&key) {
                seen.push(key);
                projects.push((winc_editor::git::repo_name(&dir), dir));
            }
        }
        projects
    }

    /// 在 `dir` 里和 `backend` 新开一段会话；不是本窗口的目录时在它的窗口里开。
    pub(in crate::app::agent) fn start_chat_at(
        &mut self,
        dir: &Path,
        backend: Backend,
        isolate: bool,
        branch: Option<String>,
    ) {
        let existing = branch.map(|name| (dir.to_path_buf(), name));
        self.reset_session_page();
        if winc_editor::same_folder(dir, &self.agent_cwd()) {
            self.sync_agent_folder();
            self.load_agent_saved();
            self.begin_agent_session(backend);
            self.agent.chat.get_mut().existing_tree = existing;
            self.agent.chat.get_mut().workspace_isolate = Some(isolate);
            self.open_agent_chat();
            return;
        }
        if !self.session_dir_exists(dir) {
            return;
        }
        let mut next = self.blank_agent_session(dir.to_path_buf(), backend);
        next.existing_tree = existing;
        next.workspace_isolate = Some(isolate);
        let action = TaskAction::Show {
            id: next.id,
            dir: dir.to_path_buf(),
        };
        {
            let mut hub = self.link.shared.agents.borrow_mut();
            hub.hold(next);
            hub.push_action(action);
        }
        let request = crate::winc::Request::NewWindow(Some(dir.to_path_buf()));
        self.link.shared.request(request);
    }

    // ---- 点击和按键 ----

    /// 在卡片打开时按下鼠标，返回是否处理了：点外面关掉。
    pub(in crate::app::agent) fn click_new_chat(&mut self, left: bool, x: f32, y: f32) -> bool {
        let Some(panel) = &self.overlays.new_chat else {
            return false;
        };
        if left {
            match hit_at(&panel.hits, x, y) {
                Some(hit) => self.press_new_chat(hit),
                None if !panel.card.contains(x, y) => self.close_new_chat(),
                None => {}
            }
        }
        true
    }

    /// 卡片打开时的按键，返回是否处理了。
    pub(in crate::app::agent) fn new_chat_key(&mut self, key: &Key) -> bool {
        if self.overlays.new_chat.is_none() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => self.close_new_chat(),
            Key::Named(NamedKey::ArrowDown) => _ = self.wheel_new_chat(40.0),
            Key::Named(NamedKey::ArrowUp) => _ = self.wheel_new_chat(-40.0),
            _ => {}
        }
        true
    }

    /// 在卡片上滚动，返回是否处理了。
    pub(in crate::app::agent) fn wheel_new_chat(&mut self, dy: f32) -> bool {
        let Some(panel) = &mut self.overlays.new_chat else {
            return false;
        };
        panel.scroll = (panel.scroll + dy).clamp(0.0, panel.most);
        self.request_redraw();
        true
    }

    /// 鼠标在卡片上移动，返回是否处理了。
    pub(in crate::app::agent) fn hover_new_chat(&mut self) -> bool {
        let open = self.overlays.new_chat.is_some();
        if open {
            self.request_redraw();
        }
        open
    }

    pub(in crate::app::agent) fn press_new_chat(&mut self, hit: NewChatHit) {
        let Some(panel) = &mut self.overlays.new_chat else {
            return;
        };
        let backend = panel.backend;
        if let NewChatHit::Agent(backend) = hit {
            panel.backend = backend;
            return self.request_redraw();
        }
        if let NewChatHit::Select(dir) = hit {
            return self.show_new_chat_at(dir, backend);
        }
        if let NewChatHit::Existing(dir, _) = &hit
            && !self.link.shared.agents.borrow().tree_available(dir)
        {
            self.flash(winc_i18n::t!("workspace-busy"));
            return;
        }
        let project = panel.project.clone();
        self.close_new_chat();
        match hit {
            NewChatHit::Close | NewChatHit::Agent(_) | NewChatHit::Select(_) => {}
            NewChatHit::Resume(dir) => self.open_workspace(&dir, false),
            NewChatHit::NewTree(dir) => self.start_chat_at(&dir, backend, true, None),
            NewChatHit::Existing(dir, branch) => {
                self.start_chat_at(&dir, backend, false, Some(branch))
            }
            NewChatHit::Project(dir) => self.start_chat_at(&dir, backend, false, None),
            NewChatHit::Folder => self.pick(Pick::Agent(AgentPick::Project(backend))),
            NewChatHit::Issue => self.open_issue_at(project, backend),
            NewChatHit::Cli => self.open_cli_sessions(),
            NewChatHit::Device(id) => self.open_device_chat(id),
            NewChatHit::Pair => self.open_phone_panel(true),
        }
    }
}

#[cfg(test)]
mod tests;

//! 手机上新建对话、换 Agent：建好的会话停放着，和手机打开的历史会话一样，在电脑上打开那个文件夹就能接过来。

use std::path::{Path, PathBuf};

use alula_remote::{Code, Failure, Reply, Start};
use winc_i18n::t;

use super::finish::halt;
use super::forbidden;
use crate::chat::phone::start::{projects, start_options, started};
use crate::chat::phone::{mode_in, phone_id, refused_out};
use crate::chat::remote::{Message, Op, Refused};
use crate::host::{Host, Shell};
use crate::hub::NoticeKind;
use crate::phone::folders::browsable;
use crate::tasks::{PhoneTree, Setup, TaskState};

impl<S: Shell> Host<'_, S> {
    /// 新建对话时能选什么。
    pub(super) fn phone_start_options(&mut self) -> Reply {
        let folders = self.0.folders();
        let settings = self.0.lend().settings;
        let missing = |backend: alula_agent::chat::Backend| {
            let custom = settings.program(backend);
            crate::agent_command(backend, custom.as_deref()).is_none()
        };
        Reply::StartOptions(start_options(folders, missing))
    }

    /// 列出过的项目，或者手机上能选到的文件夹。
    pub(super) fn phone_project(&mut self, path: &str) -> Result<PathBuf, Failure> {
        let project = PathBuf::from(path);
        let offered = browsable(&project)
            || (projects(self.0.folders()).iter()).any(|known| known.path == path);
        match offered && winc_backend::fs::is_dir(&project) {
            true => Ok(project),
            false => Err(Failure::new(Code::NotFound, "no such project")),
        }
    }

    /// 新建对话并发出第一条消息 `first`；没成时什么都不留下。
    pub(super) fn phone_start(
        &mut self,
        start: Start,
        first: Message,
        device: &str,
        full_auto: impl Fn() -> bool,
    ) -> Result<Reply, Failure> {
        let project = self.phone_project(&start.project)?;
        let existing = if let Some(id) = &start.reuse {
            if start.worktree || start.issue.is_some() {
                return Err(Failure::new(
                    Code::BadRequest,
                    "conflicting worktree choices",
                ));
            }
            let source = self.with_seen(id, |s| {
                let task = s.task.as_ref()?;
                (s.links.worker.is_none()
                    && s.prep.is_none()
                    && winc_editor::same_folder(&project, &task.repo)
                    && s.workspace_valid())
                .then(|| (s.dir.clone(), task.clone()))
            })?;
            let (dir, task) =
                source.ok_or_else(|| Failure::new(Code::NotPossible, "worktree unavailable"))?;
            if !self.hub().tree_available(&dir) {
                return Err(Failure::new(Code::NotPossible, "worktree in use"));
            }
            Some((dir, task))
        } else {
            None
        };
        let (issue, first) = match &start.issue {
            None => (None, first),
            Some(_) if !start.worktree => {
                let why = "an issue needs a new worktree";
                return Err(Failure::new(Code::BadRequest, why));
            }
            Some(issue) => match self.phone_chosen_issue(&start.project, issue, first) {
                Ok(chosen) => chosen,
                Err(why) => return Ok(halt(*why)),
            },
        };
        let tree = match start.worktree {
            true => Some(self.phone_tree(&project)?),
            false => None,
        };
        let mut session = started(&start.agent, project)
            .ok_or_else(|| Failure::new(Code::BadRequest, "unknown agent"))?;
        if let Some((dir, task)) = existing {
            session.dir = dir;
            session.task = Some(task);
        }
        let unasked = session.starts_unasked(start.mode.as_deref());
        if unasked && !full_auto() {
            return Err(forbidden());
        }
        let branch = issue.map(|(name, branch)| {
            session.rename(&name);
            branch
        });
        let mut ops = Vec::new();
        if start.model.is_some() || start.effort.is_some() {
            ops.push(Op::Model {
                model: start.model,
                effort: start.effort,
            });
        }
        ops.extend(start.mode.map(|mode| match unasked {
            true => Op::Raise {
                mode: mode_in(&mode),
                device: device.to_owned(),
            },
            false => Op::Mode(mode_in(&mode)),
        }));
        let id = self.hub().hold_started(session);
        let mut done = Ok(());
        for op in ops {
            done = done.and_then(|()| self.op(id, op).map(drop));
        }
        done = done.and_then(|()| match tree {
            Some(tree) => self.begin_tree(id, tree, branch, first),
            None => self.op(id, Op::Send(first)).map(drop),
        });
        if let Err(refused) = done {
            drop(self.hub().take_id(id));
            return Err(refused_out(&refused, false));
        }
        // 先送出新会话再答复：设备收到编号就能打开。
        self.publish_phone(true);
        Ok(Reply::Started(phone_id(id)))
    }

    /// 能不能从目录 `project` 建工作树；准备命令没同意过时一起返回它。
    fn phone_tree(&mut self, project: &Path) -> Result<(PhoneTree, Option<Setup>), Failure> {
        let (_, settings, approvals) = (self.0.approvals())
            .ok_or_else(|| Failure::new(Code::NotPossible, "no settings yet"))?;
        PhoneTree::find_or_ask(project, settings, approvals)
            .map_err(|_| Failure::new(Code::NotPossible, "not a local repository"))
    }

    /// 停放着的会话 `id` 停在卡片上，问要不要运行 `setup`；同意以后的事见 `Host::settle`。
    pub(crate) fn ask_phone_setup(
        &mut self,
        id: u64,
        tree: PhoneTree,
        setup: &Setup,
        first: Message,
    ) -> Result<(), Refused> {
        if let Some(denied) = self.start_denied(id) {
            return Err(denied);
        }
        let settings = self.0.lend().settings.clone();
        let news = {
            let mut hub = self.hub();
            let session = hub.parked_mut().find(|s| s.id == id);
            let session = session.ok_or(Refused::NoSession)?;
            session.ask_setup(tree, setup, first, &settings);
            session.news_since(TaskState::Preparing)
        };
        self.0.parked_news(id, news);
        Ok(())
    }

    /// 停放着的会话 `id` 在新工作树里开始：建好以后发出 `first`。
    pub(crate) fn start_phone_tree(
        &mut self,
        id: u64,
        tree: PhoneTree,
        first: Message,
    ) -> Result<(), Refused> {
        if let Some(denied) = self.start_denied(id) {
            return Err(denied);
        }
        let waker = self.waker();
        let session = self.hub().take_id(id);
        let mut session = session.ok_or(Refused::NoSession)?;
        let settings = self.0.lend().settings;
        tree.start(&mut session, first, settings, waker);
        self.hub().hold_started(session);
        Ok(())
    }

    /// 从会话 `id` 的第 `at` 段回答处分叉，另开一段。
    pub(super) fn phone_fork(&mut self, id: &str, at: usize) -> Result<Reply, Failure> {
        let next = self.with_phone_session(id, |session| session.forked_after(at))?;
        let next =
            next.ok_or_else(|| Failure::new(Code::NotPossible, "cannot fork from there now"))?;
        let id = self.hub().hold_started(next);
        // 启动不了时原因写在对话里，可以在那里重试。
        let _ = self.warm(id);
        self.publish_phone(true);
        Ok(Reply::Started(phone_id(id)))
    }

    /// 带着历史把会话 `id` 换到另一家，另开一段。
    pub(super) fn phone_carry(&mut self, id: &str, agent: &str) -> Result<Reply, Failure> {
        let carried = self.with_phone_session(id, |session| session.carried(agent))?;
        let next = match carried {
            Ok(next) => next,
            Err(None) => return Err(refused_out(&Refused::Unavailable, false)),
            Err(Some(why)) => {
                // 原因里可能有路径，只在电脑上显示。
                let text = t!("agent-chat-carry-failed", error = why);
                self.0.tell((NoticeKind::Warning, text));
                let why = "could not write the new session";
                return Err(Failure::new(Code::Failed, why));
            }
        };
        let id = self.hub().hold_started(next);
        // 启动不了时原因写在对话里；会话文件已经写好，留着以后还能打开。
        let _ = self.warm(id);
        self.publish_phone(true);
        Ok(Reply::Started(phone_id(id)))
    }
}

//! 手机上新建对话、换 Agent：建好的会话停放着，和手机打开的历史会话一样，在电脑上打开那个文件夹就能接过来。

use std::path::{Path, PathBuf};

use alula_remote::{Code, Failure, Reply, Start};
use winc_i18n::t;

use super::{Winc, forbidden};
use crate::app::agent::chat::phone::start::{projects, start_options, started};
use crate::app::agent::chat::phone::{mode_in, phone_id, refused_out};
use crate::app::agent::chat::remote::{Message, Op, Refused};
use crate::app::agent::hub::NoticeKind;
use crate::app::agent::phone::folders::browsable;
use crate::app::agent::tasks::{NoTree, PhoneTree};

impl Winc {
    /// 各窗口开着的文件夹。
    fn phone_folders(&self) -> Vec<PathBuf> {
        (self.windows.iter())
            .filter_map(|slot| slot.app.editor.root().map(PathBuf::from))
            .collect()
    }

    /// 新建对话时能选什么。
    pub(super) fn phone_start_options(&self) -> Reply {
        let app = self.windows.first().map(|slot| &slot.app);
        let missing = |backend: alula_agent::chat::Backend| {
            let custom = app.and_then(|app| app.agent_program(backend));
            alula_agent::launch::resolve(backend.program(), custom.as_deref()).is_err()
        };
        Reply::StartOptions(start_options(self.phone_folders(), missing))
    }

    /// 新建对话并发出第一条消息；没成时什么都不留下。
    pub(super) fn phone_start(
        &mut self,
        start: Start,
        sent: String,
        device: &str,
        full_auto: impl Fn() -> bool,
    ) -> Result<Reply, Failure> {
        // 列出过的项目，或者手机上能选到的文件夹。
        let project = PathBuf::from(&start.project);
        let offered = browsable(&project)
            || (projects(self.phone_folders()).iter()).any(|p| p.path == start.project);
        if !offered || !winc_backend::fs::is_dir(&project) {
            return Err(Failure::new(Code::NotFound, "no such project"));
        }
        let tree = match start.worktree {
            true => Some(self.phone_tree(&project)?),
            false => None,
        };
        let session = started(&start.agent, project)
            .ok_or_else(|| Failure::new(Code::BadRequest, "unknown agent"))?;
        let unasked = session.starts_unasked(start.mode.as_deref());
        if unasked && !full_auto() {
            return Err(forbidden());
        }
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
        if tree.is_none() {
            ops.push(Op::Send(Message {
                sent: Some(sent.clone()),
                ..Message::plain(&start.text)
            }));
        }
        let id = self.shared.agents.borrow_mut().hold_started(session);
        let mut done = Ok(());
        for op in ops {
            done = done.and_then(|()| self.agent_op(id, op).map(drop));
        }
        if let Some(tree) = tree {
            done = done.and_then(|()| self.start_phone_tree(id, tree, &start.text, sent));
        }
        if let Err(refused) = done {
            drop(self.shared.agents.borrow_mut().take_id(id));
            return Err(refused_out(&refused, false));
        }
        // 先送出新会话再答复：设备收到编号就能打开。
        self.publish_phone(true);
        Ok(Reply::Started(phone_id(id)))
    }

    /// 能不能从目录 `project` 建工作树。
    fn phone_tree(&self, project: &Path) -> Result<PhoneTree, Failure> {
        let app = (self.windows.first())
            .map(|slot| &slot.app)
            .ok_or_else(|| Failure::new(Code::NotPossible, "no window"))?;
        app.phone_tree(project).map_err(|why| match why {
            NoTree::NotRepository => Failure::new(Code::NotPossible, "not a local repository"),
            NoTree::SetupUnapproved => {
                Failure::new(Code::NeedsComputer, "the setup command is not approved")
            }
        })
    }

    /// 停放着的会话 `id` 在新工作树里开始：建好以后发出 `text`。
    fn start_phone_tree(
        &mut self,
        id: u64,
        tree: PhoneTree,
        text: &str,
        sent: String,
    ) -> Result<(), Refused> {
        if let Some(denied) = self.agent_start_denied(id) {
            return Err(denied);
        }
        let proxy = self.proxy.clone().map(|inner| crate::winc::WindowProxy {
            to: crate::winc::Recipient::Active,
            inner,
        });
        let app = &mut self.windows.first_mut().ok_or(Refused::Off)?.app;
        let session = self.shared.agents.borrow_mut().take_id(id);
        let mut session = session.ok_or(Refused::NoSession)?;
        app.start_phone_tree(&mut session, tree, text, sent, proxy);
        self.shared.agents.borrow_mut().hold_started(session);
        Ok(())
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
                self.tell(NoticeKind::Warning, text);
                let why = "could not write the new session";
                return Err(Failure::new(Code::Failed, why));
            }
        };
        let id = self.shared.agents.borrow_mut().hold_started(next);
        // 启动不了时原因写在对话里；会话文件已经写好，留着以后还能打开。
        let _ = self.warm_agent_session(id);
        self.publish_phone(true);
        Ok(Reply::Started(phone_id(id)))
    }
}

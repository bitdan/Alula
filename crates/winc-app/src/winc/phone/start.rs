//! 手机上新建对话、换 Agent：建好的会话停放着，和手机打开的历史会话一样，在电脑上打开那个文件夹就能接过来。

use std::path::PathBuf;

use winc_i18n::t;
use winc_remote::{Code, Failure, Reply, Start};

use super::{Winc, forbidden};
use crate::app::agent::chat::phone::start::{projects, start_options, started};
use crate::app::agent::chat::phone::{mode_in, phone_id, refused_out};
use crate::app::agent::chat::remote::{Message, Op, Refused};
use crate::app::agent::hub::NoticeKind;
use crate::app::agent::phone::folders::browsable;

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
        let missing = |backend: winc_agent::chat::Backend| {
            let custom = app.and_then(|app| app.agent_program(backend));
            winc_agent::launch::resolve(backend.program(), custom.as_deref()).is_err()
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
        ops.push(Op::Send(Message {
            sent: Some(sent),
            ..Message::plain(&start.text)
        }));
        let id = self.shared.agents.borrow_mut().hold_started(session);
        for op in ops {
            if let Err(refused) = self.agent_op(id, op) {
                drop(self.shared.agents.borrow_mut().take_id(id));
                return Err(refused_out(&refused, false));
            }
        }
        // 先送出新会话再答复：设备收到编号就能打开。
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

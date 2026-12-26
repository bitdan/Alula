//! 用户看过 Issue、写好要求以后开始：新建一段停放着的会话，和手机上的「新工作树」走同一套准备。准备命令没
//! 同意过时先停在卡片上问，什么都不建。

use std::path::PathBuf;

use alula_agent::chat::{Backend, Input};
use winc_i18n::t;

use super::{Issue, Stop};
use crate::chat::phone::start::started;
use crate::chat::remote::{Message, Refused};
use crate::host::{Host, Shell, blank};
use crate::hub::NoticeKind;
use crate::pulls::open::valid_branch;
use crate::tasks::{PhoneTree, Setup, TaskAction};

/// 用户确认要做的。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    /// 在哪个项目里。
    pub project: PathBuf,
    /// 交给哪家 Agent。
    pub backend: Backend,
    /// 用户写的要求。
    pub ask: String,
    /// 新分支的名字，重名时后面加序号。
    pub branch: String,
    /// 用户看过的 Issue。
    pub issue: Issue,
}

/// 平时用的那家 Agent。
pub fn usual_agent() -> Backend {
    blank().backend
}

/// `backend` 平时的权限是不是什么都不问。
pub fn runs_unasked(backend: Backend) -> bool {
    let session = started(backend.key(), PathBuf::new());
    session.is_some_and(|session| session.starts_unasked(None))
}

/// 用户写的分支名能不能用，返回去掉首尾空白的。
///
/// # Errors
///
/// 不能用时返回 [`Stop::BadBranch`]。
pub fn checked_branch(name: &str) -> Result<String, Stop> {
    let name = name.trim();
    let good = valid_branch(name) && !name.ends_with(".lock") && name != "HEAD";
    good.then(|| name.to_owned())
        .ok_or_else(|| Stop::BadBranch(name.to_owned()))
}

/// 没开始的原因，写给用户看。
fn why(refused: Refused) -> String {
    match refused {
        Refused::NotStarted(why) => why,
        Refused::Off => t!("agent-pull-hand-off").to_owned(),
        _ => t!("agent-pull-hand-unavailable").to_owned(),
    }
}

impl<S: Shell> Host<'_, S> {
    /// 按 `order` 开始，返回新会话的编号。
    ///
    /// # Errors
    ///
    /// 没开始时返回写给用户的原因，什么都没有留下。
    pub fn start_issue(&mut self, order: &Order) -> Result<u64, String> {
        let branch = checked_branch(&order.branch).map_err(|stop| stop.text())?;
        let (tree, setup) = {
            let off = || why(Refused::Off);
            let (_, settings, approvals) = self.0.approvals().ok_or_else(off)?;
            PhoneTree::find_or_ask(&order.project, settings, approvals)
                .map_err(|_| Stop::NoRepo.text())?
        };
        let mut session = started(order.backend.key(), order.project.clone())
            .ok_or_else(|| why(Refused::Unavailable))?;
        session.rename(&order.issue.task_name());
        let handoff = order.issue.handoff(&order.ask);
        let first = Message {
            input: vec![Input::Text(handoff.text.clone())],
            text: handoff.text,
            shown: handoff.shown,
            steer: false,
            sent: None,
        };
        let id = self.hub().hold_started(session);
        self.begin_tree(id, (tree, setup), Some(branch), first)
            .map_err(|refused| {
                drop(self.hub().take_id(id));
                why(refused)
            })?;
        Ok(id)
    }

    /// 停放着的会话 `id` 在新工作树里开始，分支叫 `branch`；准备命令没同意过时先问。
    pub(crate) fn begin_tree(
        &mut self,
        id: u64,
        (mut tree, setup): (PhoneTree, Option<Setup>),
        branch: Option<String>,
        first: Message,
    ) -> Result<(), Refused> {
        tree.branch = branch;
        match setup {
            None => self.start_phone_tree(id, tree, first),
            Some(setup) => self.ask_phone_setup(id, tree, &setup, first),
        }
    }

    /// 同 [`Host::start_issue`]，在开着那个项目的窗口里显示；没开始时告诉用户。
    pub(crate) fn start_issue_and_show(&mut self, order: Order) {
        match self.start_issue(&order) {
            Ok(id) => {
                let dir = order.project;
                // 没有窗口时就停放着做。
                let _ = self.0.act(TaskAction::Show { id, dir });
            }
            Err(why) => {
                let text = t!("agent-issue-not-started", reason = why);
                self.0.tell((NoticeKind::Error, text));
            }
        }
        self.0.redraw();
    }
}

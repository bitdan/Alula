//! 删除会话的确认框，和确认以后在窗口里做的事。

use std::path::PathBuf;

use alula_agent::chat::Capability;
use alula_host::host::Event;
use winc_i18n::t;

use super::{DeletePlace, DeleteTarget};
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::{Restore, Session};
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, NoticeKind, UserEvent};

impl App {
    fn delete_place(&self, target: &DeleteTarget) -> Option<DeletePlace> {
        let records = &self.agent.tasks.records.list;
        (self.link.shared.agents.borrow()).delete_place(
            target,
            Some(&self.agent.chat.get()),
            records,
        )
    }

    pub(in crate::app::agent) fn can_delete_session(&self, target: &DeleteTarget) -> bool {
        self.delete_place(target).is_some()
    }

    /// 归档或删除 `target` 会结束正在跑的后台任务。
    pub(in crate::app::agent::tasks) fn ends_background(&self, target: &DeleteTarget) -> bool {
        (self.link.shared.agents.borrow()).background_in(target, Some(&self.agent.chat.get()))
    }

    /// 问用户要不要删除标题为 `title` 的会话；`tree` 表示它在单独的工作树里。
    pub(in crate::app::agent) fn ask_delete_session(
        &mut self,
        target: DeleteTarget,
        title: &str,
        tree: bool,
    ) {
        if !self.can_delete_session(&target) {
            self.flash(t!("agent-session-delete-busy"));
            return;
        }
        let forever =
            target.session.is_some() && target.backend.supports(Capability::DeleteSession);
        let agent = target.backend.name();
        let mut detail = if forever {
            t!("agent-session-delete-forever-detail", agent = agent)
        } else if target.session.is_some() {
            t!(
                "agent-session-delete-list-detail",
                agent = agent,
                page = t!("agent-sessions-cli")
            )
        } else {
            t!("agent-session-delete-unsaved").to_owned()
        };
        if self.ends_background(&target) {
            detail.insert(0, '\n');
            detail.insert_str(0, t!("agent-session-delete-background"));
        }
        if tree {
            detail.push('\n');
            detail.push_str(t!("agent-session-delete-tree"));
        }
        let title: String = title
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(60)
            .collect();
        let list_only = t!("agent-session-menu-remove");
        let cancel = AlertButton::cancel(t!("common-cancel"));
        // 各按钮选中后做什么：`None` 是取消，否则是要不要永久删除。永久删除不能恢复，「取消」放在
        // 第一个，它绑的是 Esc，macOS 上也就没有按 ↩ 的默认按钮。
        let (buttons, choices) = if forever {
            let delete = AlertButton::destructive(t!("agent-session-delete-forever"));
            (
                vec![cancel, AlertButton::new(list_only), delete],
                vec![None, Some(false), Some(true)],
            )
        } else {
            (
                vec![AlertButton::destructive(list_only), cancel],
                vec![Some(false), None],
            )
        };
        self.show_alert(
            &t!("agent-session-delete-confirm", name = title),
            &detail,
            buttons,
            None,
            move |i, _| {
                let forever = choices.get(i).copied().flatten()?;
                Some(UserEvent::Agent(AgentEvent::Delete(
                    Box::new(target.clone()),
                    forever,
                )))
            },
        );
    }

    /// 正在看的会话不要了：换成新的一段，返回原来的。
    pub(crate) fn leave_removed_session(&mut self) -> Session {
        let mut next = self.agent.chat.get().fresh();
        next.restore = Restore::Nothing;
        next.dir = self.agent_cwd();
        let mut old = self.swap_agent_session(next);
        // 没发出去的话留在输入框里。
        self.agent.view.replace_draft(old.draft.take());
        old
    }

    /// 确认了删除；`forever` 是用 Agent 自己的接口永久删除，否则只从列表移除。
    pub(crate) fn delete_session(&mut self, target: &DeleteTarget, forever: bool) {
        // 确认期间它可能又开始回答了。
        let Some(place) = self.delete_place(target) else {
            self.notify(NoticeKind::Warning, t!("agent-session-delete-busy"));
            return;
        };
        let old = match place {
            DeletePlace::Current => Some(self.leave_removed_session()),
            DeletePlace::Parked(id) => self.link.shared.agents.borrow_mut().take_id(id),
            DeletePlace::Saved => None,
        };
        let job = (self.link.shared.agents.borrow_mut()).begin_delete(target, old, forever);
        self.request_redraw();
        let Some(job) = job else {
            if target.session.is_some() {
                self.flash(t!("agent-session-removed"));
            }
            return;
        };
        let program: Option<PathBuf> = self.agent_program(job.backend);
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        winc_editor::background::spawn_blocking(move || {
            let result = job.run(program);
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Host(Event::Deleted(
                job.backend,
                job.session,
                result,
            ))));
        });
    }
}

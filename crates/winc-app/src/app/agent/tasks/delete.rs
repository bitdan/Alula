//! 删除一段会话，三个入口（两种右键菜单和「⋯」）都走这里，每次都先确认。
//!
//! Codex 有正式的删除接口，用它永久删除；Claude、Antigravity 没有，只从列表移除，不碰它们的
//! 数据目录，确认框里照实说明。Codex 的在后台删，成功后才去掉记录，失败时列表不变。
//!
//! 和归档（只是收起来）、移除工作树（见 `menu`）是两回事：工作树和分支一律保留。

use std::path::PathBuf;

use alula_agent::chat::{Backend, Capability};
use winc_i18n::t;

use super::TaskState;
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::{Restore, Session, saved};
use crate::app::agent::hub::AgentHub;
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, NoticeKind, UserEvent};

/// 要删除的会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteTarget {
    /// 开着时是它的编号。
    pub(in crate::app::agent) id: Option<u64>,
    pub(in crate::app::agent) backend: Backend,
    /// Agent 的会话编号；还没有时对话只在内存里。
    pub(in crate::app::agent) session: Option<String>,
}

/// 能删除的会话在哪里。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// 本窗口正在看。
    Current,
    /// 停放着，附编号。
    Parked(u64),
    /// 只有记录。
    Saved,
}

impl DeleteTarget {
    fn is(&self, session: &Session) -> bool {
        self.id == Some(session.id)
            || (self.session.is_some()
                && self.backend == session.backend
                && self.session.as_deref() == session.record_id())
    }
}

impl Session {
    /// 没在回答、等答复、准备或收尾，可以删除。追问关掉就没了，不用删。
    pub(in crate::app::agent) fn can_delete(&self) -> bool {
        !self.side
            && !self.active()
            && !self.links.unfinished
            && self.task_state() != TaskState::Preparing
            && !(self.links.worker.as_ref()).is_some_and(|w| w.cleanup.is_some())
    }
}

impl AgentHub {
    pub(in crate::app::agent) fn deleting(&self, backend: Backend, id: &str) -> bool {
        self.deleting.iter().any(|(b, s)| *b == backend && s == id)
    }

    /// Codex 的 `id` 删完了：成功时去掉记录，失败时列表保持原样。
    pub(crate) fn deleted(&mut self, backend: Backend, id: &str, ok: bool) {
        self.deleting.retain(|(b, s)| !(*b == backend && s == id));
        if ok {
            saved::forget(backend, id);
            self.removed_links.push((backend, id.to_owned()));
        }
    }
}

impl App {
    fn delete_place(&self, target: &DeleteTarget) -> Option<Place> {
        let hub = self.link.shared.agents.borrow();
        if let Some(id) = &target.session {
            let record = (self.agent.tasks.records.list.iter())
                .find(|r| r.backend == target.backend && r.session == *id);
            if hub.deleting(target.backend, id)
                || record.is_some_and(|r| !self.can_remove_record(r))
            {
                return None;
            }
        }
        let chat = &self.agent.chat;
        if target.is(chat) {
            return chat.can_delete().then_some(Place::Current);
        }
        if let Some(s) = hub.parked().find(|s| target.is(s)) {
            return s.can_delete().then_some(Place::Parked(s.id));
        }
        // 别的窗口正在看的，到那个窗口里删。
        let elsewhere = hub.overview().sessions.iter().any(|r| {
            r.window.is_some()
                && (Some(r.id) == target.id
                    || (r.backend == target.backend
                        && r.session.is_some()
                        && r.session == target.session))
        });
        (!elsewhere && target.session.is_some()).then_some(Place::Saved)
    }

    pub(in crate::app::agent) fn can_delete_session(&self, target: &DeleteTarget) -> bool {
        self.delete_place(target).is_some()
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

    /// 确认了删除；`forever` 是用 Agent 自己的接口永久删除，否则只从列表移除。
    pub(crate) fn delete_session(&mut self, target: &DeleteTarget, forever: bool) {
        // 确认期间它可能又开始回答了。
        let Some(place) = self.delete_place(target) else {
            self.notify(NoticeKind::Warning, t!("agent-session-delete-busy"));
            return;
        };
        let old = match place {
            Place::Current => {
                let mut next = self.agent.chat.fresh();
                next.restore = Restore::Nothing;
                next.dir = self.agent_cwd();
                let mut old = self.swap_agent_session(next);
                // 没发出去的话留在输入框里。
                self.agent.view.replace_draft(old.draft.take());
                Some(old)
            }
            Place::Parked(id) => self.link.shared.agents.borrow_mut().take_id(id),
            Place::Saved => None,
        };
        if let Some(mut old) = old {
            old.stop();
            // 永久删除可能失败，先保证列表里有它。
            if forever
                && let Some(id) = old.record_id()
                && saved::pinned(old.backend, id).is_none()
            {
                saved::remember(&old, None);
            }
        }
        self.request_redraw();
        let Some(id) = target.session.clone() else {
            return;
        };
        let backend = target.backend;
        if !forever {
            (self.link.shared.agents.borrow_mut()).deleted(backend, &id, true);
            self.flash(t!("agent-session-removed"));
            return;
        }
        (self.link.shared.agents.borrow_mut().deleting).push((backend, id.clone()));
        let program: Option<PathBuf> = self.agent_program(backend);
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        winc_editor::background::spawn_blocking(move || {
            let result = alula_agent::sessions::delete(backend, &id, program.as_deref())
                .map_err(|e| change_error(backend, &e));
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::SessionDeleted(
                backend, id, result,
            )));
        });
    }
}

/// 后台启动 Agent 改它的会话没成的原因。
pub(in crate::app::agent) fn change_error(backend: Backend, error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => crate::app::agent::oneshot::start_error(backend, error),
        std::io::ErrorKind::TimedOut => t!("agent-oneshot-timeout", agent = backend.name()),
        _ => error.to_string(),
    }
}

#[cfg(test)]
#[path = "delete/tests.rs"]
mod tests;

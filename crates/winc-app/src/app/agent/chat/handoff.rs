//! 顶栏「⋯」菜单：指挥、改名、导出、审查、压缩，以及「换 Agent 继续」——把当前会话写成另一个 Agent 自己的
//! 新会话（见 `winc_agent::carry`），切过去续上它，历史原样带过去。

use winc_agent::chat::{Backend, Capability};
use winc_i18n::t;

use super::options::MenuItem;
use super::{EntryKind, Session};
use crate::app::App;

/// 「⋯」菜单里的一项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoreAction {
    /// 给会话改名。
    Rename,
    /// 在编辑器里打开整段对话。
    Export,
    /// Codex 审查未提交的更改。
    Review,
    /// 压缩上下文。
    Compact,
    /// 换到另一个 Agent 继续。
    Carry(Backend),
    /// 复制在终端里续上这个会话的命令。
    CopyResume,
    Fork,
    /// 允许 Claude 把任务交给 Codex。
    Lead,
}

impl Session {
    /// 当前对话所在的会话：Agent 报过的，或者正要续上的。Claude 要等这次会话里第一次提问后才报
    /// 会话号，续上历史会话、还没提问时只能靠后者。
    pub(crate) fn known_session(&self) -> Option<&str> {
        (self.session.as_deref()).or(self.flow.resume.as_deref())
    }

    /// 能改名：说过话的会话；追问不能。
    pub(crate) fn can_rename(&self) -> bool {
        !self.side && !self.no_talk()
    }

    /// 「⋯」菜单现在有的项，按显示顺序。
    pub(crate) fn more_actions(&self) -> Vec<MoreAction> {
        let mut out = Vec::new();
        if self.can_lead() {
            out.push(MoreAction::Lead);
        }
        if self.can_rename() {
            out.push(MoreAction::Rename);
        }
        if !self.no_talk() {
            out.push(MoreAction::Export);
        }
        // 追问没有会话文件，续不上也带不走。
        if self.side {
            return out;
        }
        let idle = !self.busy();
        if self.backend.supports(Capability::Review) && idle && self.session.is_some() {
            out.extend([MoreAction::Review, MoreAction::Compact]);
        } else if self.backend.supports(Capability::Compact)
            && !self.backend.supports(Capability::Review)
            && idle
            && self.known_session().is_some()
        {
            // 审查在 Claude 里是斜杠命令。
            out.push(MoreAction::Compact);
        }
        if self.backend.supports(Capability::Carry) && idle && self.known_session().is_some() {
            out.extend(
                (Backend::ALL.iter())
                    .filter(|&&b| b != self.backend && b.supports(Capability::Carry))
                    .map(|&b| MoreAction::Carry(b)),
            );
            out.push(MoreAction::CopyResume);
        }
        if super::fork::supported(self.backend) && self.record_id().is_some() {
            out.push(MoreAction::Fork);
        }
        out
    }

    /// 「⋯」菜单的各项。
    pub(crate) fn more_items(&self) -> Vec<MenuItem> {
        let mut carried = false;
        (self.more_actions().into_iter())
            .map(|action| {
                let (label, detail) = match action {
                    MoreAction::Lead => {
                        let busy = self.active() || self.links.unfinished;
                        let mut item = MenuItem::new(
                            t!("agent-lead-switch").into(),
                            if busy {
                                t!("agent-lead-busy")
                            } else {
                                t!("agent-lead-detail")
                            }
                            .into(),
                            self.links.leads,
                        );
                        item.disabled = busy;
                        return item;
                    }
                    MoreAction::Rename => (t!("agent-task-menu-rename").to_owned(), String::new()),
                    MoreAction::Export => (
                        t!("agent-chat-export").to_owned(),
                        t!("agent-chat-export-detail").to_owned(),
                    ),
                    MoreAction::Review => (
                        t!("agent-chat-review").to_owned(),
                        t!("agent-chat-review-detail").to_owned(),
                    ),
                    MoreAction::Compact => (
                        t!("agent-chat-compact").to_owned(),
                        t!("agent-chat-compact-detail").to_owned(),
                    ),
                    MoreAction::Carry(to) => (
                        t!("agent-chat-carry", agent = to.name()),
                        t!("agent-chat-carry-detail", agent = to.name()),
                    ),
                    MoreAction::Fork => (t!("agent-session-fork").into(), String::new()),
                    MoreAction::CopyResume => (
                        t!("agent-chat-copy-resume").to_owned(),
                        resume_command(self.backend, self.known_session().unwrap_or("")),
                    ),
                };
                let mut item = MenuItem::new(label, detail, false);
                item.disabled =
                    action == MoreAction::Fork && (self.active() || self.prep.is_some());
                // 分组：审查、压缩一组；换 Agent、复制命令一组。
                let first_carry = matches!(action, MoreAction::Carry(_)) && !carried;
                carried |= first_carry;
                let separate_compact = !self.backend.supports(Capability::Review);
                item.separator = first_carry
                    || action == MoreAction::Review
                    || (separate_compact && action == MoreAction::Compact);
                item
            })
            .collect()
    }
}

/// 在终端里续上会话 `id` 的命令。
fn resume_command(backend: Backend, id: &str) -> String {
    match backend {
        Backend::Claude => format!("claude --resume {id}"),
        Backend::Codex => format!("codex resume {id}"),
        Backend::Antigravity => String::new(),
    }
}

impl App {
    /// 选了「⋯」菜单的第 `index` 项。
    pub(super) fn pick_more(&mut self, index: usize) {
        let Some(action) = self.agent.chat.more_actions().get(index).copied() else {
            return;
        };
        let chat = &self.agent.chat;
        match action {
            MoreAction::Fork if !chat.side && !chat.active() && chat.prep.is_none() => {
                self.fork_task(&chat.row(self.link.key))
            }
            MoreAction::Lead => self.toggle_agent_leads(),
            MoreAction::Rename => self.ask_rename_task(chat.id),
            MoreAction::Export => self.export_agent_chat(),
            MoreAction::Compact => self.compact_agent_chat(),
            MoreAction::Review if !chat.busy() => {
                if let Some(session) = &chat.chat {
                    session.review();
                }
            }
            MoreAction::Carry(to) => self.carry_agent_chat(to),
            MoreAction::CopyResume => {
                if let Some(id) = chat.known_session().map(str::to_owned) {
                    let command = resume_command(chat.backend, &id);
                    self.set_clipboard(command, false);
                    self.flash(t!("agent-chat-resume-copied"));
                }
            }
            _ => {}
        }
    }

    /// 把当前会话换到 `to` 继续：写成 `to` 的新会话，切过去续上它。
    fn carry_agent_chat(&mut self, to: Backend) {
        let chat = &self.agent.chat;
        if chat.busy() {
            return;
        }
        let Some(id) = chat.known_session().map(str::to_owned) else {
            return;
        };
        let from = chat.backend;
        let cwd = self.agent_cwd();
        let carried = match winc_agent::carry::carry(from, &id, &cwd, to) {
            Ok(carried) => carried,
            Err(error) => {
                self.flash(t!("agent-chat-carry-failed", error = error));
                return;
            }
        };
        self.switch_agent(to);
        self.new_agent_chat();
        self.start_agent_chat(Some(&carried.id));
        self.agent.chat.session = Some(carried.id.clone());
        self.agent.chat.push(
            EntryKind::Note,
            t!(
                "agent-chat-carried",
                from = from.name(),
                to = to.name(),
                command = carried.command
            ),
        );
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carrying_is_offered_only_for_an_idle_session_and_to_the_other_agent() {
        let mut chat = Session {
            backend: Backend::Claude,
            ..Session::default()
        };
        assert_eq!(chat.more_actions(), [MoreAction::Lead]);
        chat.push(EntryKind::User, "问");
        assert_eq!(
            chat.more_actions(),
            [MoreAction::Lead, MoreAction::Rename, MoreAction::Export]
        );
        chat.session = Some("abc".into());
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Lead,
                MoreAction::Rename,
                MoreAction::Export,
                MoreAction::Compact,
                MoreAction::Carry(Backend::Codex),
                MoreAction::CopyResume,
                MoreAction::Fork
            ]
        );
        chat.backend = Backend::Codex;
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Rename,
                MoreAction::Export,
                MoreAction::Review,
                MoreAction::Compact,
                MoreAction::Carry(Backend::Claude),
                MoreAction::CopyResume,
                MoreAction::Fork
            ]
        );
        let items = chat.more_items();
        assert_eq!(items.len(), 7);
        assert_eq!(items[5].detail, "codex resume abc");
        assert!(items[4].separator && items[2].separator);
    }

    #[test]
    fn a_resumed_session_can_be_carried_before_the_first_question() {
        let mut chat = Session {
            backend: Backend::Claude,
            ..Session::default()
        };
        chat.flow.resume = Some("old".into());
        assert_eq!(chat.known_session(), Some("old"));
        assert_eq!(
            chat.more_actions(),
            [
                MoreAction::Lead,
                MoreAction::Compact,
                MoreAction::Carry(Backend::Codex),
                MoreAction::CopyResume,
                MoreAction::Fork
            ]
        );
        assert_eq!(chat.more_items()[3].detail, "claude --resume old");
        chat.session = Some("new".into());
        assert_eq!(chat.known_session(), Some("new"));
    }
}

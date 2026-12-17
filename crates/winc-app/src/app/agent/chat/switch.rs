//! 同一个目录的几段会话：顶栏标题是会话菜单，列出本目录的会话（在跑、等你答复、闲着），点了换过去；
//! 「＋」新开一段。换下来的会话停放到 `AgentHub` 接着跑，草稿跟着会话走（见 `hub`）。
//!
//! 菜单里有三种：窗口正在看的、停放着的、只有记录的（这次启动后还没打开过，或者已经结束）。点只有
//! 记录的那种时另起一段会话续上它，对话由 Agent 从它自己的会话文件里读回来。

use winc_agent::chat::Backend;
use winc_i18n::t;

use super::options::MenuItem;
use super::saved::{Record, Saved, dir_key};
use super::status::ago;
use super::{MenuKind, Restore, Session};
use crate::app::App;

/// 只有记录的会话在菜单里最多列这么多段。
const RECORDS_SHOWN: usize = 30;

/// 会话菜单里的一项点了换到哪里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SwitchTo {
    /// 窗口正在看的这段。
    Here,
    /// 停放着的会话（编号）。
    Parked(u64),
    /// 只有记录的会话。
    Saved(Record),
}

impl Session {
    /// 在会话菜单里的说明：哪个 Agent，在跑、等你答复还是闲着。
    fn state_text(&self) -> String {
        let state = if self.asking() {
            t!("agent-chat-state-asking")
        } else if self.busy() {
            t!("agent-chat-state-running")
        } else {
            t!("agent-chat-state-idle")
        };
        format!("{} · {state}", self.backend.name())
    }

    /// 是窗口刚打开、还什么都没做的一段：没说过话、没在干活，也没续上什么。
    fn untouched(&self) -> bool {
        self.entries.is_empty() && !self.active() && self.session.is_none()
    }
}

impl App {
    /// 会话菜单的各项和点了换到哪里：正在看的、停放着的（最近停放的在前）、只有记录的（最近用过的
    /// 在前）。`records` 是打开菜单时读出来的记录。
    pub(super) fn agent_session_menu(&self, records: &[Record]) -> (Vec<MenuItem>, Vec<SwitchTo>) {
        let untitled = || t!("agent-chat-title-new").to_owned();
        let chat = &self.agent.chat;
        let dir = self.agent_cwd();
        let hub = self.link.shared.agents.borrow();
        let mut items = vec![MenuItem::new(
            chat.title().unwrap_or_else(untitled),
            chat.state_text(),
            true,
        )];
        let mut to = vec![SwitchTo::Here];
        let mut live: Vec<(Backend, String)> = chat
            .session
            .iter()
            .map(|s| (chat.backend, s.clone()))
            .collect();
        for session in hub.in_dir(&dir) {
            let title = session.title().unwrap_or_else(untitled);
            items.push(MenuItem::new(title, session.state_text(), false));
            to.push(SwitchTo::Parked(session.id));
            live.extend(session.session.iter().map(|s| (session.backend, s.clone())));
        }
        // 停放着的追问：回答还能再看。
        if let Some(side) = self.agent.review.parked_side(&hub) {
            let title = side.title().unwrap_or_else(untitled);
            items.push(MenuItem::new(title, side.state_text(), false));
            to.push(SwitchTo::Parked(side.id));
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let saved = (records.iter())
            .filter(|r| {
                !live
                    .iter()
                    .any(|(b, id)| *b == r.backend && *id == r.session)
            })
            .take(RECORDS_SHOWN);
        for record in saved {
            let title = Some(record.name.clone().unwrap_or_else(|| record.title.clone()))
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(untitled);
            let mut detail = format!(
                "{} · {}",
                record.backend.name(),
                t!("agent-chat-state-idle")
            );
            if record.updated > 0 {
                detail = format!("{detail} · {}", ago(now, record.updated));
            }
            items.push(MenuItem::new(title, detail, false));
            to.push(SwitchTo::Saved(record.clone()));
        }
        (items, to)
    }

    /// 打开会话菜单前：读出本目录的记录。
    pub(super) fn load_agent_records(&mut self) {
        let dir = dir_key(&self.agent_cwd());
        let saved = Saved::load();
        self.agent.view.records = saved.sessions_in(&dir).cloned().collect();
    }

    /// 会话菜单开着时记下各项点了换到哪里（与画出来的各项同时算）。
    pub(super) fn store_agent_switches(&mut self) {
        if (self.agent.view.menu.as_ref()).is_some_and(|m| m.kind == MenuKind::Sessions) {
            self.agent.view.switches = self.agent_session_menu(&self.agent.view.records).1;
        }
    }

    /// 会话菜单开着时跟着各会话的状态更新。
    pub(crate) fn refresh_agent_sessions_menu(&mut self) {
        if (self.agent.view.menu.as_ref()).is_some_and(|m| m.kind == MenuKind::Sessions) {
            self.refresh_agent_menu();
            self.request_redraw();
        }
    }

    /// 选了会话菜单的第 `index` 项。
    pub(super) fn switch_agent_session(&mut self, index: usize) {
        match self.agent.view.switches.get(index).cloned() {
            None | Some(SwitchTo::Here) => {}
            Some(SwitchTo::Parked(id)) => {
                let parked = self.link.shared.agents.borrow_mut().take_id(id);
                if let Some(session) = parked {
                    self.show_and_warm(session);
                }
            }
            Some(SwitchTo::Saved(record)) => {
                self.open_agent_record(record.backend, &record.session, &record.title);
            }
        }
    }

    /// 「＋」：另开一段会话，原来的停放起来接着跑。原来那段还什么都没做时就用它。
    pub(in crate::app::agent) fn new_agent_session(&mut self) {
        let draft =
            !self.agent.view.input.text().is_empty() || !self.agent.view.attachments.is_empty();
        if self.agent.chat.untouched() && !draft {
            self.agent.chat.restore = Restore::Nothing;
            self.request_redraw();
            return;
        }
        let mut next = self.agent.chat.fresh();
        next.restore = Restore::Nothing;
        next.dir = self.agent_cwd();
        self.show_and_warm(next);
    }

    /// 续上 `backend` 的会话 `id`：开着的（正在看或停放着）就换过去，否则另开一段续上它。
    pub(super) fn open_agent_record(&mut self, backend: Backend, id: &str, title: &str) {
        let chat = &self.agent.chat;
        if chat.backend == backend && chat.session.as_deref() == Some(id) {
            return;
        }
        let dir = self.agent_cwd();
        let parked = {
            let mut hub = self.link.shared.agents.borrow_mut();
            let found = (hub.in_dir(&dir))
                .find(|s| s.backend == backend && s.session.as_deref() == Some(id))
                .map(|s| s.id);
            found.and_then(|found| hub.take_id(found))
        };
        let next = parked.unwrap_or_else(|| {
            let mut next = self.agent.chat.fresh();
            if next.backend != backend {
                next.backend = backend;
                next.models.clear();
                next.load_cached_models();
            }
            next.restore = Restore::Id(id.to_owned());
            next.name = super::saved_name(backend, id);
            // 菜单里显示的可能是名字，不当成第一个问题。
            next.saved_title =
                Some(title.to_owned()).filter(|t| !t.is_empty() && next.name.as_ref() != Some(t));
            next.dir = dir;
            next
        });
        self.show_and_warm(next);
    }

    /// 面板换成显示 `next`（原来的停放起来），面板开着时启动它的 Agent。
    fn show_and_warm(&mut self, next: Session) {
        self.show_agent_session(next);
        if self.agent_chat_shown() {
            self.warm_agent_chat();
        }
        self.set_focus(crate::app::Focus::AgentInput);
        self.relayout();
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests;

//! 几段会话之间换来换去：顶栏标题是会话菜单，上面是开着的（在跑、等你答复、闲着），下面是聊过的，
//! 点了换过去；「＋」新开一段。换下来的会话停放到 `AgentHub` 接着跑，草稿跟着会话走（见 `hub`）。
//!
//! 菜单里有这几种：窗口正在看的、停放着的、别的目录里开着的（看全部项目时）、只有记录的（这次启动
//! 后还没打开过，或者已经结束），还有「更多」里各 Agent 自己的记录（见 `picker`）。点只有记录的那
//! 种时另起一段会话续上它，对话由 Agent 从它自己的会话文件里读回来；别的目录的在那个目录的窗口里
//! 打开。

use std::path::Path;

use winc_agent::chat::Backend;
use winc_i18n::t;

use super::history_search::Words;
use super::options::MenuItem;
use super::picker::Own;
use super::saved::{Record, Saved, dir_key};
use super::status::ago;
use super::{MenuKind, Restore, Session};
use crate::app::App;
use crate::app::agent::tasks::{TaskRow, TaskState};

/// 会话菜单里的一项点了换到哪里。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SwitchTo {
    /// 窗口正在看的这段。
    Here,
    /// 停放着的会话（编号）。
    Parked(u64),
    /// 只有记录的会话。
    Saved(Record),
    /// 别的目录里开着的会话。
    Elsewhere(Box<TaskRow>),
    /// Agent 自己的记录里的会话，这里没有聊过。
    Listed(Record),
    /// 「更多」里的一个 Agent：展开或收起它自己的记录。
    Own(Backend),
}

/// 正在往菜单里放的各行。
#[derive(Default)]
struct Rows {
    words: Words,
    /// 下一行是新的一组，这是它的名字。
    heading: Option<String>,
    items: Vec<MenuItem>,
    to: Vec<SwitchTo>,
}

impl Rows {
    /// 加一行；标题和 `project` 里没有要找的词时不加。
    fn add(&mut self, mut item: MenuItem, project: &str, to: SwitchTo) {
        if !self.words.is_empty() && !self.words.all_in(&format!("{} {project}", item.label)) {
            return;
        }
        item.row.heading = self.heading.take();
        self.items.push(item);
        self.to.push(to);
    }

    fn live(&mut self, (title, backend, state): (String, Backend, TaskState), to: SwitchTo) {
        let detail = format!("{} · {}", backend.name(), state_text(state));
        let mut item = MenuItem::new(title, detail, to == SwitchTo::Here);
        item.row.dot = Some(state);
        self.add(item, "", to);
    }
}

/// 开着的会话的状态：在跑、等你答复、出错还是闲着。
fn state_text(state: TaskState) -> &'static str {
    match state {
        TaskState::Asking => t!("agent-chat-state-asking"),
        TaskState::Running | TaskState::Preparing => t!("agent-chat-state-running"),
        TaskState::Failed => t!("agent-tasks-failed"),
        TaskState::Done | TaskState::Idle => t!("agent-chat-state-idle"),
    }
}

impl Session {
    /// 是窗口刚打开、还什么都没做的一段：没说过话、没在干活，也没续上什么。
    fn untouched(&self) -> bool {
        self.entries.is_empty() && !self.active() && self.session.is_none()
    }
}

impl App {
    /// 会话菜单的各项和点了换到哪里：开着的（正在看的在最前，停放着的最近停放的在前）、聊过的
    /// （最近用过的在前）、「更多」。记录是打开菜单时读出来的。
    pub(super) fn agent_session_menu(&self) -> (Vec<MenuItem>, Vec<SwitchTo>) {
        let untitled = || t!("agent-chat-title-new").to_owned();
        let view = &self.agent.view;
        let all = view.picker.all;
        let chat = &self.agent.chat;
        let dir = self.agent_cwd();
        let hub = self.link.shared.agents.borrow();
        let mut rows = Rows {
            words: Words::new(view.session_query()),
            ..Rows::default()
        };
        let about = |s: &Session| {
            (
                s.title().unwrap_or_else(untitled),
                s.backend,
                s.task_state(),
            )
        };

        rows.heading = Some(t!("agent-sessions-live").to_owned());
        rows.live(about(chat), SwitchTo::Here);
        let mut live: Vec<(Backend, String)> = chat
            .session
            .iter()
            .map(|s| (chat.backend, s.clone()))
            .collect();
        for session in hub.in_dir(&dir) {
            rows.live(about(session), SwitchTo::Parked(session.id));
            live.extend(session.session.iter().map(|s| (session.backend, s.clone())));
        }
        // 停放着的追问：回答还能再看。
        if let Some(side) = self.agent.review.parked_side(&hub) {
            rows.live(about(side), SwitchTo::Parked(side.id));
        }
        for row in hub.overview().sessions.iter().filter(|_| all) {
            if winc_editor::same_folder(&row.dir, &dir) {
                continue;
            }
            let project = winc_editor::display_name(&row.dir);
            let state = state_text(row.state);
            let detail = format!("{} · {project} · {state}", row.backend.name());
            let mut item = MenuItem::new(row.title.clone(), detail, false);
            item.row.dot = Some(row.state);
            rows.add(item, &project, SwitchTo::Elsewhere(Box::new(row.clone())));
            live.extend(row.session.iter().map(|s| (row.backend, s.clone())));
        }

        let now = super::saved::now();
        let is_live =
            |backend: Backend, id: &str| live.iter().any(|(b, s)| *b == backend && s == id);
        let here = dir_key(&dir);
        rows.heading = Some(t!("agent-sessions-recent").to_owned());
        let saved = (view.records.iter())
            .filter(|r| (all || r.dir == here) && !is_live(r.backend, &r.session));
        for record in saved {
            let title = Some(record.name.clone().unwrap_or_else(|| record.title.clone()))
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(untitled);
            let project = if all {
                winc_editor::display_name(Path::new(&record.dir)).into_owned()
            } else {
                String::new()
            };
            let mut detail = record.backend.name().to_owned();
            if all {
                detail = format!("{detail} · {project}");
            }
            if record.updated > 0 {
                detail = format!("{detail} · {}", ago(now, record.updated));
            }
            let item = MenuItem::new(title, detail, false);
            rows.add(item, &project, SwitchTo::Saved(record.clone()));
        }

        // 各 Agent 自己的记录按目录读，只在看本项目时有。
        rows.heading = Some(t!("agent-sessions-more").to_owned());
        for backend in Backend::ALL.into_iter().filter(|_| !all) {
            self.add_own_sessions(&mut rows, backend, &here, &is_live);
        }
        (rows.items, rows.to)
    }

    /// 「更多」里的 `backend`：一行标题，展开时下面是它自己的记录里、上面没有列出的会话。
    fn add_own_sessions(
        &self,
        rows: &mut Rows,
        backend: Backend,
        here: &str,
        is_live: &dyn Fn(Backend, &str) -> bool,
    ) {
        let view = &self.agent.view;
        let own = view.picker.own(backend);
        let listed: Vec<Record> = match own {
            Some(Own::Listed(list)) => (list.iter())
                .filter(|s| {
                    !is_live(backend, &s.id)
                        && !(view.records.iter()).any(|r| r.backend == backend && r.session == s.id)
                })
                .map(|s| Record {
                    dir: here.to_owned(),
                    backend,
                    session: s.id.clone(),
                    title: s.title.clone(),
                    name: None,
                    updated: s.updated,
                    task: None,
                })
                .collect(),
            _ => Vec::new(),
        };
        // 搜索时只留找到的会话，不留没展开的标题。
        if rows.words.is_empty() {
            let detail = match own {
                None => String::new(),
                Some(Own::Loading) => t!("agent-sessions-loading").to_owned(),
                Some(Own::Listed(_)) if listed.is_empty() => t!("agent-sessions-none").to_owned(),
                Some(Own::Listed(_)) => String::new(),
                Some(Own::Failed(std::io::ErrorKind::NotFound)) => {
                    t!("agent-sessions-missing", program = backend.program())
                }
                Some(Own::Failed(std::io::ErrorKind::PermissionDenied)) => {
                    t!("agent-sessions-login").to_owned()
                }
                Some(Own::Failed(_)) => t!("agent-sessions-failed").to_owned(),
            };
            let label = t!("agent-sessions-own", agent = backend.name());
            let mut item = MenuItem::new(label, detail, false);
            item.row.fold = Some(own.is_some());
            rows.add(item, "", SwitchTo::Own(backend));
        }
        let now = super::saved::now();
        for record in listed {
            let title = Some(record.title.clone())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| t!("agent-chat-title-new").to_owned());
            let mut detail = String::new();
            if record.updated > 0 {
                detail = ago(now, record.updated);
            }
            let mut item = MenuItem::new(title, detail, false);
            item.row.child = true;
            rows.add(item, "", SwitchTo::Listed(record));
        }
    }

    /// 打开会话菜单前：读出记录。
    pub(super) fn load_agent_records(&mut self) {
        self.agent.view.records = Saved::load().sessions;
    }

    /// 会话菜单开着时记下各项点了换到哪里（与画出来的各项同时算）。
    pub(super) fn store_agent_switches(&mut self) {
        if (self.agent.view.menu.as_ref()).is_some_and(|m| m.kind == MenuKind::Sessions) {
            self.agent.view.switches = self.agent_session_menu().1;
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
            None | Some(SwitchTo::Here | SwitchTo::Own(_)) => {}
            Some(SwitchTo::Parked(id)) => {
                let parked = self.link.shared.agents.borrow_mut().take_id(id);
                if let Some(session) = parked {
                    self.show_and_warm(session);
                }
            }
            Some(SwitchTo::Elsewhere(row)) => self.open_agent_task(&row),
            Some(SwitchTo::Saved(record)) if record.dir != dir_key(&self.agent_cwd()) => {
                self.open_record_elsewhere(record);
            }
            Some(SwitchTo::Saved(record) | SwitchTo::Listed(record)) => {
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

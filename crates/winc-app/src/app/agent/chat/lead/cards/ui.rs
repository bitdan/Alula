//! 任务卡片和双向跳转在窗口里的部分。

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::super::{Progress, Worker};
use super::WorkCard;
use crate::app::App;
use crate::app::agent::chat::{ChatHit, Session};

/// 会话 `chat` 的顶栏显示指挥标记或返回按钮。
pub(crate) fn lead_badge(chat: &Session) -> Option<ChatHit> {
    if chat.links.leads {
        Some(ChatHit::Lead)
    } else {
        chat.links.worker.as_ref().map(|_| ChatHit::BackToLead)
    }
}

impl App {
    /// 只使用当前目录已知的 Git 状态，不能拿主目录代替别的工作树。
    pub(crate) fn delegation_dirty(&self) -> bool {
        let dir = &self.agent.chat.get().dir;
        self.git.status.as_ref().is_some_and(|status| {
            status.entries.iter().any(|e| {
                e.path.starts_with(dir) || e.from.as_ref().is_some_and(|p| p.starts_with(dir))
            })
        })
    }

    /// 按任务编号合并记录和总览。实时进度优先。
    pub(crate) fn work_cards(&self) -> Vec<WorkCard> {
        let s = self.agent.chat.get();
        let Some(owner) = s
            .record_id()
            .filter(|_| s.backend == Backend::Claude && s.links.last_task > 0)
        else {
            return vec![];
        };
        let mut cards = std::collections::BTreeMap::new();
        let mut add = |w: &Worker, live: Option<&crate::app::agent::tasks::TaskRow>, open: bool| {
            if w.lead != owner {
                return;
            }
            let asking =
                live.is_some_and(|r| r.state == crate::app::agent::tasks::TaskState::Asking);
            let integrating = live.is_some_and(|r| r.integrating);
            let mut state = if integrating {
                t!("agent-task-integrating")
            } else if asking {
                t!("agent-tasks-asking")
            } else if live
                .is_some_and(|r| r.state == crate::app::agent::tasks::TaskState::Preparing)
            {
                t!("agent-tasks-preparing")
            } else if w.running || w.state != Progress::Done {
                w.state.label()
            } else if w.cleanup.is_some() {
                t!("agent-task-left")
            } else if w.integrated {
                t!("agent-task-integrated")
            } else if w
                .tree
                .as_ref()
                .is_some_and(|t| !t.conflicts.is_empty() && !t.reworked)
            {
                t!("agent-task-conflict")
            } else if w.tree.is_some() {
                t!("agent-task-to-integrate")
            } else {
                w.state.label()
            }
            .to_owned();
            let since = live.filter(|_| w.running).and_then(|r| r.since);
            if let Some(start) = since {
                let secs = start.elapsed().as_secs();
                state.push_str(&format!(" · {}:{:02}", secs / 60, secs % 60));
            }
            let at = s
                .links
                .positions
                .iter()
                .find(|p| p.0 == w.id)
                .map_or(s.entries.len(), |p| p.1.min(s.entries.len()));
            cards.insert(
                w.id,
                WorkCard {
                    id: w.id,
                    at,
                    title: w.title.clone(),
                    state,
                    progress: if integrating {
                        Progress::Running
                    } else {
                        w.state
                    },
                    asking,
                    since,
                    counts: [
                        w.tree.as_ref().map(|t| t.task.branch.clone()),
                        (!w.files.is_empty())
                            .then(|| t!("agent-lead-files", files = w.files.len())),
                        (w.used > 0).then(|| t!("agent-lead-reworks", used = w.used)),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
                    last: if w.running {
                        w.last.clone()
                    } else {
                        String::new()
                    },
                    open,
                    stop: live.filter(|_| w.running).map(|r| r.id),
                },
            );
        };
        let records = &self.agent.tasks.records.list;
        if let Some(r) = records
            .iter()
            .find(|r| r.backend == Backend::Claude && r.session == owner)
        {
            for w in &r.unopened {
                add(w, None, false);
            }
        }
        for w in records.iter().filter_map(|r| r.worker.as_deref()) {
            add(w, None, true);
        }
        for row in &self.link.shared.agents.borrow().overview().sessions {
            if let Some(w) = &row.worker {
                add(w, Some(row), true);
            }
        }
        cards.into_values().collect()
    }

    /// 只停止仍属于当前会话的执行者。
    pub(in crate::app::agent::chat) fn stop_link(&mut self, id: u64) {
        if self.work_cards().iter().any(|c| c.stop == Some(id)) {
            self.link
                .shared
                .agents
                .borrow_mut()
                .push_action(crate::app::agent::tasks::TaskAction::Stop { id });
        }
    }

    /// 按任务编号打开执行者。没有编号时返回指挥会话。
    pub(in crate::app::agent::chat) fn open_agent_link(&mut self, id: Option<u32>) {
        let s = self.agent.chat.get();
        let matches = |backend, session: Option<&str>, worker: Option<&Worker>| match id {
            Some(id) => {
                worker.is_some_and(|w| Some(w.lead.as_str()) == s.record_id() && w.id == id)
            }
            None => {
                backend == Backend::Claude
                    && s.links
                        .worker
                        .as_ref()
                        .is_some_and(|w| Some(w.lead.as_str()) == session)
            }
        };
        let row = self
            .link
            .shared
            .agents
            .borrow()
            .overview()
            .sessions
            .iter()
            .find(|r| matches(r.backend, r.session.as_deref(), r.worker.as_deref()))
            .cloned();
        if let Some(row) = row {
            drop(s);
            self.open_agent_task(&row);
        } else if let Some(record) = self
            .agent
            .tasks
            .records
            .list
            .iter()
            .find(|r| matches(r.backend, Some(&r.session), r.worker.as_deref()))
            .cloned()
        {
            drop(s);
            self.resume_agent_record(&record);
        }
    }
}

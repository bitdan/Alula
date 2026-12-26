//! 按窗口现在的情况排出「会话」视图的各行。

use crate::app::agent::chat::Record;
use crate::app::agent::tasks::TaskState;
use std::path::Path;

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::super::TasksView;
use super::*;
use crate::app::App;
use crate::app::agent::chat::records::Own;

impl App {
    /// 「会话」视图的各行。记录先由 [`App::refresh_agent_records`] 读好。
    pub(crate) fn agent_session_lines(&self) -> Vec<Line> {
        let tasks = &self.agent.tasks;
        let words = Words::new(tasks.search.text());
        let cwd = self.agent_cwd();
        let here = folder_key(&cwd);
        let hub = self.link.shared.agents.borrow();
        let overview = hub.overview();
        let records = &tasks.records;

        // 执行者跟着指挥会话分组，打开时仍用自己的目录。
        let lead_dir = |worker: Option<&crate::app::agent::chat::lead::Worker>| {
            let owner = &worker?.lead;
            overview
                .sessions
                .iter()
                .find(|r| r.backend == Backend::Claude && r.session.as_ref() == Some(owner))
                .map(|r| r.dir.as_path())
                .or_else(|| {
                    records
                        .list
                        .iter()
                        .find(|r| r.backend == Backend::Claude && &r.session == owner)
                        .map(|r| Path::new(&r.dir))
                })
        };
        let homes = (overview.sessions.iter())
            .filter_map(|r| Some((folder_key(&r.dir), r.repo.clone()?)))
            .chain((records.list.iter()).filter_map(|r| {
                let task = r.task.as_ref()?;
                Some((folder_key(Path::new(&r.dir)), task.repo.clone()))
            }))
            .collect();
        let mut groups = Groups {
            homes,
            records,
            list: Vec::new(),
        };
        // 本窗口的项目总在，也总在第一个。
        groups.of(&cwd);

        // 追问不在总览里，只在自己的窗口里列。
        let chat = self.agent.chat.get();
        let side = if chat.side {
            Some(chat.row(self.agent_window()))
        } else {
            (self.agent.review.parked_side(&hub)).map(|s| s.row(None))
        };
        let normal = tasks.page == Page::Sessions;
        if normal {
            for row in side.iter().chain(&overview.sessions) {
                let mut row = row.clone();
                if row.state == TaskState::Idle
                    && records.list.iter().any(|r| row.matches(r) && r.unread)
                {
                    row.state = TaskState::Done;
                }
                let current = row.id == chat.id;
                let pinned = (records.list.iter()).any(|r| r.pinned && row.matches(r));
                let away = !current && (row.window.is_some() || folder_key(&row.dir) != here);
                let pulls = records.pulls(&row).to_vec();
                groups
                    .of(lead_dir(row.worker.as_deref()).unwrap_or(&row.dir))
                    .live
                    .push(LiveLine {
                        row,
                        current,
                        nested: false,
                        pinned,
                        pulls,
                        away,
                        project: None,
                    });
            }
            for row in &overview.terminals {
                let away = Some(row.window) != self.agent_window();
                (groups.of(&row.dir).terminals).push((row.clone(), away));
            }
        }
        let open = |record: &Record| overview.sessions.iter().any(|r| r.matches(record));
        let saved = |record: &Record| SavedLine {
            title: (record.name.as_ref().into_iter().chain([&record.title]))
                .find(|t| !t.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| t!("agent-chat-title-new").to_owned()),
            // 选中到下一次刷新总览之间也要高亮。
            nested: false,
            current: chat.backend == record.backend && chat.record_id() == Some(&record.session),
            away: folder_key(Path::new(&record.dir)) != here,
            deleting: hub.deleting(record.backend, &record.session),
            record: record.clone(),
            project: None,
        };
        let mut lines = Vec::new();
        match tasks.page {
            Page::Sessions => {}
            Page::Archived => lines.push(Line::Back(t!("agent-sessions-archive-title"))),
            Page::Cli => lines.push(Line::Back(t!("agent-sessions-cli"))),
        }
        if tasks.page == Page::Cli {
            lines.push(Line::Hint(t!("agent-sessions-cli-hint")));
            for backend in Backend::ALL {
                let own = records.own_sessions(backend);
                let mut rows = own.iter().filter(|r| !open(r)).peekable();
                lines.push(self.own_line(backend, rows.peek().is_none()));
                let found = rows
                    .map(saved)
                    .filter(|s| words.all_in(&format!("{} {}", s.title, backend.name())));
                lines.extend(found.map(Line::Saved));
            }
            return lines;
        }
        let mut archived = 0;
        for record in records.list.iter().filter(|r| !open(r)) {
            let group =
                groups.of(lead_dir(record.worker.as_deref()).unwrap_or(Path::new(&record.dir)));
            let line = saved(record);
            if !words.is_empty()
                && !words.found(
                    &group.name,
                    &line.title,
                    record.task.as_ref().map(|t| t.branch.as_str()),
                )
            {
                continue;
            }
            if record.archived == (tasks.page == Page::Archived) {
                group.saved.push(line);
            } else if normal {
                archived += 1;
            }
        }
        if !words.is_empty() {
            for group in &mut groups.list {
                group
                    .live
                    .retain(|l| words.found(&group.name, &l.row.title, l.row.branch.as_deref()));
                group
                    .terminals
                    .retain(|(r, _)| words.found(&group.name, &r.title, None));
            }
        }
        push_asking(&mut groups, &mut lines);
        if normal {
            push_pinned(&mut groups, &mut lines);
        }
        tasks.push_projects(groups, &words, &mut lines);
        if archived > 0 {
            lines.push(Line::Archived(archived, !words.is_empty()));
        }
        if lines.is_empty() || matches!(lines.as_slice(), [Line::Back(_)]) {
            let note = if tasks.page == Page::Archived && words.is_empty() {
                t!("agent-sessions-archive-empty")
            } else {
                t!("agent-chat-no-matching-sessions")
            };
            lines.push(Line::Empty(note));
        }
        nest_workers(&mut lines);
        lines
    }

    /// `backend` 自己的记录那一行；`none` 是没有可接入的。
    fn own_line(&self, backend: Backend, none: bool) -> Line {
        let own = self.agent.tasks.records.own(backend);
        let note = match own {
            None => String::new(),
            Some(Own::Loading) => t!("agent-sessions-loading").to_owned(),
            Some(Own::Listed(_)) if none => t!("agent-sessions-none").to_owned(),
            Some(Own::Listed(_)) => String::new(),
            Some(Own::Failed(std::io::ErrorKind::NotFound)) => {
                t!("agent-sessions-missing", program = backend.program())
            }
            Some(Own::Failed(std::io::ErrorKind::PermissionDenied)) => {
                t!("agent-sessions-login").to_owned()
            }
            Some(Own::Failed(_)) => t!("agent-sessions-failed").to_owned(),
        };
        Line::Agent { backend, note }
    }
}

impl TasksView {
    /// 项目计数只包含展开后实际列在这一组里的会话。
    fn push_projects(&self, groups: Groups<'_>, words: &Words, lines: &mut Vec<Line>) {
        let normal = self.page == Page::Sessions;
        for (i, group) in groups.list.into_iter().enumerate() {
            let here = i == 0 && normal && words.is_empty();
            let count = group.live.len() + group.terminals.len() + group.saved.len();
            if count == 0 && !here {
                continue;
            }
            let folds = if normal {
                &self.folds
            } else {
                &self.archive_folds
            };
            let open = !words.is_empty()
                || folds
                    .iter()
                    .find(|(k, _)| *k == group.key)
                    .map_or(here || !normal, |(_, v)| *v);
            lines.push(Line::Project {
                key: group.key,
                name: group.name,
                count,
                open,
            });
            let shown = |state| open || state != TaskState::Idle;
            lines.extend(
                group
                    .live
                    .into_iter()
                    .filter(|l| shown(l.row.state))
                    .map(Line::Live),
            );
            lines.extend(
                group
                    .terminals
                    .into_iter()
                    .filter(|(r, _)| shown(r.state))
                    .map(|(row, away)| Line::Terminal { row, away }),
            );
            lines.extend(
                group
                    .saved
                    .into_iter()
                    .filter(|s| {
                        open || s.record.unread
                            || s.record.worker.as_ref().is_some_and(|w| w.failed())
                    })
                    .map(Line::Saved),
            );
            if open && count == 0 {
                lines.push(Line::Empty(t!("agent-tasks-empty")));
            }
        }
    }
}

use super::*;
use crate::app::App;
use crate::app::agent::chat::Record;
use crate::app::agent::tasks::{TaskRow, TaskState};
use alula_agent::chat::Backend;
use alula_host::schedule::{Outcome, Task};
use std::collections::HashSet;
use winc_i18n::t;

/// 已归档任务的执行也只出现在任务管理中。
pub(super) struct Runs<'a> {
    sessions: HashSet<u64>,
    records: HashSet<(Backend, &'a str)>,
}

impl<'a> Runs<'a> {
    pub(super) fn new(tasks: &'a [Task]) -> Self {
        let runs = tasks.iter().flat_map(|t| &t.runs);
        Self {
            sessions: runs.clone().filter_map(|r| r.session).collect(),
            records: runs
                .filter_map(|r| Some((r.backend, r.record.as_deref()?)))
                .collect(),
        }
    }

    pub(super) fn live(&self, row: &TaskRow) -> bool {
        self.sessions.contains(&row.id)
            || row
                .session
                .as_deref()
                .is_some_and(|id| self.records.contains(&(row.backend, id)))
    }

    pub(super) fn saved(&self, record: &Record) -> bool {
        self.records
            .contains(&(record.backend, record.session.as_str()))
    }
}

pub(super) fn sections(
    mut devices: Vec<DeviceLine>,
    tasks: &[Task],
    current: &crate::app::agent::chat::Session,
    words: &Words,
    lines: &mut Vec<Line>,
) {
    devices.retain(|d| words.all_in(&d.name));
    if !devices.is_empty() {
        devices.sort_by_key(|d| std::cmp::Reverse(d.at));
        lines.push(Line::Section(t!("agent-chats-devices")));
        lines.extend(devices.into_iter().map(Line::Device));
    }
    let mut heading = words.is_empty();
    if heading {
        lines.push(Line::Schedules);
    }
    for task in tasks.iter().filter(|t| !t.archived) {
        let title = task.plan.title();
        let project = winc_editor::git::repo_name(&task.plan.project);
        if !words.is_empty() && !words.all_in(&format!("{project} {title} {}", task.plan.prompt)) {
            continue;
        }
        if !heading {
            lines.push(Line::Schedules);
            heading = true;
        }
        let latest = task
            .runs
            .iter()
            .find(|r| matches!(r.outcome, Outcome::Running | Outcome::Asking))
            .or_else(|| task.runs.first());
        let (state, label) = match latest.map(|r| r.outcome) {
            Some(Outcome::Asking) => (TaskState::Asking, t!("agent-tasks-asking")),
            Some(Outcome::Running) => (TaskState::Running, t!("agent-overview-running")),
            _ if task.paused => (TaskState::Idle, t!("schedule-paused")),
            Some(Outcome::Failed) => (TaskState::Failed, t!("agent-tasks-failed")),
            Some(Outcome::Missed) => (TaskState::Idle, t!("schedule-missed")),
            Some(Outcome::Busy) => (TaskState::Idle, t!("schedule-skipped")),
            Some(Outcome::Interrupted) => (TaskState::Idle, t!("schedule-interrupted")),
            Some(Outcome::Done) => (TaskState::Idle, t!("agent-tasks-done")),
            None => (TaskState::Idle, t!("schedule-next")),
        };
        let detail = match task.next {
            Some(next) if latest.is_none() => format!("{project} · {label} {next}"),
            _ => match latest.and_then(|r| r.manual) {
                Some(manual) => format!(
                    "{project} · {} · {label}",
                    if manual {
                        t!("schedule-manual")
                    } else {
                        t!("schedule-trigger")
                    }
                ),
                None => format!("{project} · {label}"),
            },
        };
        lines.push(Line::Schedule {
            id: task.id,
            title,
            detail,
            state,
            backend: task.plan.backend,
            current: task.runs.iter().any(|r| {
                r.session == Some(current.id)
                    || (r.record.is_some()
                        && r.backend == current.backend
                        && r.record.as_deref() == current.record_id())
            }),
        });
    }
}

impl App {
    pub(in crate::app::agent::tasks) fn show_schedule_list(&mut self, id: Option<u64>) {
        self.show_overview_panel();
        let panel = self.agent.overview.as_mut().unwrap();
        panel.zones = None;
        panel.editor = None;
        panel.problem = None;
        panel.hits.clear();
        use crate::app::agent::overview::schedule::View;
        panel.schedules = id.map_or(View::Manage, View::Task);
    }
}

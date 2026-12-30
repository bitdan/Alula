//! 管理页的筛选和批量操作。
use super::*;
use crate::app::agent::overview::{
    manage::{Command, Manager},
    schedule::{Action, Field},
};
use alula_host::schedule::Task;
use std::collections::BTreeSet;

impl Pen<'_, '_> {
    pub(super) fn filters(&mut self, manager: &Manager, all: &[Task], rows: &[&Task]) -> bool {
        let list = Action::List;
        let tab = |archived, label: &str| {
            if archived == manager.archived {
                format!("●  {label}")
            } else {
                label.to_owned()
            }
        };
        self.choices(&[
            (
                &tab(false, t!("schedule-manage-active")),
                list(Command::Scope(false)),
            ),
            (
                &tab(true, t!("agent-sessions-archive-title")),
                list(Command::Scope(true)),
            ),
        ]);
        let query = if manager.query.is_empty() {
            t!("schedule-manage-query")
        } else {
            &manager.query
        };
        let project = manager.project.as_deref().map_or_else(
            || t!("schedule-manage-all-projects").to_owned(),
            winc_editor::git::repo_name,
        );
        self.choices(&[
            (query, Action::Input(Field::Search)),
            (&format!("{project}  ▾"), list(Command::Projects)),
        ]);
        if manager.picking {
            self.choices(&[(
                t!("schedule-manage-all-projects"),
                list(Command::Project(None)),
            )]);
            let projects: BTreeSet<_> = all.iter().map(|t| &t.plan.project).collect();
            for path in projects {
                let title = format!("{} · {}", winc_editor::git::repo_name(path), path.display());
                self.choices(&[(&title, list(Command::Project(Some(path.clone()))))]);
            }
            return false;
        }
        if manager.project.is_some() || !manager.query.is_empty() {
            self.choices(&[(t!("schedule-manage-clear"), list(Command::Clear))]);
        }
        if rows.is_empty() {
            self.line(t!("schedule-manage-none"), self.app.palette.text_dim);
            return false;
        }
        let n = rows
            .iter()
            .filter(|t| manager.selected.contains(&t.id))
            .count();
        let select = if n == rows.len() {
            t!("schedule-manage-deselect")
        } else {
            t!("schedule-manage-select-all")
        };
        let label = format!("{select} ({})", rows.len());
        if n == 0 {
            self.choices(&[(&label, list(Command::All))]);
        } else {
            let batch = if manager.archived {
                t!("schedule-manage-batch-restore")
            } else {
                t!("schedule-manage-batch-archive")
            };
            self.choices(&[
                (&label, list(Command::All)),
                (&format!("{batch} ({n})"), list(Command::Apply)),
            ]);
        }
        true
    }

    pub(super) fn selectable_task(&mut self, id: u64, title: &str, selected: bool) {
        let width = (self.w * 0.3).min(100.);
        let rect = Rect::new(self.x, self.y + 2., width, BUTTON);
        self.card(rect, selected || self.over(rect));
        let label = if selected {
            t!("schedule-manage-selected")
        } else {
            t!("schedule-manage-select")
        };
        self.text(
            (self.x + 8., width - 16.),
            rect,
            label,
            self.app.palette.text,
        );
        self.hit(
            rect,
            OverviewHit::Schedule(Action::List(Command::Toggle(id))),
        );
        self.x += width + 6.;
        self.w -= width + 6.;
        self.choices(&[(title, Action::Task(id))]);
        self.x -= width + 6.;
        self.w += width + 6.;
    }
}

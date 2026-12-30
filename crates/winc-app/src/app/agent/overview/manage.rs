//! 任务管理只选择当前筛选结果里的任务，切换范围时清空选择。
use alula_host::schedule::{Error, Schedule, Task};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    Scope(bool),
    Projects,
    Project(Option<PathBuf>),
    Clear,
    Toggle(u64),
    All,
    Apply,
}

#[derive(Debug, Default)]
pub(crate) struct Manager {
    pub archived: bool,
    pub query: String,
    needle: String,
    pub project: Option<PathBuf>,
    pub picking: bool,
    pub selected: BTreeSet<u64>,
}

impl Manager {
    pub fn search(&mut self, value: &str) {
        self.query = value.trim().to_owned();
        self.needle = self.query.to_lowercase();
        self.selected.clear();
        self.picking = false;
    }

    pub fn matches(&self, task: &Task) -> bool {
        let plan = &task.plan;
        self.archived == task.archived
            && self
                .project
                .as_ref()
                .is_none_or(|path| *path == plan.project)
            && (self.needle.is_empty()
                || plan.name.to_lowercase().contains(&self.needle)
                || plan
                    .project
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&self.needle)
                || plan.prompt.to_lowercase().contains(&self.needle))
    }

    pub fn apply(&mut self, command: Command, schedule: &mut Schedule) -> Result<(), Error> {
        match command {
            Command::Projects => {
                self.picking = !self.picking;
                return Ok(());
            }
            Command::Scope(archived) => self.archived = archived,
            Command::Project(path) => self.project = path,
            Command::Clear => {
                self.project = None;
                self.search("");
            }
            Command::Toggle(id) => {
                if !self.selected.remove(&id) {
                    self.selected.insert(id);
                }
                return Ok(());
            }
            Command::All => {
                let visible: BTreeSet<_> = schedule
                    .tasks()
                    .iter()
                    .filter(|task| self.matches(task))
                    .map(|task| task.id)
                    .collect();
                self.selected = if visible.is_subset(&self.selected) {
                    BTreeSet::new()
                } else {
                    visible
                };
                return Ok(());
            }
            Command::Apply => {
                // 另一窗口可能在勾选后编辑或归档了任务。
                let ids: Vec<_> = schedule
                    .tasks()
                    .iter()
                    .filter(|task| self.selected.contains(&task.id) && self.matches(task))
                    .map(|task| task.id)
                    .collect();
                schedule.archive_many(&ids, !self.archived)?;
            }
        }
        self.selected.clear();
        self.picking = false;
        Ok(())
    }
}

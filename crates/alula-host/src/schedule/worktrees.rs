use super::{Minute, Task};
use std::{collections::HashSet, path::Path};

fn tree(path: &Path) -> Option<String> {
    if winc_backend::is_remote(path) {
        return None;
    }
    let path = winc_config::files::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let root = winc_editor::git::find_root(&path)?;
    Some(crate::tasks::list::folder_key(&root))
}

/// Reserve one writer per Git worktree. Plain folders keep their existing behavior.
/// Waiting is process-local, like a manual launch. Restart never replays overdue jobs.
pub(super) fn ready(
    tasks: &mut [Task],
    now: Minute,
    active: &[std::path::PathBuf],
) -> HashSet<u64> {
    let mut taken: HashSet<_> = active.iter().filter_map(|p| tree(p)).collect();
    let mut ready = HashSet::new();
    for task in tasks {
        if !task.manual && task.next.is_none_or(|at| at > now) {
            continue;
        }
        let scheduled = task.plan.time == now.time && task.plan.repeat.matches(now.date);
        if (task.manual || scheduled || task.waiting)
            && !task.runs.iter().any(|r| r.outcome.active())
            && let Some(key) = tree(&task.plan.project)
            && !taken.insert(key)
        {
            task.waiting = !task.manual;
            continue;
        }
        ready.insert(task.id);
    }
    ready
}

#[cfg(test)]
mod tests {
    use super::super::{
        Schedule,
        tests::{at, plan},
    };
    #[test]
    fn sibling_folders_wait_but_linked_trees_run_in_parallel() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["a", "b", "linked"] {
            std::fs::create_dir(root.join(name)).unwrap();
        }
        std::fs::write(root.join(".git"), "gitdir: admin").unwrap();
        std::fs::write(root.join("linked/.git"), "gitdir: other").unwrap();
        let mut schedule = Schedule::load(root.join("plans")).unwrap();
        for name in ["a", "b", "linked"] {
            schedule
                .save(None, plan(&root.join(name)), at("2026-12-25 08:59"))
                .unwrap();
        }
        let now = at("2026-12-25 09:00");
        let stamp = jiff::Timestamp::now();
        let batch = schedule.reserve_free(now, stamp, &[]).unwrap();
        assert_eq!(batch.iter().map(|s| s.0).collect::<Vec<_>>(), [1, 3]);
        assert!(matches!(
            schedule.run_now(2),
            Err(super::super::Error::Busy)
        ));
        let later = at("2026-12-25 09:02");
        assert!(
            schedule
                .reserve_free(later, stamp, &[root.join("a")])
                .unwrap()
                .is_empty()
        );
        let next = schedule.reserve_free(later, stamp, &[]).unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].0, 2);
        assert_eq!(schedule.tasks[1].runs[0].at, now);
        assert_eq!(schedule.tasks[1].runs[0].manual, Some(false));
    }
}

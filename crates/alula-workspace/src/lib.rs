//! Local worktree identity, discovery and change tracking. No project files are written.
use std::path::{Path, PathBuf};
use winc_editor::{
    format::Cancel,
    git::{self, Git, Head, task_workspace::admin},
};

mod snapshot;
#[cfg(test)]
mod tests;
pub use snapshot::{Delta, Snapshot};

/// Check both ends of a linked worktree, including a branch changed outside Alula.
pub fn matches_task(repo: &Path, dir: &Path, branch: &str) -> bool {
    let root = dir;
    if winc_editor::same_folder(repo, dir) {
        return false;
    };
    let Some(own) = admin(root) else {
        return false;
    };
    let Some(common) = git::git_common_dir(repo) else {
        return false;
    };
    git::git_common_dir(root).is_some_and(|d| winc_editor::same_folder(&d, &common))
        && std::fs::read_to_string(own.join("HEAD"))
            .is_ok_and(|s| s.trim() == format!("ref: refs/heads/{branch}"))
        && (own == root.join(".git")
            || std::fs::read_to_string(own.join("gitdir")).is_ok_and(|s| {
                let target = own.join(s.trim());
                target
                    .parent()
                    .is_some_and(|p| winc_editor::same_folder(p, root))
            }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub path: PathBuf,
    pub branch: String,
    pub changes: Option<usize>,
    pub missing: bool,
}

/// Called only by the background sidebar scan.
pub fn discover(git: &Git, root: &Path) -> Result<Vec<Tree>, String> {
    let cancel = Cancel::default();
    Ok(git
        .worktrees(root, &cancel)?
        .into_iter()
        .filter(|w| w.head.is_some())
        .map(|w| {
            let missing = w.prunable || !w.path.join(".git").exists();
            let status = (!missing)
                .then(|| git.status(&w.path, &cancel).ok())
                .flatten();
            let branch = match status
                .as_ref()
                .and_then(|s| s.head.as_ref())
                .or(w.head.as_ref())
            {
                Some(Head::Branch(name)) => name.clone(),
                _ => w
                    .oid
                    .as_deref()
                    .unwrap_or("HEAD")
                    .chars()
                    .take(10)
                    .collect(),
            };
            Tree {
                path: w.path,
                branch,
                missing,
                changes: status.map(|s| s.entries.len()),
            }
        })
        .collect())
}

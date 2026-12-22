//! 比较并行任务的工作树和它的基准快照。

use super::*;

impl App {
    /// 比较基准快照 `base`（提交号）和工作树现在的内容：打开日志，详情一栏列出改了的文件。
    ///
    /// 并行任务的改动通常没有提交，新文件也没有跟踪，所以先把工作树存成快照再比（只写 Git
    /// 对象，不动分支和暂存区）。并入有冲突后基准换成新的快照，不在任务的分支上，因此直接比较
    /// 两个快照，不找分叉点。
    pub(in crate::app) fn git_compare_snapshot(&mut self, base: String) {
        self.git_show_log();
        if !self.log_active() {
            return;
        }
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.active_log_root() != Some(&root) {
            self.set_log_repositories(vec![root.clone()]);
        }
        let Some((id, request)) = self.log_doc_mut().and_then(|doc| {
            let view = doc.log.as_deref_mut()?;
            view.compare_request += 1;
            Some((doc.id, view.compare_request))
        }) else {
            return;
        };
        let sender = self.git.log.results.0.clone();
        self.spawn_git(UserEvent::GitLog, move |tool| {
            let result = tool.map_err(|e| unusable(&e)).and_then(|git| {
                let cancel = Cancel::default();
                let from = git.resolve_revision(&root, &base, &cancel)?;
                let to = git.snapshot(&root, &cancel)?;
                let files = git.commit_files(&root, Some(&from), &to, &cancel)?;
                Ok(Compare {
                    from,
                    to,
                    from_name: Some(t!("agent-task-compare-base").to_owned()),
                    to_name: Some(t!("git-diff-side-worktree").to_owned()),
                    files: Some(files),
                    ..Compare::default()
                })
            });
            let _ = sender.send(Loaded::CompareRevision {
                doc: id,
                request,
                revision: t!("agent-task-compare-base").to_owned(),
                result: result.map(Box::new),
            });
        });
    }
}

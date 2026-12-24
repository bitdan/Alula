//! 供 [`crate::folder_state`] 用的只读查询：现在有哪些文件和 `HEAD` 不同，两个提交之间差哪些文件。

use super::*;

/// 每轮对话都要查，太慢就放弃。
const DIRTY_TIMEOUT: Duration = Duration::from_secs(10);

impl Git {
    /// 现在的 `HEAD`（还没有提交时为 `None`），和与它不同的文件、未跟踪的文件；子模块、嵌套的仓库
    /// 和忽略的文件不算，改名的两个名字都算。
    ///
    /// 多于 `limit` 个、出错或太慢时返回 `None`。
    pub fn dirty_files(
        &self,
        root: &Path,
        limit: usize,
        cancel: &Cancel,
    ) -> Option<(Option<String>, Vec<PathBuf>)> {
        if !self.reaches(root) {
            return None;
        }
        let mut command = self.command(root);
        command.args([
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "-z",
            "--branch",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ]);
        let stdout = self.run(&mut command, DIRTY_TIMEOUT, cancel).ok()?;
        let status = parse_status(&stdout, root)?;
        if status.truncated || status.entries.len() > limit {
            return None;
        }
        let paths = (status.entries.into_iter())
            .filter(|e| !e.is_dir)
            .flat_map(|e| std::iter::once(e.path).chain(e.from));
        Some((status.oid, paths.collect()))
    }

    /// 提交 `old`（为 `None` 时是空的仓库）和 `new` 之间不同的文件。
    pub fn names_between(
        &self,
        root: &Path,
        old: Option<&str>,
        new: &str,
        cancel: &Cancel,
    ) -> Option<Vec<PathBuf>> {
        let mut command = self.command(root);
        match old {
            Some(old) => {
                command.args(["diff-tree", "-r", "--name-only", "--no-renames", "-z"]);
                command.args([old, new]);
            }
            None => {
                command.args(["ls-tree", "-r", "--name-only", "--full-tree", "-z", new]);
            }
        }
        let stdout = self.run(&mut command, DIRTY_TIMEOUT, cancel).ok()?;
        let names = stdout.split(|b| *b == 0).filter(|name| !name.is_empty());
        Some(names.map(|name| root.join(bytes_to_path(name))).collect())
    }
}

//! 工作树任务需要的只读查询。复用编辑器的 Git 进程、信任检查和超时。
use super::*;

/// 工作树自己的管理目录，包括独立的 HEAD 和 index。
pub fn admin(root: &Path) -> Option<PathBuf> {
    git_dir(root)
}

impl Git {
    pub(super) fn task_removal_risks(
        &self,
        root: &Path,
        cancel: &Cancel,
    ) -> Result<WorktreeCheck, String> {
        let read = |args: &[&str]| {
            let mut cmd = self.command(root);
            cmd.args(args);
            self.run(&mut cmd, STATUS_TIMEOUT, cancel)
        };
        let ignored = read(&[
            "ls-files",
            "-z",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
        ])?
        .iter()
        .filter(|&&b| b == 0)
        .count();
        let hidden = read(&["ls-files", "-v", "-z"])?
            .split(|&b| b == 0)
            .filter(|entry| {
                entry
                    .first()
                    .is_some_and(|tag| *tag == b'S' || tag.is_ascii_lowercase())
            })
            .count();
        let count = read(&["rev-list", "--count", "HEAD", "--not", "--remotes"])?;
        let local_only = String::from_utf8_lossy(&count)
            .trim()
            .parse::<usize>()
            .map_err(|e| e.to_string())?;
        Ok(WorktreeCheck {
            ignored,
            hidden,
            local_only,
            ..Default::default()
        })
    }

    /// 暂存区相对 HEAD 的原始条目，包含完整对象号和文件模式。
    ///
    /// # Errors
    /// 仓库不可信或 Git 读取失败。
    pub fn task_index(&self, root: &Path) -> Result<Vec<u8>, String> {
        self.require_trust(root)?;
        let mut cmd = self.command(root);
        cmd.args([
            "diff",
            "--cached",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--no-ext-diff",
            "-z",
            "--",
        ]);
        self.run(&mut cmd, STATUS_TIMEOUT, &Cancel::default())
    }

    /// 本地记录的 origin 默认分支，未设置时由调用方决定基准。
    pub fn task_base(&self, root: &Path) -> Option<String> {
        self.require_trust(root).ok()?;
        let mut cmd = self.command(root);
        cmd.args(["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"]);
        let bytes = self
            .run(&mut cmd, STATUS_TIMEOUT, &Cancel::default())
            .ok()?;
        let name = std::str::from_utf8(&bytes).ok()?.trim();
        name.starts_with("refs/remotes/origin/")
            .then(|| name.to_owned())
    }
}

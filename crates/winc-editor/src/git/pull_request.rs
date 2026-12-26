//! 从分支开合并请求要知道的：推到哪个远程、推送地址是什么、比目标分支多了哪些提交。
//!
//! Alula 加的，上游没有。只读；推送用 [`Git::push_to`]。

use super::*;

/// 一段提交里的一个：首行和其余说明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeCommit {
    /// 首行。
    pub subject: String,
    /// 首行以外的说明，没有时为空。
    pub body: String,
}

impl Git {
    /// 发布分支 `branch` 用的远程：依次是用户写明的推送去处（`branch.<名字>.pushRemote`、
    /// `remote.pushDefault`）、上游与它同名时上游所在的远程、`origin`、唯一的远程。选不出时为
    /// `None`，不猜。
    ///
    /// 与 [`Git::publish_target`] 不同：上游不同名时不用上游所在的远程。从 `upstream/main` 建的分支
    /// 默认跟踪它，那只说明从哪里来，不是要推过去。
    pub fn own_remote(&self, root: &Path, branch: &str, cancel: &Cancel) -> Option<String> {
        let remotes = self.remotes(root, cancel).ok()?;
        let mut usable = remotes.iter().filter(|r| !r.starts_with('-'));
        let known = |name: &str| usable.clone().any(|r| r == name);
        let config = |key: &str| self.config_value(root, key, cancel);
        if let Some(name) =
            config(&format!("branch.{branch}.pushRemote")).or_else(|| config("remote.pushDefault"))
        {
            return known(&name).then_some(name);
        }
        let own = config(&format!("branch.{branch}.merge"))
            .filter(|merge| *merge == format!("refs/heads/{branch}"))
            .and_then(|_| config(&format!("branch.{branch}.remote")));
        if let Some(name) = own.filter(|name| known(name)) {
            return Some(name);
        }
        if known("origin") {
            return Some("origin".to_owned());
        }
        let only = usable.next()?;
        usable.next().is_none().then(|| only.clone())
    }

    /// 分支 `branch` 配置了上游。
    pub fn has_upstream(&self, root: &Path, branch: &str, cancel: &Cancel) -> bool {
        self.config_value(root, &format!("branch.{branch}.merge"), cancel)
            .is_some()
    }

    fn config_value(&self, root: &Path, key: &str, cancel: &Cancel) -> Option<String> {
        let mut command = self.command(root);
        command.args(["config", "--get", key]);
        let stdout = self.run(&mut command, STATUS_TIMEOUT, cancel).ok()?;
        let value = String::from_utf8_lossy(&stdout).trim().to_owned();
        (!value.is_empty()).then_some(value)
    }

    /// 推送到远程 `remote` 时实际去的各个地址，`pushurl`、`pushInsteadOf` 都算在内。
    ///
    /// # Errors
    ///
    /// 没有这个远程或 `git` 运行失败时返回原因。
    pub fn push_urls(
        &self,
        root: &Path,
        remote: &str,
        cancel: &Cancel,
    ) -> Result<Vec<String>, String> {
        if remote.starts_with('-') {
            return Err(winc_i18n::t!("git-push-no-remote").to_owned());
        }
        let mut command = self.command(root);
        command.args(["remote", "get-url", "--push", "--all", remote]);
        let stdout = self.run(&mut command, STATUS_TIMEOUT, cancel)?;
        let text = String::from_utf8_lossy(&stdout);
        Ok(text.lines().map(str::to_owned).collect())
    }

    /// `tip` 有而 `base` 没有的提交，最早的在前，只要最近的 `limit` 个；以及一共几个。合并提交不列。
    ///
    /// 两者须为完整的引用名或提交号：不以 `-` 开头，不会被当成选项。
    ///
    /// # Errors
    ///
    /// `git` 运行失败时返回原因。
    pub fn range_commits(
        &self,
        root: &Path,
        (base, tip): (&str, &str),
        limit: usize,
        cancel: &Cancel,
    ) -> Result<(Vec<RangeCommit>, usize), String> {
        let range = format!("{base}..{tip}");
        let mut command = self.command(root);
        command.args(["rev-list", "--count", &range]);
        let stdout = self.run(&mut command, STATUS_TIMEOUT, cancel)?;
        let total = String::from_utf8_lossy(&stdout).trim().parse();
        let mut command = self.command(root);
        command.args(["log", "--no-merges", "--format=%s%x1f%b%x1e"]);
        command.arg(format!("--max-count={limit}")).arg(&range);
        command.arg("--");
        let stdout = self.run(&mut command, STATUS_TIMEOUT, cancel)?;
        let text = String::from_utf8_lossy(&stdout);
        let mut commits: Vec<RangeCommit> = (text.split('\x1e'))
            .filter_map(|one| one.trim_start_matches('\n').split_once('\x1f'))
            .map(|(subject, body)| RangeCommit {
                subject: subject.to_owned(),
                body: body.trim().to_owned(),
            })
            .collect();
        commits.reverse();
        Ok((commits, total.unwrap_or(0)))
    }

    /// `tip` 从与 `base` 的分叉点起的改动：各文件的增删行数，后面接补丁。
    ///
    /// # Errors
    ///
    /// `git` 运行失败时返回原因。
    pub fn range_patch(
        &self,
        root: &Path,
        (base, tip): (&str, &str),
        cancel: &Cancel,
    ) -> Result<String, String> {
        let mut command = self.command(root);
        command.args(["diff", "--stat=100", "--patch", "--no-color"]);
        command.args(["--no-ext-diff", "--no-textconv"]);
        command.arg(format!("{base}...{tip}")).arg("--");
        let stdout = self.run(&mut command, STATUS_TIMEOUT, cancel)?;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    }
}

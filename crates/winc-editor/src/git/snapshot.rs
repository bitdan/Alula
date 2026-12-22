//! 用临时暂存区保存未提交的改动，在两个快照之间合并。

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use winc_backend::fs;
use winc_config::Json;
use winc_i18n::t;

mod discard;
#[cfg(test)]
mod tests;

pub use discard::SnapshotBranch;

/// 已算好的合并。检查完编辑器中未保存的文件后，交给 [`Git::apply_integration`]。
#[derive(Debug)]
pub struct PreparedIntegration {
    cleanup: SnapshotCleanup,
    target: Snapshot,
    worker: Snapshot,
    merged: String,
    conflicts: Vec<PathBuf>,
    changes: Vec<(u8, PathBuf)>,
}

impl PreparedIntegration {
    /// 实际参与合并的工作树分支。
    pub fn branch(&self) -> &str {
        &self.cleanup.branch
    }

    /// 会写入当前目录的文件（绝对路径）。有冲突时只写工作树。
    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.changes
            .iter()
            .filter(|_| self.conflicts.is_empty())
            .map(|(_, p)| p.as_path())
    }
}

/// 并入成功后保留工作树的身份和内容，用于核对、重试清理。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotCleanup {
    root: PathBuf,
    dir: PathBuf,
    branch: String,
    head: String,
    tree: String,
    removing: PathBuf,
    identity: String,
    done: bool,
}

// 改名后仍要核对原目录。不能只凭临时目录名递归删除。
#[allow(
    clippy::disallowed_methods,
    reason = "快照只支持本机目录，需要目录的文件系统标识"
)]
fn folder_id(path: &Path) -> Result<String, String> {
    local(path)?;
    let meta = std::fs::symlink_metadata(path).map_err(io)?;
    if !meta.is_dir() {
        return Err(changed());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!("{}:{}", meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        let (volume, index) = winc_backend::local::directory_id(path).map_err(io)?;
        Ok(format!(
            "{volume}:{index}:{:?}",
            meta.created().map_err(io)?
        ))
    }
}

impl SnapshotCleanup {
    /// 清理中途可能已经改名。
    pub fn remaining(&self) -> &Path {
        if fs::exists(&self.dir) {
            &self.dir
        } else {
            &self.removing
        }
    }

    /// 保存核对内容和清理进度。
    pub fn json(&self) -> Json {
        let path = |p: &Path| Json::String(p.display().to_string());
        Json::object([
            ("root", path(&self.root)),
            ("dir", path(&self.dir)),
            ("branch", Json::String(self.branch.clone())),
            ("head", Json::String(self.head.clone())),
            ("tree", Json::String(self.tree.clone())),
            ("removing", path(&self.removing)),
            ("identity", Json::String(self.identity.clone())),
            ("done", Json::Bool(self.done)),
        ])
    }

    /// 只允许继续删除同级临时目录。
    pub fn parse(j: &Json) -> Option<Self> {
        let text = |k: &str| j.get(k)?.as_str().map(str::to_owned);
        let dir = PathBuf::from(text("dir")?);
        let root = PathBuf::from(text("root")?);
        let head = text("head")?;
        let tree = text("tree")?;
        let branch = text("branch")?;
        if !root.is_absolute()
            || !dir.is_absolute()
            || !is_commit_hash(&head)
            || !is_commit_hash(&tree)
            || branch.is_empty()
            || branch.contains(['*', '?', '['])
        {
            return None;
        }
        let removing = {
            let path = PathBuf::from(text("removing")?);
            let (pid, n) = path
                .file_name()?
                .to_str()?
                .strip_prefix("winc-snapshot-")?
                .split_once('-')?;
            pid.parse::<u32>().ok()?;
            n.parse::<u64>().ok()?;
            if path.parent() != dir.parent() || path == dir || root.starts_with(&path) {
                return None;
            }
            path
        };
        Some(Self {
            root,
            dir,
            head,
            tree,
            branch,
            removing,
            identity: text("identity")?,
            done: j.get("done")?.as_bool()?,
        })
    }

    fn rounds(&self) -> String {
        rounds(&self.branch)
    }

    fn backup(&self) -> String {
        backup(&self.branch)
    }
}

fn rounds(branch: &str) -> String {
    format!("refs/winc/rounds/{branch}/")
}

fn backup(branch: &str) -> String {
    format!("refs/winc/snapshots/{branch}")
}

/// 并入结果。文件均为绝对路径，冲突文件位于工作树中。
#[derive(Debug)]
pub enum Integration {
    /// 当前目录已更新。
    Integrated {
        /// 改动的文件。
        files: Vec<PathBuf>,
        /// 清理时交还的记录。
        cleanup: SnapshotCleanup,
    },
    /// 当前目录不变，冲突已放入工作树。
    Conflicts {
        /// 下次并入前要检查的文件。
        files: Vec<PathBuf>,
        /// 下次合并用的基准提交。
        base: String,
        /// 本轮冲突前工作树的提交。
        worker: String,
        /// 冲突结果没有文本标记的文件。
        markerless: Vec<PathBuf>,
    },
}

fn has_conflict_markers(path: &Path) -> Result<bool, std::io::Error> {
    match fs::read(path) {
        Ok(data) => Ok(data
            .split(|&b| b == b'\n')
            .any(|line| line.starts_with(b"<<<<<<< ") || line.starts_with(b">>>>>>> "))),
        Err(e) if fs::is_absent(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

#[derive(Debug)]
struct Snapshot {
    head: String,
    tree: String,
    commit: String,
}

fn invalid() -> String {
    t!("git-snapshot-invalid").to_owned()
}
fn changed() -> String {
    t!("git-snapshot-changed").to_owned()
}
fn io(e: std::io::Error) -> String {
    e.to_string()
}
fn local(root: &Path) -> Result<(), String> {
    if winc_backend::is_remote(root) || crate::wsl::locate_here(root).is_some() {
        return Err(t!("git-snapshot-local").to_owned());
    }
    Ok(())
}

fn unique(parent: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    parent.join(format!(
        "winc-snapshot-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// 每次独占一个目录，取消时连同 Git 遗留的 index.lock 一起删掉。
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_all(&self.0);
        }
    }
}

struct Repo<'a> {
    git: &'a Git,
    root: &'a Path,
    cancel: &'a Cancel,
}

impl<'a> Repo<'a> {
    fn open(git: &'a Git, root: &'a Path, cancel: &'a Cancel) -> Result<Self, String> {
        local(root)?;
        git.require_trust(root)?;
        Ok(Self { git, root, cancel })
    }
    fn command(&self) -> Command {
        let mut cmd = self.git.command(self.root);
        cmd.args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.splitIndex=false",
            "-c",
            "submodule.recurse=false",
        ]);
        cmd
    }
    fn run(&self, cmd: &mut Command) -> Result<String, String> {
        let out = self.git.run(cmd, OPERATION_TIMEOUT, self.cancel)?;
        String::from_utf8(out).map_err(|_| invalid())
    }
    fn git(&self, args: &[&str]) -> Result<String, String> {
        self.run(self.command().args(args))
    }
    fn oid(&self, args: &[&str]) -> Result<String, String> {
        let out = self.git(args)?;
        let oid = out.trim();
        if !is_commit_hash(oid) {
            return Err(invalid());
        }
        Ok(oid.to_owned())
    }
    fn scratch(&self) -> Result<Scratch, String> {
        let dir = unique(&git_dir(self.root).ok_or_else(invalid)?);
        fs::create_dir(&dir).map_err(io)?;
        Ok(Scratch(dir))
    }
    fn tree(&self) -> Result<(String, String), String> {
        let dir = git_dir(self.root).ok_or_else(invalid)?;
        if Operation::detect(&dir).is_some() || fs::exists(dir.join("sequencer")) {
            return Err(t!("git-snapshot-busy").to_owned());
        }
        let head = self.oid(&["rev-parse", "--verify", "HEAD"])?;
        let temp = self.scratch()?;
        let index = temp.0.join("index");
        let source_index = dir.join("index");
        // 先读时间再复制，避免副本的新时间掩盖同秒内的修改。
        #[allow(
            clippy::disallowed_methods,
            reason = "快照只访问本机 Git 索引，需要保留精确修改时间"
        )]
        let index_time = match std::fs::metadata(&source_index) {
            Ok(meta) => Some(meta.modified().map_err(io)?),
            Err(e) if fs::is_absent(&e) => None,
            Err(e) => return Err(io(e)),
        };
        if let Some(index_time) = index_time {
            fs::copy(&source_index, &index).map_err(io)?;
            #[allow(
                clippy::disallowed_methods,
                reason = "快照只访问本机 Git 索引，需要设置临时索引时间"
            )]
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(&index)
                .map_err(io)?;
            file.set_times(std::fs::FileTimes::new().set_modified(index_time))
                .map_err(io)?;
        }
        let indexed = || {
            let mut cmd = self.command();
            cmd.env("GIT_INDEX_FILE", &index);
            cmd
        };
        // 未跟踪的内嵌仓库以斜线结尾。连同已登记的子模块一起排除，保留原暂存的提交号。
        let mut add = indexed();
        add.args(["add", "-A", "--", "."]);
        let staged = self.run(indexed().args(["ls-files", "--stage", "-z"]))?;
        for entry in staged.split_terminator('\0') {
            let (info, path) = entry.split_once('\t').ok_or_else(invalid)?;
            if !info.ends_with(" 0") {
                return Err(t!("git-snapshot-busy").to_owned());
            }
            if info.starts_with("160000 ") {
                add.arg(format!(":(exclude,literal){path}"));
            }
        }
        let other =
            self.run(indexed().args(["ls-files", "--others", "--exclude-standard", "-z"]))?;
        for path in other
            .split_terminator('\0')
            .filter_map(|p| p.strip_suffix('/'))
        {
            add.arg(format!(":(exclude,literal){path}"));
        }
        self.run(&mut add)?;
        let tree = self.run(indexed().arg("write-tree"))?;
        Ok((head, tree.trim().to_owned()))
    }
    fn snapshot(&self) -> Result<Snapshot, String> {
        let (head, tree) = self.tree()?;
        let mut cmd = self.command();
        for role in ["AUTHOR", "COMMITTER"] {
            cmd.env(format!("GIT_{role}_NAME"), "Winc")
                .env(format!("GIT_{role}_EMAIL"), "snapshot@winc.invalid");
        }
        let commit = self.run(cmd.args([
            "commit-tree",
            "--no-gpg-sign",
            &tree,
            "-p",
            &head,
            "-m",
            "Winc snapshot",
        ]))?;
        Ok(Snapshot {
            head,
            tree,
            commit: commit.trim().to_owned(),
        })
    }
}

impl Git {
    /// 本机 Git 是否支持指定合并基准。
    pub fn supports_snapshots(&self, root: &Path, cancel: &Cancel) -> bool {
        local(root).is_ok() && self.version(root, cancel) >= Some((2, 40))
    }

    /// 保存当前目录的快照，返回提交号，不移动分支。
    ///
    /// # Errors
    /// 仓库不可信、没有提交、操作未结束或 Git 失败。
    pub fn snapshot(&self, root: &Path, cancel: &Cancel) -> Result<String, String> {
        Ok(Repo::open(self, root, cancel)?.snapshot()?.commit)
    }

    /// 从快照新建分支和工作树。
    ///
    /// # Errors
    /// 仓库不可信、路径或提交号无效、Git 失败。
    pub fn add_snapshot_worktree(
        &self,
        root: &Path,
        dir: &Path,
        branch: &str,
        base: &str,
        cancel: &Cancel,
    ) -> Result<(), String> {
        local(dir)?;
        if !dir.is_absolute() || !is_commit_hash(base) {
            return Err(invalid());
        }
        let repo = Repo::open(self, root, cancel)?;
        repo.run(
            repo.command()
                .args(["worktree", "add", "-b", branch, "--"])
                .arg(dir)
                .arg(base),
        )?;
        Ok(())
    }

    /// 计算合并结果，只写 Git 对象，不改两边的文件、引用或暂存区。
    /// 上次有冲突时，传回冲突文件的绝对路径。
    ///
    /// # Errors
    /// 两边不是同一仓库的工作树、冲突未解决、无法做快照或合并。
    pub fn prepare_integration(
        &self,
        root: &Path,
        dir: &Path,
        base: &str,
        previous: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<PreparedIntegration, String> {
        let here = Repo::open(self, root, cancel)?;
        let there = Repo::open(self, dir, cancel)?;
        if !is_commit_hash(base)
            || !fs::is_file(dir.join(".git"))
            || !dir.is_absolute()
            || !root.is_absolute()
        {
            return Err(invalid());
        }
        let branch = self.worker_branch(root, dir, cancel)?;
        let target = here.snapshot()?;
        let worker = there.snapshot()?;
        let mut unresolved = Vec::new();
        for path in previous {
            let rel = path.strip_prefix(dir).map_err(|_| invalid())?;
            if !rel
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
            {
                return Err(invalid());
            }
            if has_conflict_markers(path).map_err(io)? {
                unresolved.push(rel.display().to_string());
            }
        }
        if !unresolved.is_empty() {
            return Err(t!(
                "git-snapshot-markers",
                path = unresolved.join(t!("git-list-separator"))
            ));
        }
        let mut cmd = here.command();
        cmd.args([
            "merge-tree",
            "--write-tree",
            "--name-only",
            "-z",
            &format!("--merge-base={base}"),
            &target.commit,
            &worker.commit,
        ])
        .stderr(Stdio::piped());
        let out = process::run(&mut cmd, Vec::new(), OPERATION_TIMEOUT, cancel)
            .map_err(|e| describe(&e))?;
        let text = String::from_utf8(out.stdout).map_err(|_| invalid())?;
        let mut fields = text.split('\0');
        let merged = fields.next().unwrap_or_default().to_owned();
        let mut conflicts = Vec::new();
        let (repo, before) = match out.status.code() {
            Some(0) => (&here, &target),
            Some(1) => {
                conflicts.extend(fields.take_while(|s| !s.is_empty()).map(|p| dir.join(p)));
                if conflicts.is_empty() {
                    return Err(invalid());
                }
                (&there, &worker)
            }
            _ => return Err(failure(&out.stderr)),
        };
        if !is_commit_hash(&merged) {
            return Err(invalid());
        }
        let diff = repo.git(&[
            "diff-tree",
            "-r",
            "--no-renames",
            "--name-status",
            "-z",
            &before.tree,
            &merged,
        ])?;
        let mut changes = Vec::new();
        let mut fields = diff.split_terminator('\0');
        while let Some(status) = fields.next() {
            let path = Path::new(fields.next().ok_or_else(invalid)?);
            if !path
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
            {
                return Err(invalid());
            }
            changes.push((
                *status.as_bytes().first().ok_or_else(invalid)?,
                repo.root.join(path),
            ));
        }
        let cleanup = SnapshotCleanup {
            root: root.to_owned(),
            dir: dir.to_owned(),
            branch,
            head: worker.head.clone(),
            tree: worker.tree.clone(),
            removing: unique(dir.parent().ok_or_else(invalid)?),
            identity: folder_id(dir)?,
            done: false,
        };
        Ok(PreparedIntegration {
            cleanup,
            target,
            worker,
            merged,
            conflicts,
            changes,
        })
    }

    fn worker_branch(&self, root: &Path, dir: &Path, cancel: &Cancel) -> Result<String, String> {
        let real = |path: &Path| winc_config::files::canonicalize(path).map_err(io);
        let path = real(dir)?;
        if real(root)?.starts_with(&path) {
            return Err(invalid());
        }
        self.worktrees(root, cancel)?
            .iter()
            .find(|w| crate::same_folder(&w.path, &path))
            .and_then(Worktree::branch)
            .map(str::to_owned)
            .ok_or_else(invalid)
    }

    /// 写入已检查的合并结果。有冲突时先保留工作树的原快照，再把冲突写入工作树。
    ///
    /// # Errors
    /// 准备后内容发生变化、会覆盖未纳入快照的文件或写入失败。
    pub fn apply_integration(
        &self,
        plan: PreparedIntegration,
        cancel: &Cancel,
    ) -> Result<Integration, String> {
        let c = &plan.cleanup;
        let here = Repo::open(self, &c.root, cancel)?;
        let there = Repo::open(self, &c.dir, cancel)?;
        if self.worker_branch(&c.root, &c.dir, cancel)? != c.branch {
            return Err(changed());
        }
        let clean = plan.conflicts.is_empty();
        let (dest, other, expected, second) = if clean {
            (&here, &there, &plan.target, &plan.worker)
        } else {
            (&there, &here, &plan.worker, &plan.target)
        };
        let temp = dest.scratch()?;
        let files = temp.0.join("new");
        fs::create_dir(&files).map_err(io)?;
        dest.checkout(&plan, &temp.0, &files)?;
        if !second.matches(other)? || !expected.matches(dest)? {
            return Err(changed());
        }
        if !clean {
            // 第一轮的原稿始终可以按分支名找回。各轮基准和返工稿也要能经受 Git 清理。
            let backup = c.backup();
            if here
                .git(&["for-each-ref", "--format=%(refname)", &backup])?
                .is_empty()
            {
                here.git(&["update-ref", &backup, &plan.worker.commit, ""])?;
            } else {
                let worker = &plan.worker.commit;
                here.git(&["update-ref", &format!("{}{worker}", c.rounds()), worker])?;
            }
            let base = &plan.target.commit;
            here.git(&["update-ref", &format!("{}{base}", c.rounds()), base])?;
        }
        plan.install(dest, &files)?;
        if clean {
            Ok(Integration::Integrated {
                files: plan.changes.into_iter().map(|(_, p)| p).collect(),
                cleanup: plan.cleanup,
            })
        } else {
            // 新基准里的文件若未进索引，git diff 会误报删除。修正失败也要交回冲突。
            let _ = there.track_missing(&plan.merged);
            let markerless = plan
                .conflicts
                .iter()
                .filter(|path| !has_conflict_markers(path).unwrap_or(false))
                .cloned()
                .collect();
            Ok(Integration::Conflicts {
                files: plan.conflicts,
                base: plan.target.commit,
                worker: plan.worker.commit,
                markerless,
            })
        }
    }

    /// 核对并入时的内容，再移除工作树、分支和备份。失败后用同一个记录重试。
    ///
    /// # Errors
    /// 工作树有新变化、被锁定、无法删除或 Git 失败。
    pub fn cleanup_snapshot(&self, c: &mut SnapshotCleanup, cancel: &Cancel) -> Result<(), String> {
        if c.done {
            return Ok(());
        }
        let here = Repo::open(self, &c.root, cancel)?;
        local(&c.dir)?;
        let present = |path: &Path| match fs::symlink_metadata(path) {
            Ok(_) => Ok(true),
            Err(e) if fs::is_absent(&e) => Ok(false),
            Err(e) => Err(io(e)),
        };
        let path = &c.removing;
        if present(&c.dir)? {
            if folder_id(&c.dir)? != c.identity {
                return Err(changed());
            }
            let there = Repo::open(self, &c.dir, cancel)?;
            if self.worker_branch(&c.root, &c.dir, cancel)? != c.branch
                || there.tree()? != (c.head.clone(), c.tree.clone())
            {
                return Err(changed());
            }
            if there
                .git(&["ls-files", "--others", "--exclude-standard", "-z"])?
                .split_terminator('\0')
                .any(|p| p.ends_with('/'))
            {
                return Err(changed());
            }
            if fs::exists(git_dir(&c.dir).ok_or_else(invalid)?.join("locked")) {
                return Err(changed());
            }
            // 先整体改名，避免删到一半时把残余文件误认为新的改动。
            if present(path)? {
                return Err(changed());
            }
            fs::rename(&c.dir, path).map_err(io)?;
        }
        if present(path)? && folder_id(path)? != c.identity {
            return Err(changed());
        }
        if present(&c.dir)? {
            return Err(changed());
        }
        if let Some(w) = self
            .worktrees(&c.root, cancel)?
            .into_iter()
            .find(|w| w.branch() == Some(&c.branch))
        {
            if w.path != c.dir && crate::canonical_path(&w.path) != crate::canonical_path(&c.dir) {
                return Err(changed());
            }
            here.run(
                here.command()
                    .args(["worktree", "remove", "--force", "--"])
                    .arg(&c.dir),
            )?;
        }
        if present(path)? {
            if folder_id(path)? != c.identity {
                return Err(changed());
            }
            fs::remove_all(path).map_err(io)?;
        }
        let branch = format!("refs/heads/{}", c.branch);
        if !here
            .git(&["for-each-ref", "--format=%(refname)", &branch])?
            .is_empty()
        {
            here.git(&["update-ref", "-d", &branch, &c.head])?;
        }
        here.delete_backups(&c.branch)?;
        c.done = true;
        Ok(())
    }
}

impl Snapshot {
    fn matches(&self, repo: &Repo<'_>) -> Result<bool, String> {
        let (head, tree) = repo.tree()?;
        Ok(self.head == head && self.tree == tree)
    }
}

impl Repo<'_> {
    /// 删掉分支 `branch` 各轮冲突留的备份。
    fn delete_backups(&self, branch: &str) -> Result<(), String> {
        for name in self
            .git(&["for-each-ref", "--format=%(refname)", &rounds(branch)])?
            .lines()
        {
            self.git(&["update-ref", "-d", name])?;
        }
        self.git(&["update-ref", "-d", &backup(branch)])?;
        Ok(())
    }

    fn track_missing(&self, merged: &str) -> Result<(), String> {
        let tracked = self.git(&["ls-files", "-z"])?;
        let known: std::collections::HashSet<_> = tracked.split_terminator('\0').collect();
        let tree = self.git(&["ls-tree", "-rz", merged])?;
        let mut input = Vec::new();
        for entry in tree.split_terminator('\0') {
            let (_, path) = entry.split_once('\t').ok_or_else(invalid)?;
            if !known.contains(path) {
                input.extend_from_slice(entry.as_bytes());
                input.push(0);
            }
        }
        if !input.is_empty() {
            let mut cmd = self.command();
            cmd.args(["update-index", "-z", "--index-info"])
                .stderr(Stdio::piped());
            let out = process::run(&mut cmd, input, OPERATION_TIMEOUT, self.cancel)
                .map_err(|e| describe(&e))?;
            if !out.status.success() {
                return Err(failure(&out.stderr));
            }
        }
        Ok(())
    }

    // 只签出会写入的文件，让 Git 处理换行、过滤器和权限。取消或签出失败不影响原件。
    fn checkout(
        &self,
        plan: &PreparedIntegration,
        temp: &Path,
        files: &Path,
    ) -> Result<(), String> {
        let paths: Vec<_> = plan
            .changes
            .iter()
            .filter(|(kind, _)| *kind != b'D')
            .map(|(_, p)| slash_path(self.root, p))
            .collect::<Result<_, _>>()?;
        if paths.is_empty() {
            return Ok(());
        }
        let index = temp.join("index");
        self.run(
            self.command()
                .env("GIT_INDEX_FILE", &index)
                .args(["read-tree", &plan.merged]),
        )?;
        let mut cmd = self.command();
        cmd.env("GIT_INDEX_FILE", index)
            .args(["checkout-index", "-z", "--stdin"])
            .arg(format!("--prefix={}/", files.display()))
            .stderr(Stdio::piped());
        let out = process::run(
            &mut cmd,
            nul_separated(&paths),
            OPERATION_TIMEOUT,
            self.cancel,
        )
        .map_err(|e| describe(&e))?;
        if !out.status.success() {
            return Err(failure(&out.stderr));
        }
        Ok(())
    }
}

impl PreparedIntegration {
    #[allow(
        clippy::disallowed_methods,
        reason = "只处理本机路径，回滚时只能删除本次新建且仍为空的目录"
    )]
    fn install(&self, repo: &Repo<'_>, files: &Path) -> Result<(), String> {
        let root = repo.root;
        if self.changes.is_empty() {
            return Ok(());
        }
        let mut dirs = Vec::new();
        for (kind, path) in &self.changes {
            // 包括被忽略的文件、断开的链接和挡住新文件的父路径。
            for parent in path.ancestors().take_while(|p| *p != root) {
                match fs::symlink_metadata(parent) {
                    Ok(m) => {
                        let blocked = if parent == path {
                            *kind == b'A' || m.is_dir()
                        } else {
                            !m.is_dir()
                        };
                        if blocked {
                            return Err(t!(
                                "git-snapshot-occupied",
                                path = parent.display().to_string()
                            ));
                        }
                    }
                    Err(e) if fs::is_absent(&e) => {
                        if parent != path {
                            dirs.push(parent);
                        }
                    }
                    Err(e) => return Err(io(e)),
                }
            }
        }
        dirs.sort_unstable();
        dirs.dedup();

        // 备份和原件同卷。只在实际写入期间让临时目录出现在工作区里。
        let backup = unique(root);
        fs::create_dir(&backup).map_err(io)?;
        let mut backup = Scratch(backup);
        let mut created = 0;
        let mut undo = Vec::new();
        let result = (|| {
            for dir in &dirs {
                fs::create_dir(dir)?;
                created += 1;
            }
            for (i, (kind, path)) in self.changes.iter().enumerate() {
                if repo.cancel.is_cancelled() {
                    return Err(std::io::Error::other(describe(&RunError::Cancelled)));
                }
                // 先把内容准备好，再挪走原件，紧接着装入新文件。
                let new = if *kind == b'D' {
                    None
                } else {
                    Some(Replacement::prepare(
                        &files.join(path.strip_prefix(root).unwrap()),
                        path,
                    )?)
                };
                let old = if *kind == b'A' {
                    None
                } else {
                    let old = backup.0.join(i.to_string());
                    fs::rename(path, &old)?;
                    Some(old)
                };
                undo.push((path, old, false));
                if let Some(new) = new {
                    publish(&new.0, path)?;
                    undo.last_mut().unwrap().2 = true;
                }
            }
            Ok::<_, std::io::Error>(())
        })();
        if let Err(e) = result {
            let mut failed = false;
            for (path, old, installed) in undo.into_iter().rev() {
                if installed {
                    failed |= fs::remove_file(path).is_err();
                }
                if let Some(old) = old {
                    failed |= publish(&old, path).is_err();
                }
            }
            for dir in dirs[..created].iter().rev() {
                let _ = std::fs::remove_dir(dir);
            }
            if failed {
                let path = std::mem::take(&mut backup.0);
                return Err(t!(
                    "git-snapshot-rollback",
                    path = path.display().to_string()
                ));
            }
            return Err(io(e));
        }
        drop(backup);
        // 自下而上只尝试移除本次删过文件的目录。非空目录（包括含忽略文件的）会保留。
        for (_, path) in self.changes.iter().filter(|(kind, _)| *kind == b'D') {
            for dir in path.ancestors().skip(1).take_while(|p| *p != root) {
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
            }
        }
        Ok(())
    }
}

/// 在目标文件旁边新建，继承目标目录的权限，不带入 Git 目录的访问控制项。
struct Replacement(PathBuf);

impl Drop for Replacement {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl Replacement {
    #[allow(
        clippy::disallowed_methods,
        reason = "本机文件需要独占创建并流式复制，不能复制源文件的访问控制项"
    )]
    fn prepare(source: &Path, path: &Path) -> std::io::Result<Self> {
        let temp = unique(path.parent().unwrap());
        let meta = fs::symlink_metadata(source)?;
        if meta.is_symlink() {
            fs::copy_symlink(source, &temp)?;
            return Ok(Self(temp));
        }
        let mut input = std::fs::File::open(source)?;
        let mut output = std::fs::File::create_new(&temp)?;
        let result = Self(temp);
        std::io::copy(&mut input, &mut output)?;
        if let Some(unix) = meta.unix {
            fs::set_mode(&result.0, unix.mode)?;
        }
        Ok(result)
    }
}

// 创建链接时原子地检查目的路径不存在，避免覆盖检查后才出现的文件。回滚也一样。
#[allow(
    clippy::disallowed_methods,
    reason = "仅本机同卷文件，后端没有硬链接接口"
)]
fn publish(source: &Path, path: &Path) -> std::io::Result<()> {
    if fs::symlink_metadata(source)?.is_symlink() {
        fs::copy_symlink(source, path)
    } else {
        std::fs::hard_link(source, path)
    }
}

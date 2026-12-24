//! 本 crate 的测试共用的临时仓库。

use std::path::{Path, PathBuf};
use std::process::Command;

/// 在 `dir` 里运行 `git`，返回去掉首尾空白的输出。
pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Test", "-c", "user.email=t@example.com"])
        .args(["-c", "commit.gpgSign=false"])
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(args)
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {error}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// `parent` 里一个有一次提交的仓库。
pub(crate) fn repo(parent: &Path) -> PathBuf {
    // Windows 上临时目录可能是短文件名，和 `git` 报的写法不同。
    let repo = winc_config::files::canonicalize(parent)
        .unwrap()
        .join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "core.autocrlf", "false"]);
    std::fs::write(repo.join("a"), "one\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "base"]);
    repo
}

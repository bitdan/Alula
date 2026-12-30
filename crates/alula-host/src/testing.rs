//! 本 crate 的测试共用的：临时仓库，和测试用的准备命令。

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use winc_config::RunConfig;
use winc_editor::format::Cancel;
use winc_editor::shell::{BackgroundExit, BackgroundOutput, Shell};

use crate::tasks::setup::SetupCommand;
use crate::tasks::{Setup, SetupApprovals};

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

/// 在工作树里直接运行一个脚本的准备命令。
#[derive(Debug)]
struct Script {
    config: RunConfig,
}

impl SetupCommand for Script {
    fn config(&self) -> &RunConfig {
        &self.config
    }

    fn line(&self) -> String {
        self.config.command.clone()
    }

    fn run(
        &self,
        _: &Shell,
        dir: &Path,
        _: &Cancel,
        output: Box<dyn Fn(String) + Send + Sync>,
    ) -> BackgroundOutput {
        let done = Command::new(&self.config.command).current_dir(dir).output();
        let done = done.unwrap();
        output(String::from_utf8_lossy(&done.stdout).into_owned());
        BackgroundOutput {
            stdout: String::new(),
            cut: false,
            failure: None,
            exit: BackgroundExit::Code(done.status.code().unwrap()),
        }
    }
}

/// 每个仓库都有同一条准备命令；同意过的内容记在 `approved`。
#[derive(Debug)]
pub(crate) struct Approvals {
    pub(crate) command: RunConfig,
    pub(crate) approved: Vec<RunConfig>,
}

impl Approvals {
    /// 准备命令是 `dir` 里的脚本：在当前目录写下 `ran`。
    pub(crate) fn new(dir: &Path) -> Self {
        let (name, text) = match cfg!(windows) {
            true => ("setup.cmd", "@echo ready\r\n@echo done> ran\r\n"),
            false => ("setup.sh", "#!/bin/sh\necho ready\necho done > ran\n"),
        };
        let file = dir.join(name);
        winc_backend::testing::write_script(&file, text);
        let command = RunConfig {
            name: "agent-setup".into(),
            command: file.display().to_string(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            depends_on: Vec::new(),
            depends_order: Default::default(),
        };
        Self {
            command,
            approved: Vec::new(),
        }
    }

    fn setup(&self) -> Setup {
        Arc::new(Script {
            config: self.command.clone(),
        })
    }
}

impl SetupApprovals for Approvals {
    fn approved(&self, _: &Path) -> Option<Setup> {
        (self.approved.contains(&self.command)).then(|| self.setup())
    }

    fn unapproved(&self, _: &Path) -> Option<(Setup, String)> {
        let known = self.approved.contains(&self.command);
        (!known).then(|| (self.setup(), self.command.command.clone()))
    }

    fn approve(&mut self, _: &Path, config: &RunConfig) {
        self.approved.push(config.clone());
    }
}

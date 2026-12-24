//! 准备命令的批准记录和运行。
//!
//! 记录和桌面版是同一份（状态文件里按「`.winc/run.json` 的路径加名字」记着内容的原文），所以在桌面版
//! 上同意过、内容没变的能直接用。没同意过的一律不运行，手机上会看到要到电脑上处理。

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};

use alula_host::tasks::setup::SetupCommand;
use alula_host::tasks::{Setup, SetupApprovals};
use winc_config::{RunConfig, State, load_run_configs, run_configs_path};
use winc_editor::format::Cancel;
use winc_editor::shell::{BackgroundExit, BackgroundOutput, Feed, Kept, Shell, capture_background};
use winc_i18n::t;

/// 准备命令在运行配置里的名字，和桌面版相同。
const NAME: &str = "agent-setup";

/// 按 POSIX 的写法解释命令行的 shell；用户设的是别的时改用 `/bin/sh`。
const POSIX: [&str; 6] = ["sh", "bash", "zsh", "dash", "ksh", "ash"];

/// 用户同意过的准备命令。
#[derive(Debug)]
pub struct Approvals {
    state: State,
    /// 状态文件。
    path: PathBuf,
    /// 运行命令的 shell。
    shell: PathBuf,
}

impl Approvals {
    /// `state` 是从 `path` 读出来的；`shell` 是设置里的终端 shell。
    pub fn new(state: State, path: PathBuf, shell: Option<&str>) -> Self {
        let shell = (shell.map(PathBuf::from))
            .filter(|shell| {
                let name = shell.file_name().and_then(|name| name.to_str());
                name.is_some_and(|name| POSIX.contains(&name))
            })
            .unwrap_or_else(|| "/bin/sh".into());
        Self { state, path, shell }
    }

    /// `repo` 的准备命令，和用户是不是同意过现在的内容。
    fn find(&self, repo: &Path) -> Option<(Setup, bool)> {
        let config = (load_run_configs(repo).0.into_iter()).find(|c| c.name == NAME)?;
        let approved = (self.state).command_approved(&key(repo, &config), &config.approval());
        let shell = self.shell.clone();
        Some((Arc::new(Script { config, shell }), approved))
    }
}

/// 记录里的键，写法和桌面版的 `terminal::run::trust_key` 相同。
fn key(repo: &Path, config: &RunConfig) -> PathBuf {
    let mut key = run_configs_path(repo).into_os_string();
    key.push(std::path::MAIN_SEPARATOR_STR);
    key.push(&config.name);
    PathBuf::from(key)
}

impl SetupApprovals for Approvals {
    fn approved(&self, repo: &Path) -> Option<Setup> {
        // Windows 上没有实现怎么运行，当作没同意过。
        let (setup, approved) = self.find(repo)?;
        (approved && !cfg!(windows)).then_some(setup)
    }

    fn unapproved(&self, repo: &Path) -> Option<(Setup, String)> {
        let (setup, approved) = self.find(repo)?;
        let line = setup.line();
        (!approved || cfg!(windows)).then_some((setup, line))
    }

    fn approve(&mut self, repo: &Path, config: &RunConfig) {
        let (key, approval) = (key(repo, config), config.approval());
        // 写不进去时只在这次运行里算数，下次再问。
        (self.state, _) = State::update(&self.path, &self.state, |state| {
            state.approve_command_only(&key, &approval);
        });
    }
}

/// 一条准备命令。
#[derive(Debug)]
struct Script {
    config: RunConfig,
    shell: PathBuf,
}

/// 单引号括起来，里面的单引号换成 `'\''`。
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

impl SetupCommand for Script {
    fn config(&self) -> &RunConfig {
        &self.config
    }

    fn line(&self) -> String {
        (self.config.args.iter()).fold(self.config.command.clone(), |line, arg| {
            line + " " + &quote(arg)
        })
    }

    fn run(
        &self,
        tools: &Shell,
        dir: &Path,
        cancel: &Cancel,
        output: Box<dyn Fn(String) + Send + Sync>,
    ) -> BackgroundOutput {
        if cfg!(windows) {
            let why = t!("host-setup-windows").to_owned();
            return BackgroundOutput {
                stdout: String::new(),
                cut: false,
                failure: Some(why.clone()),
                exit: BackgroundExit::Failed(why),
            };
        }
        let mut command: Command = tools.command(&self.shell);
        command.arg("-c").arg(self.line());
        command.envs(self.config.env.iter().map(|(key, value)| (key, value)));
        command.current_dir(match &self.config.cwd {
            Some(cwd) => dir.join(cwd),
            None => dir.to_path_buf(),
        });
        let rest = [const { Mutex::new(Vec::new()) }; 2];
        capture_background(
            &mut command,
            Feed::Once(Vec::new()),
            cancel,
            Kept::Nothing,
            move |pipe, data| {
                let mut rest = (rest[pipe.min(1)].lock()).unwrap_or_else(PoisonError::into_inner);
                rest.extend_from_slice(data);
                let text = whole(&mut rest);
                if !text.is_empty() {
                    output(text);
                }
            },
        )
    }
}

/// 取出 `bytes` 里完整的字符，末尾不完整的留着等下一段。
fn whole(bytes: &mut Vec<u8>) -> String {
    let last = (bytes.utf8_chunks().last()).map_or(&[][..], |chunk| chunk.invalid());
    let cut = std::str::from_utf8(last).is_err_and(|e| e.error_len().is_none());
    let rest = bytes.split_off(bytes.len() - if cut { last.len() } else { 0 });
    let text = String::from_utf8_lossy(bytes).into_owned();
    *bytes = rest;
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(dir: &Path, command: &str) {
        let text = format!(
            r#"{{"configurations":[{{"name":"agent-setup","command":"{command}","args":["it's"]}}]}}"#
        );
        std::fs::create_dir_all(dir.join(".winc")).unwrap();
        std::fs::write(run_configs_path(dir), text).unwrap();
    }

    #[test]
    fn only_the_approved_content_may_run_and_the_record_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.json");
        let load = || Approvals::new(State::load_from(&state), state.clone(), Some("fish"));
        let mut approvals = load();
        assert_eq!(approvals.shell, Path::new("/bin/sh"));
        assert!(approvals.unapproved(dir.path()).is_none(), "没有准备命令");
        repo(dir.path(), "echo");
        assert!(approvals.approved(dir.path()).is_none());
        let (setup, line) = approvals.unapproved(dir.path()).unwrap();
        assert_eq!(line, r"echo 'it'\''s'");
        approvals.approve(dir.path(), setup.config());
        assert_eq!(load().approved(dir.path()).is_some(), !cfg!(windows));
        // 改过一个字就要重新同意。
        repo(dir.path(), "echo x");
        assert!(load().approved(dir.path()).is_none());
        assert!(load().unapproved(dir.path()).is_some());
    }

    #[cfg(unix)]
    #[test]
    fn it_runs_in_the_worktree() {
        let dir = tempfile::tempdir().unwrap();
        repo(dir.path(), "touch made; printf %s");
        let approvals = Approvals::new(State::default(), dir.path().join("state.json"), None);
        let (setup, _) = approvals.unapproved(dir.path()).unwrap();
        let said = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&said);
        let done = setup.run(
            &Shell::default(),
            dir.path(),
            &Cancel::default(),
            Box::new(move |text| sink.lock().unwrap().push_str(&text)),
        );
        assert_eq!(done.exit, BackgroundExit::Code(0));
        assert_eq!(*said.lock().unwrap(), "it's");
        assert!(dir.path().join("made").exists());
    }

    #[test]
    fn characters_split_between_chunks_are_joined() {
        let text = "装好了".as_bytes();
        let mut bytes = text[..4].to_vec();
        assert_eq!(whole(&mut bytes), "装");
        bytes.extend(&text[4..]);
        assert_eq!(whole(&mut bytes), "好了");
        bytes.extend(b"a\xffb");
        assert_eq!(whole(&mut bytes), "a\u{fffd}b");
        assert!(bytes.is_empty());
    }
}

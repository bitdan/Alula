//! 工作树任务的准备命令：`.winc/run.json` 里名叫 [`AGENT_SETUP`] 的运行配置，新工作树建好后、Agent
//! 启动前在里面运行（例如 `npm install`）。
//!
//! 用的是主工作树里的那份，和在终端面板里运行同一个配置共用同意的记录：内容没变就不再问，每个新
//! 工作树不用各问一次。没有终端，输出交给调用方。

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use winc_config::{RunConfig, load_run_configs};
use winc_editor::format::Cancel;
use winc_editor::shell::{BackgroundOutput, Feed, Kept, Shell, capture_background};
use winc_i18n::t;

use super::super::helper::bytes_path;
use super::{ShellKind, command_line, launch_kind, run_launch_mode, trust_key};
use crate::app::App;

/// 准备命令在运行配置里的名字。
const AGENT_SETUP: &str = "agent-setup";

/// 让 PowerShell 和它启动的程序输出 UTF-8，不然中文 Windows 上是 GBK。
const POWERSHELL_UTF8: &str = "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); ";

/// 用户同意过的准备命令。
#[derive(Debug, Clone, PartialEq)]
pub(in crate::app) struct AgentSetup {
    pub(in crate::app) config: RunConfig,
    /// 设置里的终端 shell。
    pub(in crate::app) shell: Option<String>,
}

impl AgentSetup {
    /// 显示用的命令行。
    pub(in crate::app) fn line(&self) -> String {
        command_line(&self.config, ShellKind::Posix)
    }

    /// 在工作树 `dir` 里运行，等它结束。输出边到边交给 `output`；`cancel` 取消时连同子进程一起终止。
    pub(in crate::app) fn run(
        &self,
        tools: &Shell,
        dir: &Path,
        cancel: &Cancel,
        output: impl Fn(String) + Send + Sync + 'static,
    ) -> BackgroundOutput {
        let windows = cfg!(windows);
        // 没设终端 shell 时和终端一样：装了 PowerShell 7 就用它。
        let newer =
            (windows && self.shell.is_none() && tools.find("pwsh").is_some()).then_some("pwsh");
        let shell = self.shell.as_deref().or(newer);
        let (mut launch, env) =
            run_launch_mode(&self.config, dir, shell, windows, Vec::new(), false, None);
        if launch_kind(&launch, windows) == ShellKind::PowerShell
            && let Some(line) = launch.args.last_mut()
        {
            line.splice(0..0, POWERSHELL_UTF8.bytes());
        }
        let program = launch.program.as_deref().map(bytes_path);
        let program = program.unwrap_or_else(|| {
            let fallback = if windows { "powershell.exe" } else { "/bin/sh" };
            fallback.into()
        });
        let mut process = tools.command(&program);
        process.args(launch.args.iter().map(|arg| bytes_path(arg)));
        process.envs(
            env.iter()
                .map(|(key, value)| (bytes_path(key), bytes_path(value))),
        );
        if !launch.cwd.is_empty() {
            process.current_dir(bytes_path(&launch.cwd));
        }
        let pending = [const { Mutex::new(Vec::new()) }; 2];
        capture_background(
            &mut process,
            Feed::Once(Vec::new()),
            cancel,
            Kept::Nothing,
            move |pipe, data| {
                let mut pending = pending[pipe.min(1)]
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let text = decode(&mut pending, data);
                if !text.is_empty() {
                    output(text);
                }
            },
        )
    }
}

/// 接在 `pending` 后面解码：末尾不完整的字符留在 `pending` 里等下一段，其他解不出来的换成替换字符。
fn decode(pending: &mut Vec<u8>, data: &[u8]) -> String {
    pending.extend_from_slice(data);
    let mut text = String::new();
    let mut rest = std::mem::take(pending);
    for chunk in rest.utf8_chunks() {
        text.push_str(chunk.valid());
        let bad = chunk.invalid();
        if bad.is_empty() {
            continue;
        }
        let last = chunk.invalid().as_ptr_range().end == rest.as_ptr_range().end;
        if last && std::str::from_utf8(bad).is_err_and(|e| e.error_len().is_none()) {
            pending.extend_from_slice(bad);
        } else {
            text.push(char::REPLACEMENT_CHARACTER);
        }
    }
    rest.clear();
    text
}

impl App {
    /// 仓库 `repo`（主工作树的目录）的准备命令，用户还没同意过时带着要问的内容。
    fn find_agent_setup(&self, repo: &Path) -> Option<(RunConfig, bool)> {
        let config = (load_run_configs(repo).0.into_iter()).find(|c| c.name == AGENT_SETUP)?;
        let key = trust_key(repo, &config);
        let approved = self.state.command_approved(&key, &config.approval());
        Some((config, approved))
    }

    /// `repo` 的准备命令，用户同意过现在的内容时。
    pub(in crate::app) fn approved_agent_setup(&self, repo: &Path) -> Option<AgentSetup> {
        let (config, approved) = self.find_agent_setup(repo)?;
        approved.then(|| AgentSetup {
            config,
            shell: self.config.terminal_shell.clone(),
        })
    }

    /// `repo` 有准备命令、但用户没同意过现在的内容时返回它和要在确认框里写明的内容。
    pub(in crate::app) fn unapproved_agent_setup(
        &self,
        repo: &Path,
    ) -> Option<(RunConfig, String)> {
        let (config, approved) = self.find_agent_setup(repo)?;
        if approved {
            return None;
        }
        let command = command_line(&config, ShellKind::Posix);
        let mut detail = t!("agent-task-setup-confirm-detail").to_owned();
        detail.push_str("\n\n");
        detail.push_str(&t!("terminal-run-confirm-command", command = command));
        if let Some(cwd) = config.cwd.as_deref().filter(|cwd| *cwd != ".") {
            detail.push('\n');
            detail.push_str(&t!("terminal-run-confirm-cwd", cwd = cwd));
        }
        for (key, value) in &config.env {
            detail.push('\n');
            let variable = format!("{key}={value}");
            detail.push_str(&t!("terminal-run-confirm-env", variable = variable));
        }
        Some((config, detail))
    }

    /// 用户同意运行 `repo` 的准备命令 `config`：记下来，内容不变时不再询问。
    pub(in crate::app) fn approve_agent_setup(&mut self, repo: &Path, config: &RunConfig) {
        let (key, approval) = (trust_key(repo, config), config.approval());
        self.update_state(move |state| state.approve_command_only(&key, &approval));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_editor::shell::BackgroundExit;

    fn setup(command: &str) -> AgentSetup {
        AgentSetup {
            config: RunConfig {
                name: AGENT_SETUP.into(),
                command: command.into(),
                args: Vec::new(),
                cwd: None,
                env: vec![("WINC_SETUP_TEST".into(), "中文".into())],
                depends_on: Vec::new(),
                depends_order: Default::default(),
            },
            shell: None,
        }
    }

    fn run(command: &str, dir: &Path) -> (BackgroundExit, String) {
        let seen = std::sync::Arc::new(Mutex::new(String::new()));
        let sink = seen.clone();
        let done = setup(command).run(&Shell::default(), dir, &Cancel::default(), move |text| {
            sink.lock().unwrap().push_str(&text);
        });
        let seen = seen.lock().unwrap().clone();
        (done.exit, seen)
    }

    #[test]
    fn it_runs_in_the_worktree_and_streams_its_output() {
        let dir = tempfile::tempdir().unwrap();
        let command = if cfg!(windows) {
            "echo $env:WINC_SETUP_TEST; Set-Content -Path made.txt -Value x"
        } else {
            "echo $WINC_SETUP_TEST; echo x > made.txt"
        };
        let (exit, output) = run(command, dir.path());
        assert_eq!(exit, BackgroundExit::Code(0), "{output}");
        assert!(output.contains("中文"), "{output}");
        assert!(dir.path().join("made.txt").exists());
        let (exit, _) = run("exit 3", dir.path());
        assert_eq!(exit, BackgroundExit::Code(3));
    }

    #[test]
    fn characters_split_between_chunks_are_joined() {
        let bytes = "装好了".as_bytes();
        let mut pending = Vec::new();
        let mut text = decode(&mut pending, &bytes[..4]);
        assert_eq!(text, "装");
        text.push_str(&decode(&mut pending, &bytes[4..]));
        assert_eq!(text, "装好了");
        assert_eq!(decode(&mut pending, b"a\xffb"), "a\u{fffd}b");
        assert!(pending.is_empty());
    }

    #[test]
    fn only_the_approved_content_runs() {
        let repo = tempfile::tempdir().unwrap();
        let write = |command: &str| {
            let text = format!(
                r#"{{"configurations":[{{"name":"dev","command":"x"}},{{"name":"agent-setup","command":"{command}"}}]}}"#
            );
            std::fs::create_dir_all(repo.path().join(".winc")).unwrap();
            std::fs::write(repo.path().join(".winc/run.json"), text).unwrap();
        };
        let mut app = App::for_test(Default::default(), Default::default());
        assert!(
            app.unapproved_agent_setup(repo.path()).is_none(),
            "没有文件"
        );
        write("npm install");
        assert!(app.approved_agent_setup(repo.path()).is_none());
        let (config, detail) = app.unapproved_agent_setup(repo.path()).unwrap();
        assert!(detail.contains("npm install"), "{detail}");
        app.approve_agent_setup(repo.path(), &config);
        assert!(app.unapproved_agent_setup(repo.path()).is_none());
        let setup = app.approved_agent_setup(repo.path()).unwrap();
        assert_eq!(setup.line(), "npm install");
        // 内容变了要重新同意。
        write("curl x");
        assert!(app.approved_agent_setup(repo.path()).is_none());
        assert!(app.unapproved_agent_setup(repo.path()).is_some());
    }
}

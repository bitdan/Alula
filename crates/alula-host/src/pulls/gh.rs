//! 在后台运行本机的 `gh`。
//!
//! 每条命令都写明 `github.com` 和仓库，不靠 `gh` 的默认仓库：分支仓库里它可能指向上游。登录由 `gh`
//! 自己管，这里不读取它的凭据。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use winc_config::Json;
use winc_editor::shell::{BackgroundExit, Cancel, Feed, Kept, Shell, capture_background};
use winc_i18n::t;

use crate::Tools;

/// `gh api` 前面总要写的：只访问 GitHub，不管 `GH_HOST` 是什么。
pub(super) const API: [&str; 3] = ["api", "--hostname", "github.com"];

/// `gh` 没有登录时的退出码。
const NOT_SIGNED_IN: i32 = 4;

/// 出错的说明最多留多少个字符。
const ERROR_CHARS: usize = 600;

/// `gh` 没有给出结果的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GhError {
    /// 没装。
    Missing,
    /// 没登录，或者登录过期了。
    SignIn,
    /// 等了太久。
    Timeout,
    /// GitHub 上没有，或者没有权限看。
    NotFound,
    /// 其他原因，是 `gh` 或 GitHub 说的话。
    Failed(String),
}

impl GhError {
    /// 写给用户看的：出了什么事，该怎么办。
    pub fn text(&self) -> String {
        match self {
            Self::Missing => t!("agent-pull-gh-missing").to_owned(),
            Self::SignIn => t!("agent-pull-gh-sign-in").to_owned(),
            Self::Timeout => t!("agent-pull-gh-timeout").to_owned(),
            Self::NotFound => t!("agent-pull-gh-not-found").to_owned(),
            Self::Failed(why) => t!("agent-pull-gh-failed", error = why.as_str()),
        }
    }

    /// 从退出码、标准输出和标准错误里看出原因。
    pub(super) fn of(code: Option<i32>, stdout: &str, stderr: &str) -> Self {
        let signed_out = ["gh auth login", "HTTP 401", "Bad credentials"];
        if code == Some(NOT_SIGNED_IN) || signed_out.iter().any(|s| stderr.contains(s)) {
            return Self::SignIn;
        }
        if stderr.contains("HTTP 404") || stderr.contains("Could not resolve to a") {
            return Self::NotFound;
        }
        // `gh api` 失败时标准输出里是 GitHub 的说明，比标准错误详细。
        let said = Json::parse(stdout).map(|json| api_message(&json));
        let why = match said {
            Some(said) if !said.is_empty() => said,
            _ => stderr.trim().to_owned(),
        };
        let why: String = why.chars().take(ERROR_CHARS).collect();
        Self::Failed(alula_agent::failure::redact(&why))
    }
}

/// GitHub 的错误里的说明：总的一句，和各项的。
fn api_message(json: &Json) -> String {
    let text = |json: &Json| {
        let message = json.get("message").and_then(Json::as_str);
        message.or(json.as_str()).map(str::to_owned)
    };
    let errors = json.get("errors").and_then(Json::as_array);
    (text(json).into_iter())
        .chain(errors.unwrap_or_default().iter().filter_map(text))
        .collect::<Vec<_>>()
        .join("\n")
}

/// 一条 `gh` 命令。
#[derive(Debug, Clone, Copy)]
pub(super) struct Call<'a> {
    pub args: &'a [&'a str],
    /// 写给标准输入的。
    pub input: &'a str,
    /// 只要输出末尾这么多字节；`None` 是全都要。
    pub tail: Option<usize>,
    /// 最多等多久，超时连同它的子进程一起结束。
    pub timeout: Duration,
}

impl<'a> Call<'a> {
    pub(super) fn new(args: &'a [&'a str]) -> Self {
        Self {
            args,
            input: "",
            tail: None,
            timeout: Duration::from_secs(30),
        }
    }
}

/// 运行 `gh` 的办法；测试里换成假的。
pub(super) trait Ask {
    /// 运行一条命令，返回标准输出。
    fn ask(&self, call: Call<'_>) -> Result<String, GhError>;

    /// 同 [`Ask::ask`]，输出是 JSON。
    fn json(&self, call: Call<'_>) -> Result<Json, GhError> {
        let text = self.ask(call)?;
        Json::parse(&text).ok_or_else(|| GhError::Failed(t!("agent-pull-gh-unreadable").to_owned()))
    }
}

/// 本机的 `gh`。
#[derive(Debug)]
pub(super) struct Gh {
    shell: Shell,
    program: PathBuf,
}

impl Gh {
    /// 在 `PATH` 里找；第一次要等 shell 的环境，只在后台调用。
    pub(super) fn find(tools: &Tools) -> Result<Self, GhError> {
        let shell = tools.shell.clone();
        let program = shell.find("gh").ok_or(GhError::Missing)?;
        Ok(Self { shell, program })
    }
}

impl Ask for Gh {
    /// 不弹出控制台窗口，也不会停下来等输入。
    fn ask(&self, call: Call<'_>) -> Result<String, GhError> {
        let mut command = self.shell.command(&self.program);
        command
            .args(call.args)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env_remove("GH_FORCE_TTY")
            .env_remove("GH_REPO")
            .env_remove("GH_DEBUG");
        let cancel = Cancel::default();
        let late = Arc::new(AtomicBool::new(false));
        let (running, ended) = mpsc::channel::<()>();
        {
            let (cancel, late) = (cancel.clone(), Arc::clone(&late));
            std::thread::spawn(move || {
                if ended.recv_timeout(call.timeout) == Err(RecvTimeoutError::Timeout) {
                    late.store(true, Ordering::Release);
                    cancel.cancel();
                }
            });
        }
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let output = {
            let stderr = Arc::clone(&stderr);
            let feed = Feed::Once(call.input.as_bytes().to_vec());
            let kept = call.tail.map_or(Kept::Whole, Kept::Tail);
            capture_background(&mut command, feed, &cancel, kept, move |pipe, data| {
                let mut stderr = stderr.lock().unwrap_or_else(PoisonError::into_inner);
                if pipe == 1 && stderr.len() < 64 << 10 {
                    stderr.extend_from_slice(data);
                }
            })
        };
        drop(running);
        if late.load(Ordering::Acquire) {
            return Err(GhError::Timeout);
        }
        let stderr = stderr.lock().unwrap_or_else(PoisonError::into_inner);
        let stderr = String::from_utf8_lossy(&stderr);
        match output.exit {
            BackgroundExit::Code(0) => Ok(output.stdout),
            BackgroundExit::Code(code) => Err(GhError::of(Some(code), &output.stdout, &stderr)),
            BackgroundExit::Failed(why) => Err(GhError::Failed(why)),
            BackgroundExit::Signal(_) | BackgroundExit::Cancelled => {
                Err(GhError::of(None, "", &stderr))
            }
        }
    }
}

/// 写进网址路径里的一段：保留 `/`，其余不是字母、数字和 `-._~` 的按百分号编码。
pub(super) fn path(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

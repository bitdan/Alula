//! 「先总结，再换到 X」：请一个 Agent 写交接摘要，另起一段 X 的会话，只带着摘要过去。
//!
//! 摘要由能保证不改文件的 Agent 写：原来的 Agent 能保证就由它写；Antigravity 拦不住写文件，额度
//! 用完了的也写不了，这时由要换到的 Agent 写。写的时候不续上原会话，而是另开一个只读、不留记录的
//! 会话（见 `alula_agent::oneshot::ask_read_only`），把对话的内容给它看，所以原会话里什么都不会
//! 多出来。
//!
//! 写好以后原会话停放起来，内容和进程都不动。摘要放在新会话的输入框上，随第一个问题发出；点标签
//! 可以先改。取消、失败、中途切走时原会话照常用。

use std::path::PathBuf;
use std::time::Duration;

use alula_agent::chat::{Backend, Settings};
use winc_i18n::t;

use super::{EntryKind, Restore, Session, Tool};
use crate::app::agent::oneshot::{AskError, OneShot};

mod ui;

/// 写摘要最多等这么久：长对话加上思考可能要几分钟，用户随时能取消。
const TIMEOUT: Duration = Duration::from_secs(10 * 60);

impl Session {
    /// 换到 `to` 时由谁写摘要。
    pub(super) fn summary_writer(&self, to: Backend) -> Backend {
        let spent = (self.limit_hit().and_then(|l| l.resets))
            .is_some_and(|resets| resets > super::saved::now());
        if self.backend == Backend::Antigravity || spent {
            to
        } else {
            self.backend
        }
    }

    /// 正在写摘要时，输入框上方那一行的字。
    pub(crate) fn summary_progress(&self) -> Option<String> {
        if self.incoming.is_some() {
            return self.incoming_progress();
        }
        self.summing.as_ref()?;
        let to = self.carrying.as_ref()?.to;
        let by = self.summary_writer(to);
        Some(t!("agent-chat-summary-running", agent = by.name()))
    }

    /// 不再等换 Agent 的读取。正在写摘要时停下它，在对话里说明原因，也返回这句话。
    pub(in crate::app::agent) fn cancel_carry(&mut self, reason: &str) -> Option<String> {
        if self.incoming.is_some() {
            return self.cancel_incoming(reason);
        }
        self.carrying = None;
        self.summing.take()?;
        let note = t!("agent-chat-summary-cancelled", reason = reason);
        self.push(EntryKind::Note, note.clone());
        Some(note)
    }

    /// 请谁写摘要，先请 `by`；Codex 在没配置沙箱的 Windows 上保证不了只读，改由要换到的 Agent 写。
    /// `program` 是指定的各 Agent 的程序。
    pub(super) fn summary_writers_with(
        &self,
        program: impl Fn(Backend) -> Option<PathBuf>,
        by: Backend,
        to: Backend,
    ) -> Vec<(Backend, OneShot)> {
        let writer = |by: Backend| {
            let mut settings: Settings = self.settings.get(&by).cloned().unwrap_or_default();
            settings.mode = None;
            OneShot::new(by, settings, program(by))
        };
        ([by, to].into_iter())
            .take(if by == to { 1 } else { 2 })
            .map(|b| (b, writer(b)))
            .collect()
    }

    /// 另起一段 `to` 的会话，摘要显示在对话里；还没有进程。
    fn summarized(&self, to: Backend, written: &Written) -> Self {
        let (from, before) = (self.backend, self.access());
        let mut next = self.fresh();
        next.backend = to;
        next.load_cached_models();
        next.restore = Restore::Nothing;
        next.dir = self.dir.clone();
        next.task = self.task.clone();
        next.name = self.title();
        let mode_note = next.limit_mode(before);
        next.receive_summary(from, written, mode_note);
        next
    }

    /// 新开的会话里说明从 `from` 换过来，摘要显示在对话里；`mode_note` 是权限的说明。
    pub(super) fn receive_summary(
        &mut self,
        from: Backend,
        written: &Written,
        mode_note: Option<String>,
    ) {
        self.push(
            EntryKind::Note,
            t!(
                "agent-chat-summarized",
                from = from.name(),
                to = self.backend.name(),
                by = written.by.name()
            ),
        );
        if let Some(note) = mode_note {
            self.push(EntryKind::Note, note);
        }
        self.push_tool(Tool {
            title: t!("agent-chat-summary-title").to_owned(),
            result: String::new(),
            ok: true,
            detail: written.text.clone(),
            diff: false,
            file: None,
            open: true,
            thinking: false,
        });
    }
}

/// 写好的摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Written {
    /// 谁写的。
    pub by: Backend,
    pub text: String,
}

/// 请 `writers` 总结 `items`（和 `from` 的对话），要放在后台线程上。
pub(super) fn request_summary(
    items: Vec<alula_agent::carry::Item>,
    from: Backend,
    writers: &[(Backend, OneShot)],
    cancelled: impl Fn() -> bool,
) -> Result<Written, Option<String>> {
    let prompt = alula_agent::carry::summary_request(items, from)
        .ok_or_else(|| Some(t!("agent-chat-carry-empty").to_owned()))?;
    write_summary(writers, |agent| {
        agent.ask_read_only(prompt.clone(), TIMEOUT, &cancelled)
    })
}

/// 依次请 `writers` 写摘要：只有前一个保证不了只读时才换下一个。取消时错误为 `None`。
fn write_summary<W>(
    writers: &[(Backend, W)],
    ask: impl Fn(&W) -> Result<String, AskError>,
) -> Result<Written, Option<String>> {
    let mut last = None;
    for (by, writer) in writers {
        match ask(writer) {
            Ok(text) => return Ok(Written { by: *by, text }),
            Err(AskError::Cancelled) => return Err(None),
            Err(AskError::Failed(error)) => return Err(Some(error)),
            Err(AskError::NotReadOnly) => {
                last = Some(t!("agent-chat-summary-not-read-only", agent = by.name()));
            }
        }
    }
    Err(Some(last.unwrap_or_default()))
}

#[cfg(test)]
mod tests;

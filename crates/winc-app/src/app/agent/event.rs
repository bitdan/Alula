//! Agent 送回主线程的事件和它们的处理。
//!
//! 上游的 [`UserEvent`](crate::app::UserEvent) 只有一项 `Agent`，新的事件加在 [`AgentEvent`]
//! 里，不改上游的文件。应用一层先看一遍（见 `crate::winc` 的 `agents`）：会话的事件和删除的
//! 结果由它处理，其余交给收件的窗口，在 [`App::agent_event`] 里处理。

use std::io::ErrorKind;
use std::path::PathBuf;

use alula_agent::chat::{Backend, RateLimit, SessionInfo};
use alula_host::host::Event;

use super::chat::handoff::PendingCarry;
use super::chat::lead::{AgentIntegrateTarget, Consent};
use super::chat::summary::Written;
use super::tasks::{DeleteTarget, SetupAnswer};
use crate::app::App;
use crate::winc::WindowKey;
use winc_editor::git::SnapshotBranch;

/// Agent 送回主线程的事件。
#[derive(Debug)]
pub enum AgentEvent {
    ScheduleAdjustment(u64, Option<String>),
    /// Web content notification for one preview panel.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "只有 Windows 上的 WebView2 发送预览事件")
    )]
    Preview(u64, alula_preview::Event),
    Workspaces(PathBuf, super::new_chat::ProjectTrees),
    WorkspaceReport(u64, String),
    WorkspaceStart(
        u64,
        PathBuf,
        Result<Box<(alula_workspace::Snapshot, Option<super::tasks::TaskInfo>)>, String>,
    ),
    Prediction(std::sync::Weak<()>, Option<String>),
    /// 临时只读追问的结果。
    Aside(Box<super::chat::aside::Reply>),
    /// A read-only model check finished or the queue drained.
    Fingerprint(Box<super::chat::fingerprint::Update>),
    CodexQuota(std::time::Instant, Vec<RateLimit>, Option<Vec<RateLimit>>),
    /// Agent（Claude Code）发来了要界面处理的请求（见 [`super`]）。
    Request,
    /// 核心送回主线程的（会话来了事件、手机有请求、后台删除和同步的结果），由 `winc` 交给核心。
    Host(Event),
    /// 在托盘图标上点了「打开」或「退出」，由 `winc` 处理，见 [`super::tray`]。
    #[cfg_attr(any(test, not(windows)), allow(dead_code, reason = "由系统的托盘发出"))]
    Tray(super::tray::TrayAction),
    /// 确认框中确认了撤销设备、重置手机远程。
    PhoneConfirmed(super::phone::PhoneAction),
    /// 退出前的确认结果（还有 Agent 没做完）：用户确认时为真。
    Quit(bool),
    /// 要不要丢掉没发的差异意见：用户确认时为真，见 `agent::review::comments`。
    ReviewDiscard(bool),
    /// 确认框中回答了要不要在新工作树里运行准备命令。
    Setup(Box<SetupAnswer>),
    /// 粘贴到输入框的图片已在后台存为文件：文件的路径或失败的原因。
    ImageSaved(Result<PathBuf, String>),
    /// 会话的目录所属的仓库已在后台查出：目录和主工作树，不在仓库里时为 `None`。
    ProjectsFound(Vec<(String, Option<PathBuf>)>),
    /// 「从 Issue 新建」卡片在后台查完了，见 [`super::issues`]。
    Issue(Box<super::issues::IssueAnswer>),
    /// 「PR」卡片在后台做的事做完了，见 [`super::pulls`]。
    Pull(Box<super::pulls::PullAnswer>),
    /// 「互传」在后台做的事做完了，见 [`super::transfer`]。
    Transfer(Box<super::transfer::TransferAnswer>),
    /// 对话里的图片在后台取好了，见 `agent::chat::pictures`。
    Picture(Box<super::chat::pictures::PictureAnswer>),
    /// 目录下一个 Agent 自己的会话已在后台读出：Agent、目录、各段会话或失败的原因。
    SessionsListed(Backend, PathBuf, Result<Vec<SessionInfo>, ErrorKind>),
    /// 要移除的任务的快照分支查好了，见 `agent::tasks::remove`。
    TreeChecked,
    /// 确认移除任务的工作树；有分支时连它一起删。
    RemoveTree(PathBuf, Option<SnapshotBranch>),
    /// 确认框中确认了归档还有后台任务的会话（本进程里的编号）。
    Archive(u64),
    /// 确认框中确认了删除会话；布尔值为真时用 Agent 自己的接口永久删除。
    Delete(Box<DeleteTarget>, bool),
    /// 确认框中确认了把会话（本进程里的编号）回退到这一轮之前，见 `agent::chat::rewind`。
    Revert(u64, String),
    /// 确认框中确认了丢弃这段会话里可能由命令改的一个文件，见 `agent::chat::tools::commands`。
    DiscardGuess(u64, PathBuf),
    /// 换 Agent 继续：Antigravity 的对话已在后台读出（或失败）：发起的窗口、请求和结果，
    /// 见 `agent::chat::handoff`。
    CarryRead(
        Option<WindowKey>,
        Box<(PendingCarry, Result<Vec<alula_agent::carry::Item>, String>)>,
    ),
    /// 从会话列表换 Agent 继续、存交接文件，后台做完了，见 `agent::chat::pass`。
    Passed(Box<super::chat::pass::Passed>),
    /// 换 Agent 继续：交接摘要写好了，或没写成的原因（取消时为 `None`），见 `agent::chat::summary`。
    CarrySummary(
        Option<WindowKey>,
        Box<(PendingCarry, Result<Written, Option<String>>)>,
    ),
    /// 确认后请求并入无冲突标记的工作树版本。
    MarkerlessIntegrate(AgentIntegrateTarget, Consent),
}

impl App {
    /// 处理送到本窗口的 Agent 事件。
    pub(in crate::app) fn agent_event(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::ScheduleAdjustment(id, reply) => self.finish_schedule_adjustment(id, reply),
            AgentEvent::Preview(id, event) => self.preview_event(id, event),
            AgentEvent::Prediction(ticket, text) => self.finish_prediction(&ticket, text),
            AgentEvent::Aside(reply) => self.receive_aside(*reply),
            AgentEvent::Fingerprint(update) => self.receive_check(*update),
            AgentEvent::CodexQuota(started, before, result) => {
                if let Some(panel) = &mut self.agent.overview
                    && panel.reading_quota == Some(started)
                {
                    panel.reading_quota = None;
                    // 请求期间会话发来了新额度，优先用会话的。
                    if super::quota::latest(Backend::Codex) == before {
                        panel.quota_failed = result.is_none();
                        if let Some(limits) = result {
                            super::quota::update_codex(&before, limits);
                        }
                    }
                    self.request_redraw();
                }
            }
            AgentEvent::Request => self.poll_agent(),
            // 由 `Winc` 处理，不会送到窗口。
            AgentEvent::Tray(_) => {}
            AgentEvent::PhoneConfirmed(action) => self.ask_phone(action),
            AgentEvent::Host(Event::Session(_)) => self.poll_agent_chat(),
            AgentEvent::Quit(ok) => self.agent_quit_confirmed(ok),
            AgentEvent::ReviewDiscard(ok) => self.review_discard_answered(ok),
            AgentEvent::Setup(answer) => self.agent_setup_answered(*answer),
            AgentEvent::ImageSaved(result) => self.agent_image_saved(result),
            AgentEvent::Workspaces(root, result) => self.workspaces_found(root, result),
            AgentEvent::WorkspaceStart(id, root, result) => {
                self.workspace_started(id, root, result)
            }
            AgentEvent::WorkspaceReport(id, text) => self.workspace_report(id, text),
            AgentEvent::ProjectsFound(found) => self.agent_projects_found(found),
            AgentEvent::Issue(answer) => self.issue_answered(*answer),
            AgentEvent::Pull(answer) => self.pull_answered(*answer),
            AgentEvent::Transfer(answer) => self.transfer_answered(*answer),
            AgentEvent::Picture(answer) => self.picture_answered(*answer),
            AgentEvent::SessionsListed(backend, dir, list) => {
                self.agent_sessions_listed(backend, &dir, list);
            }
            // 由核心处理，不会送到窗口。
            AgentEvent::Host(_) => {}
            AgentEvent::Revert(id, turn) => self.revert_agent_chat(id, &turn),
            AgentEvent::DiscardGuess(id, path) => self.discard_guess(id, &path),
            AgentEvent::TreeChecked => self.agent_tree_checked(),
            AgentEvent::RemoveTree(path, branch) => self.remove_agent_tree(&path, branch),
            AgentEvent::Archive(id) => self.archive_confirmed(id),
            AgentEvent::Delete(target, forever) => self.delete_session(&target, forever),
            AgentEvent::CarryRead(from, read) => {
                let (pending, items) = *read;
                self.agent_carry_read(from, pending, items);
            }
            AgentEvent::Passed(passed) => self.agent_passed(*passed),
            AgentEvent::CarrySummary(from, read) => {
                let (pending, summary) = *read;
                self.agent_carry_summary(from, pending, summary);
            }
            AgentEvent::MarkerlessIntegrate(target, consent) => {
                self.markerless_confirmed(target, consent);
            }
        }
    }
}

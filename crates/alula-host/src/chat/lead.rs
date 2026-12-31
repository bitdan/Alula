//! Claude 指挥，Codex 执行。
//!
//! 会话先收下工具调用，等窗口事件处理完，统一检查各窗口和后台的执行者。
//! 需要确认时留在审批卡片里，答复后重新检查。写回任务编号成功才启动 Codex。
//! 执行者每轮结束时保存报告，再由 settle 放进指挥会话的普通消息队列。
//! 重启后恢复的报告等用户发问或逐条发送，处理见 report。

use std::path::PathBuf;

use alula_agent::chat::{Approval, ApprovalKind, Backend, Decision, Input, LeadNote, Remember};
use winc_config::Json;
use winc_i18n::t;

use super::records::SessionTarget;
use super::{Record, Restore, Session, saved};
use crate::hub::{AgentHub, Notice, NoticeKind};
use crate::{AgentSettings, Waker};

pub mod cards;
pub mod integrate;
pub use integrate::Windows;
pub mod place;
pub use place::Consent;
pub(crate) use place::Plan;
use place::Tree;
pub mod report;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
mod tests;
mod tools;

/// 无冲突标记时选择的并入目标。
#[derive(Clone, Debug)]
pub enum AgentIntegrateTarget {
    /// 开着的会话，按本进程里的编号。
    Live(u64),
    /// 只有记录的会话。
    Saved(SessionTarget),
}

pub use cards::WorkCard;
use report::Round;
pub use report::recover;
use tools::Request;
pub(crate) use tools::tools;

/// 一段会话的指挥或执行状态。
#[derive(Default, Debug)]
pub struct Links {
    /// 本会话启用指挥工具。
    pub leads: bool,
    /// 上次成功写给 Claude 的开关状态，随会话保存。
    pub announced: bool,
    /// 本进程在最近一次压缩后已发过开启说明。
    pub(super) reminded: bool,
    /// 写入说明失败时保留续聊编号，等下一次发送。
    pub(super) note_failed: bool,
    /// 任务编号及其后第一段消息的下标。重读历史后失效。
    pub positions: Vec<(u32, usize)>,
    /// 最近分配的任务编号。
    pub last_task: u32,
    /// 执行会话保存的任务。
    pub worker: Option<Box<Worker>>,
    /// 仍有执行者在工作。
    pub unfinished: bool,
    /// 同一目录已有别的执行者，用户排队的消息也要等。
    pub blocked: bool,
    /// 已停下或失败，收到报告时不主动唤醒。
    pub stopped: bool,
    /// Claude 更换编号后，等着更新执行者的旧编号。
    pub(super) previous: Vec<String>,
    pub(super) calls: Vec<Call>,
    /// 用户允许本次会话直接派新任务，不跨重启、不适用于返工。
    pub trusted: bool,
    /// 新工作树放在哪个目录下；没指定时按设置。
    pub parent: Option<PathBuf>,
    /// 派活要用工作树时先算好的位置，或不能用的原因。
    pub plan: Option<Result<Plan, String>>,
    /// 用户同意了、还没开始建的工作树。
    pub pending: Option<Plan>,
    /// 正在做的并入。
    pub integration: Option<Box<integrate::Job>>,
    round: Option<Round>,
    /// 等着交给指挥会话的报告：指挥会话的编号、显示的字和全文。
    pub reports: Vec<(String, String, String)>,
    notice: Option<String>,
    #[cfg(any(test, feature = "test-support"))]
    answers: Option<Vec<Result<String, String>>>,
}

/// 随 Codex 会话保存的任务信息，编号只在所属指挥会话内有效。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worker {
    /// 指挥会话在 Agent 那边的编号。
    pub lead: String,
    /// 在新工作树里做时，工作树的情况。
    pub tree: Option<Tree>,
    /// 改动已经并入。
    pub integrated: bool,
    /// 并入以后还没清理完的工作树。
    pub cleanup: Option<winc_editor::git::SnapshotCleanup>,
    /// 建树失败或取消，不能按当前目录的任务续聊。
    pub tree_failed: bool,
    /// 任务编号。
    pub id: u32,
    /// 任务的标题。
    pub title: String,
    /// 返工过几次。
    pub used: u32,
    /// 这一组返工还剩几次，中断后即使有余额也要确认。
    pub left: u32,
    /// 上一轮被中断。
    pub interrupted: bool,
    /// 正在做。
    pub running: bool,
    /// 界面用的状态。
    pub state: Progress,
    /// 交回指挥会话的原始结果，含失败原因或额度重置时间。
    outcome: String,
    /// 编辑工具报过的文件。
    pub files: Vec<String>,
    /// 最近在做什么。
    pub last: String,
}

pub(super) fn number(j: &Json, k: &str) -> Option<u32> {
    let n = j.get(k)?.as_number()?;
    (n.fract() == 0. && (0.0..=f64::from(u32::MAX)).contains(&n)).then_some(n as u32)
}

impl Worker {
    pub(super) fn json(&self) -> Json {
        Json::object([
            ("integrated", Json::Bool(self.integrated)),
            (
                "cleanup",
                self.cleanup.as_ref().map_or(Json::Null, |c| c.json()),
            ),
            ("treeFailed", Json::Bool(self.tree_failed)),
            ("tree", self.tree.as_ref().map_or(Json::Null, Tree::json)),
            ("lead", Json::String(self.lead.clone())),
            ("id", Json::Number(self.id.into())),
            ("title", Json::String(self.title.clone())),
            ("used", Json::Number(self.used.into())),
            ("left", Json::Number(self.left.into())),
            ("running", Json::Bool(self.running)),
            ("interrupted", Json::Bool(self.interrupted)),
            ("state", Json::String(self.state.key().into())),
            ("outcome", Json::String(self.outcome.clone())),
            ("last", Json::String(self.last.clone())),
            (
                "files",
                Json::Array(self.files.iter().cloned().map(Json::String).collect()),
            ),
        ])
    }

    pub(super) fn parse(j: &Json) -> Option<Self> {
        let text = |k: &str| {
            j.get(k)?
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
        };
        let running = j.get("running").and_then(Json::as_bool).unwrap_or_default();
        let state = if running {
            Progress::Running
        } else {
            Progress::parse(text("state").as_deref().unwrap_or_default())
        };
        let cleanup = j
            .get("cleanup")
            .and_then(winc_editor::git::SnapshotCleanup::parse);
        let integrated = cleanup.is_some()
            || j.get("integrated")
                .is_some_and(|v| v.as_bool() != Some(false));
        Some(Self {
            integrated,
            cleanup,
            tree_failed: j
                .get("treeFailed")
                .and_then(Json::as_bool)
                .unwrap_or_default(),
            tree: j.get("tree").filter(|_| !integrated).and_then(Tree::parse),
            lead: text("lead")?,
            id: number(j, "id").filter(|n| *n > 0)?,
            title: text("title")?,
            used: number(j, "used").unwrap_or_default(),
            left: number(j, "left").unwrap_or_default().min(2),
            interrupted: j
                .get("interrupted")
                .and_then(Json::as_bool)
                .unwrap_or_default(),
            running,
            state,
            outcome: text("outcome")
                .or_else(|| text("state"))
                .unwrap_or_else(|| state.key().into()),
            last: text("last").unwrap_or_default(),
            files: j
                .get("files")
                .and_then(Json::as_array)
                .unwrap_or_default()
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
        })
    }

    fn reported_files(&self) -> String {
        if self.files.is_empty() {
            "none reported by the edit tool; commands may still have changed files".into()
        } else {
            format!("reported by the edit tool: {}", self.files.join(", "))
        }
    }

    /// 答复 Claude 查询时的一段话；`asking` 是正等着用户答复。
    pub fn status(&self, asking: bool) -> String {
        let state = if asking {
            "waiting for the user"
        } else {
            &self.outcome
        };
        format!(
            "Task {} ({}): {state}. {}. Files: {}. Reworks used: {}, left: {}.{}",
            self.id,
            self.title,
            self.last,
            self.reported_files(),
            self.used,
            self.left,
            self.review()
        )
    }
}

/// 执行者保存的进度。等待审批从实时总览取。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// 正在做。
    Running,
    /// 做完了。
    Done,
    /// 失败了。
    Failed,
    /// 被中断。
    Interrupted,
    /// 额度用完了。
    Quota,
}

impl Progress {
    /// 写进会话记录的状态名。
    fn key(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::Quota => "quota",
        }
    }

    /// 从记录恢复状态。
    fn parse(key: &str) -> Self {
        match key {
            "running" => Self::Running,
            "completed" | "done" => Self::Done,
            "interrupted" => Self::Interrupted,
            "quota" => Self::Quota,
            _ => Self::Failed,
        }
    }

    /// 任务卡片上的状态。
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => t!("agent-tasks-running"),
            Self::Done => t!("agent-tasks-done"),
            Self::Failed => t!("agent-tasks-failed"),
            Self::Interrupted => t!("agent-chat-interrupted"),
            Self::Quota => t!("agent-lead-quota"),
        }
    }
}

impl Worker {
    pub(crate) fn state_label(&self) -> &'static str {
        self.state.label()
    }

    /// 折叠项目后仍要显示的失败任务。
    pub fn failed(&self) -> bool {
        matches!(self.state, Progress::Failed | Progress::Quota)
    }
}

/// 一次待处理的调用，确认期间保留原参数和控制请求编号。
#[derive(Debug)]
pub(super) struct Call {
    pub id: Json,
    name: String,
    args: Json,
    waiting: bool,
    reply: Option<integrate::Reply>,
    /// 这次确认是因为上轮中断。
    interrupted: bool,
    consent: Option<Decision>,
    setup: Option<winc_config::RunConfig>,
}

impl Session {
    /// 只给普通消息和自动报告附说明。斜杠命令保持原来的单个文本块。
    pub fn lead_note(&self, input: &[Input]) -> Option<LeadNote> {
        // 刚分叉的会话不能指挥，但历史里带着开启说明，第一条就要更正。
        if self.backend != Backend::Claude
            || self.side
            || self.links.worker.is_some()
            || matches!(input.first(), Some(Input::Skill { .. }))
            || matches!(input.first(), Some(Input::Text(text)) if text.trim_start().starts_with('/'))
        {
            return None;
        }
        if self.links.leads {
            (self.can_lead() && !self.links.reminded).then_some(LeadNote::Enabled)
        } else {
            self.links.announced.then_some(LeadNote::Disabled)
        }
    }

    /// 新会话可能还没有编号。拿到编号时由 remember 一起保存。
    pub fn note_sent(&mut self, note: LeadNote) {
        self.links.reminded = true;
        let enabled = note == LeadNote::Enabled;
        if std::mem::replace(&mut self.links.announced, enabled) != enabled
            && let Some(id) = self.record_id()
        {
            saved::edit(self.backend, id, |r| r.announced = enabled);
        }
    }

    /// 切换工具集，下次发送时重启进程并续上当前对话。
    pub fn toggle_leads(&mut self) {
        self.links.reminded = false;
        if self.chat.is_some() {
            let automatic = self.flow.automatic();
            self.stop();
            if automatic {
                self.flow.deliver();
            }
        }
        if self.entries.is_empty()
            && let Some(id) = self.record_id()
        {
            self.restore = Restore::Id(id.to_owned());
        } else if self.record_id().is_none() {
            self.restore = Restore::Nothing;
        }
        self.links.leads = !self.links.leads;
        if let Some(id) = self.record_id() {
            saved::edit(self.backend, id, |r| r.leads = self.links.leads);
        }
    }

    /// 只有独立的 Claude 会话可以指挥。
    pub fn can_lead(&self) -> bool {
        self.backend == Backend::Claude && !self.side && self.pending_fork().is_none()
    }

    /// 按记录 `r` 恢复指挥开关、任务和报告。
    pub fn restore_links(&mut self, r: &Record) {
        self.touched = Some(r.updated);
        self.links.leads = self.can_lead() && r.leads;
        self.links.announced = self.can_lead() && r.announced;
        self.links.last_task = r.last_task;
        self.links.worker = r.worker.clone();
        for (shown, text) in &r.reports {
            self.flow
                .enqueue(shown.clone(), vec![Input::Text(text.clone())]);
        }
        if !r.reports.is_empty() {
            self.flow.pause_restored();
        }
    }

    fn new_worker(&self) -> Self {
        let mut s = self.fresh();
        s.backend = Backend::Codex;
        s.models.clear();
        s.restore = Restore::Nothing;
        s.dir.clone_from(&self.dir);
        if let Some((_, settings)) = saved::Saved::load()
            .settings
            .into_iter()
            .find(|(backend, _)| *backend == Backend::Codex)
        {
            s.settings.insert(Backend::Codex, settings);
        }
        s
    }

    /// 收下 Claude 对指挥工具的一次调用，等统一处理。
    pub fn host_call(&mut self, id: Json, name: String, args: Json) {
        self.links.calls.push(Call {
            id,
            name,
            args,
            waiting: false,
            reply: None,
            interrupted: false,
            consent: None,
            setup: None,
        });
    }

    pub(super) fn confirm_call(&mut self, id: &Json, d: Decision) {
        if let Some(call) = self.links.calls.iter_mut().find(|c| c.id == *id) {
            call.waiting = false;
            call.consent = Some(d);
        }
    }

    /// 答复还没处理的调用：已取消。
    pub fn cancel_calls(&mut self) {
        for call in std::mem::take(&mut self.links.calls) {
            self.answer(&call.id, Err("Call cancelled".into()));
            self.resolve_request(&call.id);
        }
    }

    fn answer(&mut self, id: &Json, result: Result<String, String>) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(out) = &mut self.links.answers {
            out.push(result);
            return true;
        }
        self.chat
            .as_ref()
            .is_some_and(|chat| chat.answer_tool(id, result))
    }

    fn ask_delegate(
        &mut self,
        mut call: Call,
        title: String,
        text: String,
        interrupted: Option<bool>,
        destination: Option<&std::path::Path>,
    ) {
        let (remember, decisions) = if interrupted.is_none() {
            (
                Remember::Session,
                vec![Decision::Allow, Decision::AllowAndRemember, Decision::Deny],
            )
        } else {
            (Remember::No, vec![Decision::Allow, Decision::Deny])
        };
        call.waiting = true;
        call.interrupted = interrupted.unwrap_or_default();
        self.approvals.push_back(Approval {
            id: call.id.clone(),
            what: ApprovalKind::Delegation {
                title,
                text,
                worktree: destination.is_some(),
                folder: destination.unwrap_or(&self.dir).display().to_string(),
                mode: "auto".into(),
            },
            remember,
            decisions,
        });
        self.links.calls.push(call);
        self.cards_changed();
    }
}

/// 任务前面加的说明，告诉执行者它在替另一个 Agent 干活。
pub const PREAMBLE: &str = "You are carrying out a task given by another agent acting for the user. Work only in this folder. Do not commit, push, switch branches, stash or reset. End with a report covering changes by file, decisions, exact check results, and anything not done or not verified.";

impl Session {
    /// 空位只放行正常排队的输入，准备失败、暂停或中断时仍等用户处理。
    fn can_start_waiting(&self) -> bool {
        !self.flow.waiting.is_empty()
            && self.flow.automatic()
            && !self.flow.failed
            && !self.flow.opening
            && !self.busy()
            && !self.asking()
            && self.prep.is_none()
            && self
                .links
                .worker
                .as_ref()
                .is_some_and(|w| !w.tree_failed && !w.running)
    }

    fn unopened_worker(&self, w: Worker, lead_dir: &str) -> Session {
        let mut s = self.new_worker();
        s.saved_title = Some(w.title.clone());
        if let Some(tree) = &w.tree {
            s.dir = tree.dir.clone();
            s.task = Some(tree.task.clone());
        } else if w.integrated {
            s.dir = lead_dir.into();
        }
        s.links.worker = Some(Box::new(w));
        s
    }

    /// 只有返工真正开始后才把按记录恢复的执行者放回后台。
    ///
    /// # Errors
    ///
    /// 这个指挥会话没有编号是 `id` 的任务时返回原因。
    pub fn saved_worker(&self, owner: &str, id: u32) -> Result<Session, String> {
        for record in saved::Saved::load().sessions {
            if record
                .worker
                .as_ref()
                .is_some_and(|w| w.lead == owner && w.id == id)
            {
                let mut s = self.new_worker();
                s.restore_links(&record);
                s.dir = record.dir.into();
                s.task = record.task;
                s.name = record.name;
                s.saved_title = Some(record.title);
                s.flow.resume = Some(record.session);
                return Ok(s);
            }
            if record.backend == Backend::Claude
                && record.session == owner
                && let Some(w) = record.unopened.into_iter().find(|w| w.id == id)
            {
                return Ok(self.unopened_worker(w, &record.dir));
            }
        }
        Err("Unknown task number for this session".into())
    }

    /// 先写回编号。审批期间调用可能已经被撤回，写入失败时不能动执行者。
    fn accept(&mut self, call: &Call, id: u32, tree: bool) -> bool {
        let wait = if tree {
            "Do not poll."
        } else {
            "Do not poll or edit files in this folder until then."
        };
        let reply = format!(
            "Task {id} accepted. End the turn or keep talking to the user. The result arrives as a message. {wait}"
        );
        self.answer(&call.id, Ok(reply))
    }

    fn launch_work(&mut self, shown: String, input: String, start: &impl Fn(&mut Session) -> bool) {
        if self.session.is_none()
            && let Restore::Id(id) = &self.restore
        {
            self.flow.resume = Some(id.clone());
        }
        self.links.blocked = false;
        self.flow.deliver();
        self.flow.enqueue(shown, vec![Input::Text(input)]);
        self.begin_worker();
        if self.chat.is_some() || start(self) {
            self.send_waiting();
        } else {
            self.flow.drop_waiting();
            self.unseen = Some(true);
            self.end_worker("failed to start");
        }
    }

    fn delegate(
        &mut self,
        owner: String,
        mut call: Call,
        title: String,
        task: String,
        plan: Option<Plan>,
        start: &impl Fn(&mut Session) -> bool,
    ) -> Result<Option<Session>, String> {
        let id = self
            .links
            .last_task
            .checked_add(1)
            .ok_or("No task numbers left")?;
        let setup = plan.as_ref().and_then(|p| p.unapproved());
        if call.consent.is_none() && (!self.links.trusted || setup.is_some())
            || setup.is_some() && call.setup.as_ref() != setup
        {
            call.setup = setup.cloned();
            call.consent = None;
            let text = match plan.as_ref().and_then(|p| p.detail.as_ref()) {
                Some(detail) => format!("{detail}\n\n{task}"),
                None => task,
            };
            self.ask_delegate(
                call,
                title,
                text,
                None,
                plan.as_ref().map(|p| p.parent.as_path()),
            );
            return Ok(None);
        }
        if !self.accept(&call, id, plan.is_some()) {
            return Ok(None);
        }
        self.links.trusted |= call.consent == Some(Decision::AllowAndRemember);
        self.links.last_task = id;
        self.links.positions.push((id, self.entries.len()));
        saved::remember(self, None);
        let mut s = self.new_worker();
        s.saved_title = Some(title.clone());
        s.links.worker = Some(Box::new(Worker {
            lead: owner,
            tree: None,
            integrated: false,
            cleanup: None,
            tree_failed: false,
            id,
            title: title.clone(),
            used: 0,
            left: 2,
            running: false,
            interrupted: false,
            state: Progress::Running,
            outcome: String::new(),
            files: Vec::new(),
            last: String::new(),
        }));
        let input = format!("{PREAMBLE}\n\n{title}\n\n{task}");
        if let Some(plan) = plan {
            s.reserve_tree(plan, title, input);
        } else {
            s.launch_work(title, input, start);
        }
        Ok(Some(s))
    }

    fn follow_up(
        &mut self,
        call: Call,
        s: &mut Session,
        message: String,
        start: &impl Fn(&mut Session) -> bool,
    ) -> Result<bool, String> {
        if s.active() || !s.flow.waiting.is_empty() {
            return Err("Worker is busy or has queued input".into());
        }
        let w = s.links.worker.as_mut().ok_or("Unknown task")?;
        if (w.interrupted || w.left == 0) && call.consent.is_none() {
            self.ask_delegate(
                call,
                w.title.clone(),
                message,
                Some(w.interrupted),
                w.tree.as_ref().map(|_| s.dir.as_path()),
            );
            return Ok(false);
        }
        if !self.accept(&call, w.id, w.tree.is_some()) {
            return Ok(false);
        }
        w.used = w.used.saturating_add(1);
        w.left = if w.left == 0 { 1 } else { w.left - 1 };
        s.launch_work(message.clone(), message, start);
        Ok(true)
    }
}

fn running_workers(others: &[&mut Session], added: &[Session]) -> Vec<(PathBuf, bool)> {
    others
        .iter()
        .map(|s| &**s)
        .chain(added.iter())
        .filter(|s| {
            s.worker_running() || (s.links.worker.is_some() && !s.integrating() && s.active())
        })
        .map(|s| (s.dir.clone(), s.in_tree()))
        .collect()
}

/// 首次调用和用户确认后都从这里进入，重新检查任务归属和目录占用。
fn handle(
    lead: &mut Session,
    mut call: Call,
    others: &mut [&mut Session],
    added: &mut Vec<Session>,
    start: &impl Fn(&mut Session) -> bool,
) -> Result<(), String> {
    if !lead.can_lead() || !lead.links.leads {
        return Err("Delegation is off".into());
    }
    let owner = lead.record_id().ok_or("No Claude session id")?.to_owned();
    if matches!(call.consent, Some(Decision::Deny | Decision::Cancel)) {
        return Err("The user declined. Do not retry unchanged.".into());
    }
    let request = call.request()?;
    let locks = integrate::locks(others, added);
    let running = running_workers(others, added);
    let check = |dir: Option<&std::path::Path>, tree: bool| -> Result<(), String> {
        if dir.is_some_and(|d| integrate::locked(&locks, d)) {
            return Err("Integration in progress in this checkout".into());
        }
        if tree && running.iter().filter(|(_, tree)| *tree).count() >= 3 {
            return Err(
                "Three worktree tasks are active. Wait for a report before delegating again."
                    .into(),
            );
        }
        if dir.is_some_and(|dir| {
            running
                .iter()
                .any(|(d, _)| winc_editor::same_folder(d, dir))
        }) {
            return Err("A Codex task is already running in this folder".into());
        }
        Ok(())
    };
    let id = match request {
        Request::Delegate {
            title,
            task,
            worktree,
        } => {
            check((!worktree).then_some(lead.dir.as_path()), worktree)?;
            let plan = if worktree {
                Some(
                    lead.links
                        .plan
                        .clone()
                        .ok_or("Worktree unavailable. Use here.")??,
                )
            } else {
                None
            };
            added.extend(lead.delegate(owner, call, title, task, plan, start)?);
            return Ok(());
        }
        Request::FollowUp { id, .. }
        | Request::Integrate(id)
        | Request::Status(id)
        | Request::Stop(id) => id,
    };
    let mut restored = None;
    let worker = others
        .iter_mut()
        .map(|s| &mut **s)
        .chain(added.iter_mut())
        .find(|s| {
            s.links
                .worker
                .as_ref()
                .is_some_and(|w| w.lead == owner && w.id == id)
        });
    let s = match worker {
        Some(s) => s,
        None => restored.insert(lead.saved_worker(&owner, id)?),
    };
    if matches!(request, Request::Integrate(_)) {
        let reply = integrate::Reply::default();
        if s.begin_integration(Some(&lead.dir), &running, &locks, Some(&reply), None)? {
            call.reply = Some(reply);
            call.waiting = true;
            added.extend(restored);
        }
        lead.links.calls.push(call);
    } else if let Request::FollowUp { message, .. } = request {
        s.check_tree()?;
        check(Some(&s.dir), s.in_tree())?;
        if lead.follow_up(call, s, message, start)? {
            added.extend(restored);
        }
    } else if matches!(request, Request::Stop(_)) {
        if s.worker_running() {
            s.stop_worker();
        }
        lead.answer(&call.id, Ok("Stopped or already idle".into()));
    } else {
        let w = s.links.worker.as_ref().ok_or("Unknown task")?;
        let mut status = w.status(s.asking());
        if s.integrating() {
            status.push_str("\nIntegration in progress. Wait for the result.");
        }
        lead.answer(&call.id, Ok(status));
    }
    Ok(())
}

impl AgentHub {
    /// 汇合窗口和停放的会话，处理完再把新执行者交给后台。
    pub fn settle_leads(
        &mut self,
        enabled: bool,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) -> Vec<Notice> {
        let removed = std::mem::take(&mut self.removed_links);
        let enabled = enabled && !self.quitting;
        let mut live: Vec<_> = self.open_mut().collect();
        if removed.is_empty()
            && live.iter().all(|s| {
                s.links.worker.is_none()
                    && !s.links.unfinished
                    && s.links.calls.is_empty()
                    && s.links.previous.is_empty()
                    && s.links.reports.is_empty()
            })
        {
            return Vec::new();
        }
        let mut added = Vec::new();
        let start = |s: &mut Session| {
            let Some(waker) = &waker else {
                return false;
            };
            // 指挥的只有 Claude，执行的只有 Codex。
            let program = settings.program(if s.backend == Backend::Codex {
                Backend::Codex
            } else {
                Backend::Claude
            });
            let resume = s.record_id().map(str::to_owned);
            s.commands_watch.use_tools(&settings.tools);
            s.launch(waker.session(s.id), program, resume.as_deref())
                .is_ok()
        };
        for (backend, id) in removed {
            for s in &mut live {
                if s.integrating()
                    || s.links.worker.as_ref().is_some_and(|w| {
                        w.cleanup.is_some() || (backend == Backend::Claude && w.tree.is_some())
                    })
                {
                    continue;
                }
                if (backend == Backend::Claude
                    && s.links.worker.as_ref().is_some_and(|w| w.lead == id))
                    || (s.backend == backend && s.record_id() == Some(&id))
                {
                    s.cancel_calls();
                    s.links = Links::default();
                }
            }
        }
        let notices = settle(&mut live, &mut added, enabled, start);
        self.parked.extend(added);
        (notices.into_iter())
            .map(|text| (NoticeKind::Warning, text))
            .collect()
    }
}

/// 先同步会话编号和工具调用，再更新目录占用，最后转交本轮报告。
pub fn settle(
    live: &mut Vec<&mut Session>,
    added: &mut Vec<Session>,
    enabled: bool,
    start: impl Fn(&mut Session) -> bool,
) -> Vec<String> {
    let mut notices = Vec::new();
    for i in 0..live.len() {
        if live[i].links.previous.is_empty() {
            continue;
        }
        let previous = std::mem::take(&mut live[i].links.previous);
        let Some(id) = live[i].record_id().map(str::to_owned) else {
            continue;
        };
        for s in &mut *live {
            if let Some(w) = &mut s.links.worker
                && previous.contains(&w.lead)
            {
                w.lead.clone_from(&id);
            }
            for (target, _, _) in &mut s.links.reports {
                if previous.contains(target) {
                    target.clone_from(&id);
                }
            }
        }
    }
    for i in 0..live.len() {
        if !enabled {
            live[i].cancel_calls();
            continue;
        }
        let s = &mut live[i];
        let done: Vec<_> = s
            .links
            .calls
            .extract_if(.., |c| c.reply.as_ref().is_some_and(|r| r.get().is_some()))
            .collect();
        for c in done {
            if let Some(result) = c.reply.and_then(|r| r.get().cloned()) {
                s.answer(&c.id, result);
            }
        }
        if live[i].links.calls.iter().all(|c| c.waiting) {
            continue;
        }
        // 暂时取出指挥会话，其他窗口和停放的会话都可作为执行者。
        let lead = live.swap_remove(i);
        let calls: Vec<_> = lead.links.calls.extract_if(.., |c| !c.waiting).collect();
        for call in calls {
            let id = call.id.clone();
            if let Err(reason) = handle(lead, call, live, added, &start) {
                lead.answer(&id, Err(reason));
            }
        }
        live.push(lead);
        let last = live.len() - 1;
        live.swap(i, last);
    }
    // 包括本次新建但还没停放的会话，防止同一批调用抢到同一个目录。
    let locks = integrate::locks(live, added);
    let mut reports = Vec::new();
    let mut running = Vec::new();
    for s in live.iter_mut().map(|s| &mut **s).chain(added.iter_mut()) {
        s.links.unfinished = false;
        reports.append(&mut s.links.reports);
        notices.extend(s.links.notice.take());
        if let Some(w) = &s.links.worker
            && w.running
        {
            running.push((s.id, s.dir.clone(), w.lead.clone(), s.in_tree()));
        }
    }
    for s in live.iter_mut().map(|s| &mut **s).chain(added.iter_mut()) {
        if s.links.worker.is_some() {
            let blocked = s.integrating()
                || integrate::locked(&locks, &s.dir)
                || running
                    .iter()
                    .any(|(id, dir, _, _)| *id != s.id && winc_editor::same_folder(dir, &s.dir))
                || (s.in_tree()
                    && !s.worker_running()
                    && running.iter().filter(|r| r.3).count() >= 3);
            if enabled
                && std::mem::replace(&mut s.links.blocked, blocked)
                && !blocked
                && s.can_start_waiting()
                && (s.chat.is_some() || start(s))
                && s.send_waiting()
                && let Some(w) = &s.links.worker
            {
                running.push((s.id, s.dir.clone(), w.lead.clone(), s.in_tree()));
            }
        }
    }
    for s in &mut *live {
        if s.backend == Backend::Claude {
            s.links.unfinished = running
                .iter()
                .any(|(_, _, owner, _)| Some(owner.as_str()) == s.record_id());
        }
    }
    for (owner, shown, body) in reports {
        if let Some(s) = live
            .iter_mut()
            .find(|s| s.backend == Backend::Claude && s.record_id() == Some(&owner))
        {
            s.flow.enqueue(shown, vec![Input::Text(body)]);
            if !enabled {
                s.flow.pause();
                continue;
            }
            if !s.active()
                && !s.flow.failed
                && s.flow.automatic()
                && !s.links.stopped
                && (s.chat.is_some() || start(s))
            {
                s.send_waiting();
            }
        }
    }
    notices
}

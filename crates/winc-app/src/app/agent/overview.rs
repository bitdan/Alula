//! 总览：等你处理的、正在进行的、刚做完的，和 Agent 的剩余额度。绘制在 `crate::view::agent_overview`。
//!
//! 每帧从现成的数据拼出来（会话的汇总、互传的记录、最近报过的额度），这里只记滚动和上一帧画出的能点的
//! 地方，所以手机上答复了、别的窗口看过了，这里跟着变。

pub(crate) mod manage;
pub(crate) mod schedule;
use alula_agent::chat::Decision;
use alula_host::phone::transfer::Record;
use cpui_render::Rect;

use super::pane::hit_at;
use super::tasks::{TaskRow, TaskState, TermRow};
use crate::app::App;

/// 总览上能点的地方。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OverviewHit {
    RefreshQuota,
    Schedule(schedule::Action),
    Close,
    /// 打开会话。
    Open(Box<TaskRow>),
    /// 就地允许或拒绝。
    Answer(Box<TaskRow>, Decision),
    /// 终端里的 Agent。
    Terminal(TermRow),
    /// 打开和设备的聊天。
    Device(String),
}

/// 打开着的总览。
#[derive(Debug, Default)]
pub(crate) struct OverviewPanel {
    pub reading_quota: Option<std::time::Instant>,
    pub quota_failed: bool,
    pub manager: manage::Manager,
    pub zones: Option<schedule::Zones>,
    pub schedules: schedule::View,
    pub editor: Option<schedule::Editor>,
    pub problem: Option<&'static str>,
    /// 上一帧画出的能点的地方。
    pub hits: Vec<(Rect, OverviewHit)>,
    /// 滚动了多少，和最多能滚动多少。
    pub scroll: f32,
    pub most: f32,
}

/// 正在传的一个文件。
#[derive(Debug, Clone)]
pub(crate) struct Moving {
    /// 设备的编号和名字。
    pub device: String,
    pub name: String,
    pub record: Record,
}

/// 总览要列的东西。
#[derive(Debug, Default)]
pub(crate) struct Digest {
    pub asking: Vec<TaskRow>,
    pub asking_terminals: Vec<TermRow>,
    pub running: Vec<TaskRow>,
    pub running_terminals: Vec<TermRow>,
    pub moving: Vec<Moving>,
    /// 答完了、出错了还没看过的。
    pub done: Vec<TaskRow>,
    pub done_terminals: Vec<TermRow>,
}

impl App {
    /// 打开总览，盖在正在看的会话或设备上。
    pub(crate) fn open_overview(&mut self) {
        self.show_overview_panel();
        self.refresh_codex_quota();
    }

    pub(super) fn show_overview_panel(&mut self) {
        self.agent.tasks.pull_card = None;
        self.close_agent_menu();
        self.agent.overview.get_or_insert_default().scroll = 0.0;
        self.reveal_agent_pane();
        self.request_redraw();
    }

    fn refresh_codex_quota(&mut self) {
        use super::AgentEvent;
        use crate::app::UserEvent;
        use alula_agent::chat::Backend;
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let Some(panel) = &mut self.agent.overview else {
            return;
        };
        if panel.reading_quota.is_some() {
            return;
        }
        let started = std::time::Instant::now();
        panel.reading_quota = Some(started);
        panel.quota_failed = false;
        let before = super::quota::latest(Backend::Codex);
        let program = self.agent_program(Backend::Codex);
        self.request_redraw();
        winc_editor::background::spawn_blocking(move || {
            let result = alula_agent::sessions::codex_quota(program.as_deref())
                .ok()
                .filter(|q| !q.is_empty());
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::CodexQuota(
                started, before, result,
            )));
        });
    }

    /// 侧栏的「总览」：正显示着时关掉。
    pub(in crate::app::agent) fn toggle_overview(&mut self) {
        match self.agent.overview.is_some() && self.agent_panel_shown() {
            true => self.close_overview(),
            false => self.open_overview(),
        }
    }

    /// 关掉总览，回到原来看的。
    pub(in crate::app::agent) fn close_overview(&mut self) {
        self.agent.overview = None;
        self.settle_pane_focus();
        self.request_redraw();
    }

    /// 总览现在要列什么，都是最近的在前。
    pub(crate) fn overview_digest(&self) -> Digest {
        let mut digest = Digest {
            moving: self.moving_files(),
            ..Digest::default()
        };
        let hub = self.link.shared.agents.borrow();
        let all = hub.overview();
        for row in &all.sessions {
            match row.state {
                TaskState::Asking => digest.asking.push(row.clone()),
                TaskState::Running | TaskState::Preparing => digest.running.push(row.clone()),
                TaskState::Done | TaskState::Failed => digest.done.push(row.clone()),
                TaskState::Idle => {}
            }
        }
        digest
            .done
            .sort_by_key(|row| std::cmp::Reverse(row.touched));
        for row in &all.terminals {
            match row.state {
                TaskState::Asking => digest.asking_terminals.push(row.clone()),
                TaskState::Running | TaskState::Preparing => {
                    digest.running_terminals.push(row.clone());
                }
                TaskState::Done | TaskState::Failed => digest.done_terminals.push(row.clone()),
                TaskState::Idle => {}
            }
        }
        digest
    }

    /// 会话 `row` 属于哪个项目。
    pub(crate) fn agent_project_name(&self, row: &TaskRow) -> String {
        let folder = super::tasks::list::folder_key(&row.dir);
        let known = self.agent.tasks.records.project(&folder);
        let home = row.repo.as_ref().or(known).unwrap_or(&row.dir);
        winc_editor::git::repo_name(home)
    }

    pub(in crate::app::agent) fn click_overview(&mut self, x: f32, y: f32) {
        self.focus_agent_input();
        let hit = (self.agent.overview.as_ref()).and_then(|p| hit_at(&p.hits, x, y));
        match hit {
            Some(OverviewHit::RefreshQuota) => self.refresh_codex_quota(),
            Some(OverviewHit::Schedule(action)) => self.schedule_action(action),
            Some(OverviewHit::Close)
                if self
                    .agent
                    .overview
                    .as_ref()
                    .is_some_and(|p| p.zones.is_some()) =>
            {
                self.schedule_action(schedule::Action::Back)
            }
            Some(OverviewHit::Close)
                if self
                    .agent
                    .overview
                    .as_ref()
                    .is_some_and(|p| p.editor.is_some()) =>
            {
                self.schedule_action(schedule::Action::Cancel)
            }
            Some(OverviewHit::Close) => self.close_overview(),
            Some(OverviewHit::Open(row)) => self.open_agent_task(&row),
            Some(OverviewHit::Answer(row, decision)) => self.answer_agent_task(&row, decision),
            Some(OverviewHit::Terminal(row)) => self.open_agent_terminal(&row),
            Some(OverviewHit::Device(id)) => self.open_device_chat(id),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;

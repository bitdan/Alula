//! 会话列表里的 PR：在后台更新状态、悬停出来的卡片、右键菜单里的「打开 PR」。
//!
//! 认出 PR 和查状态在 `alula_host::pulls`，绘制在 `crate::view::agent_pulls`。卡片不用上游的悬停提示：
//! 它可以点，鼠标要能从会话的一行移过去。

use std::time::{Duration, Instant};

use alula_host::pulls::check::{Report, Watched};
use alula_host::pulls::{Pull, PullLink};
use cpui_render::Rect;
use winc_i18n::t;
use winit::event::MouseButton;

use super::{Line, LineKey, Page, TaskHit};
use crate::app::agent::chat::records::SessionCommand;
use crate::app::agent::{AgentEvent, AgentHover};
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::{App, Drag, Hover, UserEvent};

/// 鼠标离开会话和卡片以后，卡片再留多久：斜着移过去时会经过别的行。
const LINGER: Duration = Duration::from_millis(250);

/// 菜单里 PR 的标题最多多少个字。
const MENU_TITLE: usize = 48;

/// 悬停出来的卡片。
#[derive(Debug)]
pub(crate) struct PullCard {
    /// 哪一段会话的。
    key: LineKey,
    /// 会话的一行在哪里。
    pub(crate) row: Rect,
    /// 要列的 PR，最早的在前。
    pub(crate) pulls: Vec<Pull>,
    /// 点会话的一行会在别的窗口打开时的说明：有卡片时不另出提示。
    pub(crate) note: Option<String>,
    /// 上一帧画在哪里。
    pub(crate) rect: Rect,
    /// 上一帧画出的各个 PR。
    pub(crate) hits: Vec<(Rect, PullLink)>,
    /// 上一帧画出的「PR 检查和评审」。
    pub(crate) look: Rect,
    /// 从什么时候起鼠标不在会话和卡片上。
    leaving: Option<Instant>,
}

impl PullCard {
    /// 在卡片上，或者在会话的一行和卡片之间。
    fn holds(&self, x: f32, y: f32) -> bool {
        let (left, right) = if self.rect.x >= self.row.right() {
            (self.row.right(), self.rect.x)
        } else {
            (self.rect.right(), self.row.x)
        };
        let bridge = Rect::new(left, self.row.y, (right - left).max(0.0), self.row.h);
        self.rect.contains(x, y) || bridge.contains(x, y)
    }

    /// 第几个点得动的地方；最后一个是「PR 检查和评审」。
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        let rows = self.hits.iter().map(|(rect, _)| rect);
        rows.chain([&self.look]).position(|r| r.contains(x, y))
    }
}

/// 右键菜单开头的「打开 PR」和分隔线，有几个时是子菜单，最新的在前；没有 PR 时没有这一项。`panel` 时
/// 还有「开 PR」或「PR 检查和评审」，打开 `agent::pulls` 的卡片。
pub(in crate::app::agent) fn menu(pulls: &[Pull], panel: bool) -> Vec<MenuEntry> {
    let item = |command| MenuEntry::Item(MenuCommand::AgentSession(command), true);
    let open = |i| item(SessionCommand::Pull(i));
    let mut menu = match pulls.len() {
        0 => Vec::new(),
        1 => vec![open(None)],
        n => vec![MenuEntry::Submenu(
            t!("agent-pull-open").to_owned(),
            (0..n).rev().map(|i| open(Some(i))).collect(),
        )],
    };
    if panel {
        menu.push(item(SessionCommand::PullPanel(!pulls.is_empty())));
    }
    if !menu.is_empty() {
        menu.push(MenuEntry::Separator);
    }
    menu
}

impl App {
    /// 右键菜单 `target` 的会话的各个 PR。
    fn menu_pulls(&self, target: &MenuTarget) -> &[Pull] {
        let records = &self.agent.tasks.records;
        match target {
            MenuTarget::AgentTask(id) => {
                (self.agent_task_by_id(*id)).map_or(&[], |row| records.pulls(&row))
            }
            MenuTarget::AgentSession(target) => records.find(target).map_or(&[], |r| &r.pulls),
            _ => &[],
        }
    }

    /// 子菜单里第 `i` 个 PR 的文字：编号和标题。
    pub(in crate::app) fn pull_menu_title(&self, i: usize) -> String {
        let menu = self.overlays.context_menu.as_ref();
        let Some(pull) = menu.and_then(|m| self.menu_pulls(&m.target).get(i)) else {
            return String::new();
        };
        let number = pull.link.number();
        let Some(info) = &pull.info else {
            return format!("{}#{number}", pull.link.repo());
        };
        let mut title: String = info.title.chars().take(MENU_TITLE).collect();
        if title.len() < info.title.len() {
            title.push('…');
        }
        format!("#{number} {title}")
    }

    /// 打开菜单里选的 PR；`which` 为 `None` 时只有一个。
    pub(in crate::app::agent) fn open_menu_pull(
        &mut self,
        target: &MenuTarget,
        which: Option<usize>,
    ) {
        let pull = self.menu_pulls(target).get(which.unwrap_or(0));
        if let Some(link) = pull.map(|p| p.link.clone()) {
            self.open_pull(&link);
        }
    }

    /// 打开卡片说的那一行的「PR」卡片。
    fn open_line_pulls(&mut self, key: &LineKey) {
        let lines = self
            .agent
            .tasks
            .hits
            .iter()
            .filter_map(|(_, hit)| match hit {
                TaskHit::Line(line) if line.key().as_ref() == Some(key) => Some(line.clone()),
                _ => None,
            });
        match lines.into_iter().next() {
            Some(Line::Live(live)) => self.open_row_pulls(&live.row),
            Some(Line::Saved(saved)) => self.open_record_pulls(&saved.record),
            _ => {}
        }
    }

    /// 打开网页 `url`：检查、评审意见和 PR 的。
    pub(in crate::app::agent) fn open_pull_page(&mut self, url: String) {
        #[cfg(test)]
        {
            self.agent.tasks.opened_pull = Some(url);
        }
        #[cfg(not(test))]
        self.open_web_link(url, false);
    }

    /// 在浏览器中打开；网址由仓库和编号拼出来。
    fn open_pull(&mut self, link: &PullLink) {
        self.open_pull_page(link.url());
    }

    /// 一行画了出来：它的会话要不要查 PR 的情况。
    pub(crate) fn watched_pulls(&self, line: &Line) -> Option<Watched> {
        let tasks = &self.agent.tasks;
        match line {
            Line::Live(live) => {
                let record = tasks.records.list.iter().find(|r| live.row.matches(r))?;
                Watched::new(record, true)
            }
            Line::Saved(saved) if tasks.page != Page::Cli => Watched::new(&saved.record, false),
            _ => None,
        }
    }

    /// 列表画完了，露出来的是 `watched`：到时间的在后台查，并记下下一次什么时候再看。列表看不见时
    /// 不画，也就不查。
    pub(crate) fn check_pulls(&mut self, watched: &[Watched]) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let mut hub = self.link.shared.agents.borrow_mut();
        let (job, next) = hub.pull_checks.due(watched, Instant::now());
        drop(hub);
        self.agent.tasks.pulls_at = next;
        let Some(job) = job else {
            return;
        };
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let report = job.run(&tools);
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::PullsChecked(report)));
        });
    }

    /// 后台查完了。
    pub(in crate::app::agent) fn pulls_checked(&mut self, report: Report) {
        report.save();
        let mut hub = self.link.shared.agents.borrow_mut();
        hub.pull_checks.finish();
        drop(hub);
        self.request_redraw();
    }

    /// 到了再看一遍 PR 的时刻时重画列表；没到时返回那个时刻。
    pub(in crate::app::agent) fn pulls_tick(&mut self, now: Instant) -> Option<Instant> {
        let at = self.agent.tasks.pulls_at?;
        if now < at {
            return Some(at);
        }
        self.agent.tasks.pulls_at = None;
        self.request_redraw();
        None
    }

    /// 每帧画卡片之前：悬停够久了就出卡片，鼠标离开一会儿就收起来。
    pub(crate) fn settle_pull_card(&mut self) {
        let covered = self.settings.open
            || self.modal_open()
            || self.overlays.has_dialog()
            || self.overlays.picker.open
            || self.pointer.drag != Drag::None;
        if covered || !self.agent_tasks_shown() {
            self.agent.tasks.pull_card = None;
            return;
        }
        let (x, y) = self.mouse_position();
        let hovered = match self.pointer.hover {
            Hover::Agent(AgentHover::Pulls(at)) => self.agent.tasks.hits.get(at),
            _ => None,
        };
        let hovered = hovered.and_then(|(row, hit)| match hit {
            TaskHit::Line(line) => Some((*row, line, line.key()?)),
            _ => None,
        });
        let delay = self.tooltip_delay();
        let rested = (self.overlays.tooltip.since).is_some_and(|since| since.elapsed() >= delay);
        let shown = self.agent.tasks.pull_card.as_ref();
        if let Some((row, line, key)) = hovered
            && (rested || shown.is_some_and(|card| card.key == key))
            && !line.pulls().is_empty()
        {
            let note = line.elsewhere().map(|dir| {
                let name = winc_editor::display_name(&dir).into_owned();
                t!("agent-sessions-elsewhere", name = name)
            });
            self.agent.tasks.pull_card = Some(PullCard {
                key,
                row,
                pulls: line.pulls().to_vec(),
                note,
                rect: Rect::default(),
                hits: Vec::new(),
                look: Rect::default(),
                leaving: None,
            });
            return;
        }
        let Some(card) = &mut self.agent.tasks.pull_card else {
            return;
        };
        if card.holds(x, y) {
            card.leaving = None;
            return;
        }
        let until = *card.leaving.get_or_insert_with(Instant::now) + LINGER;
        if Instant::now() >= until {
            self.agent.tasks.pull_card = None;
        } else {
            let at = &mut self.agent.elapsed_at;
            *at = Some(at.map_or(until, |old| old.min(until)));
        }
    }

    /// 鼠标移动了：在卡片上时下面的部件不响应，返回 `true`。
    pub(in crate::app::agent) fn hover_pull_card(&mut self, from: (f32, f32)) -> bool {
        let (x, y) = self.mouse_position();
        let Some(card) = &self.agent.tasks.pull_card else {
            return false;
        };
        let inside = card.rect.contains(x, y) && self.pointer.drag == Drag::None;
        // 进出卡片、换了一行时重画；离开以后由画的时候决定什么时候收起来。
        if card.at(x, y) != card.at(from.0, from.1)
            || card.holds(x, y) != card.holds(from.0, from.1)
        {
            self.request_redraw();
        }
        if inside {
            self.set_hover(Hover::None);
            self.update_cursor_icon();
        }
        inside
    }

    /// (`x`, `y`) 在卡片上点得动的一行：显示手形光标。
    pub(in crate::app) fn over_pull_row(&self, x: f32, y: f32) -> bool {
        (self.agent.tasks.pull_card.as_ref()).is_some_and(|card| card.at(x, y).is_some())
    }

    /// (`x`, `y`) 在卡片上。
    pub(in crate::app::agent) fn over_pull_card(&self, x: f32, y: f32) -> bool {
        (self.agent.tasks.pull_card.as_ref()).is_some_and(|card| card.rect.contains(x, y))
    }

    /// 按下了鼠标：在卡片上时打开那个 PR，返回 `true`；在别处时收起卡片。
    pub(in crate::app::agent) fn click_pull_card(
        &mut self,
        button: MouseButton,
        x: f32,
        y: f32,
    ) -> bool {
        let Some(card) = &self.agent.tasks.pull_card else {
            return false;
        };
        let inside = card.rect.contains(x, y);
        let link = (card.at(x, y).and_then(|i| card.hits.get(i))).map(|(_, link)| link.clone());
        if button == MouseButton::Left && card.look.contains(x, y) {
            let key = card.key.clone();
            self.open_line_pulls(&key);
            return true;
        }
        match link {
            Some(link) if button == MouseButton::Left => self.open_pull(&link),
            _ if inside => return true,
            _ => {}
        }
        // 鼠标还停在会话上时，移开再回来才重新出现。
        self.agent.tasks.pull_card = None;
        self.overlays.tooltip.since = None;
        self.request_redraw();
        inside
    }
}

#[cfg(test)]
mod tests;

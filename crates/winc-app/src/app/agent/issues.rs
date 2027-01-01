//! 「从 Issue 新建」卡片：选一个 GitHub Issue，看过内容、写好要求，再建工作树让 Agent 处理。绘制在
//! `crate::view::agent_issue_panel`。
//!
//! 从「会话」视图上面的图标和输入框下面的「当前目录 / 新工作树」菜单打开，盖在窗口上，是模态的。怎么查、怎么
//! 拼消息、怎么开始都在 `alula_host::issues`；查的放到后台，查完由 [`AgentEvent::Issue`] 送回来。新会话由
//! 核心建好再显示，不碰窗口正在看的那一段。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use alula_host::Backend;
use alula_host::issues::{self, Issue, Listing, Order, Row, Stop, start};
use cpui_render::Rect;
use winc_i18n::t;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::tasks::TaskAction;
use super::{AgentEvent, AgentFocus};
use crate::app::{App, Drag, Focus, Hover, UserEvent};
use crate::field::TextField;

/// 卡片上的输入框。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueField {
    /// 搜索、编号或链接。
    Search,
    /// 要求。
    Ask,
    /// 分支名。
    Branch,
}

/// 卡片上能点的地方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IssueHit {
    Close,
    /// 展开或收起仓库的列表。
    Repos,
    /// 换成第几个仓库。
    Repo(usize),
    /// 搜索，或者打开写着的那一个。
    Find,
    /// 再列一次。
    Refresh,
    /// 看这个编号的。
    Open(u64),
    /// 从确认回到列表。
    Back,
    /// 在浏览器中打开。
    Web,
    /// 换一家 Agent。
    Agent(Backend),
    Start,
}

/// 看过内容、等用户确认的一页。
#[derive(Debug)]
pub(crate) struct Confirm {
    pub issue: Issue,
    pub ask: TextField,
    pub branch: TextField,
    pub backend: Backend,
    /// 这家平时的权限是什么都不问。
    pub unasked: bool,
    /// 没开始的原因。
    pub error: Option<String>,
}

impl Confirm {
    fn new(issue: Issue, backend: Backend) -> Self {
        let mut confirm = Self {
            ask: TextField::multiline(),
            branch: TextField::default(),
            backend,
            unasked: false,
            error: None,
            issue,
        };
        confirm.ask.set_text(issues::usual_ask());
        confirm.branch.set_text(&confirm.issue.branch());
        confirm.choose(confirm.backend);
        confirm
    }

    fn choose(&mut self, backend: Backend) {
        self.backend = backend;
        self.unasked = start::runs_unasked(backend);
    }
}

/// 开着的卡片。
#[derive(Debug)]
pub(crate) struct IssuePanel {
    /// 等的是哪一次的结果：晚到的不要。
    job: u64,
    /// 正在后台查。
    pub loading: bool,
    /// 在哪个项目里。
    project: PathBuf,
    backend: Backend,
    /// 打开以前的焦点，关掉时还回去。
    before: Focus,
    pub search: TextField,
    /// 现在列的是按什么搜的，空的是全部。
    pub searched: String,
    pub listing: Option<Listing>,
    /// 连仓库都不知道，或者没读到那一个的原因。
    pub error: Option<Stop>,
    /// 仓库的列表展开着。
    pub choosing: bool,
    pub confirm: Option<Box<Confirm>>,
    /// 上一帧画出的能点的地方。
    pub hits: Vec<(Rect, IssueHit)>,
    /// 上一帧卡片和能滚动的正文的位置。
    pub card: Rect,
    pub body: Rect,
    /// 正文滚动了多少，和最多能滚动多少。
    pub scroll: f32,
    pub most: f32,
}

impl IssuePanel {
    pub(in crate::app::agent) fn field_mut(&mut self, field: IssueField) -> Option<&mut TextField> {
        match (field, &mut self.confirm) {
            (IssueField::Search, None) => Some(&mut self.search),
            (IssueField::Ask, Some(confirm)) => Some(&mut confirm.ask),
            (IssueField::Branch, Some(confirm)) => Some(&mut confirm.branch),
            _ => None,
        }
    }

    /// 打开以前的焦点。
    pub(in crate::app::agent) fn before(&self) -> Focus {
        self.before
    }

    /// 要显示的：写着字、还没去搜时，先从列出来的里面挑。
    pub(crate) fn rows(&self) -> Vec<&Row> {
        let rows = self.listing.as_ref().and_then(|l| l.rows.as_ref().ok());
        let words = self.search.text().trim().to_lowercase();
        let all = words == self.searched.to_lowercase() || issues::names_one(&words);
        let shown = |row: &&Row| {
            all || row.title.to_lowercase().contains(&words)
                || row.labels.iter().any(|l| l.to_lowercase().contains(&words))
        };
        rows.into_iter().flatten().filter(shown).collect()
    }

    /// 现在选着的仓库。
    fn repo(&self) -> Option<String> {
        self.listing.as_ref().map(|listing| listing.repo.clone())
    }

    /// 写到一半的字：碰一下外面不能关。
    fn holds(&self) -> bool {
        self.confirm.is_some()
    }
}

/// 后台查完了。
#[derive(Debug)]
pub struct IssueAnswer {
    job: u64,
    what: What,
}

#[derive(Debug)]
enum What {
    Listed(String, Result<Listing, Stop>),
    Read(Result<Issue, Stop>),
}

impl App {
    /// 打开卡片，列出项目的 Issue。
    pub(in crate::app::agent) fn open_issue_panel(&mut self) {
        self.open_issue_at(self.agent_cwd(), start::usual_agent());
    }

    pub(in crate::app::agent) fn open_issue_at(&mut self, project: PathBuf, backend: Backend) {
        self.agent.tasks.pull_card = None;
        self.overlays.issues = Some(IssuePanel {
            job: 0,
            loading: false,
            project,
            backend,
            before: self.focus,
            search: TextField::default(),
            searched: String::new(),
            listing: None,
            error: None,
            choosing: false,
            confirm: None,
            hits: Vec::new(),
            card: Rect::default(),
            body: Rect::default(),
            scroll: 0.0,
            most: 0.0,
        });
        self.set_focus(Focus::Agent(AgentFocus::Issue(IssueField::Search)));
        self.list_issues(None, String::new());
        self.request_redraw();
    }

    fn close_issue_panel(&mut self) {
        let Some(panel) = self.overlays.issues.take() else {
            return;
        };
        self.ime.field_preedit.clear();
        self.set_focus(panel.before);
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    // ---- 后台 ----

    /// 在后台做 `job`，结果送回卡片；以前没查完的不要了。
    fn issue_job(
        &mut self,
        job: impl FnOnce(&alula_host::Tools, PathBuf) -> What + Send + 'static,
    ) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let Some(panel) = &mut self.overlays.issues else {
            return;
        };
        panel.job = NEXT.fetch_add(1, Ordering::Relaxed);
        (panel.loading, panel.error, panel.choosing) = (true, None, false);
        panel.scroll = 0.0;
        let (id, project) = (panel.job, panel.project.clone());
        // 测试里没有事件循环，不会真的运行 `gh`。
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let what = job(&tools, project);
            let answer = Box::new(IssueAnswer { job: id, what });
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Issue(answer)));
        });
    }

    fn list_issues(&mut self, repo: Option<String>, search: String) {
        self.issue_job(move |tools, project| {
            let listed = issues::list(tools, &project, repo.as_deref(), &search);
            What::Listed(search, listed)
        });
    }

    fn read_issue(&mut self, repo: Option<String>, typed: String) {
        self.issue_job(move |tools, project| {
            What::Read(issues::look(tools, &project, repo.as_deref(), &typed))
        });
    }

    /// 后台查完了。
    pub(in crate::app::agent) fn issue_answered(&mut self, answer: IssueAnswer) {
        let Some(panel) = &mut self.overlays.issues else {
            return;
        };
        if panel.job != answer.job {
            return;
        }
        panel.loading = false;
        match answer.what {
            What::Listed(search, Ok(listing)) => {
                (panel.listing, panel.searched) = (Some(listing), search);
            }
            What::Listed(_, Err(stop)) | What::Read(Err(stop)) => panel.error = Some(stop),
            What::Read(Ok(issue)) => {
                panel.confirm = Some(Box::new(Confirm::new(issue, panel.backend)));
                self.set_focus(Focus::Agent(AgentFocus::Issue(IssueField::Ask)));
            }
        }
        self.request_redraw();
    }

    // ---- 点击和按键 ----

    /// 在卡片打开时按下鼠标，返回是否处理了：卡片是模态的，点外面关掉；写着要求时不关。
    pub(in crate::app::agent) fn click_issue_panel(&mut self, left: bool, x: f32, y: f32) -> bool {
        let Some(panel) = &mut self.overlays.issues else {
            return false;
        };
        if !left {
            return true;
        }
        let hit = (panel.hits.iter())
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone());
        let inside = panel.card.contains(x, y);
        let over_body = panel.body.contains(x, y);
        let all = [IssueField::Search, IssueField::Ask, IssueField::Branch];
        let field = all.into_iter().filter(|_| over_body).find(|&field| {
            (panel.field_mut(field)).is_some_and(|text| text.view.area.contains(x, y))
        });
        match (hit, field) {
            (Some(hit), _) => self.press_issue(hit),
            (None, Some(field)) => {
                self.set_focus(Focus::Agent(AgentFocus::Issue(field)));
                self.click_field(x, y);
                self.request_redraw();
            }
            (None, None) if !inside && !panel.holds() => self.close_issue_panel(),
            (None, None) => {}
        }
        true
    }

    /// 卡片打开时的按键，返回是否处理了。没有「按回车就开始」：要点按钮确认。
    pub(in crate::app::agent) fn issue_panel_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) -> bool {
        let Some(panel) = &mut self.overlays.issues else {
            return false;
        };
        let key = &event.logical_key;
        if *key == Key::Named(NamedKey::Escape) {
            match panel.confirm.is_some() {
                true => self.press_issue(IssueHit::Back),
                false => self.close_issue_panel(),
            }
            return true;
        }
        let Focus::Agent(AgentFocus::Issue(field)) = self.focus else {
            match key {
                Key::Named(NamedKey::ArrowDown) => _ = self.wheel_issue_panel(40.0),
                Key::Named(NamedKey::ArrowUp) => _ = self.wheel_issue_panel(-40.0),
                _ => {}
            }
            return true;
        };
        let shift = self.pointer.modifiers.shift_key();
        match key {
            Key::Named(NamedKey::Tab) => {
                let next = match field {
                    IssueField::Search => IssueField::Search,
                    IssueField::Ask => IssueField::Branch,
                    IssueField::Branch => IssueField::Ask,
                };
                self.set_focus(Focus::Agent(AgentFocus::Issue(next)));
            }
            Key::Named(NamedKey::Enter) => match field {
                IssueField::Search => self.press_issue(IssueHit::Find),
                IssueField::Ask => self.edit_field(|f| f.insert("\n")),
                IssueField::Branch => {}
            },
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown))
                if !cmd && field == IssueField::Ask =>
            {
                let down = *key == NamedKey::ArrowDown;
                if let Some(text) = panel.field_mut(field) {
                    text.move_vertical(down, shift);
                }
            }
            _ => self.on_key_field(event, base, cmd),
        }
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 在卡片上滚动，返回是否处理了；鼠标在放不下的要求上时滚动它。
    pub(in crate::app::agent) fn wheel_issue_panel(&mut self, dy: f32) -> bool {
        let (x, y) = self.mouse_position();
        let Some(panel) = &mut self.overlays.issues else {
            return false;
        };
        let ask = panel.confirm.as_mut().map(|confirm| &mut confirm.ask.view);
        if let Some(view) = ask.filter(|view| view.area.contains(x, y)) {
            let rows = view.rows.last().map_or(1, |last| last + 1) as f32 * view.line_height;
            let most = (rows - view.area.h).max(0.0);
            let next = (view.scroll + dy).clamp(0.0, most);
            if next != view.scroll {
                view.scroll = next;
                self.request_redraw();
                return true;
            }
        }
        panel.scroll = (panel.scroll + dy).clamp(0.0, panel.most);
        self.request_redraw();
        true
    }

    /// 鼠标在卡片上移动，返回是否处理了：按钮的悬停样式在绘制时看鼠标的位置。
    pub(in crate::app::agent) fn hover_issue_panel(&mut self) -> bool {
        if self.overlays.issues.is_none() {
            return false;
        }
        let (x, y) = self.mouse_position();
        if self.pointer.drag == Drag::Field
            && let Some(field) = self.focused_field()
        {
            let pos = field.view.position_at_point(x, y);
            field.set_caret(pos, true);
        }
        self.set_hover(Hover::None);
        self.request_redraw();
        true
    }

    fn press_issue(&mut self, hit: IssueHit) {
        let Some(panel) = &mut self.overlays.issues else {
            return;
        };
        let repo = panel.repo();
        match hit {
            IssueHit::Close => return self.close_issue_panel(),
            IssueHit::Repos => panel.choosing = !panel.choosing,
            IssueHit::Repo(at) => {
                let to = panel
                    .listing
                    .as_ref()
                    .and_then(|l| l.repos.get(at))
                    .cloned();
                panel.search.set_text("");
                self.list_issues(to, String::new());
            }
            IssueHit::Find => {
                let typed = panel.search.text().trim().to_owned();
                match issues::names_one(&typed) {
                    true => self.read_issue(repo, typed),
                    false => self.list_issues(repo, typed),
                }
            }
            IssueHit::Refresh => {
                let searched = panel.searched.clone();
                self.list_issues(repo, searched);
            }
            IssueHit::Open(number) => self.read_issue(repo, number.to_string()),
            IssueHit::Back => {
                panel.confirm = None;
                panel.scroll = 0.0;
                self.set_focus(Focus::Agent(AgentFocus::Issue(IssueField::Search)));
            }
            IssueHit::Web => {
                if let Some(url) = panel.confirm.as_ref().map(|c| c.issue.url()) {
                    self.open_pull_page(url);
                }
            }
            IssueHit::Agent(backend) => {
                if let Some(confirm) = &mut panel.confirm {
                    confirm.choose(backend);
                }
            }
            IssueHit::Start => return self.start_issue_task(),
        }
        self.request_redraw();
    }

    /// 用户看过内容、点了「建工作树并开始」：交给核心，建好的会话在本窗口显示。
    fn start_issue_task(&mut self) {
        let Some(panel) = &mut self.overlays.issues else {
            return;
        };
        let Some(confirm) = &mut panel.confirm else {
            return;
        };
        let ask = confirm.ask.text().trim().to_owned();
        let branch = match start::checked_branch(confirm.branch.text()) {
            _ if ask.is_empty() => Err(t!("agent-issue-no-ask").to_owned()),
            branch => branch.map_err(|stop| stop.text()),
        };
        match branch {
            Ok(branch) => {
                let order = Box::new(Order {
                    project: panel.project.clone(),
                    backend: confirm.backend,
                    ask,
                    branch,
                    issue: confirm.issue.clone(),
                });
                let action = TaskAction::StartIssue(order);
                self.link.shared.agents.borrow_mut().push_action(action);
                self.close_issue_panel();
            }
            Err(error) => {
                confirm.error = Some(error);
                self.request_redraw();
            }
        }
    }
}

#[cfg(test)]
mod tests;

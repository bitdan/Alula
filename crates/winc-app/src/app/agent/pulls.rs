//! 会话的「PR」卡片：从分支开 PR，看检查结果和评审意见，把它们交给会话的 Agent。绘制在
//! `crate::view::agent_pull_panel`。
//!
//! 从对话顶栏的图标、会话的右键菜单和悬停出来的 PR 卡片打开，盖在窗口上，是模态的。能不能开、推到
//! 哪里、怎么查都在 `alula_host::pulls`，都放到后台做，做完由 [`AgentEvent::Pull`] 送回来。推送、
//! 开 PR 和发给 Agent 都只在用户点了按钮以后做。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use alula_host::pulls::check::{Owner, Report};
use alula_host::pulls::handoff::{self, Addressee, Handoff};
use alula_host::pulls::open::{self, Order, Ready, Stop};
use alula_host::pulls::status::{self, Detail};
use alula_host::pulls::{GhError, Pull, PullLink, PullState};
use cpui_render::Rect;
use winc_i18n::t;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::chat::saved::Saved;
use super::tasks::{TaskAction, TaskRow};
use super::{AgentEvent, AgentFocus};
use crate::app::{App, Drag, Focus, Hover, NoticeKind, UserEvent};
use crate::field::TextField;

/// 表单里的输入框，按 `Tab` 的次序。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullField {
    /// 标题。
    Title,
    /// 说明。
    Body,
    /// 目标分支。
    Base,
}

impl PullField {
    pub(crate) const ALL: [Self; 3] = [Self::Title, Self::Body, Self::Base];
}

/// 卡片上能点的地方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PullHit {
    Close,
    /// 再看一遍能不能开，写好的字留着。
    Look,
    Draft,
    Write,
    StopWriting,
    /// 推送并开 PR。
    Create,
    /// 看会话开过的第几个 PR。
    Show(usize),
    Refresh,
    /// 在浏览器中打开检查、意见或 PR 的网页。
    Web(String),
    HandChecks,
    HandReviews,
    /// 从预览回到检查结果。
    Back,
    /// 把预览的内容发给 Agent。
    Send,
}

/// 卡片说的是哪段会话。
#[derive(Debug, Clone)]
pub(in crate::app::agent) struct Target {
    /// 开着的会话的编号。
    id: Option<u64>,
    owner: Owner,
    dir: std::path::PathBuf,
    /// 工作树任务从哪个分支建的。
    base: Option<String>,
}

/// 填标题和说明的一页。
#[derive(Debug)]
pub(crate) struct Form {
    pub ready: Ready,
    pub title: TextField,
    pub body: TextField,
    pub base: TextField,
    pub draft: bool,
    /// 正在推送和创建。
    pub creating: bool,
    /// Agent 正在写；设为真时让它停下。
    pub writing: Option<Arc<AtomicBool>>,
    /// 没做成的原因。
    pub error: Option<String>,
}

impl Form {
    fn new(ready: Ready, kept: Option<Order>) -> Self {
        let order = kept.unwrap_or_else(|| Order {
            title: ready.title.clone(),
            body: ready.body.clone(),
            base: ready.base.clone(),
            draft: false,
        });
        let mut form = Self {
            ready,
            title: TextField::default(),
            body: TextField::multiline(),
            base: TextField::default(),
            draft: order.draft,
            creating: false,
            writing: None,
            error: None,
        };
        form.set(&order.title, &order.body);
        put(&mut form.base, &order.base);
        form
    }

    fn set(&mut self, title: &str, body: &str) {
        put(&mut self.title, title);
        put(&mut self.body, body);
    }

    fn order(&self) -> Order {
        Order {
            title: self.title.text().to_owned(),
            body: self.body.text().to_owned(),
            base: self.base.text().to_owned(),
            draft: self.draft,
        }
    }

    pub(crate) fn field(&mut self, field: PullField) -> &mut TextField {
        match field {
            PullField::Title => &mut self.title,
            PullField::Body => &mut self.body,
            PullField::Base => &mut self.base,
        }
    }

    /// 正在做的事没做完，不能再改。
    pub(crate) fn busy(&self) -> bool {
        self.creating || self.writing.is_some()
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        if let Some(stop) = &self.writing {
            stop.store(true, Ordering::Release);
        }
    }
}

/// 换上文字，光标放在开头，不全选。
fn put(field: &mut TextField, text: &str) {
    field.set_text(text);
    field.set_caret(0, false);
}

/// 看检查结果的一页。
#[derive(Debug)]
pub(crate) struct Watching {
    pub link: PullLink,
    pub detail: Option<Detail>,
    pub error: Option<String>,
    /// 正在后台查。
    pub loading: bool,
    /// 上次查完的时刻。
    looked: Option<Instant>,
    /// 正在取失败的检查的日志。
    pub gathering: bool,
    /// 等用户确认的消息。
    pub preview: Option<Handoff>,
}

/// 卡片现在的一页。
#[derive(Debug)]
pub(crate) enum PullPage {
    /// 正在看能不能开。
    Looking,
    /// 不能开。
    Stopped(Stop),
    Form(Box<Form>),
    Watching(Box<Watching>),
}

/// 开着的卡片。
#[derive(Debug)]
pub(crate) struct PullPanel {
    /// 是哪一张：后台送回来的结果可能是上一张的。
    id: u64,
    target: Target,
    /// 打开以前的焦点，关掉时还回去。
    before: Focus,
    /// 会话开过的 PR，最早的在前。
    pub pulls: Vec<Pull>,
    pub page: PullPage,
    /// 再看一遍时留着的字。
    kept: Option<Order>,
    /// 上一帧画出的能点的地方。
    pub hits: Vec<(Rect, PullHit)>,
    /// 上一帧卡片和能滚动的正文的位置。
    pub card: Rect,
    pub body: Rect,
    /// 正文滚动了多少，和最多能滚动多少。
    pub scroll: f32,
    pub most: f32,
}

impl PullPanel {
    pub(in crate::app::agent) fn field_mut(&mut self, field: PullField) -> Option<&mut TextField> {
        match &mut self.page {
            PullPage::Form(form) => Some(form.field(field)),
            _ => None,
        }
    }

    /// 打开以前的焦点。
    pub(in crate::app::agent) fn before(&self) -> Focus {
        self.before
    }

    fn form(&mut self) -> Option<&mut Form> {
        match &mut self.page {
            PullPage::Form(form) => Some(form),
            _ => None,
        }
    }

    fn watching(&mut self) -> Option<&mut Watching> {
        match &mut self.page {
            PullPage::Watching(watching) => Some(watching),
            _ => None,
        }
    }

    fn turn_to(&mut self, page: PullPage) {
        self.page = page;
        self.scroll = 0.0;
    }

    /// 有写到一半的字，或者正在推送：碰一下外面不能关。
    fn holds(&self) -> bool {
        matches!(self.page, PullPage::Form(_))
    }
}

/// 后台做完了。
#[derive(Debug)]
pub struct PullAnswer {
    panel: u64,
    owner: Owner,
    what: What,
}

#[derive(Debug)]
enum What {
    Looked(Result<Ready, Stop>),
    Created(Result<Pull, Stop>),
    Detail(PullLink, Result<Detail, GhError>),
    Gathered(Result<Handoff, GhError>),
    Written(Result<(String, String), String>),
}

/// 菜单里的一项：没有开着的 PR 时是「开 PR」。
pub(in crate::app::agent) fn entry_label(pulls: &[Pull]) -> &'static str {
    match pulls.is_empty() {
        true => t!("agent-pull-new"),
        false => t!("agent-pull-look"),
    }
}

/// 先看哪一个：还开着的最新的，都关掉了时为 `None`。还没查到状态的当作开着。
fn current(pulls: &[Pull]) -> Option<&Pull> {
    (pulls.iter().rev()).find(|p| !matches!(p.state(), Some(PullState::Merged | PullState::Closed)))
}

impl App {
    /// 本窗口正在看的会话能打开卡片时是它。追问、执行者和还没有编号的不能。
    pub(in crate::app::agent) fn chat_pull_target(&self) -> Option<Target> {
        let chat = &self.agent.chat;
        if chat.side || chat.links.worker.is_some() || chat.prep.is_some() {
            return None;
        }
        Some(Target {
            id: Some(chat.id),
            owner: chat.record_key()?,
            dir: chat.dir.clone(),
            base: chat.task.as_ref().map(|t| t.base.clone()),
        })
    }

    /// 本窗口正在看的会话开过的 PR；不能打开卡片时为 `None`。
    pub(crate) fn chat_pulls(&self) -> Option<&[Pull]> {
        let (backend, id) = self.chat_pull_target()?.owner;
        let records = &self.agent.tasks.records.list;
        let record = (records.iter()).find(|r| r.backend == backend && r.session == id);
        Some(record.map_or(&[], |r| &r.pulls))
    }

    pub(in crate::app::agent) fn open_chat_pulls(&mut self) {
        if let Some(target) = self.chat_pull_target() {
            self.open_pull_panel(target);
        }
    }

    /// 打开会话列表里开着的一段的卡片。
    pub(in crate::app::agent) fn open_row_pulls(&mut self, row: &TaskRow) {
        let Some(session) = row.session.clone().filter(|_| row.worker.is_none()) else {
            return;
        };
        self.open_pull_panel(Target {
            id: Some(row.id),
            owner: (row.backend, session),
            dir: row.dir.clone(),
            base: row.base.clone(),
        });
    }

    /// 打开只有记录的会话的卡片。
    pub(in crate::app::agent) fn open_record_pulls(&mut self, record: &super::chat::Record) {
        self.open_pull_panel(Target {
            id: None,
            owner: (record.backend, record.session.clone()),
            dir: record.dir.clone().into(),
            base: record.task.as_ref().map(|t| t.base.clone()),
        });
    }

    fn open_pull_panel(&mut self, target: Target) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (backend, id) = &target.owner;
        let record = (Saved::load().sessions.into_iter())
            .find(|r| r.backend == *backend && r.session == *id);
        let pulls = record.map(|r| r.pulls).unwrap_or_default();
        let shown = current(&pulls).map(|p| p.link.clone());
        self.agent.tasks.pull_card = None;
        self.overlays.pulls = Some(PullPanel {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            target,
            before: self.focus,
            pulls,
            page: PullPage::Looking,
            kept: None,
            hits: Vec::new(),
            card: Rect::default(),
            body: Rect::default(),
            scroll: 0.0,
            most: 0.0,
        });
        match shown {
            Some(link) => self.watch_pull(link),
            None => self.look_for_pull(),
        }
        self.request_redraw();
    }

    /// 关掉卡片，焦点还回去。正在推送的照样做完，结果用提示告诉用户。
    fn close_pull_panel(&mut self) {
        let Some(panel) = self.overlays.pulls.take() else {
            return;
        };
        self.ime.field_preedit.clear();
        self.set_focus(panel.before);
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    // ---- 后台 ----

    /// 在后台做 `job`，结果送回这张卡片。
    fn pull_job(&self, job: impl FnOnce(&alula_host::Tools) -> What + Send + 'static) {
        let Some(panel) = &self.overlays.pulls else {
            return;
        };
        // 测试里没有事件循环，不会真的运行 `gh`。
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let (panel, owner) = (panel.id, panel.target.owner.clone());
        let tools = self.agent_settings().tools;
        winc_editor::background::spawn_blocking(move || {
            let what = job(&tools);
            let answer = Box::new(PullAnswer { panel, owner, what });
            let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Pull(answer)));
        });
    }

    /// 看分支能不能开 PR。
    fn look_for_pull(&mut self) {
        let Some(panel) = &mut self.overlays.pulls else {
            return;
        };
        panel.turn_to(PullPage::Looking);
        let (dir, base) = (panel.target.dir.clone(), panel.target.base.clone());
        self.pull_job(move |tools| What::Looked(open::look(tools, &dir, base.as_deref())));
    }

    /// 看 `link` 的检查结果。
    fn watch_pull(&mut self, link: PullLink) {
        let Some(panel) = &mut self.overlays.pulls else {
            return;
        };
        panel.turn_to(PullPage::Watching(Box::new(Watching {
            link,
            detail: None,
            error: None,
            loading: false,
            looked: None,
            gathering: false,
            preview: None,
        })));
        self.refresh_pull();
    }

    fn refresh_pull(&mut self) {
        let Some(watching) = self.overlays.pulls.as_mut().and_then(PullPanel::watching) else {
            return;
        };
        if std::mem::replace(&mut watching.loading, true) {
            return;
        }
        let link = watching.link.clone();
        self.pull_job(move |tools| {
            let detail = status::look(tools, &link);
            What::Detail(link, detail)
        });
    }

    /// 每帧画卡片之前：到时间了再查一次。窗口不在前台时不查，回到前台会重画，那时再看。
    pub(crate) fn settle_pull_panel(&mut self) {
        // 顶栏图标的颜色从记录里来，列表没显示时也要跟上。没变过时不重新读。
        if self.agent_chat_shown() {
            self.agent.tasks.records.refresh_list();
        }
        if !self.window.focused {
            return;
        }
        let Some(watching) = self.overlays.pulls.as_mut().and_then(PullPanel::watching) else {
            return;
        };
        // 出错后等用户点「重试」；看着预览时不换掉下面的内容。
        if watching.loading || watching.error.is_some() || watching.preview.is_some() {
            return;
        }
        let wait = watching.detail.as_ref().and_then(Detail::again);
        let Some(at) = watching.looked.zip(wait).map(|(last, wait)| last + wait) else {
            return;
        };
        if Instant::now() >= at {
            self.refresh_pull();
        } else {
            let next = &mut self.agent.elapsed_at;
            *next = Some(next.map_or(at, |old| old.min(at)));
        }
    }

    /// 后台做完了。
    pub(in crate::app::agent) fn pull_answered(&mut self, answer: PullAnswer) {
        let PullAnswer { panel, owner, what } = answer;
        let mine = (self.overlays.pulls.as_ref()).is_some_and(|p| p.id == panel);
        match what {
            // 开成了：卡片关掉了也要记下、告诉用户。
            What::Created(Ok(pull)) => {
                let number = pull.link.number().to_string();
                self.notify(
                    NoticeKind::Done,
                    t!("agent-pull-panel-created", number = number),
                );
                self.found_pull(owner, pull, mine);
            }
            What::Looked(Err(Stop::Exists(pull))) | What::Created(Err(Stop::Exists(pull))) => {
                self.found_pull(owner, *pull, mine);
            }
            What::Created(Err(stop)) if !mine => self.notify(NoticeKind::Error, stop.text()),
            _ if !mine => return,
            What::Created(Err(stop)) => {
                if let Some(form) = self.overlays.pulls.as_mut().and_then(PullPanel::form) {
                    form.creating = false;
                    form.error = Some(stop.text());
                }
            }
            What::Looked(looked) => {
                let Some(panel) = &mut self.overlays.pulls else {
                    return;
                };
                match looked {
                    Ok(ready) => {
                        let form = Form::new(ready, panel.kept.take());
                        panel.turn_to(PullPage::Form(Box::new(form)));
                        self.set_focus(Focus::Agent(AgentFocus::Pull(PullField::Title)));
                    }
                    Err(stop) => panel.turn_to(PullPage::Stopped(stop)),
                }
            }
            What::Detail(link, detail) => self.pull_looked(owner, &link, detail),
            What::Gathered(gathered) => {
                let Some(watching) = self.overlays.pulls.as_mut().and_then(PullPanel::watching)
                else {
                    return;
                };
                watching.gathering = false;
                match gathered {
                    Ok(handoff) => self.preview_handoff(handoff),
                    Err(error) => watching.error = Some(error.text()),
                }
            }
            What::Written(written) => {
                let Some(form) = self.overlays.pulls.as_mut().and_then(PullPanel::form) else {
                    return;
                };
                // 点了停止：不管写没写出来都不要。
                let stopped = form
                    .writing
                    .take()
                    .is_none_or(|s| s.load(Ordering::Acquire));
                match written {
                    _ if stopped => {}
                    Ok((title, body)) => form.set(&title, &body),
                    Err(error) => form.error = Some(error),
                }
            }
        }
        self.request_redraw();
    }

    /// 会话有了 `pull`：记下，卡片还开着时接着看它的检查。
    fn found_pull(&mut self, owner: Owner, pull: Pull, mine: bool) {
        Report::of(owner, pull.clone()).save();
        if !mine {
            return;
        }
        let link = pull.link.clone();
        if let Some(panel) = &mut self.overlays.pulls {
            panel.pulls.retain(|p| p.link != link);
            panel.pulls.push(pull);
        }
        self.settle_agent_focus();
        self.watch_pull(link);
    }

    fn pull_looked(&mut self, owner: Owner, link: &PullLink, detail: Result<Detail, GhError>) {
        let Some(panel) = &mut self.overlays.pulls else {
            return;
        };
        if let Ok(detail) = &detail {
            for pull in panel.pulls.iter_mut().filter(|p| p.link == *link) {
                pull.info.clone_from(&detail.pull.info);
            }
            // 列表里的标题和状态跟着更新。
            Report::of(owner, detail.pull.clone()).save();
        }
        // 已经换成看另一个了。
        let Some(watching) = panel.watching().filter(|w| w.link == *link) else {
            return;
        };
        watching.loading = false;
        watching.looked = Some(Instant::now());
        match detail {
            Ok(detail) => (watching.detail, watching.error) = (Some(detail), None),
            Err(error) => watching.error = Some(error.text()),
        }
    }

    fn preview_handoff(&mut self, handoff: Handoff) {
        if let Some(panel) = &mut self.overlays.pulls {
            panel.scroll = 0.0;
            if let Some(watching) = panel.watching() {
                watching.preview = Some(handoff);
            }
        }
    }

    // ---- 点击和按键 ----

    /// 在卡片打开时按下鼠标，返回是否处理了：卡片是模态的，点外面关掉；写着字时不关。
    pub(in crate::app::agent) fn click_pull_panel(&mut self, left: bool, x: f32, y: f32) -> bool {
        let Some(panel) = &mut self.overlays.pulls else {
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
        let field = panel.form().filter(|form| over_body && !form.busy());
        let field = field.and_then(|form| {
            (PullField::ALL.into_iter()).find(|f| form.field(*f).view.area.contains(x, y))
        });
        match (hit, field) {
            (Some(hit), _) => self.press_pull(hit),
            (None, Some(field)) => {
                self.set_focus(Focus::Agent(AgentFocus::Pull(field)));
                self.click_field(x, y);
                self.request_redraw();
            }
            (None, None) if !inside && !panel.holds() => self.close_pull_panel(),
            (None, None) => {}
        }
        true
    }

    /// 卡片打开时的按键，返回是否处理了。没有「按回车就开 PR」：推送要点按钮确认。
    pub(in crate::app::agent) fn pull_panel_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) -> bool {
        let Some(panel) = &mut self.overlays.pulls else {
            return false;
        };
        let key = &event.logical_key;
        if *key == Key::Named(NamedKey::Escape) {
            match panel.watching().is_some_and(|w| w.preview.is_some()) {
                true => self.press_pull(PullHit::Back),
                false => self.close_pull_panel(),
            }
            return true;
        }
        let busy = panel.form().is_none_or(|form| form.busy());
        let field = match self.focus {
            Focus::Agent(AgentFocus::Pull(field)) if !busy => field,
            _ => {
                match key {
                    Key::Named(NamedKey::ArrowDown) => _ = self.wheel_pull_panel(40.0),
                    Key::Named(NamedKey::ArrowUp) => _ = self.wheel_pull_panel(-40.0),
                    _ => {}
                }
                return true;
            }
        };
        let shift = self.pointer.modifiers.shift_key();
        match key {
            Key::Named(NamedKey::Tab) => {
                let all = PullField::ALL;
                let step = if shift { all.len() - 1 } else { 1 };
                let next = all[(field as usize + step) % all.len()];
                self.set_focus(Focus::Agent(AgentFocus::Pull(next)));
            }
            Key::Named(NamedKey::Enter) => {
                if field == PullField::Body {
                    self.edit_field(|f| f.insert("\n"));
                }
            }
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown))
                if !cmd && field == PullField::Body =>
            {
                let down = *key == NamedKey::ArrowDown;
                if let Some(form) = panel.form() {
                    form.body.move_vertical(down, shift);
                }
            }
            _ => self.on_key_field(event, base, cmd),
        }
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 在卡片上滚动，返回是否处理了；鼠标在放不下的说明上时滚动它。
    pub(in crate::app::agent) fn wheel_pull_panel(&mut self, dy: f32) -> bool {
        let (x, y) = self.mouse_position();
        let Some(panel) = &mut self.overlays.pulls else {
            return false;
        };
        let body = panel.form().map(|form| &mut form.body.view);
        if let Some(view) = body.filter(|view| view.area.contains(x, y)) {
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
    pub(in crate::app::agent) fn hover_pull_panel(&mut self) -> bool {
        if self.overlays.pulls.is_none() {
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

    fn press_pull(&mut self, hit: PullHit) {
        let Some(panel) = &mut self.overlays.pulls else {
            return;
        };
        match hit {
            PullHit::Close => return self.close_pull_panel(),
            PullHit::Look => {
                panel.kept = panel.form().map(|form| form.order());
                self.look_for_pull();
                self.settle_agent_focus();
            }
            PullHit::Draft => {
                if let Some(form) = panel.form() {
                    form.draft = !form.draft;
                }
            }
            PullHit::Write => self.write_pull(),
            PullHit::StopWriting => {
                if let Some(stop) = panel.form().and_then(|form| form.writing.take()) {
                    stop.store(true, Ordering::Release);
                }
            }
            PullHit::Create => self.create_pull(),
            PullHit::Show(at) => {
                if let Some(link) = panel.pulls.get(at).map(|p| p.link.clone()) {
                    self.watch_pull(link);
                }
            }
            PullHit::Refresh => self.refresh_pull(),
            PullHit::Web(url) => self.open_pull_page(url),
            PullHit::HandChecks => {
                let Some(watching) = panel.watching() else {
                    return;
                };
                let Some(detail) = watching.detail.clone() else {
                    return;
                };
                if !std::mem::replace(&mut watching.gathering, true) {
                    self.pull_job(move |tools| What::Gathered(handoff::checks(tools, &detail)));
                }
            }
            PullHit::HandReviews => {
                let detail = panel.watching().and_then(|w| w.detail.as_ref());
                if let Some(handoff) = detail.and_then(handoff::opinions) {
                    self.preview_handoff(handoff);
                }
            }
            PullHit::Back => {
                panel.scroll = 0.0;
                if let Some(watching) = panel.watching() {
                    watching.preview = None;
                }
            }
            PullHit::Send => {
                let handoff = panel.watching().and_then(|w| w.preview.take());
                if let Some(handoff) = handoff {
                    let to = Addressee {
                        id: panel.target.id,
                        record: Some(panel.target.owner.clone()),
                    };
                    let handoff = Box::new(handoff);
                    let action = TaskAction::HandOver { to, handoff };
                    self.link.shared.agents.borrow_mut().push_action(action);
                    return self.close_pull_panel();
                }
            }
        }
        self.request_redraw();
    }

    /// 用户点了「推送并开 PR」：推送的是他看过的提交，内容是现在输入框里的。
    fn create_pull(&mut self) {
        let Some(form) = self.overlays.pulls.as_mut().and_then(PullPanel::form) else {
            return;
        };
        if form.busy() {
            return;
        }
        (form.creating, form.error) = (true, None);
        let (ready, order) = (form.ready.clone(), form.order());
        self.pull_job(move |tools| What::Created(open::create(tools, &ready, &order)));
    }

    /// 让面板里选的 Agent 写标题和说明。
    fn write_pull(&mut self) {
        let agent = self.agent_one_shot();
        let Some(form) = self.overlays.pulls.as_mut().and_then(PullPanel::form) else {
            return;
        };
        if form.busy() {
            return;
        }
        let Some(agent) = agent else {
            form.error = Some(t!("git-generate-agent-off").to_owned());
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        (form.writing, form.error) = (Some(Arc::clone(&stop)), None);
        let ready = form.ready.clone();
        let language = winc_i18n::external_native_name().unwrap_or_else(|| {
            match winc_i18n::locale() {
                winc_i18n::Locale::ZhCn => "Simplified Chinese",
                winc_i18n::Locale::EnUs => "English",
            }
            .to_owned()
        });
        self.pull_job(move |tools| {
            let stopped = || stop.load(Ordering::Acquire);
            What::Written(open::write(tools, &agent, &ready, &language, stopped))
        });
    }
}

#[cfg(test)]
mod tests;

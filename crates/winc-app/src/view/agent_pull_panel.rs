//! 绘制会话的「PR」卡片（状态和动作见 `crate::app::agent::pulls`）。
//!
//! 上面是标题，下面是按钮，都不动；中间的正文先从上到下排一遍，知道有多高以后再画，放不下时滚动。

use alula_host::pulls::handoff::{clean, place};
use alula_host::pulls::status::{Check, CheckState, Detail, Opinion, Verdict};
use alula_host::pulls::{Pull, PullLink, PullState};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::agent_pulls::{color, label};
use super::fields::{AREA_LINE, draw_area_field, draw_form_field, wrap_area_field};
use super::*;
use crate::app::agent::AgentFocus;
use crate::app::agent::pulls::{Form, PullField, PullHit, PullPage, PullPanel, Watching};
use crate::app::{App, Focus};

/// 卡片的宽度，窗口窄时跟着变窄。
const WIDTH: f32 = 600.0;
/// 卡片到窗口边缘至少留这么多。
const MARGIN: f32 = 16.0;
const PAD: f32 = 20.0;
const HEADER: f32 = 44.0;
/// 底下一排按钮的高度，放不下时再加一排。
const FOOTER: f32 = 48.0;
const LINE: f32 = 20.0;
const BUTTON: f32 = 28.0;
/// 单行输入框的高度。
const FIELD: f32 = 28.0;
/// 说明的输入框显示几行：最少、最多。
const BODY_ROWS: (f32, f32) = (6.0, 12.0);
/// 最多列几个提交。
const COMMITS: usize = 6;
/// 一条意见在列表里最多显示几行，全文在预览和网页里。
const OPINION_LINES: usize = 5;

/// 排好的一样东西，位置从正文的左上角算起。
enum Item {
    Text(Rect, String, Color, bool),
    Button(Rect, String, bool, PullHit),
    /// 点了打开网页的一行：左边是圆点，右边是状态。
    Row(Rect, Color, String, &'static str, Option<PullHit>),
    /// 第几个 PR：选中没有。
    Tab(Rect, String, Color, bool, PullHit),
    Check(Rect, bool),
    Field(Rect, PullField),
    Rule(Rect),
}

/// 从上往下排。
struct Column<'a, 'f> {
    app: &'a App,
    frame: &'a mut Frame<'f>,
    items: Vec<Item>,
    x: f32,
    w: f32,
    y: f32,
}

impl Column<'_, '_> {
    /// 一段折行的文字，最多 `most` 行。
    fn lines(&mut self, text: &str, color: Color, small: bool, most: usize) {
        let size = match small {
            true => self.app.fonts.ui_small,
            false => self.app.fonts.ui,
        };
        // 折行把换行当成空格，先分好行；空行也占一行。
        let mut lines = Vec::new();
        for line in text.lines() {
            match line.trim().is_empty() {
                true => lines.push(""),
                false => lines.extend(git::log::wrap(self.frame, size, line, self.w)),
            }
        }
        let cut = lines.len() > most;
        for (at, line) in lines.into_iter().take(most).enumerate() {
            let rect = Rect::new(self.x, self.y, self.w, LINE);
            let mut line = line.trim_end().to_owned();
            if cut && at + 1 == most {
                line.push_str(" …");
            }
            (self.items).push(Item::Text(rect, line, color, small));
            self.y += LINE;
        }
    }

    fn text(&mut self, text: &str, color: Color, small: bool) {
        self.lines(text, color, small, usize::MAX);
    }

    fn gap(&mut self, h: f32) {
        self.y += h;
    }

    fn rule(&mut self) {
        self.gap(12.0);
        (self.items).push(Item::Rule(Rect::new(self.x, self.y, self.w, 1.0)));
        self.gap(12.0);
    }

    fn field(&mut self, title: &str, field: PullField, h: f32) {
        let muted = self.app.palette.text_muted;
        self.text(title, muted, true);
        self.gap(2.0);
        let rect = Rect::new(self.x, self.y, self.w, h);
        self.items.push(Item::Field(rect, field));
        self.y += h;
        self.gap(10.0);
    }
}

/// 底下的一个按钮。
type Action = (&'static str, ButtonRole, bool, PullHit);

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.settle_pull_panel();
    let Some(mut panel) = app.overlays.pulls.take() else {
        return;
    };
    let window = app.layout.window;
    let w = WIDTH.min(window.w - 2.0 * MARGIN).max(0.0);
    let mut column = Column {
        app,
        frame,
        items: Vec::new(),
        x: PAD,
        w: (w - 2.0 * PAD).max(0.0),
        y: 0.0,
    };
    let title = content(&mut column, &mut panel);
    column.gap(8.0);
    let (items, height) = (column.items, column.y);
    let actions = actions(&panel);
    let (buttons, footer) = lay_out(app, frame, actions, w);

    let room = (window.h - 2.0 * MARGIN - HEADER - footer).max(0.0);
    let body_h = height.min(room);
    panel.most = (height - body_h).max(0.0);
    panel.scroll = panel.scroll.min(panel.most);
    let x = window.x + ((window.w - w) / 2.0).round();
    let y = window.y + ((window.h - HEADER - body_h - footer) / 2.0).round();
    let card = Rect::new(x, y, w, HEADER + body_h + footer);
    let body = Rect::new(x, y + HEADER, w, body_h);
    (panel.card, panel.body) = (card, body);
    panel.hits.clear();

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let covered = frame.covered(card, RADIUS_CARD);
    frame.rect_except(window, 0.0, p.scrim, covered);
    draw_card_frame(frame, p, card, RADIUS_CARD);
    frame.rounded(card, RADIUS_CARD, p.editor_bg);
    let header = Rect::new(x, y, w, HEADER);
    ui_text(frame, app, x + PAD, header, title, p.text, card);
    let (mx, my) = app.mouse_position();
    let close = Rect::new(card.right() - 36.0, y + 10.0, 24.0, 24.0);
    draw_button(frame, p, close, card, close.contains(mx, my), false);
    icons::close(frame, center(close), 7.0, p.text_muted, close);
    panel.hits.push((close, PullHit::Close));

    let offset = (body.x, body.y - panel.scroll);
    let mut caret = None;
    let mut hits = std::mem::take(&mut panel.hits);
    frame.within(body, |frame| {
        for item in items {
            match item {
                Item::Field(rect, field) => {
                    let rect = shift(rect, offset);
                    caret = caret.or(draw_field(app, frame, &mut panel, rect, field));
                }
                item => draw_item(app, frame, item, offset, body, &mut hits),
            }
        }
    });
    if caret.is_some() {
        app.ime.cursor = caret;
    }
    if panel.most > 0.0 {
        let h = (body.h * body.h / height).max(24.0);
        let top = body.y + (body.h - h) * panel.scroll / panel.most;
        let thumb = Rect::new(body.right() - 6.0, top, 3.0, h);
        frame.rounded(thumb, 1.5, p.text_dim.alpha(0.5));
    }
    for (rect, (label, role, on, hit)) in buttons {
        let rect = shift(rect, (x, body.bottom()));
        draw_action_button(app, frame, rect, label, role, on, rect.contains(mx, my));
        if on {
            hits.push((rect, hit));
        }
    }
    // 滚出去的点不到。
    hits.retain(|(rect, _)| rect.w > 0.0 && rect.h > 0.0);
    panel.hits = hits;
    app.overlays.pulls = Some(panel);
}

fn shift(rect: Rect, (dx, dy): (f32, f32)) -> Rect {
    Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h)
}

/// 排底下的按钮：靠右，第一个在最右边，放不下时往下换一排。返回各自的位置和一共多高。
fn lay_out(
    app: &App,
    frame: &mut Frame<'_>,
    actions: Vec<Action>,
    w: f32,
) -> (Vec<(Rect, Action)>, f32) {
    if actions.is_empty() {
        return (Vec::new(), PAD);
    }
    let font = Font::ui(app.fonts.ui);
    let (mut right, mut y) = (w - PAD, 8.0);
    let mut buttons = Vec::new();
    for action in actions {
        let width = (frame.measure(font, action.0) + 24.0)
            .ceil()
            .min(w - 2.0 * PAD);
        if right < w - PAD && right - width < PAD {
            (right, y) = (w - PAD, y + BUTTON + 6.0);
        }
        buttons.push((Rect::new(right - width, y, width, BUTTON), action));
        right -= width + 8.0;
    }
    (buttons, y - 8.0 + FOOTER)
}

/// 底下的按钮，主要的在前。
fn actions(panel: &PullPanel) -> Vec<Action> {
    use ButtonRole::{Normal, Primary};
    let close = |label| (label, Normal, true, PullHit::Close);
    match &panel.page {
        PullPage::Looking => vec![close(t!("agent-pull-panel-cancel"))],
        PullPage::Stopped(_) => vec![
            (t!("agent-pull-panel-retry"), Primary, true, PullHit::Look),
            close(t!("agent-pull-panel-close")),
        ],
        PullPage::Form(form) => {
            let create = match form.creating {
                true => t!("agent-pull-panel-creating"),
                false => t!("agent-pull-panel-create"),
            };
            let ready = !form.busy() && !form.title.text().trim().is_empty();
            let mut actions = vec![(create, Primary, ready, PullHit::Create)];
            if form.error.is_some() {
                let retry = t!("agent-pull-panel-retry");
                actions.push((retry, Normal, !form.busy(), PullHit::Look));
            }
            actions.push(close(t!("agent-pull-panel-cancel")));
            actions
        }
        PullPage::Watching(watching) if watching.preview.is_some() => vec![
            (t!("agent-pull-panel-send"), Primary, true, PullHit::Send),
            (t!("agent-pull-panel-back"), Normal, true, PullHit::Back),
        ],
        PullPage::Watching(watching) => watching_actions(watching),
    }
}

fn watching_actions(watching: &Watching) -> Vec<Action> {
    use ButtonRole::{Normal, Primary};
    let mut actions = Vec::new();
    if let Some(detail) = &watching.detail {
        let failed = detail.checks_in(CheckState::Failed).next().is_some();
        if failed {
            let label = match watching.gathering {
                true => t!("agent-pull-panel-gathering"),
                false => t!("agent-pull-panel-hand-checks"),
            };
            actions.push((label, Primary, !watching.gathering, PullHit::HandChecks));
        }
        if detail.opinions.iter().any(Opinion::asks) {
            let role = if failed { Normal } else { Primary };
            let label = t!("agent-pull-panel-hand-reviews");
            actions.push((label, role, !watching.gathering, PullHit::HandReviews));
        }
        let ended = [Some(PullState::Merged), Some(PullState::Closed)];
        if ended.contains(&detail.pull.state()) {
            actions.push((t!("agent-pull-new"), Normal, true, PullHit::Look));
        }
    }
    let refresh = match (watching.loading, &watching.error) {
        (true, _) => t!("agent-pull-panel-refreshing"),
        (false, Some(_)) => t!("agent-pull-panel-retry"),
        (false, None) => t!("agent-pull-panel-refresh"),
    };
    actions.push((refresh, Normal, !watching.loading, PullHit::Refresh));
    let web = PullHit::Web(watching.link.url());
    actions.push((t!("agent-pull-panel-web"), Normal, true, web));
    actions
}

/// 排正文，返回卡片的标题。
fn content(column: &mut Column<'_, '_>, panel: &mut PullPanel) -> &'static str {
    let p = std::sync::Arc::clone(&column.app.palette);
    match &mut panel.page {
        PullPage::Looking => {
            column.text(t!("agent-pull-panel-looking"), p.text_muted, false);
            t!("agent-pull-panel-new")
        }
        PullPage::Stopped(stop) => {
            column.text(&stop.text(), p.warning, false);
            t!("agent-pull-panel-new")
        }
        PullPage::Form(form) => {
            fill_in(column, form);
            t!("agent-pull-panel-new")
        }
        PullPage::Watching(watching) => match &watching.preview {
            Some(handoff) => {
                column.text(t!("agent-pull-panel-preview-note"), p.warning, true);
                column.gap(8.0);
                column.text(&handoff.text, p.text, true);
                t!("agent-pull-panel-preview")
            }
            None => {
                watch(column, watching, &panel.pulls);
                "PR"
            }
        },
    }
}

/// 开 PR 的表单。
fn fill_in(column: &mut Column<'_, '_>, form: &mut Form) {
    let p = std::sync::Arc::clone(&column.app.palette);
    let ready = &form.ready;
    let place = t!(
        "agent-pull-panel-where",
        repo = ready.repo.as_str(),
        branch = ready.branch.as_str(),
        remote = ready.remote.as_str()
    );
    column.text(&place, p.text, false);
    let count = match ready.total {
        Some(count) => t!(
            "agent-pull-panel-commits",
            base = ready.base.as_str(),
            count = count
        ),
        None => t!(
            "agent-pull-panel-commits-unknown",
            base = ready.base.as_str()
        ),
    };
    column.text(&count, p.text_muted, true);
    // 最新的在前。
    for subject in ready.commits.iter().rev().take(COMMITS) {
        column.lines(&format!("· {}", clean(subject)), p.text_dim, true, 1);
    }
    let hidden = ready.commits.len().saturating_sub(COMMITS);
    if hidden > 0 {
        let more = t!("agent-pull-panel-commits-more", count = hidden);
        column.text(&more, p.text_dim, true);
    }
    if ready.dirty > 0 {
        column.gap(6.0);
        let dirty = t!("agent-pull-panel-dirty", count = ready.dirty);
        column.text(&dirty, p.warning, true);
    }
    column.gap(12.0);
    column.field(t!("agent-pull-panel-title"), PullField::Title, FIELD);
    let focused = column.app.focus == Focus::Agent(AgentFocus::Pull(PullField::Body));
    let text_w = (column.w - 16.0).max(0.0);
    let wrap = wrap_area_field(column.app, column.frame, text_w, &mut form.body, focused);
    let rows = (wrap.lines() as f32).clamp(BODY_ROWS.0, BODY_ROWS.1);
    let body = t!("agent-pull-panel-body");
    column.field(body, PullField::Body, rows * AREA_LINE + 8.0);

    let (label, hit) = match form.writing.is_some() {
        true => (t!("agent-pull-panel-write-stop"), PullHit::StopWriting),
        false => (t!("agent-pull-panel-write"), PullHit::Write),
    };
    let font = Font::ui(column.app.fonts.ui);
    let w = (column.frame.measure(font, label) + 24.0)
        .ceil()
        .min(column.w);
    let rect = Rect::new(column.x, column.y, w, BUTTON);
    let on = !form.creating;
    (column.items).push(Item::Button(rect, label.to_owned(), on, hit));
    if form.writing.is_some() {
        let left = column.x + w + 10.0;
        let rect = Rect::new(left, column.y, (column.w - w - 10.0).max(0.0), BUTTON);
        let writing = t!("agent-pull-panel-writing").to_owned();
        (column.items).push(Item::Text(rect, writing, p.text_muted, true));
    }
    column.gap(BUTTON + 12.0);
    column.field(t!("agent-pull-panel-base"), PullField::Base, FIELD);
    let rect = Rect::new(column.x, column.y, column.w, LINE);
    column.items.push(Item::Check(rect, form.draft));
    column.gap(LINE);
    if let Some(error) = &form.error {
        column.gap(12.0);
        column.text(error, p.error, false);
    }
}

/// 检查结果和评审意见。
fn watch(column: &mut Column<'_, '_>, watching: &Watching, pulls: &[Pull]) {
    let p = std::sync::Arc::clone(&column.app.palette);
    if pulls.len() > 1 {
        tabs(column, &watching.link, pulls);
    }
    let known = pulls.iter().find(|pull| pull.link == watching.link);
    let pull = watching.detail.as_ref().map(|d| &d.pull).or(known);
    if let Some(info) = pull.and_then(|pull| pull.info.as_ref()) {
        column.lines(&clean(&info.title), p.text, false, 2);
        let state = label(info.state);
        let place = format!(
            "{state} · {}#{}",
            watching.link.repo(),
            watching.link.number()
        );
        column.text(&place, color(&p, Some(info.state)), true);
    } else {
        let place = format!("{}#{}", watching.link.repo(), watching.link.number());
        column.text(&place, p.text, false);
    }
    if let Some(error) = &watching.error {
        column.gap(8.0);
        column.text(error, p.error, false);
    }
    let Some(detail) = &watching.detail else {
        if watching.loading {
            column.gap(8.0);
            column.text(t!("agent-pull-panel-loading"), p.text_muted, false);
        }
        return;
    };
    column.rule();
    column.text(t!("agent-pull-panel-checks"), p.text_muted, true);
    column.gap(4.0);
    if detail.checks.is_empty() {
        column.text(t!("agent-pull-panel-no-checks"), p.text_dim, true);
    }
    for check in &detail.checks {
        let (state, ink) = check_look(&p, check);
        let rect = Rect::new(column.x - 6.0, column.y, column.w + 12.0, 24.0);
        let hit = check.url.clone().map(PullHit::Web);
        let name = clean(&check.label());
        column.items.push(Item::Row(rect, ink, name, state, hit));
        column.gap(24.0);
    }
    column.rule();
    opinions(column, detail);
}

fn check_look(p: &Palette, check: &Check) -> (&'static str, Color) {
    match check.state {
        CheckState::Failed => (t!("agent-pull-check-failed"), p.error),
        CheckState::Running => (t!("agent-pull-check-running"), p.accent),
        CheckState::Cancelled => (t!("agent-pull-check-cancelled"), p.warning),
        CheckState::Passed => (t!("agent-pull-check-passed"), p.git_added),
        CheckState::Skipped => (t!("agent-pull-check-skipped"), p.text_dim),
    }
}

fn opinions(column: &mut Column<'_, '_>, detail: &Detail) {
    let p = std::sync::Arc::clone(&column.app.palette);
    column.text(t!("agent-pull-panel-reviews"), p.text_muted, true);
    column.gap(4.0);
    if detail.opinions.is_empty() {
        column.text(t!("agent-pull-panel-no-reviews"), p.text_dim, true);
    }
    for opinion in &detail.opinions {
        let (state, ink) = match opinion.verdict {
            Some(Verdict::Approved) => (t!("agent-pull-review-approved"), p.git_added),
            Some(Verdict::Changes) => (t!("agent-pull-review-changes"), p.error),
            None if opinion.outdated => (t!("agent-pull-review-outdated"), p.text_dim),
            Some(Verdict::Comment) | None => (t!("agent-pull-review-comment"), p.text_muted),
        };
        let mut name = format!("@{}", clean(&opinion.author));
        if let Some(place) = place(opinion) {
            name.push_str(&format!(" · {place}"));
        }
        let url = opinion
            .url
            .clone()
            .unwrap_or_else(|| detail.pull.link.url());
        let rect = Rect::new(column.x - 6.0, column.y, column.w + 12.0, 24.0);
        let hit = Some(PullHit::Web(url));
        column.items.push(Item::Row(rect, ink, name, state, hit));
        column.gap(24.0);
        let body = clean(&opinion.body);
        if !body.trim().is_empty() {
            let (x, w) = (column.x, column.w);
            (column.x, column.w) = (x + 16.0, (w - 16.0).max(0.0));
            column.lines(body.trim(), p.text_muted, true, OPINION_LINES);
            (column.x, column.w) = (x, w);
        }
        column.gap(6.0);
    }
    if detail.more > 0 {
        let more = t!("agent-pull-panel-more", count = detail.more);
        column.text(&more, p.text_dim, true);
    }
}

/// 会话开过几个 PR 时选看哪一个，最新的在前。
fn tabs(column: &mut Column<'_, '_>, now: &PullLink, pulls: &[Pull]) {
    let p = std::sync::Arc::clone(&column.app.palette);
    let font = Font::ui(column.app.fonts.ui_small);
    let (left, right) = (column.x, column.x + column.w);
    let mut x = left;
    for (at, pull) in pulls.iter().enumerate().rev() {
        let label = format!("#{}", pull.link.number());
        let w = (column.frame.measure(font, &label) + 20.0).ceil();
        if x > left && x + w > right {
            (x, column.y) = (left, column.y + 28.0);
        }
        let rect = Rect::new(x, column.y, w, 24.0);
        let ink = color(&p, pull.state());
        let (on, hit) = (pull.link == *now, PullHit::Show(at));
        column.items.push(Item::Tab(rect, label, ink, on, hit));
        x += w + 6.0;
    }
    column.gap(34.0);
}

fn draw_item(
    app: &App,
    frame: &mut Frame<'_>,
    item: Item,
    offset: (f32, f32),
    body: Rect,
    hits: &mut Vec<(Rect, PullHit)>,
) {
    let p = &*app.palette;
    let (mx, my) = app.mouse_position();
    let over = |rect: Rect| rect.intersect(body).contains(mx, my);
    match item {
        Item::Text(rect, text, color, small) => {
            let rect = shift(rect, offset);
            // 预览可能有几百行，只画露出来的。
            if rect.bottom() < body.y || rect.y > body.bottom() {
                return;
            }
            match small {
                true => ui_text_small(frame, app, rect.x, rect, &text, color, rect),
                false => ui_text(frame, app, rect.x, rect, &text, color, rect),
            };
        }
        Item::Button(rect, label, on, hit) => {
            let rect = shift(rect, offset);
            let role = ButtonRole::Normal;
            draw_action_button(app, frame, rect, &label, role, on, over(rect));
            if on {
                hits.push((rect.intersect(body), hit));
            }
        }
        Item::Row(rect, ink, name, state, hit) => {
            let rect = shift(rect, offset);
            if hit.is_some() && over(rect) {
                frame.rounded(rect, RADIUS_ROW, p.hover);
            }
            let dot = Rect::new(rect.x + 6.0, rect.y + rect.h / 2.0 - 4.0, 8.0, 8.0);
            frame.rounded(dot, 4.0, ink);
            let small = Font::ui(app.fonts.ui_small);
            let state_w = frame.measure(small, state).ceil();
            let right = rect.right() - 6.0 - state_w;
            ui_text_small(frame, app, right, rect, state, ink, rect);
            let left = rect.x + 22.0;
            let room = (right - 12.0 - left).max(0.0);
            let name = ellipsize(frame, &name, app.fonts.ui_small, room);
            ui_text_small(frame, app, left, rect, &name, p.text, rect);
            hits.extend(hit.map(|hit| (rect.intersect(body), hit)));
        }
        Item::Tab(rect, label, ink, on, hit) => {
            let rect = shift(rect, offset);
            let fill = match (on, over(rect)) {
                (true, _) => p.selected,
                (false, true) => p.hover,
                (false, false) => p.hover.alpha(p.hover.a * 0.5),
            };
            frame.rounded(rect, RADIUS_ROW, fill);
            ui_text_small(frame, app, rect.x + 10.0, rect, &label, ink, rect);
            hits.push((rect.intersect(body), hit));
        }
        Item::Check(rect, on) => {
            let rect = shift(rect, offset);
            draw_check_option(app, frame, rect, t!("agent-pull-panel-draft"), on);
            hits.push((rect.intersect(body), PullHit::Draft));
        }
        Item::Rule(rect) => frame.rect(shift(rect, offset), p.border),
        // 要改输入框，由 `draw` 画。
        Item::Field(..) => {}
    }
}

/// 画一个输入框，返回光标的位置（没有焦点时为 `None`）。
fn draw_field(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut PullPanel,
    rect: Rect,
    field: PullField,
) -> Option<Rect> {
    let PullPage::Form(form) = &mut panel.page else {
        return None;
    };
    let p = &*app.palette;
    let focused = !form.busy() && app.focus == Focus::Agent(AgentFocus::Pull(field));
    let ring = if focused { p.accent } else { p.border };
    frame.rounded(rect.inset(-1.0, -1.0), RADIUS_ROW + 1.0, ring);
    frame.rounded(rect, RADIUS_ROW, p.editor_bg);
    let text = form.field(field);
    if field == PullField::Body {
        let area = Rect::new(rect.x + 8.0, rect.y + 4.0, rect.w - 16.0, rect.h - 8.0);
        let wrap = wrap_area_field(app, frame, area.w.max(0.0), text, focused);
        return draw_area_field(app, frame, area, text, wrap, "", focused);
    }
    let area = Rect::new(rect.x + 8.0, rect.y, rect.w - 16.0, rect.h);
    draw_form_field(app, frame, area, text, "", focused)
}

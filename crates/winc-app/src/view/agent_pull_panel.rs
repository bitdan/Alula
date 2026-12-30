//! 绘制会话的「PR」卡片（状态和动作见 `crate::app::agent::pulls`）。
//!
//! 卡片的框架和滚动见 [`super::agent_card`]。

use alula_host::pulls::handoff::{clean, place};
use alula_host::pulls::status::{Check, CheckState, Detail, Opinion, Verdict};
use alula_host::pulls::{Pull, PullLink, PullState};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;

use super::agent_card::{Action, BUTTON, Card, Item, LINE, show};
use super::agent_pulls::{color, label};
use super::fields::{AREA_LINE, draw_area_field, draw_form_field, wrap_area_field};
use super::*;
use crate::app::agent::AgentFocus;
use crate::app::agent::pulls::{Form, PullField, PullHit, PullPage, PullPanel, Watching};
use crate::app::{App, Focus};

/// 单行输入框的高度。
const FIELD: f32 = 28.0;
/// 说明的输入框显示几行：最少、最多。
const BODY_ROWS: (f32, f32) = (6.0, 12.0);
/// 最多列几个提交。
const COMMITS: usize = 6;
/// 一条意见在列表里最多显示几行，全文在预览和网页里。
const OPINION_LINES: usize = 5;

type Column<'a, 'f> = super::agent_card::Column<'a, 'f, PullHit, PullField>;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    app.settle_pull_panel();
    let Some(mut panel) = app.overlays.pulls.take() else {
        return;
    };
    let mut column = Column::new(app, frame);
    let title = content(&mut column, &mut panel);
    let laid = column.end();
    let actions = actions(&panel);
    let scroll = panel.scroll;
    let close = PullHit::Close;
    let (card, caret) = show(
        (app, frame),
        (title, close),
        laid,
        actions,
        scroll,
        |frame, rect, field| draw_field(app, frame, &mut panel, rect, field),
    );
    let Card {
        hits,
        card,
        body,
        scroll,
        most,
    } = card;
    (panel.hits, panel.card, panel.body) = (hits, card, body);
    (panel.scroll, panel.most) = (scroll, most);
    if caret.is_some() {
        app.ime.cursor = caret;
    }
    app.overlays.pulls = Some(panel);
}

/// 底下的按钮，主要的在前。
fn actions(panel: &PullPanel) -> Vec<Action<PullHit>> {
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

fn watching_actions(watching: &Watching) -> Vec<Action<PullHit>> {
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
    let wrap = wrap_area_field(
        column.app,
        column.frame,
        text_w,
        &mut form.body,
        focused,
        Font::ui(column.app.fonts.ui),
    );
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
    let draft = t!("agent-pull-panel-draft");
    let hit = PullHit::Draft;
    column.items.push(Item::Check(rect, draft, form.draft, hit));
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
        let wrap = wrap_area_field(
            app,
            frame,
            area.w.max(0.0),
            text,
            focused,
            Font::ui(app.fonts.ui),
        );
        return draw_area_field(
            app,
            frame,
            area,
            text,
            &wrap,
            focused,
            (Font::ui(app.fonts.ui), "", None),
        );
    }
    let area = Rect::new(rect.x + 8.0, rect.y, rect.w - 16.0, rect.h);
    draw_form_field(app, frame, area, text, "", focused)
}

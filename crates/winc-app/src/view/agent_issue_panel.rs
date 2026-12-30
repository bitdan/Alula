//! 绘制「从 Issue 新建」卡片（状态和动作见 `crate::app::agent::issues`）。
//!
//! 第一页选 Issue，第二页看过内容、写好要求再开始。卡片的框架和滚动见 [`super::agent_card`]。

use alula_host::Backend;
use alula_host::issues::Stop;
use cpui_render::{Font, Frame, Rect};
use winc_editor::git::Head;
use winc_i18n::t;

use super::agent_card::{Action, BUTTON, Card, Item, LINE, show};
use super::fields::{AREA_LINE, draw_area_field, draw_form_field, wrap_area_field};
use super::*;
use crate::app::agent::AgentFocus;
use crate::app::agent::issues::{Confirm, IssueField, IssueHit, IssuePanel};
use crate::app::{App, Focus};

/// 单行输入框的高度。
const FIELD: f32 = 28.0;
/// 要求的输入框显示几行：最少、最多。
const ASK_ROWS: (f32, f32) = (2.0, 8.0);
/// 列表里一行的高度。
const ROW: f32 = 28.0;
/// 一行里最多写几个标签。
const LABELS: usize = 2;
/// Issue 内容四周的留白。
const INSET: f32 = 10.0;

type Column<'a, 'f> = super::agent_card::Column<'a, 'f, IssueHit, IssueField>;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut panel) = app.overlays.issues.take() else {
        return;
    };
    let mut column = Column::new(app, frame);
    let title = match &mut panel.confirm {
        Some(confirm) => {
            confirming(&mut column, confirm);
            t!("agent-issue-title", name = confirm.issue.name())
        }
        None => {
            picking(&mut column, &panel);
            t!("agent-issue-new").to_owned()
        }
    };
    let laid = column.end();
    let actions = actions(&panel);
    let scroll = panel.scroll;
    let close = IssueHit::Close;
    let (card, caret) = show(
        (app, frame),
        (&title, close),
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
    app.overlays.issues = Some(panel);
}

/// 底下的按钮，主要的在前。
fn actions(panel: &IssuePanel) -> Vec<Action<IssueHit>> {
    use ButtonRole::{Normal, Primary};
    if panel.confirm.is_some() {
        return vec![
            (t!("agent-issue-start"), Primary, true, IssueHit::Start),
            (t!("agent-pull-panel-back"), Normal, true, IssueHit::Back),
            (t!("agent-pull-panel-web"), Normal, true, IssueHit::Web),
        ];
    }
    let failed = panel.error.is_some()
        || (panel.listing.as_ref()).is_some_and(|listing| listing.rows.is_err());
    let (label, role) = match (panel.loading, failed) {
        (true, _) => (t!("agent-pull-panel-refreshing"), Normal),
        (false, true) => (t!("agent-pull-panel-retry"), Primary),
        (false, false) => (t!("agent-pull-panel-refresh"), Normal),
    };
    let cancel = t!("agent-pull-panel-cancel");
    vec![
        (label, role, !panel.loading, IssueHit::Refresh),
        (cancel, Normal, true, IssueHit::Close),
    ]
}

/// 选 Issue 的一页。
fn picking(column: &mut Column<'_, '_>, panel: &IssuePanel) {
    let p = std::sync::Arc::clone(&column.app.palette);
    let font = Font::ui(column.app.fonts.ui);
    if let Some(listing) = &panel.listing {
        let w = (column.frame.measure(font, &listing.repo) + 34.0).ceil();
        let rect = Rect::new(column.x, column.y, w.min(column.w), FIELD);
        match listing.repos.len() {
            1 => {
                let repo = listing.repo.clone();
                column
                    .items
                    .push(Item::Text(rect, repo, p.text_muted, false));
            }
            _ => {
                let (repo, hit) = (listing.repo.clone(), IssueHit::Repos);
                (column.items).push(Item::Choice(rect, repo, panel.choosing, hit));
            }
        }
        column.gap(FIELD + 8.0);
        if panel.choosing {
            for (at, repo) in listing.repos.iter().enumerate() {
                let rect = Rect::new(column.x, column.y, column.w, 24.0);
                let on = *repo == listing.repo;
                let tab = Item::Tab(rect, repo.clone(), p.text, on, IssueHit::Repo(at));
                column.items.push(tab);
                column.gap(26.0);
            }
            column.gap(6.0);
        }
    }
    let find = t!("agent-issue-find");
    let find_w = (column.frame.measure(font, find) + 24.0).ceil();
    let field = Rect::new(column.x, column.y, column.w - find_w - 8.0, FIELD);
    column.items.push(Item::Field(field, IssueField::Search));
    let rect = Rect::new(field.right() + 8.0, column.y, find_w, BUTTON);
    let find = Item::Button(rect, find.to_owned(), !panel.loading, IssueHit::Find);
    column.items.push(find);
    column.gap(FIELD + 10.0);

    let failed = |column: &mut Column<'_, '_>, stop: &Stop| {
        column.text(&stop.text(), p.warning, false);
        column.gap(8.0);
    };
    if let Some(stop) = &panel.error {
        failed(column, stop);
    }
    let Some(listing) = &panel.listing else {
        if panel.loading {
            column.text(t!("agent-issue-listing"), p.text_muted, false);
        }
        return;
    };
    if let Err(stop) = &listing.rows {
        return failed(column, stop);
    }
    let rows = panel.rows();
    let note = match (rows.len(), listing.more) {
        _ if panel.loading => t!("agent-issue-looking").to_owned(),
        (0, _) if panel.search.text().trim().is_empty() => t!("agent-issue-none").to_owned(),
        (0, _) => t!("agent-issue-no-match").to_owned(),
        (count, true) => t!("agent-issue-count-more", count = count),
        (count, false) => t!("agent-issue-count", count = count),
    };
    column.text(&note, p.text_muted, true);
    column.gap(4.0);
    let now = crate::app::agent::chat::saved_now();
    for row in rows {
        let rect = Rect::new(column.x - 6.0, column.y, column.w + 12.0, ROW);
        let mut tail: Vec<String> = row.labels.iter().take(LABELS).cloned().collect();
        if row.updated > 0 {
            tail.push(crate::app::agent::chat::ago(now, row.updated));
        }
        let lead = format!("#{}", row.number);
        let hit = IssueHit::Open(row.number);
        let line = Item::Line(rect, lead, row.title.clone(), tail.join(" · "), hit);
        column.items.push(line);
        column.gap(ROW);
    }
}

/// 看过内容、写好要求的一页。
fn confirming(column: &mut Column<'_, '_>, confirm: &mut Confirm) {
    let p = std::sync::Arc::clone(&column.app.palette);
    if let Some(error) = &confirm.error {
        column.text(error, p.error, false);
        column.gap(8.0);
    }
    let focused = column.app.focus == Focus::Agent(AgentFocus::Issue(IssueField::Ask));
    let text_w = (column.w - 16.0).max(0.0);
    let wrap = wrap_area_field(
        column.app,
        column.frame,
        text_w,
        &mut confirm.ask,
        focused,
        Font::ui(column.app.fonts.ui),
    );
    let rows = (wrap.lines() as f32).clamp(ASK_ROWS.0, ASK_ROWS.1);
    let ask = t!("agent-issue-ask-label");
    column.field(ask, IssueField::Ask, rows * AREA_LINE + 8.0);
    let branch = t!("agent-issue-branch-label");
    column.field(branch, IssueField::Branch, FIELD);
    if let Some(status) = &column.app.git.status {
        let base = match &status.head {
            Some(Head::Branch(name)) => name.as_str(),
            _ => "HEAD",
        };
        column.y -= 6.0;
        column.text(&t!("agent-issue-base", base = base), p.text_dim, true);
        column.gap(10.0);
    }
    agents(column, confirm.backend);
    if confirm.unasked {
        column.text(t!("agent-issue-full-auto"), p.warning, true);
        column.gap(8.0);
    }

    let issue = &confirm.issue;
    column.text(t!("agent-issue-text-label"), p.text_muted, true);
    column.gap(4.0);
    let at = column.items.len();
    let (x, w, top) = (column.x, column.w, column.y);
    (column.x, column.w) = (x + INSET, (w - 2.0 * INSET).max(0.0));
    column.gap(INSET);
    column.text(&issue.title, p.text, false);
    let state = match issue.open {
        true => t!("agent-issue-open"),
        false => t!("agent-issue-closed"),
    };
    let mut about = format!("@{} · {state}", issue.author);
    if issue.comments > 0 {
        let comments = t!("agent-issue-comments", count = issue.comments);
        about.push_str(&format!(" · {comments}"));
    }
    let ink = if issue.open { p.text_muted } else { p.warning };
    column.text(&about, ink, true);
    column.gap(6.0);
    match issue.body.is_empty() {
        true => column.text(t!("agent-issue-no-body"), p.text_dim, true),
        false => column.text(&issue.body, p.text, true),
    }
    column.gap(INSET);
    (column.x, column.w) = (x, w);
    let fill = Rect::new(x, top, w, column.y - top);
    column.items.insert(at, Item::Fill(fill));
}

/// 选哪家 Agent。
fn agents(column: &mut Column<'_, '_>, now: Backend) {
    let p = std::sync::Arc::clone(&column.app.palette);
    column.text("Agent", p.text_muted, true);
    column.gap(2.0);
    let font = Font::ui(column.app.fonts.ui_small);
    let (left, right) = (column.x, column.x + column.w);
    let mut x = left;
    for backend in Backend::ALL {
        let label = backend.name().to_owned();
        let w = (column.frame.measure(font, &label) + 20.0).ceil();
        if x > left && x + w > right {
            (x, column.y) = (left, column.y + 28.0);
        }
        let rect = Rect::new(x, column.y, w, 24.0);
        let (on, hit) = (backend == now, IssueHit::Agent(backend));
        let ink = if on { p.text } else { p.text_muted };
        column.items.push(Item::Tab(rect, label, ink, on, hit));
        x += w + 6.0;
    }
    column.gap(LINE + 16.0);
}

/// 画一个输入框，返回光标的位置（没有焦点时为 `None`）。
fn draw_field(
    app: &App,
    frame: &mut Frame<'_>,
    panel: &mut IssuePanel,
    rect: Rect,
    field: IssueField,
) -> Option<Rect> {
    let p = &*app.palette;
    let focused = app.focus == Focus::Agent(AgentFocus::Issue(field));
    let ring = if focused { p.accent } else { p.border };
    frame.rounded(rect.inset(-1.0, -1.0), RADIUS_ROW + 1.0, ring);
    frame.rounded(rect, RADIUS_ROW, p.editor_bg);
    let text = match (field, &mut panel.confirm) {
        (IssueField::Search, _) => &mut panel.search,
        (IssueField::Ask, Some(confirm)) => &mut confirm.ask,
        (IssueField::Branch, Some(confirm)) => &mut confirm.branch,
        _ => return None,
    };
    if field == IssueField::Ask {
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
    let hint = match field {
        IssueField::Search => t!("agent-issue-search"),
        _ => "",
    };
    let area = Rect::new(rect.x + 8.0, rect.y, rect.w - 16.0, rect.h);
    draw_form_field(app, frame, area, text, hint, focused)
}

//! 绘制「新聊天」卡片（状态和动作见 `crate::app::agent::new_chat`）。卡片的框架和滚动见
//! [`super::agent_card`]。

use alula_agent::chat::Backend;
use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::agent_card::{Card, Item, show};
use crate::app::App;
use crate::app::agent::new_chat::{NewChatHit, ProjectTrees};

/// 一行的高度。
const ROW: f32 = 30.0;

type Column<'a, 'f> = super::agent_card::Column<'a, 'f, NewChatHit, ()>;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut panel) = app.overlays.new_chat.take() else {
        return;
    };
    let p = std::sync::Arc::clone(&app.palette);
    let devices = app.device_lines();
    let mut column = Column::new(app, frame);
    column.text(t!("agent-chats-new-agent"), p.text_muted, true);
    column.gap(6.0);
    let mut x = column.x;
    for backend in Backend::ALL {
        let font = Font::ui(column.app.fonts.ui_small);
        let w = (column.frame.measure(font, backend.name()) + 20.0).ceil();
        if x > column.x && x + w > column.x + column.w {
            x = column.x;
            column.gap(ROW);
        }
        let rect = Rect::new(x, column.y, w, 26.0);
        let on = panel.backend == backend;
        let ink = if on { p.text } else { p.text_muted };
        let hit = NewChatHit::Agent(backend);
        column
            .items
            .push(Item::Tab(rect, backend.name().to_owned(), ink, on, hit));
        x += w + 6.0;
    }
    column.gap(26.0 + 8.0);
    let project = &panel.project;
    column.lines(&project.display().to_string(), p.text_muted, true, 2);
    let git = matches!(panel.trees, ProjectTrees::Git(_));
    let isolate = git && app.config.agent.isolate != Some(false);
    let here = NewChatHit::Project(project.clone());
    let new = NewChatHit::NewTree(project.clone());
    let default = t!("workspace-default");
    row(
        &mut column,
        t!("workspace-project"),
        if git && !isolate { default } else { "" },
        here,
    );
    if git {
        let detail = if isolate {
            format!("{default} · {}", t!("workspace-new-detail"))
        } else {
            t!("workspace-new-detail").to_owned()
        };
        row(&mut column, t!("agent-task-place-worktree"), &detail, new);
        column.lines(
            t!("agent-task-place-worktree-detail"),
            p.text_muted,
            true,
            2,
        );
        if app.agent_task_dirty()
            && app
                .git
                .root
                .as_ref()
                .is_some_and(|root| project.starts_with(root))
        {
            column.lines(t!("agent-task-place-dirty"), p.warning, true, 2);
        }
    }
    match &panel.trees {
        ProjectTrees::Loading => column.text(t!("workspace-checking"), p.text_muted, true),
        ProjectTrees::Failed => column.text(t!("workspace-unavailable"), p.warning, true),
        ProjectTrees::Git(trees) if !trees.is_empty() => {
            column.rule();
            column.text(t!("workspace-existing"), p.text_muted, true);
            for tree in trees {
                let (title, detail) = app.workspace_detail(tree);
                if tree.missing {
                    column.lines(&format!("{} · {detail}", tree.branch), p.warning, true, 2);
                    continue;
                }
                let hit = NewChatHit::Existing(tree.path.clone(), tree.branch.clone());
                row(&mut column, &tree.branch, &detail, hit);
                column.lines(&tree.path.display().to_string(), p.text_muted, true, 2);
                if let Some(title) = title {
                    row(
                        &mut column,
                        &title,
                        t!("workspace-resume"),
                        NewChatHit::Resume(tree.path.clone()),
                    );
                }
            }
        }
        ProjectTrees::Folder | ProjectTrees::Git(_) => {}
    }
    column.rule();
    column.text(t!("workspace-projects"), p.text_muted, true);
    for (name, dir) in &panel.projects {
        if dir != project {
            row(
                &mut column,
                name,
                &dir.display().to_string(),
                NewChatHit::Select(dir.clone()),
            );
        }
    }
    row(
        &mut column,
        t!("agent-chats-new-folder"),
        "",
        NewChatHit::Folder,
    );
    if !devices.is_empty() {
        column.rule();
        column.text(t!("agent-chats-new-device"), p.text_muted, true);
        column.gap(4.0);
        for device in &devices {
            let state = match device.online {
                true => t!("agent-chats-online"),
                false => t!("agent-chats-offline"),
            };
            let hit = NewChatHit::Device(device.id.clone());
            row(&mut column, &device.name, state, hit);
        }
    }
    column.rule();
    column.text(t!("agent-chats-new-other"), p.text_muted, true);
    column.gap(4.0);
    row(&mut column, t!("agent-issue-new"), "", NewChatHit::Issue);
    row(&mut column, t!("agent-sessions-cli"), "", NewChatHit::Cli);
    row(
        &mut column,
        t!("agent-chats-new-pair"),
        "",
        NewChatHit::Pair,
    );
    let laid = column.end();
    let title = (t!("agent-chats-new"), NewChatHit::Close);
    let (card, _) = show(
        (app, frame),
        title,
        laid,
        Vec::new(),
        panel.scroll,
        |_, _, ()| None,
    );
    let Card {
        hits,
        card,
        scroll,
        most,
        ..
    } = card;
    (panel.hits, panel.card, panel.scroll, panel.most) = (hits, card, scroll, most);
    app.overlays.new_chat = Some(panel);
}

fn row(column: &mut Column<'_, '_>, name: &str, about: &str, hit: NewChatHit) {
    let rect = Rect::new(column.x - 6.0, column.y, column.w + 12.0, ROW);
    let (lead, name, about) = (String::new(), name.to_owned(), about.to_owned());
    column.items.push(Item::Line(rect, lead, name, about, hit));
    column.gap(ROW);
}

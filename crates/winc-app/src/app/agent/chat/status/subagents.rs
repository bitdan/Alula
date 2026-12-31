//! 子代理列表和详情各自记住滚动位置。

use cpui_render::Rect;

use crate::app::App;

#[derive(Debug, Default)]
pub(crate) struct Subagents {
    pub selected: Option<String>,
    pub card: Option<Rect>,
    pub list: Option<f32>,
    pub scroll: f32,
    pub max: f32,
}

impl App {
    pub(in crate::app::agent::chat) fn select_subagent(&mut self, index: Option<usize>) {
        let view = &mut self.agent.view.subagents;
        let chat = self.agent.chat.get();
        view.selected = index.and_then(|i| chat.agents.get(i)).map(|a| a.id.clone());
        view.scroll = 0.0;
        view.card = None;
        drop(chat);
        self.request_redraw();
    }

    pub(in crate::app::agent::chat) fn scroll_subagents(
        &mut self,
        (x, y): (f32, f32),
        dy: f32,
    ) -> bool {
        let view = &mut self.agent.view.subagents;
        if !view.card.is_some_and(|card| card.contains(x, y)) {
            return false;
        }
        let offset = if view.selected.is_some() {
            &mut view.scroll
        } else {
            view.list.get_or_insert(0.0)
        };
        *offset = (*offset + dy).clamp(0.0, view.max);
        self.request_redraw();
        true
    }
}

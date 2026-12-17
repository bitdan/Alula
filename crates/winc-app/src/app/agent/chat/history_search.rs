//! 会话菜单里的搜索：菜单开着时直接打字（输入法提交的文字也算）按标题过滤，`Backspace` 删一个字。
//! 查询记在 [`super::ChatMenu::query`]，不区分大小写，空格隔开的几个词都要出现。

use super::{ChatView, MenuKind};
use crate::app::App;

/// 查询拆成的词。
#[derive(Debug, Default)]
pub(super) struct Words(Vec<String>);

impl Words {
    pub(super) fn new(query: &str) -> Self {
        Words(query.split_whitespace().map(str::to_lowercase).collect())
    }

    /// 没有查询。
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 每个词都在 `text` 里。
    pub(super) fn all_in(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        self.0.iter().all(|w| text.contains(w.as_str()))
    }
}

impl ChatView {
    /// 开着的会话菜单的查询；没开着时为空。
    pub(crate) fn session_query(&self) -> &str {
        (self.menu.as_ref())
            .filter(|m| m.kind == MenuKind::Sessions)
            .map_or("", |m| m.query.as_str())
    }
}

impl App {
    /// 会话菜单开着时把 `text` 接到查询后面（`None` 是删一个字）。返回是否处理了。
    pub(in crate::app) fn type_into_history(&mut self, text: Option<&str>) -> bool {
        let Some(menu) = self.agent.view.menu.as_mut() else {
            return false;
        };
        if menu.kind != MenuKind::Sessions {
            return false;
        }
        match text {
            Some(text) => {
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                if text.is_empty() {
                    return false;
                }
                menu.query.push_str(&text);
            }
            None => {
                menu.query.pop();
            }
        }
        self.refresh_agent_menu();
        if let Some(menu) = self.agent.view.menu.as_mut() {
            let searching = !menu.query.trim().is_empty() && !menu.items.is_empty();
            menu.cursor = searching.then_some(0);
        }
        self.agent.view.picker.scroll.set(0.0);
        self.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_appear_in_the_title() {
        let titles = [
            "看看上游项目 Winc 有更新吗",
            "Fix the build",
            "winc 的终端滚动",
        ];
        let found = |query: &str| -> Vec<usize> {
            let words = Words::new(query);
            (titles.iter().enumerate())
                .filter(|(_, t)| words.all_in(t))
                .map(|(i, _)| i)
                .collect()
        };
        assert_eq!(found(""), [0, 1, 2]);
        assert_eq!(found("WINC"), [0, 2]);
        assert_eq!(found("winc 终端"), [2]);
        assert!(found("nothing").is_empty());
    }
}

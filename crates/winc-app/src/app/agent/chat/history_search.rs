//! 历史会话菜单里的搜索：菜单开着时直接打字（输入法提交的文字也算）按标题过滤，`Backspace`
//! 删一个字。查询记在 [`super::ChatMenu::query`]，不区分大小写，空格隔开的几个词都要出现。

use super::{ChatState, MenuKind};
use crate::app::App;

impl ChatState {
    /// 历史会话里标题符合 `query` 的那些，按列表顺序给出它们在 `sessions` 里的序号。
    pub(crate) fn session_matches(&self, query: &str) -> Vec<usize> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        (self.sessions.iter().flatten().enumerate())
            .filter(|(_, s)| {
                let title = s.title.to_lowercase();
                words.iter().all(|w| title.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// 开着的历史菜单的查询；没开着时为空。
    pub(crate) fn history_query(&self) -> &str {
        (self.menu.as_ref())
            .filter(|m| m.kind == MenuKind::History)
            .map_or("", |m| m.query.as_str())
    }
}

impl App {
    /// 历史菜单开着时把 `text` 接到查询后面（`None` 是删一个字）。返回是否处理了。
    pub(in crate::app) fn type_into_history(&mut self, text: Option<&str>) -> bool {
        let Some(menu) = self.agent.chat.menu.as_mut() else {
            return false;
        };
        if menu.kind != MenuKind::History {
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
        if let Some(menu) = self.agent.chat.menu.as_mut() {
            menu.cursor = (!menu.items.is_empty()).then_some(0);
        }
        self.request_redraw();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_agent::chat::SessionInfo;

    fn session(title: &str) -> SessionInfo {
        SessionInfo {
            id: title.into(),
            title: title.into(),
            updated: 0,
        }
    }

    #[test]
    fn every_word_must_appear_in_the_title() {
        let chat = ChatState {
            sessions: Some(vec![
                session("看看上游项目 Winc 有更新吗"),
                session("Fix the build"),
                session("winc 的终端滚动"),
            ]),
            ..ChatState::default()
        };
        assert_eq!(chat.session_matches(""), [0, 1, 2]);
        assert_eq!(chat.session_matches("WINC"), [0, 2]);
        assert_eq!(chat.session_matches("winc 终端"), [2]);
        assert!(chat.session_matches("nothing").is_empty());
    }

    #[test]
    fn typing_in_the_history_menu_filters_it_and_picks_the_right_session() {
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.show_agent_chat_tab();
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-history-search");
        app.press_agent_chat(super::super::ChatHit::Menu(MenuKind::History));
        app.agent_sessions_listed(vec![session("alpha"), session("beta"), session("gamma")]);
        assert_eq!(app.agent.chat.menu.as_ref().unwrap().items.len(), 3);
        assert!(app.type_into_history(Some("ga")));
        let menu = app.agent.chat.menu.as_ref().unwrap();
        assert_eq!(menu.items.len(), 1);
        assert_eq!(menu.items[0].label, "gamma");
        assert_eq!(menu.cursor, Some(0));
        assert!(app.type_into_history(None));
        assert_eq!(app.agent.chat.menu.as_ref().unwrap().query, "g");
        assert_eq!(app.agent.chat.session_matches("g"), [2]);
    }
}

//! 用键盘操作开着的下拉菜单：↑ ↓ 移动，`Enter` 选，`→` 打开二级菜单（思考强度），`←` 和
//! `Esc` 先关二级菜单、再关菜单。在会话菜单里打字是搜索。键盘移到的那一项记在 [`super::ChatMenu::cursor`]，画成悬停的
//! 样子；鼠标照常可用。

use winit::keyboard::{Key, NamedKey};

use super::ChatMenu;
use crate::app::App;

/// 第一次按 ↑ ↓ 时从哪一项开始：现在选的那一项，没有时第一项。
fn start(menu: &ChatMenu) -> usize {
    menu.items.iter().position(|i| i.checked).unwrap_or(0)
}

/// 在 `menu` 里移动一格。
fn step(menu: &mut ChatMenu, down: bool) {
    let n = menu.items.len();
    if n == 0 {
        return;
    }
    menu.cursor = Some(match menu.cursor {
        None => start(menu),
        Some(at) if down => (at + 1) % n,
        Some(at) => (at + n - 1) % n,
    });
}

impl App {
    /// 菜单开着时自己处理的键。返回是否处理了。
    pub(in crate::app) fn agent_menu_key(&mut self, key: &Key) -> bool {
        let Some(menu) = self.agent.view.menu.as_mut() else {
            return false;
        };
        if menu.kind == super::MenuKind::Context {
            return self.context_panel_key(key);
        }
        // 二级菜单开着且键盘在里面时，键作用于它。
        let in_sub = menu.sub.as_ref().is_some_and(|s| s.cursor.is_some());
        match key {
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) => {
                let down = *key == Key::Named(NamedKey::ArrowDown);
                match menu.sub.as_deref_mut() {
                    Some(sub) if in_sub => step(sub, down),
                    _ => step(menu, down),
                }
                self.agent.view.picker.reveal.set(true);
            }
            Key::Named(NamedKey::Enter | NamedKey::Tab) => {
                if in_sub {
                    let at = menu.sub.as_ref().and_then(|s| s.cursor).unwrap_or(0);
                    self.pick_agent_submenu(at);
                } else {
                    let Some(at) = menu.cursor else {
                        // 会话菜单里是在搜索，不能把输入框里的话发出去。
                        return menu.kind == super::MenuKind::Sessions;
                    };
                    self.pick_agent_menu(at);
                    self.enter_agent_submenu();
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                let at = menu.cursor;
                let opens = at
                    .and_then(|at| menu.items.get(at))
                    .is_some_and(|i| i.submenu);
                if !opens || in_sub {
                    return opens;
                }
                if menu.sub.is_none() {
                    self.pick_agent_menu(at.unwrap_or(0));
                }
                self.enter_agent_submenu();
            }
            Key::Named(NamedKey::ArrowLeft | NamedKey::Escape) if menu.sub.is_some() => {
                menu.sub = None;
            }
            Key::Named(NamedKey::Backspace) => return self.type_into_history(None),
            Key::Character(text) => return self.type_into_history(Some(text)),
            Key::Named(NamedKey::Space) => return self.type_into_history(Some(" ")),
            Key::Named(NamedKey::ArrowLeft) => return false,
            _ => return false,
        }
        self.request_redraw();
        true
    }

    /// 刚打开的二级菜单：键盘移进去。
    fn enter_agent_submenu(&mut self) {
        if let Some(sub) = self
            .agent
            .view
            .menu
            .as_mut()
            .and_then(|m| m.sub.as_deref_mut())
            && sub.cursor.is_none()
        {
            sub.cursor = Some(start(sub));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::options::MenuItem;
    use super::*;

    fn item(label: &str, checked: bool) -> MenuItem {
        MenuItem {
            label: label.into(),
            detail: String::new(),
            checked,
            value: String::new(),
            submenu: false,
            separator: false,
            row: Default::default(),
        }
    }

    #[test]
    fn arrows_start_at_the_checked_item_and_wrap() {
        let mut menu = ChatMenu {
            kind: super::super::MenuKind::Mode,
            anchor: cpui_render::Rect::new(0.0, 0.0, 1.0, 1.0),
            items: vec![item("a", false), item("b", true), item("c", false)],
            empty: String::new(),
            note: String::new(),
            sub: None,
            cursor: None,
            query: String::new(),
        };
        step(&mut menu, true);
        assert_eq!(menu.cursor, Some(1));
        step(&mut menu, true);
        step(&mut menu, true);
        assert_eq!(menu.cursor, Some(0));
        step(&mut menu, false);
        assert_eq!(menu.cursor, Some(2));
    }

    #[test]
    fn the_keyboard_picks_a_mode_from_the_menu() {
        use super::super::{ChatHit, MenuKind};
        let mut app = crate::app::snapshot::blank_app(false);
        app.agent.chat.saved_loaded = true;
        app.agent.chat.backend = winc_agent::chat::Backend::Claude;
        app.show_agent_chat_tab();
        crate::app::snapshot::shoot_if_asked(&mut app, "agent-menu-keys");
        app.press_agent_chat(ChatHit::Menu(MenuKind::Mode));
        assert!(app.agent.view.menu.is_some());
        let down = Key::Named(NamedKey::ArrowDown);
        assert!(app.agent_menu_key(&down));
        assert!(app.agent_menu_key(&down));
        let menu = app.agent.view.menu.as_ref().unwrap();
        let at = menu.cursor.unwrap();
        let label = menu.items[at].label.clone();
        assert!(app.agent_menu_key(&Key::Named(NamedKey::Enter)));
        assert!(app.agent.view.menu.is_none(), "picking closes the menu");
        let mode = app.agent.chat.mode();
        assert_eq!(
            super::super::mode_label(mode.as_deref()),
            label,
            "picked {label}"
        );
    }
}

//! 「打开终端登录」，以及各下拉菜单怎么对应到会话给的选项，见 [`super`]。

use alula_agent::chat::Choice;

use super::super::options::{MenuItem, MenuKind, OptionKind};
use super::super::{Session, add};
use super::{login_command, option_text};
use crate::app::App;

impl App {
    pub(in crate::app::agent::chat) fn prefill_agent_login(&mut self) {
        let backend = self.agent.chat.backend;
        let command = login_command(backend, self.agent_program(backend).as_deref());
        // 只在新标签里预填，不向已有程序输入，也不附加回车。
        self.terminal.pending_input = Some(command.into_bytes());
        self.new_terminal_tab();
    }
}

/// 菜单 `kind` 里一个选项的名字和说明，见 [`option_text`]。
pub(crate) fn choice_text(kind: MenuKind, choice: &Choice) -> (String, String) {
    option_text(kind.option().unwrap_or(OptionKind::Model), choice)
}

/// 按下拉菜单问会话：能不能打开、有哪些项、选了第几项。
pub(crate) trait SessionMenus {
    fn offers(&self, kind: MenuKind) -> bool;
    fn session_menu(&self, kind: MenuKind) -> Option<Vec<MenuItem>>;
    #[cfg(test)]
    fn pick_session_option(&mut self, kind: MenuKind, index: usize) -> bool;
}

impl SessionMenus for Session {
    fn offers(&self, kind: MenuKind) -> bool {
        match kind.option() {
            Some(option) => self.offers_option(option),
            // 追问不切换 Agent。
            None => !(self.side && kind == MenuKind::Agent),
        }
    }

    fn session_menu(&self, kind: MenuKind) -> Option<Vec<MenuItem>> {
        if kind == MenuKind::Add && !self.offers_commands() {
            return Some(add::available_items(false));
        }
        self.option_items(kind.option()?)
    }

    #[cfg(test)]
    fn pick_session_option(&mut self, kind: MenuKind, index: usize) -> bool {
        (kind.option()).is_some_and(|option| self.pick_option(option, index))
    }
}

//! 输入框左下角的「＋」菜单（同 Claude 的样子）：添加文件或照片、添加文件夹、提及文件、斜杠命令。
//!
//! 文件和文件夹从系统的对话框里选（`AgentPick::Attach`），选好后作为附件（图片作为图片）；
//! 提及文件和斜杠命令只是在输入框里写上 `@`、`/`，补全照常弹出。

use winc_i18n::t;

use super::options::MenuItem;
use crate::app::agent::{AgentFocus, AgentPick};
use crate::app::workspace::files::Pick;
use crate::app::{App, Focus};

/// 「＋」菜单的各项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AddItem {
    #[cfg(windows)]
    Preview,
    File,
    Folder,
    Mention,
    Command,
}

const ITEMS: &[AddItem] = &[
    AddItem::File,
    AddItem::Folder,
    AddItem::Mention,
    #[cfg(windows)]
    AddItem::Preview,
    AddItem::Command,
];

/// 选附件的系统对话框的标题。
pub(crate) fn attach_title(folder: bool) -> &'static str {
    if folder {
        t!("agent-chat-add-folder")
    } else {
        t!("agent-chat-add-file")
    }
}

/// 「＋」菜单的各项：名字，右边灰字是在输入框里直接打的字。
pub(super) fn add_items() -> Vec<MenuItem> {
    available_items(true)
}

pub(super) fn available_items(commands: bool) -> Vec<MenuItem> {
    (ITEMS.iter())
        .filter(|&&kind| commands || kind != AddItem::Command)
        .map(|kind| {
            let (label, key) = match kind {
                #[cfg(windows)]
                AddItem::Preview => (t!("agent-preview-add"), ""),
                AddItem::File => (t!("agent-chat-add-file"), ""),
                AddItem::Folder => (t!("agent-chat-add-folder"), ""),
                AddItem::Mention => (t!("agent-chat-add-mention"), "@"),
                AddItem::Command => (t!("agent-chat-add-command"), "/"),
            };
            let mut item = MenuItem::new(label.to_owned(), String::new(), false);
            item.value = key.to_owned();
            // 上面两项加附件，下面两项写进输入框。
            item.separator = *kind == AddItem::Mention;
            item
        })
        .collect()
}

impl App {
    /// 选了「＋」菜单的第 `index` 项。
    pub(super) fn pick_add_item(&mut self, index: usize) {
        match ITEMS.get(index) {
            #[cfg(windows)]
            Some(AddItem::Preview) => self.open_web_preview(None),
            Some(AddItem::File) => self.pick(Pick::Agent(AgentPick::Attach { folder: false })),
            Some(AddItem::Folder) => self.pick(Pick::Agent(AgentPick::Attach { folder: true })),
            Some(AddItem::Mention) => self.type_into_agent_input("@", false),
            Some(AddItem::Command) if self.agent.chat.get().offers_commands() => {
                self.type_into_agent_input("/", true)
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// 在输入框里写上 `text`：`at_start` 时写在最前面（斜杠命令只在开头才补全），否则写在光标处、
    /// 前面不是空白时先空一格。
    fn type_into_agent_input(&mut self, text: &str, at_start: bool) {
        let field = &mut self.agent.view.input;
        if at_start {
            if !field.text().starts_with(text) {
                let rest = field.text().to_owned();
                field.set_text(&format!("{text}{rest}"));
            }
            field.set_caret(text.chars().count(), false);
        } else {
            // 写在光标处，不替换选中的字。
            field.set_caret(field.caret(), false);
            let before = field.text().chars().take(field.caret()).last();
            if before.is_some_and(|c| !c.is_whitespace()) {
                field.insert(" ");
            }
            field.insert(text);
        }
        self.set_focus(Focus::Agent(AgentFocus::Input));
        self.reset_blink();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::snapshot::blank_app;

    #[test]
    fn mention_and_command_write_their_key_into_the_input() {
        let mut app = blank_app(false);
        app.agent.view.input.set_text("看看");
        app.pick_add_item(2);
        assert_eq!(app.agent.view.input.text(), "看看 @");
        app.agent.view.input.set_text("修一下");
        let command = ITEMS
            .iter()
            .position(|item| *item == AddItem::Command)
            .unwrap();
        app.pick_add_item(command);
        assert_eq!(app.agent.view.input.text(), "/修一下");
        assert_eq!(app.agent.view.input.caret(), 1);
        app.pick_add_item(command);
        assert_eq!(app.agent.view.input.text(), "/修一下", "已经有了不再加");
        assert_eq!(add_items().len(), ITEMS.len());
        assert!(add_items()[2].separator && !add_items()[1].separator);
    }
}

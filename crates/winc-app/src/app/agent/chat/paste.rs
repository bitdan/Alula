//! 把图片和文件放进 Agent 的输入框：
//! - 粘贴：剪贴板里是复制的文件时，每个文件成为附件；没有文字、只有图片（例如截图）时，图片在
//!   后台存成 PNG，放进图片库（见 `pictures`），存好后成为图片附件；其余照常粘贴文字。
//! - 拖放：从系统文件管理器拖到 Agent 面板上的文件成为附件（图片作为图片）。

use std::path::PathBuf;

use winc_i18n::t;

use crate::app::agent::AgentEvent;
use crate::app::{App, NoticeKind, UserEvent};

impl App {
    /// 焦点在 Agent 输入框时粘贴：剪贴板里的文件或图片成为附件。返回是否这样处理了（否则照常
    /// 粘贴文字）。
    pub(in crate::app) fn paste_into_agent(&mut self) -> bool {
        let files = self.clipboard.files();
        if !files.is_empty() {
            for path in &files {
                self.hand_file_to_agent(path);
            }
            return true;
        }
        if self
            .clipboard
            .text()
            .is_some_and(|text| !text.trim().is_empty())
        {
            return false;
        }
        let Some(image) = self.clipboard.image() else {
            return false;
        };
        if self.focus == crate::app::Focus::Agent(crate::app::agent::AgentFocus::Transfer) {
            self.paste_into_transfer(image);
            return true;
        }
        let dir = crate::app::terminal::local_paste::paste_dir();
        let task = move || {
            let saved = crate::app::terminal::local_paste::save(&dir, image);
            (saved.map(super::pictures::keep_pasted)).map_err(|e| e.to_string())
        };
        match self.link.proxy.clone() {
            Some(proxy) => {
                winc_editor::background::spawn_blocking(move || {
                    let _ = proxy.send_event(UserEvent::Agent(AgentEvent::ImageSaved(task())));
                });
            }
            None => {
                let result = task();
                self.agent_image_saved(result);
            }
        }
        true
    }

    /// 粘贴的图片已存成文件（[`App::paste_into_agent`]）：成为图片附件；失败时说明原因。
    pub(crate) fn agent_image_saved(&mut self, result: Result<PathBuf, String>) {
        match result {
            Ok(path) => self.attach_path_to_agent(&path),
            Err(error) => self.notify(
                NoticeKind::Error,
                t!("agent-chat-image-paste-failed", error = error),
            ),
        }
    }

    /// (`x`, `y`) 在显示着的 Agent 面板上：拖进来的文件放到这里成为附件，正看着设备时发给
    /// 它。总览上不能放。
    pub(in crate::app) fn agent_chat_drop_at(&self, x: f32, y: f32) -> bool {
        self.agent.overview.is_none()
            && self.agent_panel_shown()
            && self.agent.view.area.contains(x, y)
    }

    /// 拖进来、粘贴的文件：看着设备时发给它，否则成为对话的附件。
    pub(in crate::app) fn hand_file_to_agent(&mut self, path: &std::path::Path) {
        match self.agent.transfer.is_some() {
            true => self.send_transfer_files(vec![path.to_path_buf()]),
            false => self.attach_path_to_agent(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    use crate::app::workspace::file_drop::DropZone;

    #[test]
    fn the_shown_panel_is_a_drop_target_for_files() {
        let mut app = blank_app(false);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        shoot_if_asked(&mut app, "agent-drop");
        let area = app.agent.view.area;
        assert!(area.w > 0.0 && area.h > 0.0, "the panel was laid out");
        let (x, y) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        assert_eq!(app.drop_zone(x, y), DropZone::Agent);
        assert_ne!(app.drop_zone(area.x - 20.0, y), DropZone::Agent);
    }

    /// 粘贴的多行文字整段留在输入框里，框跟着长高，太长时在框里滚动；发出以后、换一段会话以后
    /// 也一样。
    #[test]
    fn pasted_lines_stay_whole_and_the_box_grows() {
        use crate::app::Focus;
        use crate::app::agent::AgentFocus;
        let mut app = blank_app(false);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        app.set_focus(Focus::Agent(AgentFocus::Input));
        let text = "已经实现，参考现有的选人功能。\r\n\r\n在提交弹窗中：\r\n- 展示名称和状态。\r\n\
                    - 默认选中原来的人，支持搜索。\r\n- 不可用的账号禁止选择。\r\n- 支持刷新状态。";
        let whole = text.replace("\r\n", "\n");
        app.edit_field(|field| field.insert(text));
        assert_eq!(app.agent.view.input.text(), whole);
        shoot_if_asked(&mut app, "agent-paste-lines");
        let height = |app: &crate::app::App| app.agent.view.input.view.area.h;
        assert_eq!(height(&app), 7.0 * 20.0, "七行都露出来");

        // 很长时框不再长高，滚轮在框里滚动。
        app.edit_field(|field| field.insert(&"\n又一行".repeat(40)));
        shoot_if_asked(&mut app, "agent-paste-long");
        let view = &app.agent.view.input.view;
        assert!(view.area.h <= 12.0 * 20.0 && view.scroll > 0.0);
        let (area, before) = (view.area, view.scroll);
        let up = winit::event::MouseScrollDelta::LineDelta(0.0, 1.0);
        assert!(app.agent_chat_wheel((area.x + 5.0, area.y + 5.0), up));
        assert!(app.agent.view.input.view.scroll < before);

        app.agent.view.replace_draft(None);
        app.edit_field(|field| field.insert("一\n二"));
        assert_eq!(app.agent.view.input.text(), "一\n二");
        app.agent
            .chat
            .get_mut()
            .push(crate::app::agent::chat::EntryKind::User, whole);
        shoot_if_asked(&mut app, "agent-paste-sent");
    }
}

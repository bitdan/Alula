//! 工具块和改动列表上的按钮：展开、看差异、保留和丢弃，见 [`super`]。

use std::path::Path;

use winc_backend::fs;
use winc_editor::diff_view::{DiffSide, DiffView};
use winc_i18n::t;

use super::{FileSnapshot, commands};
use crate::app::App;

impl App {
    /// 编辑器里的文件写在界面上的路径：打开的目录里的写相对路径。
    pub(crate) fn agent_display_path(&self, path: &Path) -> String {
        let shown = self
            .editor
            .root()
            .and_then(|root| path.strip_prefix(root).ok())
            .unwrap_or(path);
        shown.display().to_string()
    }

    /// 点开或收起第 `index` 段的工具块。
    pub(in crate::app::agent::chat) fn toggle_agent_tool(&mut self, index: usize) {
        let chat = &mut self.agent.chat;
        chat.next_revision += 1;
        let revision = chat.next_revision;
        if let Some(entry) = chat.entries.get_mut(index)
            && let Some(tool) = entry.tool.as_mut()
        {
            tool.open = !tool.open;
            entry.revision = revision;
            // 点开最后一块时不要被「跟着最新内容」拉走。
            self.agent.view.follow = false;
            self.agent.view.release_find();
        }
        self.request_redraw();
    }

    /// 在差异视图里比较第 `index` 段改的文件：本次会话改之前和现在。
    pub(in crate::app::agent::chat) fn open_agent_tool_diff(&mut self, index: usize) {
        let chat = &self.agent.chat;
        let Some(path) = (chat.entries.get(index))
            .and_then(|e| e.tool.as_ref())
            .and_then(|tool| tool.file.clone())
        else {
            return;
        };
        self.open_agent_change(&path);
    }

    /// 在差异视图里比较 `path` 在本次会话里改之前和现在的内容。
    pub(in crate::app) fn open_agent_change(&mut self, path: &Path) {
        let original = (self.agent.chat.changes.iter())
            .find(|c| c.path == path)
            .and_then(|c| c.original.clone());
        let name = winc_editor::display_name(path).into_owned();
        let Some(original) = original else {
            self.flash(t!("agent-chat-no-original", name = name.as_str()));
            return;
        };
        let now = self.agent_current_text(path);
        let language = winc_syntax::detect(&name);
        let old = DiffSide::new(
            t!("agent-chat-side-before", name = name.as_str()),
            &original,
            None,
            language,
        );
        let new = DiffSide::new(
            t!("agent-chat-side-now", name = name.as_str()),
            &now,
            None,
            language,
        );
        let title = t!("agent-chat-diff-title", name = name.as_str());
        self.show_compare(&title, DiffView::new(old, new));
    }

    /// 文件现在的内容：编辑器里打开着时取编辑器里的（可能还没保存），否则读磁盘；文件不在了时
    /// 为空。
    pub(in crate::app) fn agent_current_text(&self, path: &Path) -> String {
        let open = (self.editor.documents.iter())
            .find(|doc| doc.path.as_deref() == Some(path))
            .and_then(|doc| doc.text().rope().map(ToString::to_string));
        open.unwrap_or_else(|| winc_backend::fs::read_to_string(path).unwrap_or_default())
    }
}

impl App {
    /// 保留第 `index` 个改动：从列表里拿掉，文件不动。
    pub(in crate::app::agent::chat) fn keep_agent_change(&mut self, index: usize) {
        let chat = &mut self.agent.chat;
        if index < chat.changes.len() {
            chat.changes.remove(index);
        }
        self.agent.view.confirm_discard = false;
        self.request_redraw();
    }

    /// 全部保留。
    pub(in crate::app::agent::chat) fn keep_agent_changes(&mut self) {
        let chat = &mut self.agent.chat;
        chat.changes.clear();
        self.agent.view.confirm_discard = false;
        self.request_redraw();
    }

    /// 只丢弃能确认是 Agent 写入的改动，跳过的文件留在列表里。
    pub(in crate::app::agent::chat) fn discard_agent_change(&mut self, index: usize) -> bool {
        !self.holds_back_guess(index) && self.discard_checked(index)
    }

    /// 核对过文件没有再变，才丢弃第 `index` 个改动。
    pub(super) fn discard_checked(&mut self, index: usize) -> bool {
        let Some(change) = self.agent.chat.changes.get(index) else {
            return false;
        };
        let name = self.agent.chat.display_path(&change.path);
        let document_path = self.editor.document_path(&change.path);
        if self
            .editor
            .documents
            .iter()
            .any(|doc| doc.path.as_deref() == Some(document_path.as_path()) && doc.is_dirty())
        {
            self.flash(t!("agent-chat-discard-unsaved", name = name.as_str()));
            return false;
        }
        let Some(original) = &change.original else {
            self.flash(t!("agent-chat-no-original", name = name.as_str()));
            return false;
        };
        let (Some(after), Some(now)) = (&change.after, FileSnapshot::read(&change.path)) else {
            self.flash(t!("agent-chat-discard-unverified", name = name.as_str()));
            return false;
        };
        if *after != now {
            self.flash(t!("agent-chat-discard-changed", name = name.as_str()));
            return false;
        }
        let saving = winc_editor::writes::saving(&change.path);
        let result = match (change.created, after) {
            (true, FileSnapshot::Text(_)) => fs::remove_file(&change.path),
            (true, FileSnapshot::Missing) => Ok(()),
            // 即使在检查之后又有人创建了同名文件，也不能覆盖。
            (false, FileSnapshot::Missing) => commands::restore_parent(&change.path)
                .and_then(|()| fs::create_new(&change.path, original.as_bytes())),
            (false, FileSnapshot::Text(_)) => {
                fs::save(&change.path, &fs::SaveOptions::default(), |out| {
                    out.write_all(original.as_bytes())
                })
                .map(|_| ())
                .map_err(std::io::Error::other)
            }
        };
        // 已打开的干净文档由文件监视重新读取。
        match result {
            Ok(()) => {
                saving.done();
                self.agent.chat.changes.remove(index);
                self.request_redraw();
                true
            }
            Err(e) => {
                let error = e.to_string();
                self.flash(t!(
                    "agent-chat-discard-failed",
                    name = name.as_str(),
                    error = error
                ));
                false
            }
        }
    }

    /// 「全部丢弃」：第一次点只是要求确认，再点一次才丢弃。
    pub(in crate::app::agent::chat) fn discard_agent_changes(&mut self) {
        if !self.agent.view.confirm_discard {
            self.agent.view.confirm_discard = true;
            self.request_redraw();
            return;
        }
        self.agent.view.confirm_discard = false;
        let mut index = 0;
        while index < self.agent.chat.changes.len() {
            if self.skips_guess(index) || !self.discard_checked(index) {
                index += 1;
            }
        }
        self.tell_skipped_guesses();
        self.request_redraw();
    }

    /// 在差异视图里看第 `index` 个改动。
    pub(in crate::app::agent::chat) fn open_agent_change_at(&mut self, index: usize) {
        if let Some(path) = self.agent.chat.changes.get(index).map(|c| c.path.clone()) {
            self.open_agent_change(&path);
        }
    }
}

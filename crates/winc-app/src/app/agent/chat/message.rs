//! 对话里的图片与文件共用一个右键菜单。文件沿用对话里的路径检查，只能操作会话目录里的文件。

use std::collections::HashSet;
use std::sync::Arc;

use winc_i18n::t;

use super::refs::Reference;
use super::{Attachment, ChatHit, Entry, EntryKind};
use crate::app::App;
use crate::app::agent::AgentPick;
use crate::app::agent::tasks::TaskCommand;
use crate::app::agent::transfer::messages::{Action, ChatTarget};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::workspace::files::Pick;

pub(super) fn item(action: Action, enabled: bool) -> MenuEntry {
    MenuEntry::Item(
        MenuCommand::AgentTask(TaskCommand::Message(action)),
        enabled,
    )
}

#[derive(Debug, Default)]
pub(crate) struct Media {
    pub scroll: f32,
    pub files: Vec<Arc<Reference>>,
    entries: usize,
}

impl Media {
    /// `attach::compose` 把文件写进提问末尾的清单。仅从清单还原附件，不收集回答里的任意路径。
    pub(crate) fn refresh(&mut self, entries: &[Entry]) {
        if self.entries == entries.len() {
            return;
        }
        self.entries = entries.len();
        self.files.clear();
        let mut seen = HashSet::new();
        for entry in entries.iter().filter(|e| e.kind == EntryKind::User) {
            for block in entry.text.split("\n\n") {
                let Some((heading, list)) = block.split_once("\n- ") else {
                    continue;
                };
                if heading != t!("agent-chat-mentioned")
                    && !(heading.ends_with([':', '：'])
                        && heading.len() > 20
                        && winc_i18n::matches_other_locales(
                            "agent-chat-mentioned",
                            &heading.to_lowercase(),
                        ))
                {
                    continue;
                }
                for path in list.split("\n- ") {
                    if !path.is_empty()
                        && !path.ends_with('/')
                        && !path.contains(['\r', '\n'])
                        && seen.insert(path)
                    {
                        self.files.push(Arc::new(Reference::File {
                            path: path.to_owned(),
                            lines: None,
                        }));
                    }
                }
            }
        }
    }
}

impl App {
    pub(super) fn toggle_chat_media(&mut self) {
        if self.agent.view.media.take().is_none() {
            self.close_agent_find();
            self.agent.view.sel = None;
            self.agent.view.media = Some(Media::default());
        }
        self.request_redraw();
    }

    pub(super) fn open_chat_file(&mut self, index: usize) {
        if let Some(reference) = self
            .agent
            .view
            .media
            .as_ref()
            .and_then(|m| m.files.get(index))
            .cloned()
        {
            self.open_agent_ref(&reference);
        }
    }

    pub(super) fn target_chat_attachment(&mut self, x: f32, y: f32) -> Option<ChatTarget> {
        let target = match self.agent_chat_hit(x, y)? {
            ChatHit::Picture(entry, index) => ChatTarget::Picture(entry, index),
            ChatHit::MediaFile(index) => ChatTarget::File(index),
            _ => return None,
        };
        self.agent.view.sel = None;
        Some(target)
    }

    fn media_path(&self, index: usize) -> Option<&std::path::Path> {
        let view = &self.agent.view;
        let Reference::File { path, .. } = view.media.as_ref()?.files.get(index)?.as_ref() else {
            return None;
        };
        view.refs.file(path)
    }

    pub(super) fn chat_attachment_menu(&self, target: &ChatTarget) -> Vec<MenuEntry> {
        let (enabled, copy) = match *target {
            ChatTarget::Picture(entry, index) => {
                let chat = self.agent.chat.get();
                let ready = chat
                    .entries
                    .get(entry)
                    .and_then(|e| e.images.get(index))
                    .is_some_and(|p| p.stored().is_some());
                (ready, MenuEntry::Item(MenuCommand::Copy, ready))
            }
            ChatTarget::File(index) => {
                let ready = self.media_path(index).is_some();
                (ready, item(Action::Path, ready))
            }
            _ => return Vec::new(),
        };
        vec![
            MenuEntry::Item(MenuCommand::QuoteToAgent, enabled),
            copy,
            item(Action::Forward, enabled),
            item(Action::Save, enabled),
        ]
    }

    pub(super) fn run_chat_attachment_menu(&mut self, target: &ChatTarget, command: MenuCommand) {
        let (path, picture) = match *target {
            ChatTarget::Picture(entry, index) => {
                let Some(path) = self.chat_picture_file(entry, index) else {
                    self.flash(t!("agent-picture-gone"));
                    return;
                };
                (path, true)
            }
            ChatTarget::File(index) => {
                let Some(path) = self.media_path(index) else {
                    return;
                };
                (path.to_path_buf(), false)
            }
            _ => return,
        };
        match command {
            MenuCommand::QuoteToAgent => {
                self.agent.view.media = None;
                self.attach_to_draft(if picture {
                    Attachment::Image(path)
                } else {
                    Attachment::File(path)
                });
            }
            MenuCommand::Copy if picture => self.copy_image_file(path),
            MenuCommand::AgentTask(TaskCommand::Message(Action::Forward)) => {
                self.forward_chat_file(path)
            }
            MenuCommand::AgentTask(TaskCommand::Message(Action::Path)) => {
                self.set_clipboard(path.to_string_lossy().into_owned(), false)
            }
            MenuCommand::AgentTask(TaskCommand::Message(Action::Save)) => {
                self.pick(Pick::Agent(if picture {
                    AgentPick::SavePicture(path)
                } else {
                    AgentPick::SaveChatFile(path)
                }))
            }
            _ => {}
        }
        self.request_redraw();
    }
}

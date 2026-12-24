//! 改动列表里可能由命令改的文件，和丢弃它们的规矩。
//!
//! 这些文件是比较目录得来的（见 `review::turn::commands`），说不准里面有没有用户自己的修改。所以：
//! 「全部丢弃」跳过它们；用户或别的会话同时写过的不能丢弃；其余的单独点「丢弃」时说明白再问一次，
//! 同意以后仍要核对文件和这一轮结束时一样。

use std::path::{Path, PathBuf};

use winc_core::diff::line_hunks;
use winc_editor::folder_state::FileState;
use winc_editor::writes::same_file;
use winc_i18n::t;

use super::{FileSnapshot, SessionChange};
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::Session;
use crate::app::agent::review::turn::commands::Found;
use crate::app::lifecycle::alert::AlertButton;
use crate::app::{App, UserEvent};

/// 一个文件的改动有多少把握是 Agent 做的。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Doubt {
    /// 编辑工具报的。
    #[default]
    None,
    /// 可能是命令改的。
    Guessed,
    /// 同上，而且用户或别的会话同时也写过。
    Mixed,
}

fn snapshot(state: &FileState) -> Option<FileSnapshot> {
    match state {
        FileState::Missing => Some(FileSnapshot::Missing),
        FileState::Text(text) => Some(FileSnapshot::Text(text.clone())),
        FileState::Other => None,
    }
}

fn text(state: &FileSnapshot) -> &str {
    match state {
        FileSnapshot::Text(text) => text,
        FileSnapshot::Missing => "",
    }
}

impl SessionChange {
    /// 按原文和现在的内容重新数行数；不知道原文时不动。
    fn recount(&mut self, now: &str) {
        if let Some(original) = &self.original {
            let hunks = line_hunks(original, now);
            self.added = hunks.iter().map(|h| h.new.len()).sum();
            self.deleted = hunks.iter().map(|h| h.old.len()).sum();
        }
    }
}

impl Session {
    /// 第 `turn` 轮里命令可能改了 `found`：记进改动列表。
    pub(in crate::app::agent) fn record_command_change(&mut self, turn: u64, found: &Found) {
        let change = &found.change;
        let before = change.before.as_ref().and_then(snapshot);
        let Some(now) = snapshot(&change.after) else {
            return;
        };
        let doubt = if found.mixed {
            Doubt::Mixed
        } else {
            Doubt::Guessed
        };
        let created = before == Some(FileSnapshot::Missing);
        let after = (change.exact && before.is_some()).then(|| now.clone());
        let known = (self.changes.iter_mut()).find(|c| same_file(&c.path, &change.path));
        let Some(known) = known else {
            let mut new = SessionChange {
                path: change.path.clone(),
                original: before.as_ref().map(|b| text(b).to_owned()),
                added: 0,
                deleted: 0,
                created,
                after,
                turn,
                doubt,
            };
            new.recount(text(&now));
            self.changes.push(new);
            return;
        };
        // 用户或别的会话也写过：编辑工具报的原文和行数不动，只是不能再丢弃。
        if !found.mixed {
            let fresh = known.turn == turn;
            // 从上一轮的改动到这一轮开始，中间没有别人动过。
            let joined = fresh || (known.after.is_some() && (found.own || known.after == before));
            if fresh && let Some(before) = &before {
                known.original = Some(text(before).to_owned());
                known.created = created;
            }
            known.after = after.filter(|_| joined);
            known.recount(text(&now));
        }
        known.doubt = known.doubt.max(doubt);
    }
}

impl App {
    /// 第 `index` 个改动不能直接丢弃时，说明原因或者问用户，返回真。
    pub(super) fn holds_back_guess(&mut self, index: usize) -> bool {
        let chat = &self.agent.chat;
        let Some(change) = chat.changes.get(index) else {
            return false;
        };
        let name = chat.display_path(&change.path);
        match change.doubt {
            Doubt::None => return false,
            Doubt::Mixed => self.flash(t!("agent-chat-discard-mixed", name = name.as_str())),
            Doubt::Guessed => {
                let (id, path) = (chat.id, change.path.clone());
                self.show_alert(
                    &t!("agent-chat-discard-guess", name = name.as_str()),
                    t!("agent-chat-discard-guess-detail"),
                    vec![
                        AlertButton::cancel(t!("common-cancel")),
                        AlertButton::destructive(t!("agent-chat-discard")),
                    ],
                    None,
                    move |i, _| {
                        (i == 1)
                            .then(|| UserEvent::Agent(AgentEvent::DiscardGuess(id, path.clone())))
                    },
                );
            }
        }
        true
    }

    /// 「全部丢弃」不动第 `index` 个改动：不能确定是 Agent 改的。
    pub(super) fn skips_guess(&self, index: usize) -> bool {
        (self.agent.chat.changes.get(index)).is_some_and(|c| c.doubt != Doubt::None)
    }

    /// 「全部丢弃」以后说一声留下了几个不能确定的。
    pub(super) fn tell_skipped_guesses(&mut self) {
        let left = (self.agent.chat.changes.iter())
            .filter(|c| c.doubt != Doubt::None)
            .count();
        if left > 0 {
            self.flash(t!("agent-chat-discard-guesses-left", count = left));
        }
    }

    /// 确认了丢弃会话 `id` 里 `path` 可能由命令做的改动；仍要核对文件没有再变过。
    pub(in crate::app::agent) fn discard_guess(&mut self, id: u64, path: &Path) {
        let chat = &self.agent.chat;
        let index = (chat.changes.iter()).position(|c| c.path == path && c.doubt == Doubt::Guessed);
        // 确认期间可能换了会话，或者用户又动了这个文件。
        if let Some(index) = index.filter(|_| chat.id == id) {
            self.discard_checked(index);
        }
    }
}

/// 删掉的文件连同目录一起没了时，先把目录建回来。
pub(super) fn restore_parent(path: &Path) -> std::io::Result<()> {
    let parent: Option<PathBuf> = path.parent().map(Path::to_path_buf);
    parent.map_or(Ok(()), |dir| winc_backend::fs::create_dir_all(&dir))
}

#[cfg(test)]
impl App {
    /// 点两次「全部丢弃」。
    pub(in crate::app::agent) fn discard_all_for_test(&mut self) {
        self.discard_agent_changes();
        self.discard_agent_changes();
    }

    /// 点第 `index` 个改动的「丢弃」。
    pub(in crate::app::agent) fn discard_for_test(&mut self, index: usize) -> bool {
        self.discard_agent_change(index)
    }
}

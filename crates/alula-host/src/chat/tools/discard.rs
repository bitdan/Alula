//! 丢弃一个文件的改动：核对它还是 Agent 写完时的样子，再写回第一次改之前的内容。
//!
//! 有没保存的修改、说不清原来是什么、后来又被动过的一律不写，留在列表里。可能由命令改的要用户看过
//! 说明才丢，规矩见 [`super::commands`]。

use std::path::Path;

use winc_backend::fs;
use winc_i18n::t;

use super::{FileSnapshot, commands};
use crate::chat::Session;
use commands::Doubt;

/// 为什么没有丢弃；附上写在界面上的文件名。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// 列表里没有这一项了。
    Gone,
    /// 可能是命令改的，用户还没同意丢弃。
    Guessed(String),
    /// 可能是命令改的，用户或别的会话同时也写过：不能丢弃。
    Mixed(String),
    /// 编辑器里有没保存的修改。
    Unsaved(String),
    /// 不知道改之前是什么。
    NoOriginal(String),
    /// 核实不了现在的内容是不是 Agent 写的。
    Unverified(String),
    /// 后来又变过。
    Changed(String),
    /// 写不回去，附上原因。
    Failed(String, String),
}

impl Kept {
    /// 要告诉用户的话。
    pub fn text(&self) -> String {
        match self {
            Kept::Gone => String::new(),
            Kept::Guessed(name) => t!("agent-chat-discard-guess", name = name.as_str()),
            Kept::Mixed(name) => t!("agent-chat-discard-mixed", name = name.as_str()),
            Kept::Unsaved(name) => t!("agent-chat-discard-unsaved", name = name.as_str()),
            Kept::NoOriginal(name) => t!("agent-chat-no-original", name = name.as_str()),
            Kept::Unverified(name) => t!("agent-chat-discard-unverified", name = name.as_str()),
            Kept::Changed(name) => t!("agent-chat-discard-changed", name = name.as_str()),
            Kept::Failed(name, error) => t!(
                "agent-chat-discard-failed",
                name = name.as_str(),
                error = error.as_str()
            ),
        }
    }
}

impl Session {
    /// 丢弃第 `index` 个改动。`agreed` 是用户看过说明，同意丢弃可能由命令改的；`unsaved` 说一个文件
    /// 在编辑器里有没有没保存的修改。
    ///
    /// # Errors
    ///
    /// 没有丢弃时返回原因，文件和列表都不动。
    pub fn discard_change(
        &mut self,
        index: usize,
        agreed: bool,
        unsaved: impl Fn(&Path) -> bool,
    ) -> Result<(), Kept> {
        let change = self.changes.get(index).ok_or(Kept::Gone)?;
        let name = self.display_path(&change.path);
        match change.doubt {
            Doubt::Mixed => return Err(Kept::Mixed(name)),
            Doubt::Guessed if !agreed => return Err(Kept::Guessed(name)),
            Doubt::Guessed | Doubt::None => {}
        }
        if unsaved(&change.path) {
            return Err(Kept::Unsaved(name));
        }
        let Some(original) = &change.original else {
            return Err(Kept::NoOriginal(name));
        };
        let (Some(after), Some(now)) = (&change.after, FileSnapshot::read(&change.path)) else {
            return Err(Kept::Unverified(name));
        };
        if *after != now {
            return Err(Kept::Changed(name));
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
        if let Err(e) = result {
            return Err(Kept::Failed(name, e.to_string()));
        }
        saving.done();
        self.changes.remove(index);
        Ok(())
    }

    /// 丢弃全部能确定是 Agent 写的改动，返回没丢成的原因；可能由命令改的不动，见
    /// [`Session::guessed_changes`]。
    pub fn discard_changes(&mut self, unsaved: impl Fn(&Path) -> bool) -> Vec<Kept> {
        let mut kept = Vec::new();
        let mut index = 0;
        while let Some(change) = self.changes.get(index) {
            if change.doubt != Doubt::None {
                index += 1;
            } else if let Err(why) = self.discard_change(index, false, &unsaved) {
                kept.push(why);
                index += 1;
            }
        }
        kept
    }

    /// 列表里有几个可能由命令改的。
    pub fn guessed_changes(&self) -> usize {
        (self.changes.iter())
            .filter(|c| c.doubt != Doubt::None)
            .count()
    }
}

#[cfg(test)]
mod tests;

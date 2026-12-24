//! 差异段头上的说明。

use std::path::Path;

use winc_editor::DocumentId;

use crate::app::App;

impl App {
    /// 本轮改动的差异里 `path` 那一段的说明：可能由命令改动、原来叫什么。
    pub(crate) fn agent_turn_note(&self, path: &Path) -> Option<&str> {
        self.combined_turn()?;
        self.agent.review.turn_notes.get(path).map(String::as_str)
    }

    /// 文档 `id` 里标出的行可能是命令改的。
    pub(crate) fn agent_marks_guessed(&self, id: DocumentId) -> bool {
        self.agent.review.turn_marks.guessed.contains(&id)
    }
}

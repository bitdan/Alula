//! 差异段头上的说明，和借给各会话的 Git。

use std::path::Path;
use std::sync::{Arc, PoisonError};

use winc_editor::DocumentId;

use super::{FindGit, GIT};
use crate::app::App;

impl App {
    /// 让各会话用本窗口的 `git`，见 [`GIT`]。
    pub(crate) fn lend_git(&self) {
        let (tool, shell) = (self.git.tool.clone(), self.format.formatter.shell().clone());
        let program = self.config.git_path.clone();
        let trust_all = self.config.git_trust_all_repositories == Some(true);
        let find: FindGit = Arc::new(move || {
            let git = tool.resolve(&shell, program.as_deref()).ok()?;
            git.trust_all(trust_all);
            Some(git)
        });
        *GIT.lock().unwrap_or_else(PoisonError::into_inner) = Some(find);
    }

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

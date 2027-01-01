//! 新对话只复用文件和分支，不继承旧对话的权限、消息或执行者身份。

use std::path::Path;

use super::TaskInfo;
use crate::chat::lead::integrate::inside;
use crate::chat::saved::Saved;
use crate::hub::AgentHub;

/// 已有工作树仍属于原仓库、原分支时，沿用它的比较基准。
pub fn recorded_tree(dir: &Path, branch: &str) -> Option<TaskInfo> {
    Saved::load().sessions.into_iter().find_map(|record| {
        let task = record.task?;
        (record.worker.is_none()
            && task.branch == branch
            && winc_editor::same_folder(Path::new(&record.dir), dir)
            && alula_workspace::matches_task(&task.repo, dir, branch))
        .then_some(task)
    })
}

impl AgentHub {
    /// 复用前检查所有窗口和停放的会话，包括在工作树子目录里执行的任务。
    pub fn tree_available(&self, dir: &Path) -> bool {
        self.available_except(dir, None)
    }

    fn available_except(&self, dir: &Path, except: Option<u64>) -> bool {
        !self.removing.iter().any(|r| inside(dir, &r.dir))
            && !self.open().any(|s| {
                Some(s.id) != except
                    && (s.active() || s.background_running() || s.links.worker.is_some())
                    && inside(&s.dir, dir)
            })
    }

    /// 切回旧对话继续发消息时也要检查，不能只在创建时排除并发写入。
    pub(crate) fn shared_tree_busy(&self, id: u64) -> bool {
        self.open().find(|s| s.id == id).is_some_and(|s| {
            s.task.is_some()
                && s.links.worker.is_none()
                && s.prep.is_none()
                && !self.available_except(&s.dir, Some(id))
        })
    }
}

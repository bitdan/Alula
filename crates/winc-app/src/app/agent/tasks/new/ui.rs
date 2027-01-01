//! 窗口里的「新工作树」：能不能选、发出第一个问题、准备好以后的输入框。

use crate::app::agent::chat::EntryKind;
use std::path::Path;

use super::super::setup::SetupApprovals;
use super::{Prepared, TaskInfo, branch_name};
use crate::app::App;

impl App {
    /// 输入框下面能选「新工作树」：Agent 开着、本机目录在 Git 仓库里、这段会话还什么都没问过
    /// （打开面板时预先启动的 Agent 不算；建工作树失败后留下的说明也不算，这样再发一次还是去建）。
    pub(crate) fn agent_task_place_shown(&self) -> bool {
        self.agent_wanted()
            && self
                .git
                .root
                .as_deref()
                .is_some_and(|r| !winc_backend::is_remote(r))
            && self.blank_workspace_chat()
    }

    pub(in crate::app::agent) fn blank_workspace_chat(&self) -> bool {
        let chat = self.agent.chat.get();
        (chat.entries.iter()).all(|e| matches!(e.kind, EntryKind::Note | EntryKind::Error))
            && !chat.busy()
            && chat.prep.is_none()
            && chat.pending_fork().is_none()
            && chat.flow.resume.is_none()
            && chat.task.is_none()
            && !chat.side
            && chat.links.worker.is_none()
    }

    /// 选了「新工作树」，发出问题时建工作树（见本模块）。
    pub(crate) fn agent_wants_worktree(&self) -> bool {
        self.workspace_selected() && self.agent_task_place_shown()
    }

    /// 主目录有没提交的改动：新工作树里看不到它们，菜单里写明。
    pub(crate) fn agent_task_dirty(&self) -> bool {
        self.git
            .status
            .as_ref()
            .is_some_and(|s| !s.entries.is_empty())
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "只用于本机目录：远端仓库不显示「新工作树」"
    )]
    /// 把第一个问题 `prompt`（界面上显示 `shown`，发给 Agent 的是 `input`）变成工作树任务：
    /// 后台建工作树，建好后启动 Agent 发出去。返回是否开始了。
    pub(in crate::app::agent) fn start_agent_task(
        &mut self,
        prompt: &str,
        shown: String,
        input: Vec<alula_agent::chat::Input>,
    ) -> bool {
        let Some(waker) = self.agent_waker() else {
            return false;
        };
        let Some(repo) = self.worktree_main_path().map(Path::to_path_buf) else {
            return false;
        };
        // 后台优先查 origin 的默认分支，这里只准备没有本地远端引用时的基准。
        let base = match self.git.status.as_ref().and_then(|s| s.head.as_ref()) {
            Some(winc_editor::git::Head::Branch(name)) => name.clone(),
            _ => "HEAD".to_owned(),
        };
        let branches: Vec<String> = (self.git.branches.iter())
            .filter(|b| !b.remote)
            .map(|b| b.name.clone())
            .collect();
        let branch = branch_name(prompt, |name| {
            branches.iter().any(|b| b == name)
                || self.new_worktree_dir(name).is_some_and(|d| d.exists())
        });
        let Some(dir) = self.new_worktree_dir(&branch) else {
            return false;
        };
        let settings = self.agent_settings();
        // 只运行同意过的；没同意过的在这之前已经问过了。
        let setup = (!self.agent.view.skip_setup)
            .then(|| self.approved(&repo))
            .flatten();
        let task = TaskInfo { repo, branch, base };
        let mut chat = self.agent.chat.get_mut();
        let job = chat.begin_tree_task(Some(waker.clone()), &settings, prompt, task, dir, setup);
        chat.flow.enqueue(shown, input);
        self.agent.view.place_session = None;

        job.spawn(&settings, Some(waker));
        true
    }

    /// 本窗口的会话准备好了没有；失败时把问题放回输入框（输入框空着时）。
    pub(in crate::app::agent) fn poll_agent_prep(&mut self) {
        let prepared = self.agent.chat.get_mut().poll_prep();
        if let Prepared::Failed(prompt) = prepared
            && self.agent.view.input.text().trim().is_empty()
        {
            self.agent.view.input.set_text(&prompt);
            let end = self.agent.view.input.text().chars().count();
            self.agent.view.input.set_caret(end, false);
            self.agent.view.place_session = Some(self.agent.chat.get().id);
            self.agent.view.new_worktree = true;
        }
    }
}

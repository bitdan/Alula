//! 手机上新建任务时借用窗口的部分。

use crate::app::agent::chat::Session;
use std::path::Path;

use super::{NoTree, PhoneTree};
use crate::app::App;
use crate::app::agent::{AgentSettings, Waker};

impl App {
    /// 能不能从目录 `project` 建工作树，建的话按 `settings` 放。
    ///
    /// # Errors
    ///
    /// 不能时返回原因。
    pub(crate) fn phone_tree(
        &self,
        project: &Path,
        settings: &AgentSettings,
    ) -> Result<PhoneTree, NoTree> {
        PhoneTree::find(project, settings, self)
    }

    /// 在后台为 `session` 建工作树，建好后在那里启动 Agent，发出设备 `sent` 发来的 `text`。
    pub(crate) fn start_phone_tree(
        &mut self,
        session: &mut Session,
        tree: PhoneTree,
        text: &str,
        sent: String,
        settings: &AgentSettings,
        waker: Option<Waker>,
    ) {
        let job = tree.begin(session, text, sent, settings, waker);
        self.spawn_tree(job);
    }
}

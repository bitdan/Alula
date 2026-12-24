//! 测试用：手机上新建任务时，准备命令同意过没有由窗口的记录说了算。

use std::path::Path;

use super::{NoTree, PhoneTree};
use crate::app::App;
use crate::app::agent::AgentSettings;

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
}

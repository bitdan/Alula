//! 用户在窗口里归档以后排上同步。

use alula_agent::chat::Backend;
use alula_agent::sessions::Change;

use crate::app::App;

impl App {
    /// 用户归档（`on`）或取消归档了 `backend` 的会话 `id`。
    pub(in crate::app::agent) fn sync_archive(&mut self, backend: Backend, id: &str, on: bool) {
        let mut hub = self.link.shared.agents.borrow_mut();
        hub.sync(backend, id, Change::Archive(on));
    }
}

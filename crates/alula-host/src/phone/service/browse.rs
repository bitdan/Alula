//! 手机上选文件夹、看改动和文件：在后台读，读好了回到主线程答复。

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use alula_remote::{Code, Failure, Reply, RequestKey, Server};

use crate::host::{Host, Shell};
use crate::phone::folders;

impl<S: Shell> Host<'_, S> {
    pub(super) fn phone_browse(&mut self, key: RequestKey, path: Option<String>) {
        let home = self.0.home();
        self.phone_later(key, move || {
            folders::list(path.map(PathBuf::from).as_deref(), home)
                .map(Reply::Folders)
                .map_err(|why| Failure::new(Code::NotFound, why.kind().to_string()))
        });
    }

    /// 在后台做 `job`，做完回到主线程用它的结果答复 `key`。
    pub(super) fn phone_later(
        &mut self,
        key: RequestKey,
        job: impl FnOnce() -> Result<Reply, Failure> + Send + 'static,
    ) {
        // 关掉服务时换成新的一份，晚到的结果就没有人取了。
        let listed = Arc::clone(&self.hub().phone.listed);
        let wake = self.phone_waker();
        winc_editor::background::spawn_blocking(move || {
            let found = job();
            let mut listed = listed.lock().unwrap_or_else(PoisonError::into_inner);
            listed.push((key, found));
            drop(listed);
            wake();
        });
    }

    /// 答复已经读好的。
    pub(super) fn answer_browsed(&mut self, server: &Server) {
        let listed = {
            let hub = self.hub();
            let mut listed = (hub.phone.listed.lock()).unwrap_or_else(PoisonError::into_inner);
            std::mem::take(&mut *listed)
        };
        // 先记下再答复：设备接着就会来问。
        self.save_found_pulls();
        for (key, found) in listed {
            server.reply(key, found);
        }
    }
}

//! 手机上选文件夹：在后台读，读好了回到主线程答复。

use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use alula_remote::{Code, Failure, Reply, RequestKey, Server};

use crate::host::{Host, Shell};
use crate::phone::folders;

impl<S: Shell> Host<'_, S> {
    pub(super) fn phone_browse(&mut self, key: RequestKey, path: Option<String>) {
        // 关掉服务时换成新的一份，晚到的结果就没有人取了。
        let listed = Arc::clone(&self.hub().phone.listed);
        let wake = self.phone_waker();
        let home = self.0.home();
        winc_editor::background::spawn_blocking(move || {
            let found = folders::list(path.map(PathBuf::from).as_deref(), home)
                .map(Reply::Folders)
                .map_err(|why| Failure::new(Code::NotFound, why.kind().to_string()));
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
        for (key, found) in listed {
            server.reply(key, found);
        }
    }
}

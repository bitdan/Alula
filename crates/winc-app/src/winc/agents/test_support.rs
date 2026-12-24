//! 测试没有事件循环：给它们代替主循环的办法，和直接对会话做事的入口。

use alula_agent::chat::Backend;

use super::*;
use crate::app::agent::chat::remote::{Done, Op, Refused};

impl Winc {
    /// 测试用：对会话 `id` 做 `op`，不管它在哪个窗口里还是停放着。
    pub(crate) fn agent_op(&mut self, id: u64, op: Op) -> Result<Done, Refused> {
        Host::new(self).op(id, op)
    }

    /// 测试用：现在不能为会话 `id` 启动进程的原因。
    pub(crate) fn agent_start_denied(&mut self, id: u64) -> Option<Refused> {
        Host::new(self).start_denied(id)
    }

    /// 测试用：会话 `id` 来了事件。
    pub(crate) fn agent_session(&mut self, id: u64) {
        Host::new(self).event(Event::Session(id));
    }

    /// 测试用：后台永久删除会话有了结果。
    pub(crate) fn agent_session_deleted(
        &mut self,
        backend: Backend,
        id: &str,
        result: Result<(), String>,
    ) {
        Host::new(self).event(Event::Deleted(backend, id.to_owned(), result));
    }

    /// 测试用：在目录 `state` 里存着私钥，开着手机远程（只听回环地址）。
    pub(crate) fn open_phone_for_test(&mut self, state: &std::path::Path) {
        self.shared.agents.borrow_mut().phone.test = Some(state.to_path_buf());
        self.settle();
    }

    /// 测试用：同打开设置里的开关，端口是 `port`。
    pub(crate) fn start_phone_for_test(&mut self, port: u16) {
        Host::new(self).start_phone_for_test(port);
    }

    /// 测试用：同关掉设置里的开关。
    pub(crate) fn close_phone_for_test(&mut self) {
        self.shared.agents.borrow_mut().phone.test = None;
        self.settle();
    }

    /// 测试用：界面线程转一圈，处理服务的叫醒、会话 `ids` 的事件和到点的事。
    pub(crate) fn turn_for_test(&mut self, ids: &[u64]) {
        for &id in ids {
            self.agent_session(id);
        }
        let woken = &std::sync::Arc::clone(&self.shared.agents.borrow().phone.woken);
        if woken.load(std::sync::atomic::Ordering::Acquire) {
            Host::new(self).event(Event::Phone);
        }
        self.settle();
        Host::new(self).phone_tick_for_test();
    }
}

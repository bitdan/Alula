//! 测试没有事件循环：给它们代替「叫醒界面线程」的办法。

use super::*;

impl Winc {
    /// 测试用：在目录 `state` 里存着私钥，开着手机远程（只听回环地址）。
    pub(crate) fn open_phone_for_test(&mut self, state: &std::path::Path) {
        self.shared.agents.borrow_mut().phone.test = Some(state.to_path_buf());
        self.settle();
    }

    /// 测试用：同打开设置里的开关，端口是 `port`。
    pub(crate) fn start_phone_for_test(&mut self, port: u16) {
        self.start_phone(port);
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
        if (self.shared.agents.borrow().phone.woken).load(Ordering::Acquire) {
            self.phone_event();
        }
        self.settle();
        self.phone_tick(Instant::now());
    }
}

#[test]
fn start_errors_say_what_to_do() {
    let of = |kind: ErrorKind| problem(&io::Error::new(kind, "x"));
    assert_eq!(of(ErrorKind::AddrInUse), Problem::PortInUse);
    assert_eq!(of(ErrorKind::PermissionDenied), Problem::PortDenied);
    assert_eq!(of(ErrorKind::InvalidData), Problem::Damaged);
    assert_eq!(of(ErrorKind::OutOfMemory), Problem::Other("x".to_owned()));
}

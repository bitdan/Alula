//! 用系统自带的 `caffeinate`。

use std::process::{Child, Command, Stdio};

#[derive(Debug)]
pub(super) struct Request(Child);

impl Request {
    pub(super) fn new() -> Option<Self> {
        // -i：不因闲置而休眠；-w：本进程没了（包括崩溃）它也退出。
        Command::new("/usr/bin/caffeinate")
            .args(["-i", "-w", &std::process::id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
            .map(Self)
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

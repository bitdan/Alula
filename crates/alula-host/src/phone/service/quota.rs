//! 手机总览每分钟轮询，多台设备共享一次查询。

use std::time::{Duration, Instant};

use alula_agent::chat::Backend;
use alula_remote::{Reply, RequestKey};

use crate::host::{Host, Shell};
use crate::quota;

pub(super) fn due(last: &mut Option<Instant>, now: Instant) -> bool {
    if last.is_some_and(|at| now.duration_since(at) < Duration::from_secs(45)) {
        return false;
    }
    *last = Some(now);
    true
}

impl<S: Shell> Host<'_, S> {
    pub(super) fn phone_quota(&mut self, key: RequestKey) {
        let program = self.0.lend().settings.program(Backend::Codex);
        let before = quota::latest(Backend::Codex);
        self.phone_later(key, move || {
            if let Ok(limits) = alula_agent::sessions::codex_quota(program.as_deref()) {
                quota::update_codex(&before, limits);
            }
            Ok(Reply::Quota(quota::left(crate::chat::saved_now())))
        });
    }
}

#[test]
fn repeated_requests_do_not_postpone_the_next_poll() {
    let mut last = None;
    let start = Instant::now();
    assert!(due(&mut last, start));
    assert!(!due(&mut last, start + Duration::from_secs(40)));
    assert!(due(&mut last, start + Duration::from_secs(60)));
}

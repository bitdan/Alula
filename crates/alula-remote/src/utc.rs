//! 协议中的绝对时间使用 UTC Unix 毫秒。经过的时长和超时由单调时钟计算。

use std::time::{SystemTime, UNIX_EPOCH};

/// 系统时间早于纪元或超出协议整数范围时按未知时间（0）处理。
pub fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or_default()
}

/// Agent 和本地历史提供 Unix 秒，只有进入协议时才换算一次。
pub fn from_seconds(seconds: u64) -> u64 {
    seconds.checked_mul(1000).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps_use_whole_milliseconds_since_the_epoch() {
        let base = UNIX_EPOCH + Duration::from_secs(1_798_000_000);
        assert_eq!(millis(base), from_seconds(1_798_000_000));
        assert_eq!(
            millis(base + Duration::from_micros(123_999)),
            1_798_000_000_123
        );
        assert_eq!(millis(UNIX_EPOCH - Duration::from_secs(1)), 0);
        assert_eq!(from_seconds(u64::MAX), 0);
    }
}

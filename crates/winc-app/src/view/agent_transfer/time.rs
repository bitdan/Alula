//! 设备聊天按相邻记录在本地的日期分组，不改动记录或顺序。

type Clock = (i32, i32, i32, i32, i32, i32);

pub(super) fn local_clock() -> impl Fn(i64) -> Clock {
    #[cfg(windows)]
    {
        let zone = crate::windows::time_zone::snapshot();
        move |secs| crate::system::time_in_zone(secs, zone.as_ref())
    }
    #[cfg(unix)]
    crate::system::local_time_at
}

#[derive(Clone, Copy)]
pub(super) struct Stamp {
    utc_minute: u64,
    date: (i32, i32, i32),
    hour: i32,
    minute: i32,
}

impl Stamp {
    pub(super) fn new(at: u64, previous: Option<Self>, local: impl FnOnce(i64) -> Clock) -> Self {
        // 只复用这次布局中的换算，切换时区后下一帧就会重新计算。
        let utc_minute = at / 60_000;
        if let Some(stamp) = previous.filter(|stamp| stamp.utc_minute == utc_minute) {
            return stamp;
        }
        let (y, m, d, hour, minute, _) = local((at / 1000) as i64);
        Self {
            utc_minute,
            date: (y, m, d),
            hour,
            minute,
        }
    }

    pub(super) fn clock(self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub(super) fn divider(self, previous: Option<Self>) -> Option<String> {
        if previous.is_some_and(|stamp| stamp.date == self.date) {
            return None;
        }
        let (y, m, d) = self.date;
        Some(format!("{y:04}-{m:02}-{d:02}"))
    }
}

pub(super) fn continues(previous: u64, current: u64, same_side: bool) -> bool {
    same_side && previous > 0 && current >= previous && current - previous <= 120_000
}

#[cfg(test)]
mod tests {
    #[test]
    fn nearby_messages_keep_their_direction_and_order() {
        assert!(super::continues(1, 120_001, true));
        assert!(!super::continues(1, 120_002, true));
        assert!(!super::continues(1, 2, false));
        assert!(!super::continues(2, 1, true));
        assert!(!super::continues(0, 1, true));
    }

    use super::Stamp;

    #[test]
    fn divider_tracks_calendar_dates_not_elapsed_time() {
        let current = Stamp {
            utc_minute: 0,
            date: (2026, 1, 1),
            hour: 0,
            minute: 3,
        };
        let yesterday = Stamp {
            date: (2025, 12, 31),
            ..current
        };
        assert_eq!(current.clock(), "00:03");
        assert_eq!(current.divider(None).as_deref(), Some("2026-01-01"));
        assert_eq!(current.divider(Some(yesterday)), current.divider(None));
        assert_eq!(current.divider(Some(current)), None);
    }

    #[test]
    fn millisecond_boundary_starts_a_new_minute() {
        let local = super::local_clock();
        let start = Stamp::new(1_772_953_199_999, None, &local);
        let next = Stamp::new(1_772_953_200_000, Some(start), &local);
        assert_eq!(next.utc_minute, start.utc_minute + 1);
        assert_eq!(
            next.clock(),
            Stamp::new(1_772_953_259_999, None, local).clock()
        );
    }

    // 用系统安装的规则，不修改运行测试的电脑的时区。
    #[cfg(windows)]
    #[allow(unsafe_code)]
    fn clock_in(key: &str) -> impl Fn(i64) -> super::Clock {
        use windows_sys::Win32::System::Time::{
            DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation,
        };
        for index in 0.. {
            let mut zone = std::mem::MaybeUninit::<DYNAMIC_TIME_ZONE_INFORMATION>::zeroed();
            // SAFETY: 系统成功填充结构后才读取结果。
            let zone = unsafe {
                assert_eq!(
                    EnumDynamicTimeZoneInformation(index, zone.as_mut_ptr()),
                    0,
                    "{key}"
                );
                zone.assume_init()
            };
            let name = zone.TimeZoneKeyName.iter().copied().take_while(|&c| c != 0);
            if name.eq(key.encode_utf16()) {
                return move |secs| crate::system::time_in_zone(secs, Some(&zone));
            }
        }
        unreachable!()
    }

    #[cfg(windows)]
    #[test]
    fn a_new_zone_regroups_the_same_utc_messages() {
        let start = 1_767_230_580_000;
        let layout = |local: &dyn Fn(i64) -> super::Clock| {
            let first = Stamp::new(start - 7_200_000, None, local);
            let last = Stamp::new(start, Some(first), local);
            (last.clock(), last.divider(Some(first)))
        };
        assert_eq!(
            layout(&clock_in("UTC")),
            ("01:23".to_owned(), Some("2026-01-01".to_owned()))
        );
        assert_eq!(
            layout(&clock_in("Eastern Standard Time")),
            ("20:23".to_owned(), None)
        );
    }

    #[cfg(windows)]
    #[test]
    fn daylight_saving_gaps_and_folds_do_not_split_the_day() {
        let local = clock_in("Eastern Standard Time");
        for (at, clock) in [(1_772_953_200_000, "03:00"), (1_793_512_800_000, "01:00")] {
            let before = Stamp::new(at - 1, None, &local);
            let after = Stamp::new(at, Some(before), &local);
            assert_eq!(before.clock(), "01:59");
            assert_eq!(after.clock(), clock);
            assert_eq!(after.divider(Some(before)), None);
        }
    }
}

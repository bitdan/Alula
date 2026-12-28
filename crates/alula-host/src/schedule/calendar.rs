//! 本机墙上时间，按分钟比较。夏令时回拨不重复，跳过的分钟按错过处理。
use std::fmt;

/// 本地日期。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date(u16, u8, u8);

impl Date {
    /// 解析 YYYY-MM-DD。
    pub fn parse(s: &str) -> Option<Self> {
        let mut parts = s.split('-');
        let date = Self(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        );
        (date.0 >= 1970
            && date.0 <= 9999
            && date.2 > 0
            && date.2 <= date.days()
            && date.to_string() == s)
            .then_some(date)
    }
    fn days(self) -> u8 {
        let y = self.0;
        match self.1 {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400)) => 29,
            2 => 28,
            _ => 0,
        }
    }
    /// 周一是 1，周日是 7。
    pub fn weekday(self) -> u8 {
        let mut year = u32::from(self.0);
        let month = usize::from(self.1);
        if month < 3 {
            year -= 1;
        }
        let days = year + year / 4 - year / 100
            + year / 400
            + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][month - 1]
            + u32::from(self.2);
        ((days + 6) % 7 + 1) as u8
    }
    /// 下一天。
    pub fn tomorrow(self) -> Self {
        let Self(y, m, d) = self;
        if d < self.days() {
            Self(y, m, d + 1)
        } else if m < 12 {
            Self(y, m + 1, 1)
        } else {
            Self(y + 1, 1, 1)
        }
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.0, self.1, self.2)
    }
}

/// 本地的一分钟。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Minute {
    /// 本机日期。
    pub date: Date,
    /// 午夜起的分钟数。
    pub time: u16,
}
impl fmt::Display for Minute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {:02}:{:02}",
            self.date,
            self.time / 60,
            self.time % 60
        )
    }
}
impl Minute {
    pub(super) fn parse(s: &str) -> Option<Self> {
        let (date, clock) = s.split_once(' ')?;
        let at = Self {
            date: Date::parse(date)?,
            time: parse_time(clock)?,
        };
        Some(at)
    }
    /// 当前本地时间，读取时钟失败时不启动任务。
    #[cfg(windows)]
    #[allow(unsafe_code)]
    pub fn now() -> Option<Self> {
        let mut t = std::mem::MaybeUninit::<windows_sys::Win32::Foundation::SYSTEMTIME>::zeroed();
        // SAFETY: GetLocalTime 只写入传入的 SYSTEMTIME。
        let t = unsafe {
            windows_sys::Win32::System::SystemInformation::GetLocalTime(t.as_mut_ptr());
            t.assume_init()
        };
        Some(Self {
            date: Date(t.wYear, t.wMonth as u8, t.wDay as u8),
            time: t.wHour * 60 + t.wMinute,
        })
    }
    /// 当前本地时间，读取时钟失败时不启动任务。
    #[cfg(unix)]
    #[allow(unsafe_code)]
    pub fn now() -> Option<Self> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs() as libc::time_t;
        let mut tm = std::mem::MaybeUninit::<libc::tm>::zeroed();
        // SAFETY: 指针有效，成功返回后 tm 已初始化。
        let t = unsafe { libc::localtime_r(&now, tm.as_mut_ptr()).as_ref()? };
        Some(Self {
            date: Date(
                (t.tm_year + 1900) as u16,
                (t.tm_mon + 1) as u8,
                t.tm_mday as u8,
            ),
            time: (t.tm_hour * 60 + t.tm_min) as u16,
        })
    }
}

/// 解析 24 小时制 HH:MM。
pub fn parse_time(s: &str) -> Option<u16> {
    let (h, m) = s.split_once(':')?;
    let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
    if h >= 24 || m >= 60 || format!("{h:02}:{m:02}") != s {
        return None;
    }
    Some(h * 60 + m)
}

/// 运行周期。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    /// 每天。
    Daily,
    /// 周一到周五。
    Weekdays,
    /// 每周，周一为 1。
    Weekly(u8),
    /// 指定日期一次。
    Once(Date),
}

impl Repeat {
    pub(super) fn matches(self, date: Date) -> bool {
        match self {
            Self::Daily => true,
            Self::Weekdays => date.weekday() <= 5,
            Self::Weekly(n) => date.weekday() == n,
            Self::Once(d) => date == d,
        }
    }
    pub(super) fn next(self, time: u16, after: Minute) -> Option<Minute> {
        if time >= 1440 {
            return None;
        }
        if let Self::Once(date) = self {
            let at = Minute { date, time };
            return (at > after).then_some(at);
        }
        let mut date = if after.time >= time {
            after.date.tomorrow()
        } else {
            after.date
        };
        for _ in 0..7 {
            if self.matches(date) {
                return Some(Minute { date, time });
            }
            date = date.tomorrow();
        }
        None
    }
}

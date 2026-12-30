//! 全部任务共用一个时区。历史只展示执行时的快照，避免夏令时或设置变化改写记录。
use super::*;
use jiff::{Timestamp, tz::TimeZone};

#[derive(Debug, Clone)]
pub(super) struct Zone(TimeZone);

impl Default for Zone {
    fn default() -> Self {
        Self(jiff::tz::TimeZone::get("Asia/Shanghai").unwrap_or(TimeZone::UTC))
    }
}

fn label(name: &str, seconds: i32) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let minutes = seconds.unsigned_abs() / 60;
    format!("{name} · UTC{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

impl Zone {
    pub(super) fn read(name: Option<&str>) -> Option<Self> {
        Some(Self(match name {
            Some(name) => TimeZone::get(name).ok()?,
            None => TimeZone::try_system().ok()?,
        }))
    }
    pub(super) fn name(&self) -> Option<&str> {
        self.0.iana_name()
    }
    pub(super) fn minute(&self, stamp: Timestamp) -> Option<Minute> {
        Minute::parse(
            &stamp
                .to_zoned(self.0.clone())
                .strftime("%Y-%m-%d %H:%M")
                .to_string(),
        )
    }
    pub(super) fn snapshot(&self, at: Minute, stamp: Timestamp) -> String {
        // 回拨时两个相同的钟点有不同偏移，实际运行用触发瞬间。错过的计划用原定日期。
        let offset = if self.minute(stamp) == Some(at) {
            Some(self.0.to_offset(stamp))
        } else {
            format!("{at}:00")
                .parse::<jiff::civil::DateTime>()
                .ok()
                .and_then(|dt| self.0.to_zoned(dt).ok())
                .map(|z| z.offset())
        };
        let name = self.name().unwrap_or("Local");
        offset.map_or_else(|| name.to_owned(), |o| label(name, o.seconds()))
    }
}

/// 选择器按当前偏移、再按 IANA 名排序。
pub fn zones() -> Vec<(String, String)> {
    let stamp = Timestamp::now();
    let mut rows: Vec<_> = jiff::tz::db()
        .available()
        .filter_map(|id| {
            let name = id.to_string();
            let seconds = TimeZone::get(&name).ok()?.to_offset(stamp).seconds();
            Some((seconds, name))
        })
        .collect();
    rows.sort();
    rows.into_iter()
        .map(|(seconds, name)| {
            let title = label(&name, seconds);
            (name, title)
        })
        .collect()
}

impl Schedule {
    /// 全局时区和当前偏移。
    pub fn zone_label(&self) -> String {
        label(
            self.zone.name().unwrap_or("Local"),
            self.zone.0.to_offset(Timestamp::now()).seconds(),
        )
    }
    /// 调度和编辑使用同一时钟。
    pub fn now(&self) -> Option<Minute> {
        self.zone.minute(Timestamp::now())
    }
    /// 保留计划的当地钟点，跳过新时区已经过去的触发点。
    ///
    /// # Errors
    /// 时区无效或无法保存。
    pub fn set_zone(&mut self, name: &str) -> Result<(), Error> {
        self.switch_zone(name, Timestamp::now())
    }
    pub(super) fn switch_zone(&mut self, name: &str, stamp: Timestamp) -> Result<(), Error> {
        let zone = Zone::read(Some(name)).ok_or(Error::Invalid)?;
        if zone.name() == self.zone.name() {
            return Ok(());
        }
        let now = zone.minute(stamp).ok_or(Error::Invalid)?;
        self.change(|s| {
            s.zone = zone;
            for task in &mut s.tasks {
                if task.next.is_some() {
                    task.next = task
                        .plan
                        .repeat
                        .next(task.plan.time, task.last.unwrap_or(now).max(now));
                }
            }
            Ok(())
        })
    }
}

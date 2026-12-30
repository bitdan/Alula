//! 独占本机调度目录，先写临时文件再原子替换。损坏或未知版本不执行、不覆盖。
#![allow(clippy::disallowed_methods, reason = "仅访问本机状态目录")]
use super::*;
use std::io::{ErrorKind, Write};
use winc_config::Json;

#[derive(Debug)]
pub(super) struct Store {
    _claim: crate::data::Claim,
    file: PathBuf,
}

fn string(v: impl ToString) -> Json {
    Json::String(v.to_string())
}
fn text<'a>(j: &'a Json, k: &str) -> Option<&'a str> {
    j.get(k)?.as_str()
}
fn backend(j: &Json) -> Option<Backend> {
    let key = text(j, "agent")?;
    Backend::ALL.into_iter().find(|b| b.key() == key)
}
fn minute(j: &Json, k: &str) -> Option<Option<Minute>> {
    match j.get(k)? {
        Json::Null => Some(None),
        v => Some(Some(Minute::parse(v.as_str()?)?)),
    }
}
const STATES: [(Outcome, &str); 7] = [
    (Outcome::Running, "running"),
    (Outcome::Asking, "asking"),
    (Outcome::Done, "done"),
    (Outcome::Failed, "failed"),
    (Outcome::Missed, "missed"),
    (Outcome::Busy, "busy"),
    (Outcome::Interrupted, "interrupted"),
];
impl Run {
    fn json(&self) -> Json {
        let state = STATES
            .iter()
            .find(|p| p.0 == self.outcome)
            .map_or("interrupted", |p| p.1);
        Json::object([
            ("at", string(self.at)),
            ("state", string(state)),
            ("agent", string(self.backend.key())),
            ("record", self.record.as_ref().map_or(Json::Null, string)),
        ])
    }
    fn read(j: &Json) -> Option<Self> {
        let state = text(j, "state")?;
        let outcome = STATES.iter().find(|p| p.1 == state)?.0;
        Some(Self {
            at: Minute::parse(text(j, "at")?)?,
            outcome,
            backend: backend(j)?,
            session: None,
            record: match j.get("record")? {
                Json::Null => None,
                r => Some(r.as_str()?.into()),
            },
        })
    }
}
impl Task {
    fn json(&self) -> Json {
        let plan = &self.plan;
        let repeat = match plan.repeat {
            Repeat::Daily => "daily".into(),
            Repeat::Weekdays => "weekdays".into(),
            Repeat::Weekly(n) => format!("weekly-{n}"),
            Repeat::Once(d) => d.to_string(),
        };
        Json::object([
            ("id", string(self.id)),
            ("name", string(&plan.name)),
            ("prompt", string(&plan.prompt)),
            ("project", string(plan.project.display())),
            ("agent", string(plan.backend.key())),
            ("mode", string(&plan.mode)),
            ("repeat", string(repeat)),
            ("time", string(plan.time)),
            ("archived", Json::Bool(self.archived)),
            ("paused", Json::Bool(self.paused)),
            ("next", self.next.map_or(Json::Null, string)),
            ("last", self.last.map_or(Json::Null, string)),
            (
                "runs",
                Json::Array(self.runs.iter().map(Run::json).collect()),
            ),
        ])
    }
    fn read(j: &Json) -> Option<Self> {
        let repeat = match text(j, "repeat")? {
            "daily" => Repeat::Daily,
            "weekdays" => Repeat::Weekdays,
            s if s.starts_with("weekly-") => Repeat::Weekly(s[7..].parse().ok()?),
            s => Repeat::Once(Date::parse(s)?),
        };
        let plan = Plan {
            name: text(j, "name")?.into(),
            prompt: text(j, "prompt")?.into(),
            project: text(j, "project")?.into(),
            backend: backend(j)?,
            mode: text(j, "mode")?.into(),
            repeat,
            time: text(j, "time")?.parse().ok()?,
        };
        let paused = j.get("paused")?.as_bool()?;
        let next = minute(j, "next")?;
        let last = minute(j, "last")?;
        if !plan.valid()
            || paused && next.is_some()
            || next.is_some_and(|at| {
                at.time != plan.time || Some(at) <= last || !repeat.matches(at.date)
            })
        {
            return None;
        }
        Some(Self {
            id: text(j, "id")?.parse().ok()?,
            plan,
            archived: match j.get("archived") {
                Some(value) => value.as_bool()?,
                None => false,
            },
            paused,
            next,
            last,
            manual: false,
            runs: j
                .get("runs")?
                .as_array()?
                .iter()
                .map(Run::read)
                .collect::<Option<_>>()?,
        })
    }
}

impl Schedule {
    /// 在临时目录中初始化调度器，供桌面测试使用。
    #[cfg(feature = "test-support")]
    pub fn for_test(dir: PathBuf) -> Option<Self> {
        Self::load(dir)
    }
    pub(crate) fn load(dir: PathBuf) -> Option<Self> {
        let claim = crate::data::Claim::alone(&dir).ok()??;
        let file = dir.join("tasks.json");
        let mut s = Self::default();
        match std::fs::read_to_string(&file) {
            Ok(data) => {
                let root = Json::parse(&data)?;
                if text(&root, "version")? != "1" {
                    return None;
                }
                s.serial = text(&root, "serial")?.parse().ok()?;
                for item in root.get("tasks")?.as_array()? {
                    let mut t = Task::read(item)?;
                    if t.id == 0 || t.id > s.serial || s.tasks.iter().any(|other| other.id == t.id)
                    {
                        return None;
                    }
                    for run in &mut t.runs {
                        if run.outcome.active() {
                            run.outcome = Outcome::Interrupted;
                            s.dirty = true;
                        }
                    }
                    s.tasks.push(t);
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        s.store = Some(Store {
            _claim: claim,
            file,
        });
        Some(s)
    }
    pub(super) fn persist(&mut self) -> Result<(), Error> {
        let store = self.store.as_ref().ok_or(Error::Storage)?;
        let data = Json::object([
            ("version", string(1)),
            ("serial", string(self.serial)),
            (
                "tasks",
                Json::Array(self.tasks.iter().map(Task::json).collect()),
            ),
        ]);
        let mut tmp = tempfile::NamedTempFile::new_in(store.file.parent().ok_or(Error::Storage)?)
            .map_err(|_| Error::Storage)?;
        tmp.write_all(data.compact().as_bytes())
            .and_then(|()| tmp.as_file().sync_all())
            .map_err(|_| Error::Storage)?;
        tmp.persist(&store.file).map_err(|_| Error::Storage)?;
        self.dirty = false;
        self.write_failed = false;
        Ok(())
    }
}

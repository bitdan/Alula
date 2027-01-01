//! 独占本机调度目录，先写临时文件再原子替换。损坏或未知版本不执行、不覆盖。
#![allow(clippy::disallowed_methods, reason = "仅访问本机状态目录")]
mod segments;
use super::*;
use std::io::{ErrorKind, Write};
use winc_config::Json;

#[derive(Debug)]
pub(super) struct Store {
    _claim: crate::data::Claim,
    file: PathBuf,
    sealed: std::collections::BTreeMap<u64, usize>,
}

fn string(v: impl ToString) -> Json {
    Json::String(v.to_string())
}
fn text<'a>(j: &'a Json, k: &str) -> Option<&'a str> {
    j.get(k)?.as_str()
}
fn optional(j: &Json, key: &str) -> Option<Option<String>> {
    match j.get(key) {
        None | Some(Json::Null) => Some(None),
        Some(v) => Some(Some(v.as_str()?.to_owned())),
    }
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
            ("prompt", self.prompt.as_ref().map_or(Json::Null, string)),
            ("manual", self.manual.map_or(Json::Null, Json::Bool)),
            ("zone", self.zone.as_ref().map_or(Json::Null, string)),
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
            prompt: optional(j, "prompt")?,
            manual: match j.get("manual") {
                None | Some(Json::Null) => None,
                Some(v) => Some(v.as_bool()?),
            },
            zone: optional(j, "zone")?,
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
    fn json(&self, sealed: usize) -> Json {
        let plan = &self.plan;
        let repeat = match plan.repeat {
            Repeat::Daily => "daily".into(),
            Repeat::Weekdays => "weekdays".into(),
            Repeat::Weekly(n) => format!("weekly-{n}"),
            Repeat::Once(d) => d.to_string(),
        };
        Json::object([
            ("id", string(self.id)),
            ("sealed", string(sealed)),
            ("name", string(&plan.name)),
            ("prompt", string(&plan.prompt)),
            ("project", string(plan.project.display())),
            ("agent", string(plan.backend.key())),
            ("mode", string(&plan.mode)),
            ("model", plan.model.as_ref().map_or(Json::Null, string)),
            ("effort", plan.effort.as_ref().map_or(Json::Null, string)),
            ("repeat", string(repeat)),
            ("time", string(plan.time)),
            ("archived", Json::Bool(self.archived)),
            ("paused", Json::Bool(self.paused)),
            ("next", self.next.map_or(Json::Null, string)),
            ("last", self.last.map_or(Json::Null, string)),
            (
                "runs",
                Json::Array(
                    self.runs[..self.runs.len() - sealed]
                        .iter()
                        .map(Run::json)
                        .collect(),
                ),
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
            model: optional(j, "model")?,
            effort: optional(j, "effort")?,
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
            waiting: false,
            manual: false,
            retry_prompt: None,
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
        let mut store = Store {
            _claim: claim,
            file: dir.join("tasks.json"),
            sealed: std::collections::BTreeMap::new(),
        };
        let mut s = Self::default();
        let mut migrate = false;
        match std::fs::read_to_string(&store.file) {
            Ok(data) => {
                let root = Json::parse(&data)?;
                migrate = match text(&root, "version")? {
                    "1" => true,
                    "2" => false,
                    _ => return None,
                };
                s.zone = zone::Zone::read(optional(&root, "zone")?.as_deref())?;
                s.serial = text(&root, "serial")?.parse().ok()?;
                for item in root.get("tasks")?.as_array()? {
                    let mut t = Task::read(item)?;
                    if t.id == 0 || t.id > s.serial || s.tasks.iter().any(|other| other.id == t.id)
                    {
                        return None;
                    }
                    if !migrate {
                        store.restore(&mut t, item)?;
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
        s.store = Some(store);
        if migrate {
            s.persist().ok()?;
        }
        Some(s)
    }
    pub(super) fn persist(&mut self) -> Result<(), Error> {
        let store = self.store.as_mut().ok_or(Error::Storage)?;
        let mut sealed = std::collections::BTreeMap::new();
        let mut tasks = Vec::with_capacity(self.tasks.len());
        for task in &self.tasks {
            let count = store.stage(task)?;
            sealed.insert(task.id, count);
            tasks.push(task.json(count));
        }
        let data = Json::object([
            ("version", string(2)),
            ("zone", self.zone.name().map_or(Json::Null, string)),
            ("serial", string(self.serial)),
            ("tasks", Json::Array(tasks)),
        ]);
        segments::write(&store.file, &data)?;
        store.commit(sealed);
        self.dirty = false;
        self.write_failed = false;
        Ok(())
    }
}

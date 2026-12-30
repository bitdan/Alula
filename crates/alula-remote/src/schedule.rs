//! Scheduled tasks, see protocol/schedule.json.
use crate::{Failure, message::bad, write::Object};

/// Editable settings in the host's time zone.
#[derive(Clone, PartialEq, Eq)]
pub struct Plan {
    /// Host name setting.
    pub name: String,
    /// Host prompt setting.
    pub prompt: String,
    /// Host project setting.
    pub project: String,
    /// Host agent setting.
    pub agent: String,
    /// Host mode setting.
    pub mode: String,
    /// Host model setting.
    pub model: String,
    /// Host effort setting.
    pub effort: String,
    /// Host time setting.
    pub time: String,
    /// Host repeat setting.
    pub repeat: String,
}
/// A single explicit action. Creation never falls back from an invalid edit ID.
#[derive(Clone, PartialEq, Eq)]
pub enum Command {
    /// Read the current snapshot.
    List,
    /// Change the pause flag.
    Pause(u64, bool),
    /// Trigger a manual run.
    Run(u64),
    /// Create or replace the settings.
    Save(Option<u64>, Box<Plan>),
}
pub(crate) fn parse(text: impl Fn(&str) -> Result<String, Failure>) -> Result<Command, Failure> {
    let id = || {
        text("id")?
            .parse::<u64>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| bad("invalid task id"))
    };
    let action = text("action")?;
    Ok(match action.as_str() {
        "list" => Command::List,
        "pause" | "resume" => Command::Pause(id()?, action == "pause"),
        "run" => Command::Run(id()?),
        "create" | "edit" => Command::Save(
            (action == "edit").then(id).transpose()?,
            Box::new(Plan {
                name: text("name")?,
                prompt: text("prompt")?,
                project: text("project")?,
                agent: text("agent")?,
                mode: text("mode")?,
                model: text("model")?,
                effort: text("effort")?,
                time: text("time")?,
                repeat: text("repeat")?,
            }),
        ),
        _ => return Err(bad("invalid schedule action")),
    })
}
/// Tasks and the time zone used to interpret them.
#[derive(Clone, PartialEq, Eq)]
pub struct Snapshot {
    /// Current host zone.
    pub zone: String,
    /// Includes archived tasks.
    pub tasks: Vec<Task>,
}
impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Snapshot(..)")
    }
}
/// One task.
#[derive(Clone, PartialEq, Eq)]
pub struct Task {
    /// Stable task ID.
    pub id: u64,
    /// Editable settings.
    pub plan: Plan,
    /// Automatic runs disabled.
    pub paused: bool,
    /// Hidden in the main desktop list.
    pub archived: bool,
    /// Next local execution time, empty if none.
    pub next: String,
    /// Recent runs, including pending approvals.
    pub runs: Vec<Run>,
}
/// A result links to an ordinary conversation.
#[derive(Clone, PartialEq, Eq)]
pub struct Run {
    /// Trigger time.
    pub at: String,
    /// Original time zone.
    pub zone: String,
    /// Execution state.
    pub outcome: &'static str,
    /// Published session ID, when available.
    pub session: Option<String>,
}
impl Snapshot {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .text("zone", &self.zone)
            .list(
                "tasks",
                self.tasks.iter().map(|t| {
                    Object::new()
                        .text("id", &t.id.to_string())
                        .flag("paused", t.paused)
                        .flag("archived", t.archived)
                        .text("next", &t.next)
                        .text("name", &t.plan.name)
                        .text("prompt", &t.plan.prompt)
                        .text("project", &t.plan.project)
                        .text("agent", &t.plan.agent)
                        .text("mode", &t.plan.mode)
                        .text("model", &t.plan.model)
                        .text("effort", &t.plan.effort)
                        .text("time", &t.plan.time)
                        .text("repeat", &t.plan.repeat)
                        .list(
                            "runs",
                            t.runs.iter().map(|r| {
                                Object::new()
                                    .text("at", &r.at)
                                    .text("zone", &r.zone)
                                    .text("outcome", r.outcome)
                                    .maybe_text("session", r.session.as_deref())
                                    .done()
                            }),
                        )
                        .done()
                }),
            )
            .done()
    }
}

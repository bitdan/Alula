//! Phone scheduling shares the desktop store and conversation IDs.
use super::{Code, Failure, Host, Reply, Shell, phone_id};
use crate::{
    Backend,
    schedule::{Date, Error, Outcome, Plan, Repeat, parse_time},
};
use alula_remote::schedule::{self as wire, Command};

fn invalid() -> Failure {
    Failure::new(Code::BadRequest, "invalid schedule")
}
fn check_mode(plan: &Plan) -> Result<(), Failure> {
    // Persistent full-auto runs would outlive revocation of the device.
    if crate::chat::unasked::is_full_auto(plan.backend, &plan.mode) {
        return Err(Failure::new(
            Code::NeedsComputer,
            "manage full-auto schedules on the computer",
        ));
    }
    Ok(())
}
fn decode(p: wire::Plan) -> Result<Plan, Failure> {
    let backend = match p.agent.as_str() {
        "Claude" => Backend::Claude,
        "Codex" => Backend::Codex,
        _ => return Err(invalid()),
    };
    let repeat = match p.repeat.as_str() {
        "daily" => Repeat::Daily,
        "weekdays" => Repeat::Weekdays,
        value => match value.split_once(':') {
            Some(("weekly", day)) => Repeat::Weekly(day.parse().map_err(|_| invalid())?),
            Some(("once", date)) => Repeat::Once(Date::parse(date).ok_or_else(invalid)?),
            _ => return Err(invalid()),
        },
    };
    let plan = Plan {
        name: p.name,
        prompt: p.prompt,
        project: p.project.into(),
        backend,
        mode: p.mode,
        model: (!p.model.is_empty()).then_some(p.model),
        effort: (!p.effort.is_empty()).then_some(p.effort),
        repeat,
        time: parse_time(&p.time).ok_or_else(invalid)?,
    };
    if !plan.valid() || !winc_backend::fs::is_dir(&plan.project) {
        return Err(invalid());
    }
    check_mode(&plan)?;
    Ok(plan)
}
fn encode(p: &Plan) -> wire::Plan {
    wire::Plan {
        name: p.name.clone(),
        prompt: p.prompt.clone(),
        project: p.project.display().to_string(),
        agent: p.backend.name().into(),
        mode: p.mode.clone(),
        model: p.model.clone().unwrap_or_default(),
        effort: p.effort.clone().unwrap_or_default(),
        time: format!("{:02}:{:02}", p.time / 60, p.time % 60),
        repeat: match p.repeat {
            Repeat::Daily => "daily".into(),
            Repeat::Weekdays => "weekdays".into(),
            Repeat::Weekly(day) => format!("weekly:{day}"),
            Repeat::Once(date) => format!("once:{date}"),
        },
    }
}
impl<S: Shell> Host<'_, S> {
    pub(super) fn phone_schedule(&mut self, command: Command) -> Result<Reply, Failure> {
        let mut hub = self.hub();
        let schedule = &mut hub.schedule;
        if !schedule.ready() {
            return Err(Failure::new(Code::Failed, "schedule unavailable"));
        }
        let now = schedule.now().ok_or_else(invalid)?;
        if let Command::Run(id) | Command::Pause(id, false) | Command::Save(Some(id), _) = &command
        {
            let task = schedule
                .tasks()
                .iter()
                .find(|t| t.id == *id)
                .ok_or_else(invalid)?;
            check_mode(&task.plan)?;
        }
        match command {
            Command::List => Ok(()),
            Command::Pause(id, paused) => schedule.pause(id, paused, now),
            Command::Run(id) => schedule.run_now(id),
            Command::Save(id, plan) => schedule.save(id, decode(*plan)?, now),
        }
        .map_err(|e| match e {
            Error::Invalid => invalid(),
            Error::Busy => Failure::new(Code::NotPossible, "task busy"),
            Error::Storage => Failure::new(Code::Failed, "schedule storage"),
        })?;
        let tasks = hub
            .schedule
            .tasks()
            .iter()
            .map(|task| wire::Task {
                id: task.id,
                plan: encode(&task.plan),
                paused: task.paused,
                archived: task.archived,
                next: task.next.map(|at| at.to_string()).unwrap_or_default(),
                runs: task
                    .recent()
                    .map(|run| {
                        let key = run.record.as_ref().map(|id| (run.backend, id.clone()));
                        let session = hub
                            .open()
                            .find(|s| {
                                s.listed()
                                    && (Some(s.id) == run.session
                                        || (key.is_some() && s.record_key() == key))
                            })
                            .map(|s| s.id)
                            .or_else(|| hub.phone.shelf.id(key.as_ref()?));
                        wire::Run {
                            at: run.at.to_string(),
                            zone: run.zone.clone().unwrap_or_default(),
                            session: session.map(phone_id),
                            outcome: match run.outcome {
                                Outcome::Running => "Running",
                                Outcome::Asking => "Asking",
                                Outcome::Done => "Done",
                                Outcome::Failed => "Failed",
                                Outcome::Missed => "Missed",
                                Outcome::Busy => "Busy",
                                Outcome::Interrupted => "Interrupted",
                            },
                        }
                    })
                    .collect(),
            })
            .collect();
        Ok(Reply::Schedule(wire::Snapshot {
            zone: hub.schedule.zone_label(),
            tasks,
        }))
    }
}

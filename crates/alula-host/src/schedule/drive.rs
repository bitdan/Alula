//! Host 主循环：预写启动记录后交给普通会话，审批、工具和通知仍走相同路径。
use super::*;
use crate::chat::remote::{Message, Op};
use crate::host::{Host, Shell, blank};
use crate::tasks::TaskState;
use alula_agent::chat::Input;
use std::time::Duration;

impl Outcome {
    pub(crate) fn observe(&mut self, event: &alula_agent::chat::Event) {
        use alula_agent::chat::Event;
        if !self.active() {
            return;
        }
        *self = match event {
            Event::TurnDone { status, .. } if status == "interrupted" => Self::Interrupted,
            Event::TurnDone {
                status,
                error: None,
            } if status == "completed" => Self::Done,
            Event::TurnDone { .. }
            | Event::OpenFailed(_)
            | Event::WindowsSandboxNotConfigured
            | Event::Exited(Some(_)) => Self::Failed,
            _ => return,
        };
    }
}

impl Schedule {
    #[cfg(test)]
    pub(super) fn reserve(&mut self, now: Minute) -> Result<Vec<(u64, Plan)>, Error> {
        self.reserve_at(now, jiff::Timestamp::now())
    }

    #[cfg(test)]
    pub(super) fn reserve_at(
        &mut self,
        now: Minute,
        stamp: jiff::Timestamp,
    ) -> Result<Vec<(u64, Plan)>, Error> {
        self.reserve_free(now, stamp, &[])
    }

    pub(super) fn reserve_free(
        &mut self,
        now: Minute,
        stamp: jiff::Timestamp,
        active: &[PathBuf],
    ) -> Result<Vec<(u64, Plan)>, Error> {
        let mut launches = vec![];
        if self
            .tasks
            .iter()
            .any(|t| t.manual || t.next.is_some_and(|at| at <= now))
        {
            let ready = worktrees::ready(&mut self.tasks, now, active);
            if ready.is_empty() {
                return Ok(launches);
            }
            self.change(|s| {
                for t in &mut s.tasks {
                    if ready.contains(&t.id) && t.advance(now, &s.zone, stamp) {
                        let mut plan = t.plan.clone();
                        if let Some(prompt) = &t.runs[0].prompt {
                            plan.prompt.clone_from(prompt);
                        }
                        launches.push((t.id, plan));
                    }
                }
                Ok(())
            })
            .inspect_err(|_| {
                for task in &mut self.tasks {
                    task.manual = false;
                    task.retry_prompt = None;
                }
                self.write_failed = true;
            })?;
        }
        Ok(launches)
    }
}

impl<S: Shell> Host<'_, S> {
    fn launch_schedule(&mut self, plan: Plan) -> Option<u64> {
        if !plan.valid() || !winc_backend::fs::is_dir(&plan.project) {
            return None;
        }
        let mut session = blank();
        session.scheduled = Some(Outcome::Running);
        session.rename(&plan.title());
        session.backend = plan.backend;
        session.dir = plan.project;
        session.load_cached_models();
        session.settings_mut().model = plan.model;
        session.settings_mut().effort = plan.effort;
        session.own_mode = Some(Some(plan.mode.clone()));
        if session.settings().mode.as_ref() != Some(&plan.mode) {
            return None;
        }
        let id = self.hub().hold_started(session);
        let msg = Message {
            text: plan.prompt.clone(),
            shown: plan.prompt.clone(),
            input: vec![Input::Text(plan.prompt)],
            steer: false,
            sent: None,
        };
        if self.op(id, Op::Send(msg)).is_err() {
            self.hub().take_id(id);
            return None;
        }
        Some(id)
    }

    fn refresh_runs(&mut self) {
        let mut hub = self.hub();
        let mut schedule = std::mem::take(&mut hub.schedule);
        for task in &mut schedule.tasks {
            for run in task.runs.iter_mut().filter(|r| r.outcome.active()) {
                let state = match hub.open().find(|s| Some(s.id) == run.session) {
                    None => Outcome::Interrupted,
                    Some(s) => {
                        if let Some(id) = s.record_id()
                            && run.record.as_deref() != Some(id)
                        {
                            run.record = Some(id.into());
                            schedule.dirty = true;
                        }
                        match (s.scheduled, s.task_state()) {
                            (Some(result), _) if !result.active() => result,
                            (_, TaskState::Asking) => Outcome::Asking,
                            (_, TaskState::Failed) => Outcome::Failed,
                            _ if s.has_work() => Outcome::Running,
                            _ => Outcome::Done,
                        }
                    }
                };
                if state != run.outcome {
                    run.outcome = state;
                    if state == Outcome::Done {
                        run.prompt = None;
                    }
                    schedule.dirty = true;
                }
            }
        }
        hub.schedule = schedule;
    }

    pub(crate) fn schedule_tick(&mut self, now: Instant) -> Option<Instant> {
        if self.0.leaving() || !self.0.lend().settings.enabled || self.0.post().is_none() {
            return None;
        }
        if !self.hub().schedule.ready() {
            if crate::data::testing() {
                return None;
            }
            if let Some(at) = self.hub().schedule.retry
                && now < at
            {
                return Some(at);
            }
            let path = winc_config::state_path()?.parent()?.join("schedules");
            let Some(loaded) = Schedule::load(path) else {
                let retry = now + Duration::from_secs(30);
                self.hub().schedule.retry = Some(retry);
                return Some(retry);
            };
            self.hub().schedule = loaded;
            self.0.redraw();
        }
        if let Some(at) = self.hub().schedule.wake
            && now < at
        {
            return Some(at);
        }
        if self.hub().schedule.tasks.is_empty() {
            return None;
        }
        let wake = now + Duration::from_secs(5);
        let stamp = jiff::Timestamp::now();
        let Some(local) = self.hub().schedule.zone.minute(stamp) else {
            return Some(wake);
        };
        self.refresh_runs();
        let changed = {
            let hub = self.hub();
            hub.schedule.dirty
                || hub
                    .schedule
                    .tasks
                    .iter()
                    .any(|t| t.manual || t.next.is_some_and(|at| at <= local))
        };
        let launches = {
            let mut hub = self.hub();
            let active = hub
                .open()
                .filter(|s| s.has_work())
                .map(|s| s.dir.clone())
                .collect::<Vec<_>>();
            hub.schedule.reserve_free(local, stamp, &active)
        };
        if let Ok(plans) = launches {
            for (id, plan) in plans {
                let session = self.launch_schedule(plan);
                let mut hub = self.hub();
                if let Ok(task) = hub.schedule.find(id) {
                    let run = &mut task.runs[0];
                    run.session = session;
                    if session.is_none() {
                        run.outcome = Outcome::Failed;
                    }
                    hub.schedule.dirty = true;
                }
            }
        } else {
            self.hub().schedule.wake = Some(wake);
            self.0.redraw();
            return Some(wake);
        }
        {
            let mut hub = self.hub();
            if hub.schedule.dirty && hub.schedule.persist().is_err() {
                hub.schedule.write_failed = true;
            }
        }
        if changed {
            self.0.redraw();
        }
        let mut hub = self.hub();
        let schedule = &mut hub.schedule;
        let wait = schedule.pending() || schedule.dirty || schedule.tasks.iter().any(Task::busy);
        schedule.wake = wait.then_some(wake);
        schedule.wake
    }
}

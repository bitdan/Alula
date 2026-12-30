//! 总览中列出本机计划。编辑时沿用总览的滚动和点击范围。
use super::*;
use crate::app::agent::overview::schedule::{Action, Editor, Field};
use alula_host::schedule::{Outcome, Repeat, Run};

fn outcome(run: &Run) -> String {
    let state = match run.outcome {
        Outcome::Running => t!("agent-overview-running"),
        Outcome::Asking => t!("agent-tasks-asking"),
        Outcome::Done => t!("agent-tasks-done"),
        Outcome::Failed => t!("agent-tasks-failed"),
        Outcome::Missed => t!("schedule-missed"),
        Outcome::Busy => t!("schedule-skipped"),
        Outcome::Interrupted => t!("schedule-interrupted"),
    };
    format!("{} · {state}", run.at)
}
impl Pen<'_, '_> {
    fn choices(&mut self, choices: &[(&str, Action)]) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let width = ((self.w + 6.) / choices.len() as f32).max(1.);
        for (i, (label, action)) in choices.iter().enumerate() {
            let rect = Rect::new(
                self.x + width * i as f32,
                self.y + 2.,
                (width - 6.).max(1.),
                BUTTON,
            );
            self.card(rect, self.over(rect));
            self.text((rect.x + 10., rect.w - 20.), rect, label, p.text);
            self.hit(rect, OverviewHit::Schedule(action.clone()));
        }
        self.y += BUTTON + 7.;
    }
    fn history(&mut self, run: &Run) {
        let label = outcome(run);
        if run.session.is_some() || run.record.is_some() {
            self.choices(&[(&format!("{label}  ›"), Action::Open(run.clone()))]);
        } else {
            self.line(&label, self.app.palette.text_dim);
        }
    }
    pub(super) fn schedules(&mut self) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let hub = self.app.link.shared.agents.borrow();
        let schedule = &hub.schedule;
        self.head(t!("schedule-title"), "", p.text);
        if !schedule.ready() || schedule.write_failed() {
            self.line(t!("schedule-storage"), p.text_dim);
        }
        if !schedule.ready() {
            return;
        }
        self.choices(&[(t!("schedule-new"), Action::New)]);
        for task in schedule.tasks() {
            let when = if task.paused {
                t!("schedule-paused").to_owned()
            } else if let Some(next) = task.next {
                format!("{} {next}", t!("schedule-next"))
            } else {
                t!("schedule-ended").to_owned()
            };
            let title = format!("{} · {}  ›", task.plan.title(), task.plan.backend.name());
            self.y += 6.;
            self.choices(&[(&title, Action::Edit(task.id))]);
            self.line(
                &format!(
                    "{} · {when}",
                    winc_editor::git::repo_name(&task.plan.project)
                ),
                p.text_dim,
            );
            if let Some(last) = task.runs.first() {
                self.history(last);
            }
            let toggle = if task.paused {
                t!("schedule-resume")
            } else {
                t!("schedule-pause")
            };
            let run = (t!("schedule-now"), Action::Run(task.id));
            if task.next.is_some() || task.paused {
                self.choices(&[(toggle, Action::Pause(task.id, !task.paused)), run]);
            } else {
                self.choices(&[run]);
            }
        }
    }
    pub(super) fn schedule_editor(&mut self, editor: &Editor) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let plan = &editor.plan;
        self.head(
            if editor.id.is_some() {
                t!("schedule-edit")
            } else {
                t!("schedule-new")
            },
            "",
            p.text,
        );
        self.line(t!("schedule-help"), p.text_dim);
        let input = |pen: &mut Self, field: Field| {
            let value = editor.value(field);
            let value = if value.is_empty() {
                field.hint()
            } else {
                &value
            };
            pen.choices(&[(
                &format!("{}   ·   {value}", field.label()),
                Action::Input(field),
            )]);
        };
        input(self, Field::Name);
        input(self, Field::Prompt);
        input(self, Field::Project);
        let mode = alula_host::chat::mode_label(Some(&plan.mode));
        self.choices(&[
            (plan.backend.name(), Action::Agent),
            (&format!("{} · {mode}", t!("schedule-mode")), Action::Mode),
        ]);
        if matches!(plan.mode.as_str(), "full-access" | "bypassPermissions") {
            self.line(t!("schedule-auto"), p.warning);
        }
        let repeat = match plan.repeat {
            Repeat::Daily => t!("schedule-daily"),
            Repeat::Weekdays => t!("schedule-weekdays"),
            Repeat::Weekly(_) => t!("schedule-weekly"),
            Repeat::Once(_) => t!("schedule-once"),
        };
        self.choices(&[(
            &format!("{} · {repeat}", t!("schedule-frequency")),
            Action::Repeat,
        )]);
        match plan.repeat {
            Repeat::Weekly(n) => {
                let days = [
                    t!("schedule-mon"),
                    t!("schedule-tue"),
                    t!("schedule-wed"),
                    t!("schedule-thu"),
                    t!("schedule-fri"),
                    t!("schedule-sat"),
                    t!("schedule-sun"),
                ];
                self.choices(&[(days[usize::from(n - 1)], Action::Day)]);
            }
            Repeat::Once(_) => input(self, Field::Date),
            _ => {}
        }
        input(self, Field::Time);
        self.choices(&[
            (t!("schedule-save"), Action::Save),
            (t!("schedule-cancel"), Action::Cancel),
        ]);
        if let Some(id) = editor.id {
            self.choices(&[(
                if editor.confirm_delete {
                    t!("schedule-confirm-delete")
                } else {
                    t!("schedule-delete")
                },
                Action::Delete(id),
            )]);
            let hub = self.app.link.shared.agents.borrow();
            if let Some(task) = hub.schedule.tasks().iter().find(|t| t.id == id)
                && !task.runs.is_empty()
            {
                self.head(t!("schedule-recent"), "", p.text);
                for run in task.recent() {
                    self.history(run);
                }
            }
        }
    }
}

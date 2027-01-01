//! 总览中列出本机计划。编辑时沿用总览的滚动和点击范围。
use super::*;
use crate::app::agent::overview::schedule::{Action, Editor, Field, View, Zones, zone_title};
use alula_host::schedule::{Outcome, Repeat, Run};

fn frequency(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Daily => t!("schedule-daily"),
        Repeat::Weekdays => t!("schedule-weekdays"),
        Repeat::Weekly(_) => t!("schedule-weekly"),
        Repeat::Once(_) => t!("schedule-once"),
    }
}
fn weekday(n: u8) -> &'static str {
    [
        t!("schedule-mon"),
        t!("schedule-tue"),
        t!("schedule-wed"),
        t!("schedule-thu"),
        t!("schedule-fri"),
        t!("schedule-sat"),
        t!("schedule-sun"),
    ][usize::from(n - 1)]
}
fn effort(value: Option<&str>) -> String {
    value.map_or_else(
        || t!("schedule-default").into(),
        alula_host::chat::options::effort_label,
    )
}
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
    let source = match run.manual {
        Some(true) => t!("schedule-manual"),
        Some(false) => t!("schedule-trigger"),
        None => "",
    };
    format!("{} · {source} {state}", run.at)
}
impl Pen<'_, '_> {
    pub(super) fn schedule_zones(&mut self, zones: &Zones) {
        let p = std::sync::Arc::clone(&self.app.palette);
        self.head(t!("schedule-zone"), "", p.text);
        self.line(
            &zone_title(&self.app.link.shared.agents.borrow().schedule.zone_label()),
            p.text,
        );
        self.line(t!("schedule-zone-help"), p.text_muted);
        let query = if zones.filter.is_empty() {
            t!("schedule-zone-search")
        } else {
            &zones.filter
        };
        self.choices(&[
            (query, Action::Input(Field::Zone)),
            (t!("schedule-cancel"), Action::Back),
        ]);
        let mut found = false;
        for (name, title) in &zones.rows {
            if !zones.filter.is_empty()
                && !title
                    .to_lowercase()
                    .replace('_', " ")
                    .contains(&zones.filter)
            {
                continue;
            }
            found = true;
            if self.y + BUTTON < self.clip.y || self.y >= self.clip.bottom() {
                self.y += BUTTON + 7.;
            } else {
                self.choices(&[(title, Action::SetZone(name.clone()))]);
            }
        }
        if !found {
            self.line(t!("schedule-zone-empty"), p.text_muted);
        }
    }
    pub(super) fn choices(&mut self, choices: &[(&str, Action)]) {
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
    fn toolbar(&mut self, actions: &[(&str, Action)]) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let mut x = self.x;
        for (label, action) in actions {
            let width = (self.frame.measure(self.small(), label) + 26.).min(self.w);
            if x > self.x && x + width > self.x + self.w {
                x = self.x;
                self.y += BUTTON + 6.;
            }
            let rect = Rect::new(x, self.y, width, BUTTON);
            let primary = matches!(
                action,
                Action::New
                    | Action::Save
                    | Action::Run(_)
                    | Action::Retry(..)
                    | Action::Open(_)
                    | Action::Input(Field::Adjust)
            );
            let bg = if self.over(rect) {
                p.hover
            } else if primary {
                p.accent.alpha(0.14)
            } else {
                p.text_muted.alpha(0.09)
            };
            self.frame.rect_clipped(rect, 7., bg, self.clip);
            self.text(
                (x + 12., width - 20.),
                rect,
                label,
                if primary { p.accent } else { p.text },
            );
            self.hit(rect, OverviewHit::Schedule(action.clone()));
            x += width + 7.;
        }
        self.y += BUTTON + 8.;
    }
    fn history(&mut self, run: &Run, ordinal: usize) {
        let label = format!(
            "{} · {}",
            t!("schedule-number", count = ordinal),
            outcome(run)
        );
        let p = &self.app.palette;
        let ink = match run.outcome {
            Outcome::Asking | Outcome::Failed | Outcome::Interrupted => p.warning,
            Outcome::Running | Outcome::Done => p.accent,
            _ => p.text_muted,
        };
        self.line(&label, ink);
        if let Some(zone) = &run.zone {
            self.line(
                &format!("{} · {}", run.backend.name(), zone_title(zone)),
                self.app.palette.text_dim,
            );
        }
        if run.session.is_some() || run.record.is_some() {
            self.toolbar(&[(t!("schedule-result"), Action::Open(run.clone()))]);
        }
    }
    fn task_summary(
        &mut self,
        task: &alula_host::schedule::Task,
        title: &str,
        when: &str,
        offset: f32,
    ) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let area = Rect::new(self.x + offset, self.y, (self.w - offset).max(1.), 78.);
        self.card(area, self.over(area));
        let toggle = (task.paused || task.next.is_some()).then(|| {
            (
                if task.paused {
                    t!("schedule-resume")
                } else {
                    t!("schedule-pause")
                },
                Action::Pause(task.id, !task.paused),
            )
        });
        let secondary = (offset > 0.).then(|| {
            if task.archived {
                (t!("agent-chats-restore"), Action::Archive(task.id, false))
            } else {
                (t!("schedule-edit"), Action::Edit(task.id))
            }
        });
        let actions = [toggle, secondary];
        let w = actions
            .iter()
            .flatten()
            .map(|(label, _)| self.frame.measure(self.small(), label) + 20.)
            .fold(0., f32::max)
            .min(area.w * 0.42);
        let width = (area.w - w - 8.).max(0.);
        for (i, (label, action)) in actions.into_iter().flatten().enumerate() {
            let button = Rect::new(area.x + width, area.y + 6. + i as f32 * 36., w, BUTTON);
            let bg = if self.over(button) {
                p.hover
            } else {
                p.accent.alpha(0.09)
            };
            self.frame.rect_clipped(button, 7., bg, self.clip);
            self.text((button.x + 10., w - 16.), button, label, p.accent);
            self.hit(button, OverviewHit::Schedule(action));
        }
        let row = |y| Rect::new(area.x, area.y + y, area.w, 22.);
        let room = (area.x + 12., width - 18.);
        self.text(room, row(6.), title, p.text);
        let plan = &task.plan;
        let repeat = match plan.repeat {
            Repeat::Weekly(n) => weekday(n).to_owned(),
            Repeat::Once(date) => date.to_string(),
            other => frequency(other).to_owned(),
        };
        let info = format!(
            "{repeat} {:02}:{:02} · {} · {when}",
            plan.time / 60,
            plan.time % 60,
            winc_editor::git::repo_name(&plan.project)
        );
        self.text(
            room,
            row(28.),
            &info,
            if task.paused { p.text_muted } else { p.accent },
        );
        let last = task.runs.first();
        let status = last.map_or_else(|| t!("schedule-no-runs").to_owned(), outcome);
        self.text(
            room,
            row(50.),
            &status,
            if last.is_some_and(|r| matches!(r.outcome, Outcome::Asking | Outcome::Running)) {
                p.accent
            } else {
                p.text_muted
            },
        );
        self.hit(
            Rect::new(area.x, area.y, width, area.h),
            OverviewHit::Schedule(Action::Task(task.id)),
        );
        self.y += area.h + 4.;
    }
    pub(super) fn schedules(
        &mut self,
        view: View,
        manager: Option<&crate::app::agent::overview::manage::Manager>,
    ) {
        let p = std::sync::Arc::clone(&self.app.palette);
        let hub = self.app.link.shared.agents.borrow();
        let schedule = &hub.schedule;
        if view == View::Overview {
            self.head(t!("schedule-title"), "", p.text);
        }
        if !schedule.ready() || schedule.write_failed() {
            self.line(t!("schedule-storage"), p.text_muted);
        }
        if !schedule.ready() {
            return;
        }
        match view {
            View::History(id, count) => {
                self.choices(&[(t!("schedule-title"), Action::Task(id))]);
                if let Some(task) = schedule.tasks().iter().find(|t| t.id == id) {
                    self.head(t!("schedule-history"), &task.runs.len().to_string(), p.text);
                    self.line(&task.plan.title(), p.text_muted);
                    if task.runs.is_empty() {
                        self.line(t!("schedule-no-runs"), p.text_muted);
                    }
                    for (index, run) in task.runs.iter().take(count).enumerate() {
                        let ordinal = task.runs.len() - index;
                        self.history(run, ordinal);
                        if matches!(run.outcome, Outcome::Failed | Outcome::Interrupted) {
                            self.choices(&[(t!("schedule-retry"), Action::Retry(id, ordinal))]);
                        }
                    }
                    if task.runs.len() > count {
                        self.choices(&[(t!("schedule-more"), Action::History(id, count + 10))]);
                    }
                }
                return;
            }
            View::Manage => {
                self.toolbar(&[
                    (t!("schedule-new"), Action::New),
                    (
                        &format!(
                            "{} · {}  ›",
                            t!("schedule-zone"),
                            zone_title(&schedule.zone_label())
                        ),
                        Action::Zones,
                    ),
                ]);
            }
            View::Task(_) => {
                self.toolbar(&[(&format!("‹  {}", t!("agent-chats-manage")), Action::Manage)])
            }
            _ => self.choices(&[(t!("schedule-new"), Action::New)]),
        }
        let tasks: Vec<_> = schedule
            .tasks()
            .iter()
            .filter(|task| match view {
                View::Overview => !task.archived,
                View::Manage => manager.is_some_and(|m| m.matches(task)),
                View::History(..) => false,
                View::Task(id) => task.id == id,
            })
            .collect();
        if let Some(m) = manager
            && !self.filters(m, schedule.tasks(), &tasks)
        {
            return;
        }
        for task in tasks {
            let when = if task.paused {
                t!("schedule-paused").to_owned()
            } else if let Some(next) = task.next {
                format!("{} {next}", t!("schedule-next"))
            } else {
                t!("schedule-ended").to_owned()
            };
            let title = format!("{} · {}", task.plan.title(), task.plan.backend.name());
            self.y += 6.;
            if view != View::Task(task.id) {
                let offset = manager.map_or(0., |m| {
                    self.task_selection(task.id, m.selected.contains(&task.id))
                });
                self.task_summary(task, &title, &when, offset);
                continue;
            } else {
                let heading = ellipsize(self.frame, &title, self.app.fonts.ui_small, self.w);
                self.head(&heading, "", p.text);
                let plan = &task.plan;
                let repeat = match plan.repeat {
                    Repeat::Weekly(n) => format!("{} {}", frequency(plan.repeat), weekday(n)),
                    Repeat::Once(date) => date.to_string(),
                    other => frequency(other).to_owned(),
                };
                self.line(
                    &format!(
                        "{} {} · {} · {} {}",
                        t!("schedule-mode"),
                        alula_host::chat::mode_label(Some(&plan.mode)),
                        plan.model
                            .as_deref()
                            .unwrap_or(t!("agent-chat-model-default")),
                        t!("schedule-effort"),
                        effort(plan.effort.as_deref())
                    ),
                    p.text_muted,
                );
                self.line(
                    &format!(
                        "{repeat} {:02}:{:02} · {}",
                        plan.time / 60,
                        plan.time % 60,
                        zone_title(&schedule.zone_label())
                    ),
                    p.text_muted,
                );
            }
            self.line(
                &format!(
                    "{} · {when}",
                    winc_editor::git::repo_name(&task.plan.project)
                ),
                p.text_muted,
            );
            let toggle = if task.paused {
                t!("schedule-resume")
            } else {
                t!("schedule-pause")
            };
            let retry = task
                .runs
                .first()
                .is_some_and(|r| matches!(r.outcome, Outcome::Failed | Outcome::Interrupted));
            let run = (
                if retry {
                    t!("schedule-retry")
                } else {
                    t!("schedule-now")
                },
                if retry {
                    Action::Retry(task.id, task.runs.len())
                } else {
                    Action::Run(task.id)
                },
            );

            let mut actions = vec![run];
            if task.next.is_some() || task.paused {
                actions.push((toggle, Action::Pause(task.id, !task.paused)));
            }
            if view != View::Overview {
                actions.push((t!("schedule-edit"), Action::Edit(task.id)));
                actions.push((
                    if task.archived {
                        t!("agent-chats-restore")
                    } else {
                        t!("agent-session-archive")
                    },
                    Action::Archive(task.id, !task.archived),
                ));
            }
            self.y += 6.;
            self.toolbar(&actions);
            if view == View::Task(task.id) {
                self.head(t!("schedule-prompt"), "", p.text);
                self.line(&task.plan.prompt, p.text);
                self.y += 14.;
                self.frame.rect_clipped(
                    Rect::new(self.x, self.y, self.w, 1.),
                    0.,
                    p.border,
                    self.clip,
                );
                self.y += 12.;
                self.toolbar(&[(
                    &format!("{} ({})  ›", t!("schedule-history"), task.runs.len()),
                    Action::History(task.id, 10),
                )]);
            }
            if let Some(last) = task.runs.first() {
                self.history(last, task.runs.len());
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
        self.line(t!("schedule-help"), p.text_muted);
        if editor.adjusting.is_some() {
            self.line(t!("schedule-adjust-busy"), p.accent);
        } else {
            self.toolbar(&[(t!("schedule-adjust"), Action::Input(Field::Adjust))]);
        }
        let input = |pen: &mut Self, field: Field| {
            let value = editor.value(field);
            let rect = Rect::new(pen.x, pen.y, pen.w, BUTTON + 4.);
            let label_width = (pen.w * 0.38).min(155.);
            pen.card(rect, pen.over(rect));
            pen.text(
                (rect.x + 10., label_width - 14.),
                rect,
                field.label(),
                p.text_muted,
            );
            let (text, ink) = if value.is_empty() {
                (field.hint(), p.text_dim)
            } else {
                (value.as_str(), p.text)
            };
            pen.text(
                (rect.x + label_width, rect.w - label_width - 10.),
                rect,
                text,
                ink,
            );
            pen.hit(rect, OverviewHit::Schedule(Action::Input(field)));
            pen.y += rect.h + 6.;
        };
        input(self, Field::Name);
        input(self, Field::Prompt);
        if !plan.prompt.is_empty() {
            self.line(&plan.prompt, p.text);
        }
        input(self, Field::Project);
        let mode = alula_host::chat::mode_label(Some(&plan.mode));
        self.choices(&[
            (plan.backend.name(), Action::Agent),
            (&format!("{} · {mode}", t!("schedule-mode")), Action::Mode),
        ]);
        if matches!(plan.mode.as_str(), "full-access" | "bypassPermissions") {
            self.line(t!("schedule-auto"), p.warning);
        }
        let model = plan.model.as_deref().unwrap_or(t!("schedule-default"));
        let mut options = vec![(format!("{} · {model}", t!("schedule-model")), Action::Model)];
        if !editor.efforts().is_empty() || plan.effort.is_some() {
            options.push((
                format!(
                    "{} · {}",
                    t!("schedule-effort"),
                    effort(plan.effort.as_deref())
                ),
                Action::Effort,
            ));
        }
        self.choices(
            &options
                .iter()
                .map(|(name, action)| (name.as_str(), action.clone()))
                .collect::<Vec<_>>(),
        );
        if editor.models.is_empty() {
            self.line(t!("schedule-model-help"), p.text_muted);
        }
        let repeat = frequency(plan.repeat);
        self.choices(&[(
            &format!("{} · {repeat}", t!("schedule-frequency")),
            Action::Repeat,
        )]);
        match plan.repeat {
            Repeat::Weekly(n) => {
                self.choices(&[(weekday(n), Action::Day)]);
            }
            Repeat::Once(_) => input(self, Field::Date),
            _ => {}
        }
        input(self, Field::Time);
        self.line(
            &zone_title(&self.app.link.shared.agents.borrow().schedule.zone_label()),
            p.text_muted,
        );
        self.toolbar(&[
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
                for (i, run) in task.runs.iter().take(10).enumerate() {
                    self.history(run, task.runs.len() - i);
                }
            }
        }
    }
}

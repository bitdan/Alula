//! 总览内编辑定时任务；提交前所有改动只在本窗口里。
use crate::app::{App, TextField};
use alula_agent::chat::Backend;
use alula_host::schedule::{Date, Error, Minute, Plan, Repeat, Run, parse_time};
use winc_i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Prompt,
    Project,
    Time,
    Date,
}
impl Field {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Name => t!("schedule-name"),
            Self::Prompt => t!("schedule-prompt"),
            Self::Project => t!("schedule-project"),
            Self::Time => t!("schedule-time"),
            Self::Date => t!("schedule-date"),
        }
    }
    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Name => t!("schedule-name-hint"),
            Self::Time => "HH:MM",
            Self::Date => "YYYY-MM-DD",
            _ => self.label(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    New,
    Edit(u64),
    Cancel,
    Save,
    Delete(u64),
    Pause(u64, bool),
    Run(u64),
    Open(Run),
    Input(Field),
    Agent,
    Mode,
    Repeat,
    Day,
}
#[derive(Debug)]
pub(crate) struct Editor {
    pub id: Option<u64>,
    pub plan: Plan,
    pub confirm_delete: bool,
}
impl Editor {
    pub fn value(&self, field: Field) -> String {
        let p = &self.plan;
        match field {
            Field::Name => p.name.clone(),
            Field::Prompt => p.prompt.clone(),
            Field::Project => p.project.display().to_string(),
            Field::Time => format!("{:02}:{:02}", p.time / 60, p.time % 60),
            Field::Date => {
                if let Repeat::Once(d) = p.repeat {
                    d.to_string()
                } else {
                    String::new()
                }
            }
        }
    }
}

impl App {
    pub(in crate::app) fn schedule_input(&mut self, field: Field, value: String) {
        let Some(panel) = self.agent.overview.as_mut() else {
            return;
        };
        let Some(editor) = panel.editor.as_mut() else {
            return;
        };
        let p = &mut editor.plan;
        panel.problem = None;
        match field {
            Field::Name => p.name = value,
            Field::Prompt => p.prompt = value,
            Field::Project => p.project = value.trim().into(),
            Field::Time => {
                if let Some(time) = parse_time(value.trim()) {
                    p.time = time
                } else {
                    panel.problem = Some(t!("schedule-invalid-time"))
                }
            }
            Field::Date => {
                if let Some(date) = Date::parse(value.trim()) {
                    p.repeat = Repeat::Once(date)
                } else {
                    panel.problem = Some(t!("schedule-invalid-date"))
                }
            }
        }
        self.request_redraw();
    }

    pub(super) fn schedule_action(&mut self, action: Action) {
        let Some(now) = Minute::now() else { return };
        let Some(panel) = self.agent.overview.as_mut() else {
            return;
        };
        panel.problem = None;
        panel.hits.clear();
        let mut result = Ok(());
        match action {
            Action::New => {
                let chat = self.agent.chat.get();
                let backend = if chat.backend == Backend::Claude {
                    Backend::Claude
                } else {
                    Backend::Codex
                };
                let plan = Plan {
                    name: String::new(),
                    prompt: String::new(),
                    project: chat.dir.clone(),
                    backend,
                    mode: default_mode(backend),
                    repeat: Repeat::Daily,
                    time: 540,
                };
                panel.editor = Some(Editor {
                    id: None,
                    plan,
                    confirm_delete: false,
                });
                panel.scroll = 0.;
            }
            Action::Edit(id) => {
                let hub = self.link.shared.agents.borrow();
                if let Some(task) = hub.schedule.tasks().iter().find(|t| t.id == id) {
                    panel.editor = Some(Editor {
                        id: Some(id),
                        plan: task.plan.clone(),
                        confirm_delete: false,
                    });
                    panel.scroll = 0.;
                }
            }
            Action::Cancel => {
                panel.editor = None;
                panel.scroll = 0.;
            }
            Action::Pause(id, paused) => {
                result = self
                    .link
                    .shared
                    .agents
                    .borrow_mut()
                    .schedule
                    .pause(id, paused, now)
            }
            Action::Run(id) => result = self.link.shared.agents.borrow_mut().schedule.run_now(id),
            Action::Open(run) => {
                if let Some(row) = run.session.and_then(|id| self.agent_task_by_id(id)) {
                    self.open_agent_task(&row);
                } else if let Some(record) = alula_host::chat::saved::Saved::load()
                    .sessions
                    .into_iter()
                    .find(|r| r.backend == run.backend && Some(&r.session) == run.record.as_ref())
                {
                    self.open_saved_session(&record);
                } else if let Some(panel) = self.agent.overview.as_mut() {
                    panel.problem = Some(t!("schedule-no-chat"));
                }
                self.request_redraw();
                return;
            }
            other => {
                let Some(editor) = panel.editor.as_mut() else {
                    return;
                };
                let p = &mut editor.plan;
                if !matches!(other, Action::Delete(_)) {
                    editor.confirm_delete = false;
                }
                match other {
                    Action::Input(field) => {
                        let mut input = TextField::default();
                        input.set_text(&editor.value(field));
                        self.show_form_dialog(
                            crate::app::git::form::FormKind::Schedule(field),
                            input,
                            winc_layout::DialogPart::Branch,
                        );
                        return;
                    }
                    Action::Agent => {
                        p.backend = if p.backend == Backend::Claude {
                            Backend::Codex
                        } else {
                            Backend::Claude
                        };
                        p.mode = default_mode(p.backend);
                    }
                    Action::Mode => {
                        let modes = p.backend.modes();
                        let index = modes.iter().position(|m| *m == p.mode).unwrap_or_default();
                        p.mode = modes[(index + 1) % modes.len()].into();
                    }
                    Action::Repeat => {
                        p.repeat = match p.repeat {
                            Repeat::Daily => Repeat::Weekdays,
                            Repeat::Weekdays => Repeat::Weekly(now.date.weekday()),
                            Repeat::Weekly(_) => Repeat::Once(now.date.tomorrow()),
                            Repeat::Once(_) => Repeat::Daily,
                        }
                    }
                    Action::Day => {
                        if let Repeat::Weekly(n) = p.repeat {
                            p.repeat = Repeat::Weekly(n % 7 + 1);
                        }
                    }
                    Action::Save => {
                        if !p.valid() || !winc_backend::fs::is_dir(&p.project) {
                            panel.problem = Some(t!("schedule-invalid"));
                        } else {
                            result = self.link.shared.agents.borrow_mut().schedule.save(
                                editor.id,
                                p.clone(),
                                now,
                            );
                            if result.is_ok() {
                                panel.editor = None;
                                panel.scroll = 0.;
                            }
                        }
                    }
                    Action::Delete(id) if editor.id == Some(id) => {
                        if editor.confirm_delete {
                            result = self.link.shared.agents.borrow_mut().schedule.delete(id);
                            if result.is_ok() {
                                panel.editor = None;
                                panel.scroll = 0.;
                            }
                        } else {
                            editor.confirm_delete = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Err(error) = result {
            panel.problem = Some(match error {
                Error::Invalid => t!("schedule-invalid"),
                Error::Busy => t!("schedule-busy"),
                Error::Storage => t!("schedule-storage"),
            });
        }
        if panel.problem.is_some() {
            panel.scroll = 0.;
        }
        self.request_redraw();
    }
}
fn default_mode(backend: Backend) -> String {
    if backend == Backend::Codex {
        "read-only".into()
    } else {
        "default".into()
    }
}

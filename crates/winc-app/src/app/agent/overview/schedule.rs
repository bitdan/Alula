//! 总览内编辑定时任务；提交前所有改动只在本窗口里。
mod adjust;
use crate::app::{App, TextField};
use alula_agent::chat::{Backend, ModelInfo};
use alula_host::schedule::{Date, Error, Plan, Repeat, Run, parse_time};
use winc_i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Adjust,
    Search,
    Zone,
    Name,
    Prompt,
    Project,
    Time,
    Date,
}
impl Field {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Adjust => t!("schedule-adjust"),
            Self::Search => t!("schedule-manage-query"),
            Self::Zone => t!("schedule-zone-search"),
            Self::Name => t!("schedule-name"),
            Self::Prompt => t!("schedule-prompt"),
            Self::Project => t!("schedule-project"),
            Self::Time => t!("schedule-time"),
            Self::Date => t!("schedule-date"),
        }
    }
    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Adjust => t!("schedule-adjust-hint"),
            Self::Search => t!("schedule-manage-query"),
            Self::Zone => t!("schedule-zone-search"),
            Self::Name => t!("schedule-name-hint"),
            Self::Time => "HH:MM",
            Self::Date => "YYYY-MM-DD",
            _ => self.label(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum View {
    #[default]
    Overview,
    Manage,
    Task(u64),
    History(u64, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Action {
    List(super::manage::Command),
    Zones,
    SetZone(String),
    Back,
    Task(u64),
    History(u64, usize),
    Model,
    Effort,
    Archive(u64, bool),
    Manage,
    New,
    Edit(u64),
    Cancel,
    Save,
    Delete(u64),
    Pause(u64, bool),
    Run(u64),
    Retry(u64, usize),
    Open(Run),
    Input(Field),
    Agent,
    Mode,
    Repeat,
    Day,
}
pub(crate) fn zone_title(label: &str) -> String {
    let city = match label.split(' ').next().unwrap_or_default() {
        "Asia/Shanghai" => t!("schedule-shanghai"),
        "Asia/Hong_Kong" => t!("schedule-hong-kong"),
        "Asia/Tokyo" => t!("schedule-tokyo"),
        "America/Los_Angeles" => t!("schedule-los-angeles"),
        "America/New_York" => t!("schedule-new-york"),
        "Europe/London" => t!("schedule-london"),
        _ => return label.to_owned(),
    };
    format!("{city} · {label}")
}

#[derive(Debug)]
pub(crate) struct Zones {
    pub rows: Vec<(String, String)>,
    pub filter: String,
}

#[derive(Debug)]
pub(crate) struct Editor {
    pub adjusting: Option<u64>,
    pub models: Vec<ModelInfo>,
    pub id: Option<u64>,
    pub plan: Plan,
    pub confirm_delete: bool,
}
fn cycle<'a>(
    current: &Option<String>,
    mut items: impl Iterator<Item = &'a String>,
) -> Option<String> {
    if let Some(value) = current {
        items.find(|item| *item == value)?;
    }
    items.next().cloned()
}

impl Editor {
    pub fn model(&self) -> Option<&ModelInfo> {
        self.models.iter().find(|m| {
            self.plan
                .model
                .as_ref()
                .map_or(m.is_default, |id| *id == m.id)
        })
    }
    pub fn efforts(&self) -> &[String] {
        self.model().map_or(&[], |m| m.efforts.as_slice())
    }
    pub fn value(&self, field: Field) -> String {
        let p = &self.plan;
        match field {
            Field::Adjust | Field::Search | Field::Zone => String::new(),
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
    pub(in crate::app) fn open_schedule_zones(&mut self) {
        let panel = self.agent.overview.get_or_insert_default();
        panel.hits.clear();
        panel.scroll = 0.;
        panel.zones = Some(Zones {
            rows: alula_host::schedule::zones()
                .into_iter()
                .map(|(name, title)| (name, zone_title(&title)))
                .collect(),
            filter: String::new(),
        });
        self.request_redraw();
    }
    pub(in crate::app) fn schedule_input(&mut self, field: Field, value: String) {
        let Some(panel) = self.agent.overview.as_mut() else {
            return;
        };
        if field == Field::Search {
            panel.manager.search(&value);
            panel.scroll = 0.;
            panel.hits.clear();
            self.request_redraw();
            return;
        }
        if let Some(zones) = &mut panel.zones {
            zones.filter = value.trim().to_lowercase().replace('_', " ");
            panel.scroll = 0.;
            panel.hits.clear();
            self.request_redraw();
            return;
        }
        let Some(editor) = panel.editor.as_mut() else {
            return;
        };
        editor.adjusting = None;
        let p = &mut editor.plan;
        panel.problem = None;
        match field {
            Field::Adjust => {
                self.adjust_schedule(value);
                return;
            }
            Field::Search | Field::Zone => return,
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
        let Some(now) = self.link.shared.agents.borrow().schedule.now() else {
            return;
        };
        let Some(panel) = self.agent.overview.as_mut() else {
            return;
        };
        panel.problem = None;
        panel.hits.clear();
        let mut result = Ok(());
        match action {
            Action::List(command) => {
                if !matches!(command, super::manage::Command::Toggle(_)) {
                    panel.scroll = 0.;
                }
                result = panel
                    .manager
                    .apply(command, &mut self.link.shared.agents.borrow_mut().schedule);
            }
            Action::Zones => {
                self.open_schedule_zones();
                return;
            }
            Action::Input(field @ (Field::Search | Field::Zone)) => {
                let mut input = TextField::default();
                if field == Field::Search {
                    input.set_text(&panel.manager.query);
                } else if let Some(zones) = &panel.zones {
                    input.set_text(&zones.filter);
                }
                self.show_form_dialog(
                    crate::app::git::form::FormKind::Schedule(field),
                    input,
                    winc_layout::DialogPart::Branch,
                );
                return;
            }
            Action::SetZone(name) => {
                result = self
                    .link
                    .shared
                    .agents
                    .borrow_mut()
                    .schedule
                    .set_zone(&name);
                if result.is_ok() {
                    panel.zones = None;
                    panel.scroll = 0.;
                }
            }
            Action::Back => {
                panel.zones = None;
                panel.scroll = 0.;
            }
            Action::Task(id) => {
                panel.schedules = View::Task(id);
                panel.scroll = 0.;
            }
            Action::History(id, n) => {
                if !matches!(panel.schedules, View::History(..)) {
                    panel.scroll = 0.;
                }
                panel.schedules = View::History(id, n);
            }
            Action::Manage => {
                panel.schedules = View::Manage;
                panel.scroll = 0.;
            }
            Action::Archive(id, archived) => {
                result = self
                    .link
                    .shared
                    .agents
                    .borrow_mut()
                    .schedule
                    .archive(id, archived);
                if result.is_ok() {
                    panel.manager.selected.remove(&id);
                    panel.schedules = View::Manage;
                    panel.scroll = 0.;
                }
            }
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
                    model: None,
                    effort: None,
                    repeat: Repeat::Daily,
                    time: 540,
                };
                panel.editor = Some(Editor {
                    id: None,
                    models: if backend == chat.backend && !chat.models.is_empty() {
                        chat.models.clone()
                    } else {
                        alula_host::chat::cached_models(backend)
                    },
                    plan,
                    adjusting: None,
                    confirm_delete: false,
                });
                panel.scroll = 0.;
            }
            Action::Edit(id) => {
                let hub = self.link.shared.agents.borrow();
                if let Some(task) = hub.schedule.tasks().iter().find(|t| t.id == id) {
                    panel.editor = Some(Editor {
                        id: Some(id),
                        models: alula_host::chat::cached_models(task.plan.backend),
                        plan: task.plan.clone(),
                        adjusting: None,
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
            Action::Retry(id, n) => {
                result = self
                    .link
                    .shared
                    .agents
                    .borrow_mut()
                    .schedule
                    .retry_run(id, n);
                if result.is_ok() {
                    panel.scroll = 0.;
                }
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
                editor.adjusting = None;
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
                        p.model = None;
                        p.effort = None;
                        editor.models = alula_host::chat::cached_models(p.backend);
                    }
                    Action::Model => {
                        p.model = cycle(&p.model, editor.models.iter().map(|m| &m.id));
                        p.effort = None;
                    }
                    Action::Effort => {
                        editor.plan.effort = cycle(&editor.plan.effort, editor.efforts().iter());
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
                                panel.manager.selected.clear();
                                panel.editor = None;
                                panel.scroll = 0.;
                            }
                        }
                    }
                    Action::Delete(id) if editor.id == Some(id) => {
                        if editor.confirm_delete {
                            result = self.link.shared.agents.borrow_mut().schedule.delete(id);
                            if result.is_ok() {
                                if panel.schedules == View::Task(id) {
                                    panel.schedules = View::Manage;
                                }
                                panel.manager.selected.clear();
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

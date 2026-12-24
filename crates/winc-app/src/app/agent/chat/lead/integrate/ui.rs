//! 并入的菜单和确认框，和借用窗口的部分。

use std::path::Path;

use winc_i18n::t;

use super::super::{AgentIntegrateTarget, Consent, Worker};
use super::{Windows, names};
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::Session;
use crate::app::agent::hub::Integration;
use crate::app::agent::tasks::TaskCommand;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};
use crate::app::{AlertButton, App, NoticeKind, UserEvent};

/// 执行者 `worker` 的右键菜单里的「并入」或「重试清理」；`idle` 是会话没在做别的。
pub(crate) fn integration_menu(worker: &Worker, idle: bool) -> Option<MenuEntry> {
    let (cmd, ready) = if worker.cleanup.is_some() {
        (TaskCommand::Cleanup, true)
    } else {
        let tree = worker.tree.as_ref()?;
        (
            TaskCommand::Integrate,
            !worker.tree_failed && !tree.task.base.is_empty(),
        )
    };
    Some(MenuEntry::Item(
        MenuCommand::AgentTask(cmd),
        ready && idle && !worker.running,
    ))
}

/// 可并入的会话来源。
enum AgentIntegrateCandidate {
    Live(u64),
    Saved(Box<Session>),
}

impl App {
    fn markerless_candidate(
        &mut self,
        target: &AgentIntegrateTarget,
        consent: &Consent,
    ) -> Option<AgentIntegrateCandidate> {
        match target {
            AgentIntegrateTarget::Live(id) => {
                let parked = self
                    .link
                    .shared
                    .agents
                    .borrow()
                    .parked()
                    .any(|s| s.id == *id);
                (self.agent_task_by_id(*id).is_some() || parked)
                    .then_some(AgentIntegrateCandidate::Live(*id))
            }
            AgentIntegrateTarget::Saved(target) => {
                let record = self.saved_session(target)?.clone();
                let worker = record.worker.as_ref()?;
                let overview_live = self
                    .link
                    .shared
                    .agents
                    .borrow()
                    .overview()
                    .sessions
                    .iter()
                    .any(|row| row.matches(&record));
                let own_live = self.agent.chat.backend == record.backend
                    && self.agent.chat.record_id() == Some(record.session.as_str());
                let parked_live = self.link.shared.agents.borrow().parked().any(|s| {
                    s.backend == record.backend && s.record_id() == Some(record.session.as_str())
                });
                if overview_live || own_live || parked_live {
                    return None;
                }
                let session = self.agent.chat.saved_worker(&worker.lead, worker.id).ok()?;
                if session.record_id() != Some(record.session.as_str())
                    || session.links.worker.as_ref().and_then(|w| w.consent())
                        != Some(consent.clone())
                {
                    return None;
                }
                Some(AgentIntegrateCandidate::Saved(Box::new(session)))
            }
        }
    }

    pub(in crate::app::agent) fn confirm_markerless(
        &mut self,
        target: AgentIntegrateTarget,
        consent: Consent,
    ) {
        let files = names(&consent.files);
        let shown = self.present_alert(
            t!("agent-task-markerless-confirm"),
            &t!("agent-task-markerless-detail", files = &files),
            vec![
                AlertButton::cancel(t!("common-cancel")),
                AlertButton::new(t!("agent-task-markerless-integrate")),
            ],
            None,
            move |i, _| {
                (i == 1).then(|| {
                    UserEvent::Agent(AgentEvent::MarkerlessIntegrate(
                        target.clone(),
                        consent.clone(),
                    ))
                })
            },
        );
        if !shown {
            self.notify(
                NoticeKind::Warning,
                t!("agent-task-markerless-refused", files = &files),
            );
        }
    }

    pub(in crate::app) fn markerless_confirmed(
        &mut self,
        target: AgentIntegrateTarget,
        consent: Consent,
    ) {
        let Some(candidate) = self.markerless_candidate(&target, &consent) else {
            self.notify(NoticeKind::Warning, t!("agent-task-busy"));
            return;
        };
        let mut hub = self.link.shared.agents.borrow_mut();
        let id = match candidate {
            AgentIntegrateCandidate::Live(id) => id,
            AgentIntegrateCandidate::Saved(session) => {
                let id = session.id;
                hub.hold(*session);
                id
            }
        };
        hub.integrations.push(Integration {
            id,
            cleanup: false,
            consent: Some(consent),
        });
    }

    pub(in crate::app) fn agent_integrate_menu(&mut self, id: u64) {
        let consent = self
            .agent_task_by_id(id)
            .and_then(|r| r.worker?.tree.as_ref()?.consent());
        let Some(consent) = consent else {
            self.link
                .shared
                .agents
                .borrow_mut()
                .integrations
                .push(Integration {
                    id,
                    cleanup: false,
                    consent: None,
                });
            return;
        };
        self.confirm_markerless(AgentIntegrateTarget::Live(id), consent);
    }

    pub(crate) fn refresh_integration(&mut self) {
        self.schedule_git_refresh();
        self.request_redraw();
    }
}

/// 并入时要窗口做的事。
pub(crate) trait InWindow {
    /// 记下窗口 `app` 里没保存的文件和占着的目录。
    fn inspect(&mut self, app: &App);
    /// 用窗口 `app` 的 Git 在后台做排好的事。
    fn dispatch(self, app: &mut App);
}

impl InWindow for Windows {
    fn inspect(&mut self, app: &App) {
        self.dirty.extend(
            app.editor
                .documents
                .iter()
                .filter(|d| d.is_dirty())
                .filter_map(|d| d.path.clone()),
        );
        self.open.extend(app.editor.root().map(Path::to_owned));
        self.open.extend(app.terminal_dirs());
    }

    fn dispatch(self, app: &mut App) {
        for (id, job) in self.jobs {
            app.spawn_git(UserEvent::Agent(AgentEvent::Session(id)), move |git| {
                job(git.map_err(|e| crate::app::git::unusable(&e)));
            });
        }
    }
}

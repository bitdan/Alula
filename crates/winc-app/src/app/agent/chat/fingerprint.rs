//! Model checks live at window scope, independent of the selected chat.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Instant;

use alula_agent::chat::Backend;
use alula_host::fingerprint::{self, Outcome, Route};
use winc_i18n::t;

use super::{MenuKind, options::MenuItem};
use crate::app::{App, UserEvent, agent::AgentEvent};

/// Reply tagged with the originating window's unique cancellation token.
#[derive(Debug)]
pub struct Update {
    job: Arc<AtomicBool>,
    result: Option<(Route, Outcome)>,
}

#[derive(Debug)]
struct Saved {
    route: Route,
    time: Instant,
    result: Outcome,
    batch: u64,
    rounds: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Checks {
    history: Vec<Saved>,
    job: Option<Arc<AtomicBool>>,
    batch: u64,
    routes: Vec<Route>,
    peers: Vec<Route>,
    page: usize,
    detail: Option<usize>,
    rounds: usize,
    finished: usize,
    showing_results: bool,
}

impl Drop for Checks {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.store(true, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Info,
    Run(usize),
    Compare,
    Retry(usize),
    Cancel,
    Page(usize),
    Detail(usize),
    Setup,
    Back,
}

fn label(route: &Route) -> String {
    if route.name.is_empty() {
        return route.id.clone();
    }
    if let Some((provider, _)) = route.id.split_once('/')
        && !route.name.contains('·')
    {
        return format!("{} · {provider}", route.name);
    }
    route.name.clone()
}

fn summary(saved: &Saved) -> String {
    match &saved.result {
        Ok(r) => r.status.clone(),
        Err(_) => t!("fp-failed").to_owned(),
    }
}

fn age(saved: &Saved) -> String {
    t!(
        "fp-age",
        minutes = (saved.time.elapsed().as_secs() / 60).to_string()
    )
}

impl Checks {
    fn saved(&self, route: &Route) -> Option<&Saved> {
        self.history.iter().find(|s| &s.route == route)
    }

    fn rows(&self) -> Vec<(MenuItem, Action)> {
        let mut rows = Vec::new();
        let mut add = |title: String, detail: String, action: Action| {
            let mut item = MenuItem::new(title, detail, false);
            item.disabled = matches!(action, Action::Info);
            rows.push((item, action));
        };
        let back = || t!("fp-back").to_owned();
        if let Some(i) = self.detail
            && let Some(route) = self.routes.get(i)
            && let Some(saved) = self.saved(route)
        {
            add(label(route), route.id.clone(), Action::Info);
            add(summary(saved), age(saved), Action::Info);
            match &saved.result {
                Ok(report) => {
                    for (n, candidate) in report.ranked.iter().enumerate() {
                        add(
                            format!("{}. {candidate}", n + 1),
                            String::new(),
                            Action::Info,
                        );
                    }
                    add(t!("fp-disclaimer").into(), String::new(), Action::Info);
                }
                Err(error) => add(error.clone(), String::new(), Action::Info),
            }
            add(back(), String::new(), Action::Back);
        } else if self.showing_results {
            if self.job.is_some() {
                add(
                    format!(
                        "{}  {}/{}",
                        t!("fp-cancel"),
                        self.finished,
                        self.routes.len()
                    ),
                    String::new(),
                    Action::Cancel,
                );
            } else {
                add(t!("fp-rerun").into(), String::new(), Action::Setup);
                let failures: Vec<_> = self
                    .routes
                    .iter()
                    .filter_map(|r| self.saved(r))
                    .filter(|s| s.result.is_err())
                    .collect();
                if let Some(rounds) = failures.iter().map(|s| s.rounds).min() {
                    add(
                        t!("fp-retry").into(),
                        t!("fp-cost", count = (rounds * failures.len()).to_string()),
                        Action::Retry(rounds),
                    );
                }
            }
            const PAGE: usize = 4;
            let start = self.page * PAGE;
            if start > 0 {
                add(
                    t!("fp-prev").into(),
                    String::new(),
                    Action::Page(self.page - 1),
                );
            }
            if start + PAGE < self.routes.len() {
                add(
                    t!("fp-next").into(),
                    String::new(),
                    Action::Page(self.page + 1),
                );
            }
            for (i, route) in self.routes.iter().enumerate().skip(start).take(PAGE) {
                if let Some(saved) = self.saved(route) {
                    let mut text = summary(saved);
                    if let Ok(report) = &saved.result {
                        let group = route.group();
                        let mut peers = self
                            .routes
                            .iter()
                            .filter(|other| other.group() == group)
                            .filter_map(|r| self.saved(r))
                            .filter(|s| {
                                s.batch == saved.batch
                                    && s.result
                                        .as_ref()
                                        .is_ok_and(|r| r.distance(report).is_some())
                            });
                        if let Some(first) = peers.next()
                            && peers.next().is_some()
                            && let Ok(reference) = &first.result
                            && let Some(distance) = report.distance(reference)
                        {
                            let diff = if first.route == *route {
                                t!("fp-reference").to_owned()
                            } else {
                                t!("fp-distance", value = format!("{:.1}%", distance * 100.0))
                            };
                            text = format!("{text} · {diff}");
                        }
                    }
                    let name = if let Ok(report) = &saved.result
                        && let Some(top) = report.ranked.first()
                    {
                        format!("{} → {top}", label(route))
                    } else {
                        label(route)
                    };
                    add(name, text, Action::Detail(i));
                } else {
                    let state = if self.job.is_none() && self.finished >= self.routes.len() {
                        t!("fp-not-checked")
                    } else if self.job.is_none() {
                        t!("fp-cancelled")
                    } else if i == self.finished {
                        t!("fp-running")
                    } else {
                        t!("fp-waiting")
                    };
                    add(label(route), state.into(), Action::Info);
                }
            }
            if self.job.is_none() {
                add(back(), String::new(), Action::Back);
            }
        } else {
            let count = self.routes.len();
            let title = if count == 1 {
                label(&self.routes[0])
            } else {
                format!(
                    "{} · {count}",
                    if self.peers.is_empty() {
                        t!("fp-all")
                    } else {
                        t!("fp-compare")
                    }
                )
            };
            add(title, t!("fp-download").into(), Action::Info);
            for (n, title) in [(1, t!("fp-quick")), (3, t!("fp-deep"))] {
                add(
                    title.into(),
                    t!("fp-cost", count = (count * n).to_string()),
                    Action::Run(n),
                );
            }
            if count == 1 && self.peers.len() > 1 {
                add(
                    t!("fp-compare").into(),
                    self.peers.iter().map(label).collect::<Vec<_>>().join(" / "),
                    Action::Compare,
                );
            }
            if self.routes.iter().any(|r| self.saved(r).is_some()) {
                add(t!("fp-report").into(), String::new(), Action::Page(0));
            }
            add(back(), String::new(), Action::Back);
        }
        rows
    }
}

impl App {
    pub(crate) fn can_check_models(&self) -> bool {
        let chat = self.agent.chat.get();
        chat.backend != Backend::Antigravity && !chat.models.is_empty()
    }

    pub(crate) fn check_tip(&self, index: Option<usize>) -> String {
        if self.agent.checks.job.is_some() {
            return t!("fp-progress").into();
        }
        let chat = self.agent.chat.get();
        let Some(model) = index.and_then(|i| chat.models.get(i)) else {
            return t!("fp-all").into();
        };
        let route = Route::new(chat.backend, model);
        let mut tip = format!("{} · {}", t!("fp-check"), route.id);
        if let Some(saved) = self.agent.checks.saved(&route) {
            tip.push_str(&format!(" · {} · {}", summary(saved), age(saved)));
            if let Ok(report) = &saved.result
                && let Some(top) = report.ranked.first()
            {
                tip.push_str(&format!(" · {}", t!("fp-closest", name = top.as_str())));
            }
        }
        tip
    }

    pub(super) fn open_check(&mut self, index: Option<usize>) {
        if !self.can_check_models() {
            return;
        }
        let Some(anchor) = self.agent.view.menu.as_ref().map(|m| m.anchor) else {
            return;
        };
        let checks = &mut self.agent.checks;
        if checks.job.is_none() {
            let chat = self.agent.chat.get();
            let mut routes: Vec<_> = chat
                .models
                .iter()
                .map(|m| Route::new(chat.backend, m))
                .collect();
            drop(chat);
            if let Some(i) = index
                && let Some(selected) = routes.get(i)
                && routes
                    .iter()
                    .any(|r| r.id == selected.id && r.name != selected.name)
            {
                self.notify(
                    crate::app::lifecycle::notice::NoticeKind::Warning,
                    t!("fp-unavailable"),
                );
                return;
            }
            checks.peers.clear();
            if let Some(i) = index {
                let Some(route) = routes.get(i).cloned() else {
                    return;
                };
                checks.peers = routes
                    .into_iter()
                    .filter(|r| r.group() == route.group())
                    .collect();
                routes = vec![route];
            }
            checks.routes = routes;
            checks.routes.sort_by_key(Route::group);
            checks.finished = checks.routes.len();
            checks.page = 0;
            checks.detail = None;
            checks.showing_results = false;
        }
        self.toggle_agent_menu(MenuKind::Fingerprint, anchor);
    }

    pub(super) fn check_items(&self) -> Vec<MenuItem> {
        self.agent
            .checks
            .rows()
            .into_iter()
            .map(|(item, _)| item)
            .collect()
    }

    pub(super) fn pick_check(&mut self, index: usize) {
        let checks = &mut self.agent.checks;
        let Some((_, action)) = checks.rows().get(index).cloned() else {
            return;
        };
        match action {
            Action::Info => return,
            Action::Run(n) => self.start_checks(n),
            Action::Cancel => {
                if let Some(job) = checks.job.take() {
                    job.store(true, Ordering::Relaxed);
                }
            }
            Action::Compare => {
                checks.routes.clone_from(&checks.peers);
                checks.finished = checks.routes.len();
            }
            Action::Retry(rounds) => {
                checks.routes = checks
                    .routes
                    .iter()
                    .filter(|r| checks.saved(r).is_some_and(|s| s.result.is_err()))
                    .cloned()
                    .collect();
                self.start_checks(rounds);
            }
            Action::Page(page) => {
                checks.showing_results = true;
                checks.page = page;
            }
            Action::Detail(i) => checks.detail = Some(i),
            Action::Setup => checks.showing_results = false,
            Action::Back if checks.detail.take().is_some() => {}
            Action::Back => {
                if let Some(menu) = self.agent.view.menu.as_mut() {
                    menu.kind = MenuKind::Model;
                }
            }
        }
        self.update_checks();
    }

    fn update_checks(&mut self) {
        if let Some(menu) = self.agent.view.menu.as_mut() {
            menu.cursor = None;
            self.refresh_agent_menu();
        }
        self.request_redraw();
    }

    fn start_checks(&mut self, rounds: usize) {
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let Some(agent) = self.agent_one_shot() else {
            return;
        };
        let checks = &mut self.agent.checks;
        if checks.job.is_some()
            || checks.routes.is_empty()
            || checks.routes.iter().any(|r| r.backend != agent.backend)
        {
            return;
        }
        let routes = checks.routes.clone();
        checks.history.retain(|s| !routes.contains(&s.route));
        checks.finished = 0;
        checks.batch += 1;
        checks.page = 0;
        checks.rounds = rounds;
        checks.showing_results = true;
        let job = Arc::new(AtomicBool::new(false));
        checks.job = Some(job.clone());
        winc_editor::background::spawn_blocking(move || {
            let send = |result| {
                let update = Update {
                    job: job.clone(),
                    result,
                };
                if proxy
                    .send_event(UserEvent::Agent(AgentEvent::Fingerprint(Box::new(update))))
                    .is_err()
                {
                    job.store(true, Ordering::Relaxed);
                }
            };
            fingerprint::run(
                agent,
                &routes,
                rounds,
                || job.load(Ordering::Relaxed),
                |r, result| send(Some((r.clone(), result))),
            );
            send(None);
        });
    }

    pub(crate) fn receive_check(&mut self, update: Update) {
        let checks = &mut self.agent.checks;
        if !checks
            .job
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &update.job))
        {
            return;
        }
        let completed = update.result.is_none();
        if let Some((route, result)) = update.result {
            checks.history.push(Saved {
                route,
                time: Instant::now(),
                result,
                batch: checks.batch,
                rounds: checks.rounds,
            });
            checks.finished += 1;
        } else {
            checks.job = None;
        }
        if self
            .agent
            .view
            .menu
            .as_ref()
            .is_some_and(|m| m.kind == MenuKind::Fingerprint)
        {
            self.update_checks();
        } else if completed {
            self.notify(
                crate::app::lifecycle::notice::NoticeKind::Info,
                t!("fp-done"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::chat::ChatHit;
    use crate::app::snapshot::{blank_app, shoot_if_asked};
    use alula_agent::chat::ModelInfo;

    #[test]
    fn model_checks_keep_the_selected_route_and_group_by_model() {
        let mut app = blank_app(false);
        app.agent.chat.get_mut().saved_loaded = true;
        app.show_agent_chat_tab();
        let mut chat = app.agent.chat.get_mut();
        chat.backend = Backend::Codex;
        chat.models_fresh = true;
        chat.models = [
            ("gpt-6.3-astra", "GPT-6.3-Astra"),
            ("gpt-6.2-sol", "GPT-6.2-Sol"),
            ("inwo/gpt-6.3-astra", "GPT-6.3 Astra · INWO"),
        ]
        .into_iter()
        .map(|(id, name)| ModelInfo {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            efforts: vec![],
            default_effort: None,
            is_default: !id.contains('/') && id.contains("astra"),
        })
        .collect();
        let before = chat.settings();
        drop(chat);
        shoot_if_asked(&mut app, "fingerprint-start");
        let anchor = app.agent_hit_rect(ChatHit::Menu(MenuKind::Model)).unwrap();
        app.toggle_agent_menu(MenuKind::Model, anchor);
        shoot_if_asked(&mut app, "fingerprint-menu");
        for index in [None, Some(0), Some(1), Some(2)] {
            let hit = ChatHit::CheckModel(index);
            let rect = app.agent_hit_rect(hit).unwrap();
            assert_eq!(app.agent_chat_hit(rect.x + 4., rect.y + 4.), Some(hit));
        }
        app.open_check(Some(2));
        shoot_if_asked(&mut app, "fingerprint-single");
        assert_eq!(app.agent.checks.routes[0].id, "inwo/gpt-6.3-astra");
        assert_eq!(app.agent.checks.routes.len(), 1);
        app.pick_agent_menu(3);
        assert_eq!(app.agent.checks.routes.len(), 2);
        assert_eq!(app.agent.checks.routes[0].id, "gpt-6.3-astra");
        assert_eq!(app.agent.checks.routes[1].id, "inwo/gpt-6.3-astra");
        shoot_if_asked(&mut app, "fingerprint-compare");
        app.pick_agent_menu(3);
        app.open_check(None);
        assert_eq!(app.agent.checks.routes.len(), 3);
        assert_eq!(before, app.agent.chat.get().settings());
        assert!(app.agent.checks.job.is_none());
    }
}

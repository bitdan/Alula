//! The phone may only select a build already offered by the desktop updater.
use std::cell::Cell;
use std::sync::Mutex;

use alula_remote::desktop::{Action, Status};

use super::Winc;
use crate::updates::{self, Delivery};
use crate::winc::UpdateState;

thread_local! {
    static PHONE_RESTART: Cell<bool> = const { Cell::new(false) };
}

impl Winc {
    fn update_blocked(&self) -> bool {
        let hub = self.shared.agents.borrow();
        hub.open()
            .any(|s| s.has_work() || !s.flow.waiting.is_empty())
            || hub.phone.transfers.as_ref().is_some_and(|transfers| {
                hub.phone
                    .devices
                    .iter()
                    .any(|d| transfers.unfinished(&d.id) > 0)
            })
            || self.windows.iter().any(|s| {
                s.app.asks_before_quit()
                    || s.app.closing_pending()
                    || s.app.review_comments().next().is_some()
            })
    }

    pub(in crate::winc) fn phone_restart_blocked(&self) -> bool {
        PHONE_RESTART.get() && self.update_blocked()
    }

    pub(in crate::winc) fn clear_phone_restart(&self) {
        PHONE_RESTART.set(false);
    }

    pub(super) fn phone_update(&mut self, action: Action) -> Status {
        let mut status = snapshot(&self.shared.update_state.borrow());
        if !status.target.is_empty() {
            status.notes = notes(&status.target);
        }
        if action.installs()
            && (self.quitting.is_some()
                || self.left_screen
                || PHONE_RESTART.get()
                || self.update_blocked())
        {
            status.state = "busy";
        } else if action.installs() && updates::delivery() != Some(Delivery::Install) {
            status.state = "manual";
        } else {
            match action {
                Action::Status => {}
                Action::Check if !matches!(status.state, "ready" | "downloading" | "off") => {
                    updates::check();
                    status.state = "checking";
                    status.target.clear();
                    status.notes.clear();
                }
                Action::Check => {}
                Action::Prepare(v) if matches_target(&status, &v) => {
                    if status.state == "found" {
                        updates::install_target(Some(&v));
                        status.state = "downloading";
                    }
                }
                Action::Restart(v) if status.state == "ready" && matches_target(&status, &v) => {
                    status.state = "busy";
                    if let Some(slot) = self
                        .windows
                        .iter_mut()
                        .find(|s| !s.app.is_settings_window())
                    {
                        slot.app.request_quit();
                        if slot.app.closing.quit_requested {
                            PHONE_RESTART.set(true);
                            updates::restart();
                            status.state = "restarting";
                        }
                    }
                }
                _ => status.state = "failed",
            }
        }
        status
    }
}

fn matches_target(status: &Status, target: &str) -> bool {
    !target.is_empty()
        && status.target == target
        && matches!(status.state, "found" | "downloading" | "ready")
}

fn snapshot(state: &UpdateState) -> Status {
    let (state, target, progress) = match state {
        UpdateState::Off => ("off", "", 0),
        UpdateState::Idle => ("idle", "", 0),
        UpdateState::Checking => ("checking", "", 0),
        UpdateState::Latest => ("latest", "", 0),
        UpdateState::Found(v) => ("found", v.as_str(), 0),
        UpdateState::Downloading(v, p) => ("downloading", v.as_str(), *p),
        UpdateState::Ready(v) => ("ready", v.as_str(), 100),
        UpdateState::Failed(_) | UpdateState::InstallFailed(_) => ("failed", "", 0),
    };
    Status {
        current: winc_version::product::BUILD_VERSION.to_owned(),
        target: target.to_owned(),
        state,
        progress,
        notes: String::new(),
    }
}

// Release pages currently contain installer instructions. Use the changes between
// the two build tags for the preview, never for selecting packages.
fn tag(version: &str) -> Option<String> {
    if version.split('.').count() != 4 || !version.split('.').all(|n| n.parse::<u32>().is_ok()) {
        return None;
    }
    let (base, build) = version.rsplit_once('.')?;
    Some(format!("alula-v{base}-{build}"))
}

fn changes(json: &winc_config::Json) -> String {
    let mut lines = Vec::new();
    for entry in json
        .get("commits")
        .and_then(winc_config::Json::as_array)
        .unwrap_or_default()
        .iter()
        .rev()
    {
        if let Some(subject) = entry
            .get("commit")
            .and_then(|c| c.get("message"))
            .and_then(winc_config::Json::as_str)
            .and_then(|m| m.lines().next())
            && !subject.starts_with("Merge ")
            && !subject.trim().is_empty()
        {
            lines.push(format!(
                "• {}",
                subject.chars().take(180).collect::<String>()
            ));
            if lines.len() == 8 {
                break;
            }
        }
    }
    lines.join("\n")
}

fn notes(version: &str) -> String {
    static CACHE: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
    let (Some(from), Some(to)) = (tag(winc_version::product::BUILD_VERSION), tag(version)) else {
        return String::new();
    };
    let Ok(mut cache) = CACHE.lock() else {
        return String::new();
    };
    if cache.0 != version {
        *cache = (version.to_owned(), String::new());
        let url = format!("https://api.github.com/repos/bitdan/Alula/compare/{from}...{to}");
        let version = version.to_owned();
        std::thread::spawn(move || {
            if let Ok(bytes) = crate::web::fetch_https(&url, 8, Some(4 << 20))
                && let Some(json) = winc_config::Json::parse(&String::from_utf8_lossy(&bytes))
                && let Ok(mut cached) = CACHE.lock()
                && cached.0 == version
            {
                cached.1 = changes(&json);
            }
        });
    }
    cache.1.clone()
}

#[test]
fn preview_uses_build_tags_and_first_lines() {
    assert_eq!(tag("1.2.3.4").as_deref(), Some("alula-v1.2.3-4"));
    assert_eq!(tag("1.2.3./foo"), None);
    let json = winc_config::Json::parse(r#"{"commits":[{"commit":{"message":"fix: time\nbody"}},{"commit":{"message":"Merge branch"}}]}"#).unwrap();
    assert_eq!(changes(&json), "• fix: time");
}

#[test]
fn only_confirmed_build_can_restart() {
    let ready = snapshot(&UpdateState::Ready("1.2.3.4".into()));
    assert!(matches_target(&ready, "1.2.3.4"));
    assert!(!matches_target(&ready, "1.2.3.5"));
    assert!(!matches_target(&snapshot(&UpdateState::Idle), ""));
}

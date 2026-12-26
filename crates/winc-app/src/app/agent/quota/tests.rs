use super::*;
use alula_agent::chat::{Backend, RateLimit};

fn limit(window: &str, used: f64, resets: u64, rejected: bool) -> RateLimit {
    RateLimit {
        window: window.into(),
        used: Some(used),
        resets: Some(resets),
        rejected,
    }
}

#[test]
fn the_status_bar_shows_the_chat_agents_quota() {
    let now = crate::app::agent::chat::saved_now();
    record(
        Backend::Claude,
        vec![
            limit("five_hour", 0.92, now + 3700, false),
            limit("seven_day", 0.16, now + 400_000, false),
        ],
    );
    let mut app = crate::app::snapshot::blank_app(false);
    app.config.agent_enabled = Some(true);
    app.agent.chat.get_mut().saved_loaded = true;
    app.show_agent_chat_tab();
    crate::app::snapshot::shoot_if_asked(&mut app, "agent-quota-status");
    assert!(latest(Backend::Claude).len() == 2);
}

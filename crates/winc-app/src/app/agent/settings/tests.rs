use super::*;
use alula_agent::chat::Backend;
use winc_config::Config;

#[test]
fn the_settings_come_from_the_config_alone() {
    let mut config = Config::default();
    let mut usual = AgentSettings::default();
    usual.image_days = alula_host::media::KEEP_DAYS;
    assert_eq!(AgentSettings::new(&config, None), usual);

    config.agent.codex_path = Some("  /opt/codex ".into());
    config.agent.claude_path = Some("  ".into());
    config.agent.phone = Some(true);
    config.git_worktree_root = Some("~/trees".into());
    let settings = AgentSettings::new(&config, Some("/home/me".into()));
    assert_eq!(settings.program(Backend::Codex), Some("/opt/codex".into()));
    assert_eq!(settings.program(Backend::Claude), None, "只有空白");
    assert_eq!(settings.worktree_root.as_deref(), Some("~/trees"));
    assert_eq!(settings.home, Some("/home/me".into()));
    assert_eq!(settings.phone_port(), None, "Agent 关着");

    config.agent_enabled = Some(true);
    let port = |config: &Config| AgentSettings::new(config, None).phone_port();
    assert_eq!(port(&config), Some(alula_remote::DEFAULT_PORT));
    config.agent.phone_port = Some(4000);
    assert_eq!(port(&config), Some(4000));
    let tailscale = |config: &Config| AgentSettings::new(config, None).phone_tailscale;
    assert_eq!(tailscale(&config), None);
    config.agent.phone_tailscale = Some("100.101.2.3".into());
    assert_eq!(tailscale(&config), "100.101.2.3".parse().ok());
    config.agent.phone = None;
    assert_eq!(port(&config), None);
}

use super::*;

#[test]
fn only_user_settings_can_select_agent_programs() {
    let path = Path::new("config.json");
    let json =
        r#"{"agent":{"claudePath":"one","codexPath":"two","antigravityPath":"launcher.cmd"}}"#;
    let (user, problems) = Config::parse_at(path, json, false);
    assert!(problems.is_empty());
    let user = user.unwrap();
    let (user, problems) = Config::parse(&user.to_json());
    assert!(problems.is_empty());
    assert_eq!(user.agent.claude_path.as_deref(), Some("one"));
    assert_eq!(user.agent.codex_path.as_deref(), Some("two"));
    assert_eq!(user.agent.antigravity_path.as_deref(), Some("launcher.cmd"));
    let (project, problems) = Config::parse_at(path, json, true);
    assert!(!problems.is_empty());
    let project = project.unwrap();
    assert_eq!(project.agent.claude_path, None);
    assert_eq!(project.agent.codex_path, None);
    assert_eq!(project.agent.antigravity_path, None);
}

#[test]
fn archive_days_accept_custom_intervals_and_reject_out_of_range() {
    for days in [-1, 0, 1, 13, 365, 366] {
        let (config, problems) =
            Config::parse(&format!(r#"{{"agent":{{"autoArchiveDays":{days}}}}}"#));
        let valid = (0..=365).contains(&days);
        assert_eq!(problems.is_empty(), valid);
        assert_eq!(config.agent.archive_days, valid.then_some(days as u16));
        assert_eq!(
            Config::parse(&config.to_json()).0.agent.archive_days,
            config.agent.archive_days
        );
    }
}

#[test]
fn a_project_cannot_open_the_computer_to_phones() {
    let path = Path::new("config.json");
    let json = r#"{"agent":{"phoneRemote":true,"phonePort":30000}}"#;
    let (user, problems) = Config::parse_at(path, json, false);
    assert!(problems.is_empty());
    let user = Config::parse(&user.unwrap().to_json()).0;
    assert_eq!(
        (user.agent.phone, user.agent.phone_port),
        (Some(true), Some(30000))
    );
    let (project, problems) = Config::parse_at(path, json, true);
    assert!(!problems.is_empty());
    let project = project.unwrap();
    assert_eq!(
        (project.agent.phone, project.agent.phone_port),
        (None, None)
    );
    for port in [0, 80, 65536] {
        let json = format!(r#"{{"agent":{{"phonePort":{port}}}}}"#);
        let (config, problems) = Config::parse(&json);
        assert!(!problems.is_empty());
        assert_eq!(config.agent.phone_port, None);
    }
}

#[test]
fn staying_in_the_tray_can_be_turned_off() {
    let (config, problems) = Config::parse(r#"{"agent":{"stayInTray":false}}"#);
    assert!(problems.is_empty());
    let config = Config::parse(&config.to_json()).0;
    assert_eq!(config.agent.tray, Some(false));
}

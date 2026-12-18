use super::*;

#[test]
fn only_user_settings_can_select_the_antigravity_program() {
    let path = Path::new("config.json");
    let json = r#"{"agent":{"antigravityPath":"launcher.cmd"}}"#;
    let (user, problems) = Config::parse_at(path, json, false);
    assert!(problems.is_empty());
    assert_eq!(
        user.unwrap().agent_antigravity_path.as_deref(),
        Some("launcher.cmd")
    );
    let (project, problems) = Config::parse_at(path, json, true);
    assert!(!problems.is_empty());
    assert_eq!(project.unwrap().agent_antigravity_path, None);
}

#[test]
fn archive_days_accept_custom_intervals_and_reject_out_of_range() {
    for days in [-1, 0, 1, 13, 365, 366] {
        let (config, problems) =
            Config::parse(&format!(r#"{{"agent":{{"autoArchiveDays":{days}}}}}"#));
        let valid = (0..=365).contains(&days);
        assert_eq!(problems.is_empty(), valid);
        assert_eq!(config.agent_archive_days, valid.then_some(days as u16));
        assert_eq!(
            Config::parse(&config.to_json()).0.agent_archive_days,
            config.agent_archive_days
        );
    }
}

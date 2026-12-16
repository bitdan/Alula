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

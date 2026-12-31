use super::*;

#[test]
fn agent_prewarm_round_trips() {
    for on in [true, false] {
        let json = format!(r#"{{"agent":{{"prewarm":{on}}}}}"#);
        let (config, problems) = Config::parse(&json);
        assert!(problems.is_empty());
        assert_eq!(config.agent.prewarm, Some(on));
        assert_eq!(Config::parse(&config.to_json()).0.agent.prewarm, Some(on));
    }
}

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
fn image_days_are_kept_and_reject_out_of_range() {
    for days in [-1, 0, 30, 90, 3650, 3651] {
        let json = format!(r#"{{"agent":{{"keepImageDays":{days}}}}}"#);
        let (config, problems) = Config::parse(&json);
        let valid = (0..=3650).contains(&days);
        assert_eq!(problems.is_empty(), valid);
        assert_eq!(config.agent.image_days, valid.then_some(days as u16));
        let again = Config::parse(&config.to_json()).0;
        assert_eq!(again.agent.image_days, config.agent.image_days);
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
fn only_an_address_tailscale_assigns_is_accepted() {
    let read = |json: &str, project| {
        let (config, problems) = Config::parse_at(Path::new("config.json"), json, project);
        (config.unwrap().agent.phone_tailscale, problems.is_empty())
    };
    let json = |text: &str| format!(r#"{{"agent":{{"phoneTailscaleAddress":"{text}"}}}}"#);
    for text in ["100.64.0.1", "100.127.255.254", "fd7a:115c:a1e0::1"] {
        assert_eq!(read(&json(text), false), (Some(text.to_owned()), true));
        assert_eq!(read(&json(text), true), (None, false), "项目不能改");
        let saved = Config::parse(&json(text)).0.to_json();
        assert_eq!(read(&saved, false).0.as_deref(), Some(text));
    }
    for text in ["", "192.168.1.2", "100.128.0.1", "100.87.75.20:27866", "pc"] {
        assert_eq!(read(&json(text), false), (None, false), "{text}");
    }
}

#[test]
fn staying_in_the_tray_can_be_turned_off() {
    let (config, problems) = Config::parse(r#"{"agent":{"stayInTray":false}}"#);
    assert!(problems.is_empty());
    let config = Config::parse(&config.to_json()).0;
    assert_eq!(config.agent.tray, Some(false));
}

#[test]
fn only_the_user_chooses_where_received_files_go() {
    let read = |json: &str, project| {
        let (config, problems) = Config::parse_at(Path::new("config.json"), json, project);
        (config.unwrap().agent.transfer_folder, problems.is_empty())
    };
    let json = r#"{"agent":{"transferFolder":"D:/inbox"}}"#;
    assert_eq!(read(json, false), (Some("D:/inbox".to_owned()), true));
    assert_eq!(read(json, true), (None, false));
    let saved = Config::parse(json).0.to_json();
    assert_eq!(read(&saved, false).0.as_deref(), Some("D:/inbox"));
}

#[test]
fn suggestion_requests_are_user_opt_in_only() {
    let json = r#"{"agent":{"promptSuggestions":true,"predictWithClaude":true}}"#;
    let (user, problems) = Config::parse(json);
    assert!(problems.is_empty());
    let agent = Config::parse(&user.to_json()).0.agent;
    assert_eq!((agent.suggestions, agent.predict), (Some(true), Some(true)));
    let (project, _) = Config::parse_at(Path::new("config.json"), json, true);
    let agent = project.unwrap().agent;
    assert_eq!((agent.suggestions, agent.predict), (None, None));
}

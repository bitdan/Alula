//! Agent 设置页的测试：分类、搜索、恢复默认、模块关闭后的选中项，以及定位到指定的设置项。

use super::*;
use winc_layout::AgentSetting as A;

#[test]
fn agent_settings_pages() {
    use Setting as S;
    use SettingsPage as P;
    let mut app = blank_app(false);
    app.window.settings_only = true;
    app.config.plugins_enabled = Some(true);
    app.config.git_enabled = Some(true);
    app.config.terminal_enabled = Some(true);
    app.config.remote_enabled = Some(true);
    app.config.agent_enabled = Some(false);
    app.open_settings();
    let pages = |app: &App| P::listed(app.settings_modules()).collect::<Vec<_>>();
    assert!(!pages(&app).contains(&P::Agent));
    app.settings_show_page(P::Modules);
    app.settings_toggle(S::Agent(A::Module));
    let visible = pages(&app);
    let index = |p| visible.iter().position(|&page| page == p).unwrap();
    assert!(index(P::Terminal) < index(P::Agent) && index(P::Agent) < index(P::Plugins));
    // 上游的模型服务设置不列出：Git 页没有 AI 的行，搜索也找不到。
    let listed = &app.settings.listed;
    let modules = app.settings_modules();
    let git_rows = P::Git.sections(listed);
    assert!(
        git_rows
            .iter()
            .flat_map(|section| &section.items)
            .all(|setting| !matches!(
                setting,
                S::AiBaseUrl
                    | S::AiApiKey
                    | S::AiProtocol
                    | S::AiModel
                    | S::AiReasoningEffort
                    | S::AiTimeout
                    | S::AiVerifyCertificate
                    | S::AiHeader(_)
                    | S::AddAiHeader
            ))
    );
    for query in ["API", "base URL", "model"] {
        assert!(
            S::found(query, listed, modules)
                .iter()
                .all(|setting| !matches!(
                    setting,
                    S::AiBaseUrl
                        | S::AiApiKey
                        | S::AiProtocol
                        | S::AiModel
                        | S::AiReasoningEffort
                        | S::AiTimeout
                        | S::AiVerifyCertificate
                        | S::AiHeader(_)
                        | S::AddAiHeader
                ))
        );
    }
    assert_eq!(S::Agent(A::Module).page(), P::Modules);
    shoot_if_asked(&mut app, "settings-modules");
    app.settings_show_page(P::Agent);
    shoot_if_asked(&mut app, "settings-agent");
    let listed = &app.settings.listed;
    let modules = app.settings_modules();
    for (setting, cn, en) in [
        (S::Agent(A::Prewarm), "预热 Agent", "Prewarm Agent"),
        (
            S::Agent(A::ScheduleZone),
            "定时任务时区",
            "Schedule time zone",
        ),
        (
            S::Agent(A::Archive),
            "自动归档闲置会话",
            "Auto-archive idle sessions",
        ),
        (
            S::Agent(A::Images),
            "对话图片保留时间",
            "Keep chat images for",
        ),
        (S::Agent(A::ClaudePath), "程序路径", "Claude"),
        (S::Agent(A::CodexPath), "程序路径", "Codex"),
        (S::Agent(A::AntigravityPath), "程序路径", "Antigravity"),
        (
            S::GitGenerateCommitMessage,
            "生成提交信息",
            "Generate Commit Messages",
        ),
        (S::AiCommitPrompt, "提交信息提示词", "Commit Message Prompt"),
    ] {
        assert_eq!(setting.page(), P::Agent);
        assert!(app.settings_layout().row(setting).is_some());
        assert_eq!(
            S::all(listed, modules)
                .iter()
                .filter(|&&s| s == setting)
                .count(),
            1
        );
        for query in [cn, en] {
            assert!(
                S::found(query, listed, modules).contains(&setting),
                "{query}"
            );
        }
    }
    let prewarm = S::Agent(A::Prewarm);
    app.settings_toggle(prewarm);
    assert_eq!(app.config.agent.prewarm, Some(false));
    assert_eq!(app.config.agent_enabled, Some(true));
    app.settings_reset(prewarm);
    assert_eq!(app.config.agent.prewarm, None);
    let mut config = app.config.clone();
    config.agent.archive_days = Some(30);
    config.git_generate_commit_message = Some(true);
    app.adopt_config(config);
    for setting in [S::Agent(A::Archive), S::GitGenerateCommitMessage] {
        assert!(app.settings.changed.contains(&setting));
        app.settings_reset(setting);
        assert!(!app.config.is_set(setting.key().unwrap()));
    }
    let mut config = app.config.clone();
    config.git_enabled = Some(false);
    app.settings.selected = S::AiCommitPrompt;
    app.adopt_config(config);
    assert_eq!(app.settings.selected, S::Agent(A::ScheduleZone));
    assert!(app.settings_layout().row(S::AiCommitPrompt).is_none());
    assert!(
        !S::found(
            "commit message",
            &app.settings.listed,
            app.settings_modules()
        )
        .contains(&S::GitGenerateCommitMessage)
    );
    let mut config = app.config.clone();
    config.agent_enabled = Some(false);
    app.adopt_config(config);
    assert_eq!(app.settings.selected.page(), P::Modules);
    assert!(!pages(&app).contains(&P::Agent));
}

/// 出错卡片的「打开设置」：指定设置项时窗口还没建好，有了大小以后那一项要在可见范围内。
#[test]
fn a_new_settings_window_shows_the_requested_setting() {
    let mut app = blank_app(false);
    app.config.agent_enabled = Some(true);
    app.window.settings_only = true;
    let renderer = offscreen(&app, (800.0, 560.0), SCALE);
    app.frame.renderer = None;
    app.layout = Default::default();
    app.open_settings_local(crate::winc::SettingsTarget::Setting(Setting::Agent(
        A::ClaudePath,
    )));

    app.frame.renderer = Some(renderer);
    app.relayout();
    app.settings_reveal_target();
    let layout = app.settings_layout();
    let row = layout.row(Setting::Agent(A::ClaudePath)).unwrap().row;
    assert!(
        row.y >= layout.body.y && row.bottom() <= layout.body.bottom(),
        "{row:?} {:?}",
        layout.body
    );
}

//! 设置浮层的测试：模态行为、键盘遍历、快捷键打开、分类列表的滚动、窗口位置的记录，以及开始页的
//! 首次设置。

// 格式化设置页的测试用 sh 脚本冒充格式化工具。
mod appearance;
mod plugins;
mod transfer;

use super::*;

#[cfg(windows)]
#[test]
fn standalone_settings_allows_native_resize_below_the_title_bar() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HTBOTTOM, HTCLIENT, HTRIGHT};
    let mut app = blank_app(false);
    app.window.settings_only = true;
    app.window.controls = true;
    app.open_settings();
    let hit = app.window_hit_test();
    assert_eq!(hit.hit(799.0, 300.0, 800.0, 600.0, false), HTRIGHT);
    assert_eq!(hit.hit(400.0, 599.0, 800.0, 600.0, false), HTBOTTOM);
    assert_eq!(hit.hit(400.0, 599.0, 800.0, 600.0, true), HTCLIENT);
}

#[test]
fn settings_window_header_clears_window_controls() {
    let mut app = blank_app(false);
    app.config.plugins_enabled = Some(true);
    app.window.settings_only = true;
    app.window.controls = true;
    app.frame.renderer = Some(offscreen(&app, (860.0, 620.0), SCALE));
    app.set_window_controls(WindowControls::default());
    app.relayout();
    app.open_settings();
    app.settings_show_page(SettingsPage::Keys);
    let keys = app.keys_layout().header;
    shoot_if_asked(&mut app, "settings-window-keys");
    app.settings_show_page(SettingsPage::Plugins);
    shoot_if_asked(&mut app, "settings-window-plugins");
    let layout = app.settings_layout();
    let tools = layout.row(Setting::InstallPlugin).unwrap();
    let search = winc_layout::plugin_search_rect(tools);
    assert_eq!(app.window_control_rects().count(), 3);
    let items = [keys.search, keys.record, search, tools.control];
    let end = app.layout.controls.x - 8.0;
    assert!(
        items.iter().all(|r| r.w > 0.0 && r.right() <= end),
        "{items:?}, end = {end}"
    );
    assert!(keys.search.y >= layout.header.y && keys.search.bottom() <= layout.header.bottom());
    app.set_window_controls(WindowControls {
        left: WindowControl::ALL.to_vec(),
        right: Vec::new(),
    });
    let left_search = app.settings_layout().search;
    assert!(left_search.y >= app.layout.controls_left.bottom());
    assert!(left_search.w > 120.0);
}

#[test]
fn remote_settings_page_shows_global_defaults_and_host_overrides() {
    let mut app = blank_app(false);
    app.config.remote_enabled = Some(true);
    app.config.remote_server_dir = Some("~/.local/share/winc-server".into());
    app.config
        .remote_env
        .insert("HTTP_PROXY".into(), "http://127.0.0.1:7890".into());
    app.window.settings_only = true;
    app.frame.renderer = Some(offscreen(&app, (860.0, 680.0), SCALE));
    app.relayout();
    app.open_settings();
    app.settings_show_page(SettingsPage::Remote);

    let layout = app.settings_layout();
    assert!(layout.row(Setting::RemoteServerDir).is_some());
    assert!(layout.row(Setting::AddRemoteEnv).is_some());
    assert!(layout.row(Setting::HostServerDir).is_none());
    shoot_if_asked(&mut app, "settings-remote-global");

    app.settings.listed.remote_host = Some("prod");
    let layout = app.settings_layout();
    assert!(layout.row(Setting::HostServerDir).is_some());
    assert!(layout.row(Setting::AddHostEnv).is_some());
    shoot_if_asked(&mut app, "settings-remote-with-host");
}

#[test]
fn palette_shortcuts_outline_toggle_and_open_global_config() {
    use winc_keymap::Action;

    let dir = search_folder("keymap-commands-preview");
    let config_path = dir.join("config.json");
    let mut app = app_with(&dir, false);
    app.store.config_path = Some(config_path.clone());
    app.frame.renderer = Some(offscreen(&app, (980.0, 660.0), SCALE));
    app.relayout();

    // 1. ShowOutline 两次触发切换大纲显示与隐藏。
    assert!(!app.panels.outline.open);
    app.run_action(Action::ShowOutline);
    assert!(app.panels.outline.open);
    app.run_action(Action::ShowOutline);
    assert!(!app.panels.outline.open);

    // 2. 命令面板 `>` 显示右侧快捷键配置按钮，点击直达对应命令的快捷键录制。
    app.open_palette();
    app.overlays.picker.input.set_text(">折叠所有目录");
    app.palette_refresh();
    draw(&mut app);
    shoot_if_asked(&mut app, "palette-shortcuts-light");
    let hit = app.overlays.picker.hits[0];
    let part = crate::app::PickerPart::ConfigureShortcut(hit);
    assert!(app.hits.picker_parts.iter().any(|(_, p)| *p == part));
    app.press_picker_part(part);
    assert!(app.settings.open);
    assert_eq!(app.settings.selected.page(), SettingsPage::Keys);
    assert_eq!(
        app.settings.key_edit.as_ref().map(|e| e.row),
        Some(winc_keymap::RowId::Action(Action::CollapseAllFolders))
    );
    shoot_if_asked(&mut app, "settings-keys-jump-light");

    // 3. 设置 → 通用 中的「全局配置文件」按钮一键写出并打开 config.json。
    app.settings_show_page(SettingsPage::General);
    app.settings.scroll = app.settings_layout().max_scroll();
    shoot_if_asked(&mut app, "settings-general-config-light");
    app.run_action(Action::OpenConfigFile);
    assert!(!app.settings.open);
    assert!(config_path.exists());
    assert_eq!(
        app.editor.active().and_then(|d| d.path.as_deref()),
        Some(config_path.as_path())
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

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
    app.settings_toggle(S::AgentModule);
    let visible = pages(&app);
    let index = |p| visible.iter().position(|&page| page == p).unwrap();
    assert!(index(P::Terminal) < index(P::Agent) && index(P::Agent) < index(P::Plugins));
    // 上游的 AI 页不列出，分类栏也不留位置。
    assert!(!visible.contains(&P::Ai));
    let layout = app.settings_layout();
    assert!(layout.pages.iter().all(|&(page, _)| page != P::Ai));
    assert_eq!(S::AgentModule.page(), P::Modules);
    shoot_if_asked(&mut app, "settings-modules");
    app.settings_show_page(P::Agent);
    shoot_if_asked(&mut app, "settings-agent");
    let listed = &app.settings.listed;
    let modules = app.settings_modules();
    for (setting, cn, en) in [
        (
            S::AgentArchive,
            "自动归档闲置会话",
            "Auto-archive idle sessions",
        ),
        (S::ClaudePath, "程序路径", "Claude"),
        (S::CodexPath, "程序路径", "Codex"),
        (S::AntigravityPath, "程序路径", "Antigravity"),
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
    let mut config = app.config.clone();
    config.agent_archive_days = Some(30);
    config.git_generate_commit_message = Some(true);
    app.adopt_config(config);
    for setting in [S::AgentArchive, S::GitGenerateCommitMessage] {
        assert!(app.settings.changed.contains(&setting));
        app.settings_reset(setting);
        assert!(!app.config.is_set(setting.key().unwrap()));
    }
    let mut config = app.config.clone();
    config.git_enabled = Some(false);
    app.settings.selected = S::AiCommitPrompt;
    app.adopt_config(config);
    assert_eq!(app.settings.selected, S::AgentArchive);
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
    app.open_settings_local(crate::winc::SettingsTarget::Setting(Setting::ClaudePath));

    app.frame.renderer = Some(renderer);
    app.relayout();
    app.settings_reveal_target();
    let layout = app.settings_layout();
    let row = layout.row(Setting::ClaudePath).unwrap().row;
    assert!(
        row.y >= layout.body.y && row.bottom() <= layout.body.bottom(),
        "{row:?} {:?}",
        layout.body
    );
}

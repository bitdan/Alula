//! Git 更改列表的跨平台显示模式测试，不依赖外部 Git 进程。

use super::*;
use winc_editor::git::{Change, Entry, Status};

/// 暂存区视图按暂存区和工作区分组；切换视图只改变分组，不改变仓库状态。
#[test]
fn staging_groups_partition_index_and_worktree_changes() {
    use crate::app::CommitGroup::{Changes, Conflicts, Staged, Untracked};

    let folder = sample_folder("git-staging-groups");
    let mut app = app_with(&folder, false);
    let root = app.editor.root().unwrap().to_path_buf();
    let status = Status {
        entries: [
            ("src/added.rs", Some(Change::Added), None),
            ("src/modified.rs", None, Some(Change::Modified)),
            (
                "src/partial.rs",
                Some(Change::Modified),
                Some(Change::Modified),
            ),
            ("src/untracked.rs", None, Some(Change::Untracked)),
            ("src/conflict.rs", None, Some(Change::Conflicted)),
        ]
        .into_iter()
        .map(|(path, staged, unstaged)| Entry {
            path: root.join(path),
            from: None,
            staged,
            unstaged,
            is_dir: false,
            is_submodule: false,
        })
        .collect(),
        ..Status::default()
    };
    app.git.root = Some(root);
    app.git.status = Some(status.clone());
    app.settings_toggle(Setting::GitStagingArea);

    let rows = app.commit_rows();
    assert_eq!(rows.group(Staged), [0, 2]);
    assert_eq!(rows.group(Changes), [1, 2, 3]);
    assert_eq!(rows.group(Conflicts), [4]);
    assert!(rows.group(Untracked).is_empty());

    // 显式切回勾选式会重新分组，但不能改动暂存区或工作区的状态。
    app.settings_toggle(Setting::GitStagingArea);
    let rows = app.commit_rows();
    assert!(rows.group(Staged).is_empty());
    assert_eq!(rows.group(Changes), [0, 1, 2]);
    assert_eq!(rows.group(Untracked), [3]);
    assert_eq!(app.git.status.as_ref(), Some(&status));

    std::fs::remove_dir_all(&folder).unwrap();
}

/// 提交信息由 Agent 生成：开关和提示词都在 Agent 页，Agent 模块关着时只提示，不启动 Agent。
#[test]
fn commit_messages_come_from_the_agent_and_are_set_up_on_the_agent_page() {
    use winc_layout::SettingsPage;

    for setting in [Setting::GitGenerateCommitMessage, Setting::AiCommitPrompt] {
        assert_eq!(setting.page(), SettingsPage::Agent);
    }
    let folder = sample_folder("git-generate-agent-off");
    let mut app = app_with(&folder, false);
    app.git.root = app.editor.root().map(Path::to_path_buf);
    use crate::app::NoticeAction::ShowSetting;
    app.config.git_enabled = Some(true);
    let notice = |app: &mut App, setting| {
        app.generate_commit_message();
        assert_eq!(
            app.notices.top().unwrap().action,
            Some(ShowSetting(setting))
        );
    };
    app.config.agent_enabled = Some(false);
    notice(&mut app, Setting::Agent(winc_layout::AgentSetting::Module));
    app.open_settings_local(crate::winc::SettingsTarget::Setting(
        Setting::GitGenerateCommitMessage,
    ));
    assert_eq!(
        app.settings.selected,
        Setting::Agent(winc_layout::AgentSetting::Module)
    );
    app.config.agent_enabled = Some(true);
    notice(&mut app, Setting::GitGenerateCommitMessage);
    app.config.git_generate_commit_message = Some(true);
    app.config.agent_enabled = Some(false);
    app.generate_commit_message();
    assert!(!app.git.commit.generating.running());
    assert!(app.agent_one_shot().is_none());
    app.config.agent_enabled = Some(true);
    assert!(app.agent_one_shot().is_some());

    app.open_settings_local(crate::winc::SettingsTarget::Setting(
        Setting::AiCommitPrompt,
    ));
    assert_eq!(app.settings.selected, Setting::AiCommitPrompt);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// 真的让本机的 Claude 写一次提交信息；需要装好 Git 和 Claude 并登录：
/// `cargo test -p winc-app generate_live -- --ignored --nocapture`。
#[test]
#[ignore = "需要本机装好并登录的 Claude"]
fn generate_live() {
    let folder = sample_folder("git-generate-live");
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .current_dir(&folder)
            .status();
        assert!(status.unwrap().success());
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "feat(base): 初始化示例项目"]);
    std::fs::write(
        folder.join("retry.rs"),
        "/// 失败时最多重试三次。\npub const RETRIES: u32 = 3;\n",
    )
    .unwrap();
    git(&["add", "."]);

    let mut app = app_with(&folder, false);
    app.config.git_generate_commit_message = Some(true);
    app.config.agent_enabled = Some(true);
    // 测试里的 `PATH` 默认是隔离的，这里要用本机的 Git。
    let vars = std::env::vars_os().collect();
    app.format.formatter = winc_editor::format::Formatter::with_vars(vars);
    app.settings_toggle(Setting::GitModule);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(50);
    assert!(
        app.git.status.is_some(),
        "没有读到仓库状态：{:?} {:?}",
        app.git.root,
        app.git.problem
    );
    app.run_action(winc_keymap::Action::ShowCommit);
    app.generate_commit_message();
    assert!(app.git.commit.generating.running() || !app.git.commit.message.text().is_empty());
    while app.git.commit.generating.running() && std::time::Instant::now() < deadline {
        app.poll_commit();
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let message = app.git.commit.message.text().to_owned();
    eprintln!("{message}");
    assert!(message.contains("重试"), "{message}");
    super::shoot_if_asked(&mut app, "commit-generated");
    let _ = std::fs::remove_dir_all(&folder);
}

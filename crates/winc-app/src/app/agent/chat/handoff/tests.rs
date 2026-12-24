//! 换 Agent 继续的异步一半：后台读完 Antigravity 的对话后，只有会话没被动过才写文件、才切。
#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：测试把会话目录指到临时目录里"
)]

use super::*;
use crate::app::App;
use crate::app::agent::chat::saved;
use crate::app::agent::hub::tests::opened;
use crate::winc::Winc;
use alula_agent::carry::Item;

/// 把 Claude、Codex 的会话目录指到临时目录（测试专用的覆盖，不改环境），不碰用户真实的
/// ~/.claude、~/.codex；释放时恢复。
pub(in crate::app::agent::chat) struct Homes {
    claude: tempfile::TempDir,
    codex: tempfile::TempDir,
}

impl Homes {
    pub fn new() -> Self {
        let homes = Self {
            claude: tempfile::tempdir().unwrap(),
            codex: tempfile::tempdir().unwrap(),
        };
        alula_agent::carry::use_homes_for_test(
            Some(homes.claude.path().to_path_buf()),
            Some(homes.codex.path().to_path_buf()),
        );
        homes
    }

    /// 临时的 Claude 目录里写出的会话文件数。
    pub fn written(&self) -> usize {
        std::fs::read_dir(self.claude.path().join("projects"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .flat_map(|e| std::fs::read_dir(e.path()).into_iter().flatten())
            .filter_map(Result::ok)
            .count()
    }
}

impl Drop for Homes {
    fn drop(&mut self) {
        alula_agent::carry::use_homes_for_test(None, None);
    }
}

/// 一段闲着的 Antigravity 会话，正在后台读，准备换到 Claude。窗口编号来自 `Winc`，
/// 结果只有送回同一个窗口才有效。
fn reading(dir: &std::path::Path) -> (Winc, crate::winc::WindowKey, PendingCarry) {
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir));
    saved::use_file_for_test(Some(dir.join("chat.json")));
    let chat = &mut winc.app(key).agent.chat;
    chat.backend = Backend::Antigravity;
    chat.session = Some("source".into());
    chat.dir = dir.to_path_buf();
    chat.push_for_test(EntryKind::User, "问过了");
    let pending = PendingCarry {
        chat: chat.id,
        dir: dir.to_path_buf(),
        cwd: dir.to_path_buf(),
        source: "source".into(),
        to: Backend::Claude,
        turns: chat.flow.turn(),
    };
    chat.carrying = Some(pending.clone());
    (winc, key, pending)
}

fn items() -> Vec<Item> {
    vec![
        Item::User {
            text: "问过了".into(),
            images: vec![],
        },
        Item::Assistant("答过了".into()),
    ]
}

/// 失败提示用的是既有的「没能换 Agent」文案。
fn failed_shown(app: &App, reason: &str) {
    let text = app.status_text().unwrap_or_default().into_owned();
    let expected = t!("agent-chat-carry-failed", error = reason).to_string();
    assert_eq!(text, expected);
}

#[test]
fn a_finished_read_switches_only_while_the_session_is_untouched() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    let chat = &winc.app(key).agent.chat;
    assert_eq!(chat.backend, Backend::Claude);
    assert!(chat.carrying.is_none());
    assert!(chat.session.as_deref().is_some_and(|id| id != "source"));
    assert!(
        chat.entries
            .last()
            .unwrap()
            .text
            .contains("claude --resume")
    );
    assert_eq!(homes.written(), 1, "新文件写在临时的 Claude 目录里");
    saved::use_file_for_test(None);
}

#[test]
fn a_read_that_finishes_after_a_change_writes_nothing_and_says_why() {
    let homes = Homes::new();
    for change in ["session", "question", "folder"] {
        let dir = tempfile::tempdir().unwrap();
        let (mut winc, key, pending) = reading(dir.path());
        let reason = match change {
            "session" => {
                let next = winc.app(key).agent.chat.fresh();
                winc.app(key).show_agent_session(next);
                t!("agent-chat-carry-stale-session")
            }
            "question" => {
                winc.app(key).agent.chat.flow.begin_turn();
                t!("agent-chat-carry-stale-asked")
            }
            _ => {
                winc.app(key).agent.chat.dir = dir.path().join("elsewhere");
                t!("agent-chat-carry-stale-folder")
            }
        };
        winc.app(key)
            .agent_carry_read(Some(key), pending.clone(), Ok(items()));
        // 没切、没写。
        assert!(
            winc.app(key)
                .agent
                .chat
                .session
                .as_deref()
                .is_none_or(|id| id == "source")
        );
        assert_eq!(homes.written(), 0, "{change}");
        failed_shown(winc.app(key), reason);
        saved::use_file_for_test(None);
    }
}

#[test]
fn a_read_that_finishes_after_parking_and_reopening_writes_nothing() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    let chat_id = pending.chat;
    // 停放再取回：读取标记随离开视野作废，菜单里立刻又能切换。
    let next = winc.app(key).agent.chat.fresh();
    winc.app(key).show_agent_session(next);
    assert!(winc.app(key).show_agent_task(chat_id));
    let chat = &winc.app(key).agent.chat;
    assert_eq!(chat.id, chat_id);
    assert!(chat.carrying.is_none(), "标记不能留在取回的会话上");
    assert!(
        chat.more_actions()
            .contains(&MoreAction::Carry(Backend::Claude))
    );
    // 迟到的结果：不写、不切，但要告诉用户。
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    assert_eq!(winc.app(key).agent.chat.backend, Backend::Antigravity);
    assert_eq!(homes.written(), 0);
    failed_shown(winc.app(key), t!("agent-chat-carry-stale-session"));
    saved::use_file_for_test(None);
}

#[test]
fn a_result_for_another_window_writes_nothing_and_says_why() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    // 另一个窗口收到了这份结果（原窗口关掉时事件会转交）：不写、不切。
    let other = winc.add_detached(opened(dir.path()));
    winc.app(other)
        .agent_carry_read(Some(key), pending.clone(), Ok(items()));
    assert_eq!(homes.written(), 0);
    failed_shown(winc.app(other), t!("agent-chat-carry-stale-session"));
    // 原窗口的标记还在，自己的结果照常生效。
    assert!(winc.app(key).agent.chat.carrying.is_some());
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    assert_eq!(winc.app(key).agent.chat.backend, Backend::Claude);
    assert_eq!(homes.written(), 1);
    saved::use_file_for_test(None);
}

#[test]
fn a_failed_read_leaves_the_source_usable_and_the_switch_retryable() {
    let homes = Homes::new();
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    winc.app(key)
        .agent_carry_read(Some(key), pending.clone(), Err("timed out".into()));
    let chat = &winc.app(key).agent.chat;
    assert_eq!(chat.backend, Backend::Antigravity);
    assert_eq!(chat.session.as_deref(), Some("source"));
    assert!(chat.carrying.is_none());
    // 菜单又提供切换。
    assert!(
        chat.more_actions()
            .contains(&MoreAction::Carry(Backend::Claude))
    );
    failed_shown(winc.app(key), "timed out");
    // 再读一次成功。
    let chat = &mut winc.app(key).agent.chat;
    chat.carrying = Some(pending.clone());
    winc.app(key)
        .agent_carry_read(Some(key), pending, Ok(items()));
    assert_eq!(winc.app(key).agent.chat.backend, Backend::Claude);
    assert_eq!(homes.written(), 1);
    saved::use_file_for_test(None);
}

/// 从 Antigravity 的模式 `before` 换到上次选了 `last` 的 Claude。
fn carried_from(
    before: Option<&str>,
    last: Option<&str>,
) -> (tempfile::TempDir, Winc, crate::winc::WindowKey) {
    let dir = tempfile::tempdir().unwrap();
    let (mut winc, key, pending) = reading(dir.path());
    let app = winc.app(key);
    app.load_agent_saved();
    app.agent.chat.backend = Backend::Antigravity;
    app.agent.chat.agent_mode = before.map(str::to_owned);
    app.agent.chat.options.current.mode = before.map(str::to_owned);
    let claude = app.agent.chat.settings.entry(Backend::Claude).or_default();
    claude.mode = last.map(str::to_owned);
    app.agent_carry_read(Some(key), pending, Ok(items()));
    assert_eq!(app.agent.chat.backend, Backend::Claude);
    (dir, winc, key)
}

fn said(app: &App, text: &str) -> bool {
    app.agent.chat.entries.iter().any(|e| e.text == text)
}

#[test]
fn switching_agents_never_widens_permissions_and_says_what_applies() {
    let _homes = Homes::new();
    for (before, last, now) in [
        (
            Some("default"),
            Some("bypassPermissions"),
            Some("acceptEdits"),
        ),
        (Some("plan"), Some("bypassPermissions"), Some("plan")),
        (Some("plan"), None, Some("plan")),
        // 不知道原来有多宽，或者是不认识的模式：按最严的算。
        (None, Some("default"), Some("plan")),
        (Some("someday"), Some("acceptEdits"), Some("plan")),
        // 上次选的更严就用更严的。
        (Some("default"), Some("default"), Some("default")),
        (Some("bypassPermissions"), Some("plan"), Some("plan")),
        (
            Some("bypassPermissions"),
            Some("bypassPermissions"),
            Some("bypassPermissions"),
        ),
        (Some("bypassPermissions"), None, None),
    ] {
        let (_dir, mut winc, key) = carried_from(before, last);
        let app = winc.app(key);
        assert_eq!(app.agent.chat.mode().as_deref(), now, "{before:?} {last:?}");
        let label = mode_label(now);
        let kept = t!(
            "agent-chat-carry-mode-kept",
            mode = label.as_str(),
            agent = "Claude",
            last = mode_label(last)
        );
        let stricter = t!(
            "agent-chat-carry-mode-stricter",
            mode = label.as_str(),
            agent = "Claude"
        );
        assert_eq!(said(app, &kept), now != last);
        let strict = now == last && now.is_some_and(|m| m != "bypassPermissions");
        assert_eq!(said(app, &stricter), strict, "{before:?} {last:?}");
        // 用户给 Claude 选的没变，新会话照旧用它。
        app.save_agent_choices();
        let saved = saved::Saved::load();
        let usual = saved.settings.iter().find(|(b, _)| *b == Backend::Claude);
        assert_eq!(usual.unwrap().1.mode.as_deref(), last);
        assert_eq!(app.agent.chat.fresh().mode().as_deref(), last);
        saved::use_file_for_test(None);
    }
}

#[test]
fn a_disconnected_full_auto_no_longer_counts_as_full_auto() {
    let mut chat = Session {
        backend: Backend::Antigravity,
        agent_mode: Some("bypassPermissions".into()),
        ..Session::default()
    };
    assert_eq!(chat.access(), Some(Access::Edits));
    chat.agent_mode = None;
    assert_eq!(chat.access(), None);
}

#[test]
fn codex_from_config_counts_as_wide_as_it_reported() {
    let mut chat = Session {
        backend: Backend::Codex,
        ..Session::default()
    };
    assert_eq!(chat.access(), None);
    chat.apply(alula_agent::chat::Event::ConfiguredAccess(
        Access::Workspace,
    ));
    assert_eq!(chat.access(), Some(Access::Workspace));
    chat.settings.entry(Backend::Codex).or_default().mode = Some("read-only".into());
    assert_eq!(chat.access(), Some(Access::Ask));
}

#[test]
fn the_tightened_mode_yields_to_the_user_and_stays_out_of_the_defaults() {
    use super::super::MenuKind;
    let _homes = Homes::new();
    let (_dir, mut winc, key) = carried_from(Some("default"), Some("bypassPermissions"));
    let app = winc.app(key);
    let usual = |app: &App| app.agent.chat.settings[&Backend::Claude].mode.clone();
    // 历史读回来以后才说一句，不会被顶到最上面。
    app.agent.chat.entries.clear();
    app.agent.chat.after_history = Some("现在的模式".into());
    app.agent.chat.flow.restore_history = true;
    let past = vec![alula_agent::chat::Past::User("问过了".into())];
    app.agent_chat_event(alula_agent::chat::Event::History(past));
    assert_eq!(app.agent.chat.entries.last().unwrap().text, "现在的模式");
    // Agent 自己换了模式（批准计划以后）：只记在这段会话上。
    app.agent_chat_event(alula_agent::chat::Event::ModeChanged("default".into()));
    assert_eq!(app.agent.chat.mode().as_deref(), Some("default"));
    assert_eq!(usual(app).as_deref(), Some("bypassPermissions"));
    // 分叉沿用收紧的模式，也不改用户平时的选择。
    app.agent.chat.session = Some("carried".into());
    let row = app.agent.chat.row(None);
    let id = row.id;
    app.fork_task(&row);
    assert_eq!(app.agent.chat.mode().as_deref(), Some("default"));
    assert_eq!(usual(app).as_deref(), Some("bypassPermissions"));
    assert!(app.show_agent_task(id));
    // 用户手动改：马上生效，并照常记成他的选择。
    app.apply_agent_menu(MenuKind::Mode, 2);
    assert_eq!(app.agent.chat.mode().as_deref(), Some("acceptEdits"));
    assert_eq!(usual(app).as_deref(), Some("acceptEdits"));
    saved::use_file_for_test(None);
}

/// 重启：用同一份记录另开一个窗口，还没续上任何会话。
fn restarted(dir: &std::path::Path) -> (Winc, crate::winc::WindowKey) {
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir));
    let app = winc.app(key);
    app.sync_agent_folder();
    app.load_agent_saved();
    app.refresh_agent_records();
    (winc, key)
}

#[test]
fn the_tightened_mode_survives_a_restart_until_the_user_changes_it() {
    use super::super::MenuKind;
    let _homes = Homes::new();
    let (dir, mut winc, key) = carried_from(Some("default"), Some("bypassPermissions"));
    let usual = |app: &App| app.agent.chat.settings[&Backend::Claude].mode.clone();
    // 换过来还没问过就关掉，也已经记下了。
    winc.app(key).save_agent_choices();
    let id = winc.app(key).agent.chat.session.clone().unwrap();
    let record = |id: &str| {
        let saved = saved::Saved::load();
        let found = saved.sessions.into_iter().find(|r| r.session == id);
        found.unwrap()
    };
    assert!(record(&id).own_mode);
    assert_eq!(record(&id).title, "问过了");
    drop(winc);

    // 打开面板时自动续上。
    let (mut winc, key) = restarted(dir.path());
    let app = winc.app(key);
    assert_eq!(app.agent.chat.mode().as_deref(), Some("bypassPermissions"));
    assert_eq!(app.take_restore().as_deref(), Some(id.as_str()));
    assert_eq!(app.agent.chat.mode().as_deref(), Some("acceptEdits"));
    assert_eq!(usual(app).as_deref(), Some("bypassPermissions"));
    assert_eq!(
        app.agent.chat.fresh().mode().as_deref(),
        Some("bypassPermissions"),
        "新会话照旧用平时选的"
    );

    // 从列表里点开。
    let (mut winc, key) = restarted(dir.path());
    let app = winc.app(key);
    app.open_agent_record(&record(&id));
    assert_eq!(app.agent.chat.mode().as_deref(), Some("acceptEdits"));
    // Agent 自己换了模式：还是只属于这段会话，也记下来。
    app.agent_chat_event(alula_agent::chat::Event::ModeChanged("default".into()));
    let changed = record(&id);
    assert!(changed.own_mode);
    assert_eq!(changed.settings.unwrap().mode.as_deref(), Some("default"));
    assert_eq!(usual(app).as_deref(), Some("bypassPermissions"));

    // 直接从记录分叉，也不放宽，不改平时的选择。
    let (mut winc, key) = restarted(dir.path());
    let app = winc.app(key);
    app.fork_record(&record(&id));
    assert_eq!(app.agent.chat.mode().as_deref(), Some("default"));
    assert_eq!(usual(app).as_deref(), Some("bypassPermissions"));

    // 用户手动改过以后不再收紧。
    let (mut winc, key) = restarted(dir.path());
    let app = winc.app(key);
    app.open_agent_record(&record(&id));
    app.apply_agent_menu(MenuKind::Mode, 3);
    assert!(!record(&id).own_mode);
    let chosen = usual(app);
    let (mut winc, key) = restarted(dir.path());
    let app = winc.app(key);
    app.open_agent_record(&record(&id));
    assert_eq!(app.agent.chat.mode(), chosen);
    saved::use_file_for_test(None);
}

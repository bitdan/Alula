//! 同一个目录的几段会话：同时回答互不影响、在会话列表里换来换去、重启后从记录续上。进程那条用
//! `hub::tests` 里假的 `claude`。

use crate::app::agent::chat::{Restore, Session};
use alula_agent::chat::Backend;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::app::agent::chat::EntryKind;
use crate::app::agent::chat::records::{Own, SessionCommand, SessionTarget};
use crate::app::agent::chat::saved::{remember, use_file_for_test};
use crate::app::agent::hub::tests::{opened, says, start_two_turns};
use crate::app::agent::tasks::Line;
use crate::app::input::context_menu::MenuCommand;
use crate::winc::Winc;
use winc_i18n::t;

fn lines(app: &mut App) -> Vec<Line> {
    app.refresh_agent_records();
    app.agent_session_lines()
}

fn title(line: &Line) -> Option<&str> {
    match line {
        Line::Live(live) => Some(&live.row.title),
        Line::Saved(saved) => Some(&saved.title),
        _ => None,
    }
}

/// 列表里各段会话的标题。
fn titles(app: &mut App) -> Vec<String> {
    (lines(app).iter())
        .filter_map(|l| title(l).map(str::to_owned))
        .collect()
}

/// 点列表里标题是 `name` 的那一段。
fn open(app: &mut App, name: &str) {
    let lines = lines(app);
    let line = lines.iter().find(|l| title(l) == Some(name)).unwrap();
    app.open_agent_line(line);
}

#[test]
fn two_sessions_in_one_folder_answer_side_by_side_and_keep_their_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let app = winc.app(a);
    start_two_turns(app, dir.path());
    let one = app.agent.chat.get().id;
    app.agent.view.input.set_text("草稿一");

    // 「＋」：第一段停放起来接着跑，第二段从空白开始。
    app.new_agent_session();
    let two = app.agent.chat.get().id;
    assert_ne!(one, two);
    assert!(app.agent.view.input.text().is_empty());
    assert!(app.agent.chat.get().entries.is_empty());
    start_two_turns(app, dir.path());
    app.agent.view.input.set_text("草稿二");
    assert_eq!(app.link.shared.agents.borrow().active(), 1, "第一段在后台");

    let start = Instant::now();
    loop {
        let busy = winc.app(a).agent.chat.get().active() || {
            let hub = winc.app(a).link.shared.agents.borrow();
            hub.in_dir(dir.path()).any(Session::active)
        };
        if !busy {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "没有答完");
        std::thread::sleep(Duration::from_millis(50));
        winc.agent_session_for_test(one);
        winc.agent_session_for_test(two);
    }

    // 列表里两段都在，正在看的是第二段；点第一段换过去，草稿跟着换。
    winc.settle_for_test();
    let app = winc.app(a);
    let lines = lines(app);
    let live: Vec<(u64, bool, bool)> = (lines.iter())
        .filter_map(|l| match l {
            Line::Live(l) => Some((l.row.id, l.current, l.away)),
            _ => None,
        })
        .collect();
    assert_eq!(live.len(), 2);
    assert!(live.contains(&(one, false, false)) && live.contains(&(two, true, false)));
    let first = (lines.iter())
        .find(|l| matches!(l, Line::Live(l) if l.row.id == one))
        .unwrap();
    app.open_agent_line(first);
    assert_eq!(app.agent.chat.get().id, one);
    assert_eq!(app.agent.view.input.text(), "草稿一");

    let talk = [
        (EntryKind::User, "问一"),
        (EntryKind::Agent, "one"),
        (EntryKind::User, "问二"),
        (EntryKind::Agent, "two"),
    ]
    .map(|(k, t)| (k, t.to_owned()));
    assert_eq!(says(&app.agent.chat.get()), talk, "两段互不影响");
    let parked = app.link.shared.agents.borrow_mut().take_id(two).unwrap();
    assert_eq!(says(&parked), talk);
    assert_eq!(parked.draft.as_ref().unwrap().0.text(), "草稿二");
    app.stop_agent_session();
}

#[test]
fn a_new_session_reuses_an_untouched_one_and_blank_ones_are_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    let first = app.agent.chat.get().id;
    app.new_agent_session();
    assert_eq!(app.agent.chat.get().id, first, "还什么都没做：就用它");
    assert_eq!(
        app.agent.chat.get().restore,
        Restore::Nothing,
        "也不再续上记录"
    );

    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "问过了");
    app.new_agent_session();
    let second = app.agent.chat.get().id;
    assert_ne!(second, first);
    // 空白的第二段换下来时不留。
    assert!(app.show_agent_task(first));
    assert_eq!(app.agent.chat.get().id, first);
    assert!(
        app.link
            .shared
            .agents
            .borrow_mut()
            .take_id(second)
            .is_none()
    );
}

#[test]
fn every_saved_session_of_the_folder_can_be_resumed_after_a_restart() {
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    // 上次退出前记下的三段：两段在这个目录。
    for (folder, backend, id, title) in [
        (dir.path(), Backend::Claude, "c1", "旧的"),
        (other.path(), Backend::Claude, "x", "别的目录"),
        (dir.path(), Backend::Codex, "x1", "新的"),
    ] {
        let mut session = Session {
            backend,
            dir: folder.to_path_buf(),
            session: Some(id.into()),
            ..Session::default()
        };
        session.push_for_test(EntryKind::User, title);
        remember(&session, None);
    }

    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let app = winc.app(a);
    app.sync_agent_folder();
    // 窗口刚打开时续上最近一段（Agent 是选的那个时）。
    assert_eq!(app.agent.chat.get().restore, Restore::Latest);
    assert_eq!(
        app.latest_agent_record().map(|r| r.session).as_deref(),
        Some("c1")
    );
    assert_eq!(titles(app), ["新的", "旧的"], "最近用过的在前");
    let folded = lines(app);
    assert!(
        matches!(
            folded.last(),
            Some(Line::Project {
                open: false,
                count: 1,
                ..
            })
        ),
        "别的项目收着"
    );

    // 选 Codex 那段：另开一段，Agent 换成 Codex，启动时续上它。
    open(app, "新的");
    let chat = app.agent.chat.get();
    assert_eq!(chat.backend, Backend::Codex);
    assert_eq!(chat.record_id(), Some("x1"));
    assert_eq!(chat.title().as_deref(), Some("新的"));
    assert!(Path::new(&chat.dir) == app.agent_cwd());
    drop(chat);
    let current =
        (lines(app).iter()).any(|l| matches!(l, Line::Saved(s) if s.current && s.title == "新的"));
    assert!(current, "对话还没读回来时也看得出选的是它");

    // 对话读回来以后它算开着的，不列两遍。
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "新的");
    winc.settle_for_test();
    assert_eq!(titles(winc.app(a)), ["新的", "旧的"]);
    use_file_for_test(None);
}

fn record(dir: &Path, backend: Backend, id: &str, title: &str) {
    let mut session = Session {
        backend,
        dir: dir.to_path_buf(),
        session: Some(id.into()),
        ..Session::default()
    };
    session.push_for_test(EntryKind::User, title);
    remember(&session, None);
}

#[test]
fn searching_finds_sessions_of_every_project_and_agent() {
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    record(other.path(), Backend::Codex, "o", "别处的登录问题");
    record(dir.path(), Backend::Claude, "a", "修复登录超时");
    record(dir.path(), Backend::Codex, "b", "README 末尾加一行");
    record(dir.path(), Backend::Antigravity, "c", "Fix the build");
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let app = winc.app(a);
    app.sync_agent_folder();
    app.agent.chat.get_mut().saved_loaded = true;
    app.agent.chat.get_mut().restore = Restore::Nothing;
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "现在这段");
    winc.settle_for_test();
    let app = winc.app(a);
    let all = [
        "现在这段",
        "Fix the build",
        "README 末尾加一行",
        "修复登录超时",
    ];
    assert_eq!(titles(app), all);

    // 搜索时别的项目不用展开，键盘停在找到的第一段上。
    let found = ["修复登录超时", "别处的登录问题"];
    app.agent.tasks.search.set_text("登录");
    app.session_search_changed();
    assert_eq!(titles(app), found);
    let rows = lines(app);
    assert_eq!(
        app.agent.tasks.cursor,
        rows.iter().find(|row| row.is_session()).unwrap().key()
    );

    // 别的项目的交给那个目录的窗口。
    open(app, found[1]);
    winc.settle_for_test();
    assert!(
        winc.app(a).agent.chat.get().record_id().is_none(),
        "本窗口不动"
    );
    let b = winc.add_detached(opened(other.path()));
    winc.settle_for_test();
    let chat = winc.app(b).agent.chat.get();
    assert_eq!(chat.backend, Backend::Codex);
    assert_eq!(chat.title().as_deref(), Some("别处的登录问题"));
    use_file_for_test(None);
}

#[test]
fn cli_lists_what_the_agent_kept_itself_without_repeating() {
    use alula_agent::chat::SessionInfo;
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let dir = tempfile::tempdir().unwrap();
    record(dir.path(), Backend::Codex, "a", "聊过的");
    let mut app = opened(dir.path());
    app.sync_agent_folder();
    super::super::saved::edit(Backend::Codex, "a", |r| r.archived = true);
    app.open_cli_sessions();
    let rows = lines(&mut app);
    assert!(matches!(rows[..2], [Line::Back(_), Line::Hint(_)]));
    assert_eq!(
        rows.iter()
            .filter(|l| matches!(l, Line::Agent { .. }))
            .count(),
        Backend::ALL.len()
    );
    let own = |app: &App| app.agent.tasks.records.own(Backend::Codex).cloned();
    assert_eq!(own(&app), Some(Own::Loading));
    let info = |id: &str, title: &str| SessionInfo {
        id: id.into(),
        title: title.into(),
        updated: 5,
    };
    let list = vec![info("a", "聊过的"), info("z", "命令行里聊的")];
    // 别的目录的结果不要。
    app.agent_sessions_listed(Backend::Codex, Path::new("nowhere"), Ok(list.clone()));
    assert_eq!(own(&app), Some(Own::Loading));
    let cwd = app.agent_cwd();
    app.agent_sessions_listed(Backend::Codex, &cwd, Ok(list));
    assert_eq!(titles(&mut app), ["命令行里聊的"]);
    app.agent.tasks.search.set_text("nothing");
    assert!(titles(&mut app).is_empty());
    assert!(
        lines(&mut app)
            .iter()
            .any(|l| matches!(l, Line::Agent { backend: Backend::Codex, note } if note.is_empty()))
    );
    app.agent.tasks.search.set_text("");
    open(&mut app, "命令行里聊的");
    assert_eq!(app.agent.chat.get().record_id(), Some("z"));
    assert_eq!(titles(&mut app), ["命令行里聊的"]);
    use_file_for_test(None);
}

#[test]
fn a_row_can_be_renamed_and_taken_off_the_list() {
    let state = tempfile::tempdir().unwrap();
    use_file_for_test(Some(state.path().join("agent-chat.json")));
    let dir = tempfile::tempdir().unwrap();
    record(dir.path(), Backend::Codex, "a", "第一段");
    record(dir.path(), Backend::Claude, "b", "第二段");
    let mut winc = Winc::new(None, None);
    let a = winc.add_detached(opened(dir.path()));
    let app = winc.app(a);
    app.sync_agent_folder();
    app.rename_agent_record(Backend::Codex, "a", " 修登录 \n");
    assert_eq!(titles(app), ["第二段", "修登录"]);

    let target = SessionTarget {
        backend: Backend::Claude,
        session: "b".into(),
    };
    let remove = MenuCommand::AgentSession(SessionCommand::Delete);
    app.run_agent_session_menu(remove, target);
    app.press_alert_for_test(t!("agent-session-menu-remove"));
    assert_eq!(titles(app), ["修登录"]);

    // 停放着、闲着的也能移除，记录一起删掉。
    app.agent.chat.get_mut().restore = Restore::Nothing;
    app.agent.chat.get_mut().session = Some("live".into());
    app.agent
        .chat
        .get_mut()
        .push_for_test(EntryKind::User, "停放的");
    remember(&app.agent.chat.get(), None);
    let id = app.agent.chat.get().id;
    app.new_agent_session();
    winc.settle_for_test();
    let app = winc.app(a);
    assert_eq!(titles(app), ["停放的", "修登录"]);
    let forget = MenuCommand::AgentTask(crate::app::agent::tasks::TaskCommand::Delete);
    app.run_agent_task_menu(forget, id);
    app.press_alert_for_test(t!("agent-session-menu-remove"));
    winc.settle_for_test();
    assert_eq!(titles(winc.app(a)), ["修登录"]);
    use_file_for_test(None);
}

#[test]
fn chosen_session_shows_its_saved_title_before_history_arrives() {
    let dir = tempfile::tempdir().unwrap();
    use_file_for_test(Some(dir.path().join("chat.json")));
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir.path()));
    winc.app(key).sync_agent_folder();
    for (id, name) in [("a", None), ("b", Some("我的名字"))] {
        record(dir.path(), Backend::Claude, id, "第一个问题");
        let app = winc.app(key);
        if let Some(name) = name {
            app.rename_agent_record(Backend::Claude, id, name);
        }
        let expected = name.unwrap_or("第一个问题");
        open(app, expected);
        assert!(app.agent.chat.get().entries.is_empty());
        assert_eq!(app.agent.chat.get().restore, Restore::Id(id.into()));
        winc.settle_for_test();
        let rows = lines(winc.app(key));
        let row = rows
            .iter()
            .find_map(|line| match line {
                Line::Live(live) if live.current => Some(&live.row),
                _ => None,
            })
            .unwrap();
        assert_eq!(row.session.as_deref(), Some(id));
        assert_eq!(row.title, expected);
    }
    use_file_for_test(None);
}

#[test]
fn program_fields_trim_clear_and_reset_without_starting_an_agent() {
    use winc_layout::{AgentSetting, Setting};
    let mut app = crate::app::snapshot::blank_app(false);
    app.config.agent_enabled = Some(true);
    app.open_settings();
    for (setting, backend) in [
        (Setting::Agent(AgentSetting::ClaudePath), Backend::Claude),
        (Setting::Agent(AgentSetting::CodexPath), Backend::Codex),
        (
            Setting::Agent(AgentSetting::AntigravityPath),
            Backend::Antigravity,
        ),
    ] {
        let key = setting.key().unwrap();
        let enter = |app: &mut App, text| {
            app.settings_start_editing(setting);
            app.settings.editing.as_mut().unwrap().1.set_text(text);
            app.settings_commit_field();
        };
        enter(&mut app, "  C:/My Tools/agent.exe  ");
        assert_eq!(
            app.agent_program(backend).as_deref(),
            Some(Path::new("C:/My Tools/agent.exe"))
        );
        assert!(app.settings.changed.contains(&setting));
        enter(&mut app, "   ");
        assert!(!app.config.is_set(key));
        assert_eq!(app.agent_program(backend), None);
        enter(&mut app, "launcher");
        app.settings_reset(setting);
        assert!(!app.config.is_set(key));
        assert_eq!(app.agent_program(backend), None);
    }
}

#[test]
fn the_panel_takes_over_what_a_phone_opened_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut winc = Winc::new(None, None);
    let key = winc.add_detached(opened(dir.path()));
    let app = winc.app(key);
    app.sync_agent_folder();
    let own = app.agent.chat.get().id;
    let park = |app: &App, backend: Backend| {
        let mut session = app.agent.chat.get().fresh();
        session.backend = backend;
        session.dir = dir.path().to_path_buf();
        session.restore = Restore::Id("opened".to_owned());
        let id = session.id;
        app.link.shared.agents.borrow_mut().hold(session);
        id
    };
    // 别的 Agent 的不接，写到一半的不换掉。
    park(app, Backend::Codex);
    app.agent.chat.get_mut().backend = Backend::Claude;
    app.take_opened_by_phone();
    assert_eq!(app.agent.chat.get().id, own);
    let phone = park(app, Backend::Claude);
    app.agent.view.input.set_text("写到一半");
    app.take_opened_by_phone();
    assert_eq!(app.agent.chat.get().id, own);

    app.agent.view.input.set_text("");
    app.take_opened_by_phone();
    assert_eq!(app.agent.chat.get().id, phone);
    assert_eq!(app.link.shared.agents.borrow().parked().count(), 1);
}

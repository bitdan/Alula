//! 聊天面板记下来的东西，重启 Winc 后还在：选的 Agent、各 Agent 的设置（权限模式、模型、思考
//! 强度），以及各目录的会话（哪个 Agent、会话编号、标题、最后什么时候用过）。
//!
//! 存在状态文件 `state.json` 旁边的 `agent-chat.json`（本机的路径，不随账户漫游）。读不出来就当
//! 没有：用 Agent 自己的默认。
//!
//! 会话的记录：一个目录可以有几段，都列在侧栏的「会话」视图里，点了续上。打开一个目录、又没有
//! 停放着的会话时，自动续上这个目录最近的一段（Agent 是现在选的那个时）。对话内容不另存，续上时
//! 由 Agent 从它自己的会话文件里读。
//!
//! 旧版每个目录只记一段（`last`），读进来时转成记录；写的时候只写新的格式。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use winc_agent::chat::{Backend, Settings};
use winc_config::Json;

use super::Session;
use crate::app::App;
use crate::app::agent::tasks::TaskInfo;

/// 现在写的格式。读到更新的版本时只读不写，免得旧版 Winc 把它覆盖成自己的格式。
const VERSION: u64 = 2;

/// 最多记这么多段会话，多了删最旧的。
const LIMIT: usize = 200;

#[cfg(test)]
thread_local! {
    /// 测试里存放的文件；没设时不读不写，免得碰到真的记录。
    static TEST_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// 本进程改过几次记录。
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// 记录改过几次：没变时不用重新读。
pub(super) fn version() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// 存放的文件。
#[cfg(not(test))]
fn file() -> Option<PathBuf> {
    let state = winc_config::state_path()?;
    Some(state.parent()?.join("agent-chat.json"))
}

#[cfg(test)]
fn file() -> Option<PathBuf> {
    TEST_FILE.with(|f| f.borrow().clone())
}

/// 测试里把记录放到 `path`（`None` 时不读不写）。
#[cfg(test)]
pub(crate) fn use_file_for_test(path: Option<PathBuf>) {
    TEST_FILE.with(|f| *f.borrow_mut() = path);
    CHANGES.fetch_add(1, Ordering::Relaxed);
}

fn key(backend: Backend) -> &'static str {
    backend.key()
}

fn backend_of(key: &str) -> Option<Backend> {
    Backend::ALL.into_iter().find(|b| self::key(*b) == key)
}

/// 一段会话的记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    /// 会话的目录（作为键的写法，见 [`dir_key`]）。
    pub dir: String,
    pub backend: Backend,
    /// Agent 的会话编号。
    pub session: String,
    /// 标题：第一个问题的第一行；不知道时为空。
    pub title: String,
    /// 用户起的名字。
    pub name: Option<String>,
    /// 最后用过的时刻（Unix 秒）；旧格式转来的为 0。
    pub updated: u64,
    /// 工作树任务：仓库、分支、基准（见 `tasks::new`）。
    pub task: Option<TaskInfo>,
}

/// 记下来的全部内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    /// 选的 Agent。
    pub backend: Option<Backend>,
    /// 各 Agent 的设置。
    pub settings: Vec<(Backend, Settings)>,
    /// 各目录的会话，最近用过的在前。
    pub sessions: Vec<Record>,
    /// 文件是更新的版本写的：不写回去。
    pub newer: bool,
}

impl Saved {
    fn to_json(&self) -> Json {
        let text = |s: &str| Json::String(s.to_owned());
        let opt = |s: &Option<String>| s.as_deref().map_or(Json::Null, text);
        let settings = (self.settings.iter())
            .map(|(b, s)| {
                let value = Json::object([
                    ("mode", opt(&s.mode)),
                    ("model", opt(&s.model)),
                    ("effort", opt(&s.effort)),
                ]);
                (key(*b).to_owned(), value)
            })
            .collect::<Vec<_>>();
        let sessions = (self.sessions.iter())
            .map(|r| {
                let task = r.task.as_ref().map_or(Json::Null, |t| {
                    Json::object([
                        ("repo", text(&dir_key(&t.repo))),
                        ("branch", text(&t.branch)),
                        ("base", text(&t.base)),
                    ])
                });
                Json::object([
                    ("dir", text(&r.dir)),
                    ("backend", text(key(r.backend))),
                    ("session", text(&r.session)),
                    ("title", text(&r.title)),
                    ("name", opt(&r.name)),
                    ("updated", Json::Number(r.updated as f64)),
                    ("task", task),
                ])
            })
            .collect();
        Json::object([
            ("version", Json::Number(VERSION as f64)),
            ("backend", self.backend.map_or(Json::Null, |b| text(key(b)))),
            ("settings", Json::object(settings)),
            ("sessions", Json::Array(sessions)),
        ])
    }

    fn from_json(json: &Json) -> Self {
        let text = |j: &Json, k: &str| j.get(k).and_then(Json::as_str).map(str::to_owned);
        let list = |k: &str| json.get(k).and_then(Json::as_array).unwrap_or(&[]);
        let backend = text(json, "backend").and_then(|k| backend_of(&k));
        let settings = (Backend::ALL.into_iter())
            .filter_map(|b| {
                let s = json.get("settings")?.get(key(b))?;
                let settings = Settings {
                    mode: text(s, "mode"),
                    model: text(s, "model"),
                    effort: text(s, "effort"),
                };
                Some((b, settings))
            })
            .collect();
        let record = |r: &Json| {
            Some(Record {
                dir: text(r, "dir")?,
                backend: backend_of(&text(r, "backend")?)?,
                session: text(r, "session")?,
                title: text(r, "title").unwrap_or_default(),
                name: text(r, "name").filter(|n| !n.trim().is_empty()),
                updated: r.get("updated").and_then(Json::as_number).unwrap_or(0.0) as u64,
                task: r.get("task").and_then(|t| {
                    Some(TaskInfo {
                        repo: PathBuf::from(text(t, "repo")?),
                        branch: text(t, "branch")?,
                        base: text(t, "base").unwrap_or_default(),
                    })
                }),
            })
        };
        let mut sessions: Vec<Record> = list("sessions").iter().filter_map(record).collect();
        // 旧格式：每个目录一段，没有标题和时刻。
        if json.get("sessions").is_none() {
            sessions = list("last").iter().filter_map(record).collect();
        }
        let version = json.get("version").and_then(Json::as_number).unwrap_or(1.0);
        Saved {
            backend,
            settings,
            sessions,
            newer: version > VERSION as f64,
        }
    }

    /// 读出记下来的；没有或读不出来时为空。
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：状态文件在本机的用户目录里"
    )]
    pub(crate) fn load() -> Self {
        (file().and_then(|f| std::fs::read_to_string(f).ok()))
            .and_then(|text| Json::parse(&text))
            .map(|json| Self::from_json(&json))
            .unwrap_or_default()
    }

    /// 写下来；写不进去、或文件是更新的版本写的就算了。
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：状态文件在本机的用户目录里"
    )]
    fn store(&self) {
        let Some(path) = file().filter(|_| !self.newer) else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, self.to_json().compact());
        CHANGES.fetch_add(1, Ordering::Relaxed);
    }

    /// 目录 `dir` 的会话，最近用过的在前。
    pub(crate) fn sessions_in<'a>(&'a self, dir: &'a str) -> impl Iterator<Item = &'a Record> {
        self.sessions.iter().filter(move |r| r.dir == dir)
    }

    /// 记下 `record`，放到最前；它接替了会话 `replaces` 时一起去掉那一条。标题空着、不知道是
    /// 哪个工作树任务时沿用原来的。
    fn put(&mut self, mut record: Record, replaces: Option<&str>) {
        let same = |r: &Record, id: &str| r.backend == record.backend && r.session == id;
        let old = (self.sessions.iter())
            .position(|r| same(r, &record.session) || replaces.is_some_and(|id| same(r, id)));
        if let Some(old) = old.map(|at| self.sessions.remove(at)) {
            if record.title.is_empty() {
                record.title = old.title;
            }
            // 续上的工作树任务不带着 `task`。
            if record.task.is_none() && record.dir == old.dir {
                record.task = old.task;
            }
        }
        self.sessions
            .retain(|r| !(same(r, &record.session) || replaces.is_some_and(|id| same(r, id))));
        self.sessions.insert(0, record);
        // 超出时删最旧的普通会话；工作树任务的不自动删。
        while self.sessions.len() > LIMIT {
            match self.sessions.iter().rposition(|r| r.task.is_none()) {
                Some(at) => self.sessions.remove(at),
                None => break,
            };
        }
    }

    /// 忘掉 `backend` 的会话 `id`。
    fn drop_session(&mut self, backend: Backend, id: &str) {
        self.sessions
            .retain(|r| !(r.backend == backend && r.session == id));
    }
}

/// 记下会话 `session`（它有 Agent 的会话编号时）；它接替了 Agent 的会话 `replaces` 时换掉那一条。
pub(crate) fn remember(session: &Session, replaces: Option<&str>) {
    let Some(id) = session.session.clone() else {
        return;
    };
    let mut saved = Saved::load();
    let record = Record {
        dir: dir_key(&session.dir),
        backend: session.backend,
        session: id,
        title: session
            .agent_title
            .clone()
            .or_else(|| session.first_question())
            .unwrap_or_default(),
        name: session.name.clone(),
        updated: now(),
        task: session.task.clone(),
    };
    saved.put(record, replaces);
    saved.store();
}

/// 忘掉 `backend` 的会话 `id`（续不上了）。
pub(crate) fn forget(backend: Backend, id: &str) {
    let mut saved = Saved::load();
    saved.drop_session(backend, id);
    saved.store();
}

/// `backend` 的会话 `id` 改名（`None` 是去掉名字），次序和时刻不变。
pub(super) fn rename(backend: Backend, id: &str, name: Option<String>) {
    let mut saved = Saved::load();
    let record = (saved.sessions.iter_mut()).find(|r| r.backend == backend && r.session == id);
    if let Some(record) = record {
        record.name = name;
        saved.store();
    }
}

/// 记录里 `backend` 的会话 `id` 的名字。
pub(in crate::app::agent) fn saved_name(backend: Backend, id: &str) -> Option<String> {
    let saved = Saved::load();
    (saved.sessions.into_iter())
        .find(|r| r.backend == backend && r.session == id)
        .and_then(|r| r.name)
}

/// 现在的 Unix 秒。
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Session {
    /// 用记下来的选择：Agent 和各 Agent 的设置。
    pub(super) fn apply_saved(&mut self, saved: &Saved) {
        if let Some(backend) = saved.backend {
            self.backend = backend;
        }
        for (backend, settings) in &saved.settings {
            self.settings.insert(*backend, settings.clone());
        }
    }

    /// 现在的选择，连同各会话的记录（从 `saved` 来）。
    fn to_saved(&self, saved: Saved) -> Saved {
        let mut settings: Vec<(Backend, Settings)> = (self.settings.iter())
            .map(|(b, s)| (*b, s.clone()))
            .collect();
        settings.sort_by_key(|(b, _)| key(*b));
        Saved {
            backend: Some(self.backend),
            settings,
            ..saved
        }
    }
}

impl App {
    /// 第一次打开面板时读出记下来的选择。
    pub(in crate::app::agent) fn load_agent_saved(&mut self) {
        if self.agent.chat.saved_loaded {
            return;
        }
        self.agent.chat.saved_loaded = true;
        let saved = Saved::load();
        self.agent.chat.apply_saved(&saved);
    }

    /// 选择变了：写下来。
    pub(super) fn save_agent_choices(&self) {
        let chat = &self.agent.chat;
        if !chat.saved_loaded || chat.side {
            return;
        }
        chat.to_saved(Saved::load()).store();
    }

    /// 这个目录最近的一段会话，Agent 是现在选的那个、又没有正开着时。
    pub(super) fn latest_agent_record(&self) -> Option<String> {
        let saved = Saved::load();
        let dir = dir_key(&self.agent_cwd());
        let backend = self.agent.chat.backend;
        let hub = self.link.shared.agents.borrow();
        (saved.sessions_in(&dir))
            .filter(|r| r.backend == backend && !hub.has_agent_session(backend, &r.session))
            .map(|r| r.session.clone())
            .next()
    }
}

/// 目录作为键的写法。
pub(crate) fn dir_key(dir: &Path) -> String {
    dir.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(dir: &str, session: &str, title: &str) -> Record {
        Record {
            dir: dir.into(),
            backend: Backend::Claude,
            session: session.into(),
            title: title.into(),
            name: None,
            updated: 7,
            task: None,
        }
    }

    #[test]
    fn saved_choices_and_sessions_round_trip_with_the_latest_first() {
        let mut saved = Saved {
            backend: Some(Backend::Codex),
            settings: vec![(
                Backend::Claude,
                Settings {
                    mode: Some("plan".into()),
                    model: None,
                    effort: Some("high".into()),
                },
            )],
            ..Saved::default()
        };
        saved.put(record("F:/a", "1", "一"), None);
        saved.put(record("F:/b", "2", "二"), None);
        saved.put(record("F:/a", "3", "三"), None);
        // 再用一次：挪到最前，标题空着时沿用原来的。
        saved.put(record("F:/a", "1", ""), None);
        let ids = |s: &Saved, dir: &str| -> Vec<String> {
            s.sessions_in(dir).map(|r| r.session.clone()).collect()
        };
        assert_eq!(ids(&saved, "F:/a"), ["1", "3"]);
        assert_eq!(saved.sessions[0].title, "一");
        assert_eq!(Saved::from_json(&saved.to_json()), saved);

        // Agent 换了会话编号：接替原来那条，不留两条。
        saved.put(record("F:/a", "4", ""), Some("3"));
        assert_eq!(ids(&saved, "F:/a"), ["4", "1"]);
        assert_eq!(saved.sessions[0].title, "三");
        saved.drop_session(Backend::Claude, "1");
        assert_eq!(ids(&saved, "F:/a"), ["4"]);
    }

    #[test]
    fn the_old_one_session_per_folder_format_is_migrated() {
        let old = r#"{"backend":"claude","settings":{},"last":[
            {"dir":"F:/a","backend":"codex","session":"x"},
            {"dir":"F:/b","backend":"claude","session":"y"}]}"#;
        let saved = Saved::from_json(&Json::parse(old).unwrap());
        assert_eq!(saved.sessions.len(), 2);
        assert_eq!(saved.sessions[0].backend, Backend::Codex);
        assert_eq!(saved.sessions[1].session, "y");
        assert!(!saved.newer);
        // 写回去是新格式，读回来不变。
        let json = saved.to_json();
        assert!(json.get("last").is_none());
        assert_eq!(Saved::from_json(&json), saved);
    }

    #[test]
    fn a_file_from_a_newer_version_is_read_but_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agent-chat.json");
        let newer = r#"{"version":99,"backend":"codex","sessions":[
            {"dir":"F:/a","backend":"claude","session":"x","title":"t","updated":5,"more":1}]}"#;
        std::fs::write(&path, newer).unwrap();
        use_file_for_test(Some(path.clone()));
        let saved = Saved::load();
        assert!(saved.newer);
        assert_eq!(saved.sessions_in("F:/a").count(), 1);
        forget(Backend::Claude, "x");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
        use_file_for_test(None);
    }

    #[test]
    fn a_name_is_kept_apart_from_the_title_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        use_file_for_test(Some(dir.path().join("agent-chat.json")));
        let mut session = Session {
            session: Some("x".into()),
            ..Session::default()
        };
        session.push_for_test(super::super::EntryKind::User, "第一个问题");
        remember(&session, None);
        session.rename("修登录");
        let record = Saved::load().sessions[0].clone();
        assert_eq!(record.title, "第一个问题");
        assert_eq!(record.name.as_deref(), Some("修登录"));
        assert_eq!(saved_name(Backend::Claude, "x").as_deref(), Some("修登录"));
        // 之后的轮次再记一遍，名字还在。
        remember(&session, None);
        assert_eq!(saved_name(Backend::Claude, "x").as_deref(), Some("修登录"));
        // 从菜单里选了它、还没启动 Agent 时改名，也记下来。
        let mut waiting = Session {
            restore: super::super::session::Restore::Id("x".into()),
            ..Session::default()
        };
        waiting.rename("修登录页");
        assert_eq!(
            saved_name(Backend::Claude, "x").as_deref(),
            Some("修登录页")
        );
        session.rename("");
        assert_eq!(saved_name(Backend::Claude, "x"), None);
        use_file_for_test(None);
    }

    #[test]
    fn sessions_are_kept_up_to_the_limit() {
        let mut saved = Saved::default();
        for i in 0..LIMIT + 5 {
            saved.put(record("F:/a", &i.to_string(), ""), None);
        }
        assert_eq!(saved.sessions.len(), LIMIT);
        assert_eq!(saved.sessions[0].session, (LIMIT + 4).to_string());
    }
}

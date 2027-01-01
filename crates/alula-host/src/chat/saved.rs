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
//! 分叉在拿到独立编号后才记下；写入时保留来源记录，不接替它。
//!
//! 旧版每个目录只记一段（`last`），读进来时转成记录；写的时候只写新的格式。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use alula_agent::chat::{Backend, Settings};
use winc_config::Json;

use super::Session;
use crate::hub::{AgentHub, Seat};
use crate::tasks::TaskInfo;

/// 现在写的格式。读到更新的版本时只读不写，免得旧版 Winc 把它覆盖成自己的格式。
const VERSION: u64 = 2;

/// 超过这个数时先淘汰已归档的普通会话。
const LIMIT: usize = 200;

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// 测试里存放的文件；没设时不读不写，免得碰到真的记录。
    static TEST_FILE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// 本进程改过几次记录。
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// 记录改过几次：没变时不用重新读。
pub fn version() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// 用户的记录。
fn user_file() -> Option<PathBuf> {
    let state = winc_config::state_path()?;
    Some(state.parent()?.join("agent-chat.json"))
}

/// 存放的文件。
#[cfg(not(any(test, feature = "test-support")))]
fn file() -> Option<PathBuf> {
    user_file()
}

#[cfg(any(test, feature = "test-support"))]
fn file() -> Option<PathBuf> {
    match crate::data::testing() {
        true => TEST_FILE.with(|f| f.borrow().clone()),
        false => user_file(),
    }
}

/// 存交接文件的目录，见 `handoff_file`。
pub(super) fn handoffs_dir() -> Option<PathBuf> {
    Some(file()?.parent()?.join("handoffs"))
}

/// 测试里把记录放到 `path`（`None` 时不读不写）。
#[cfg(any(test, feature = "test-support"))]
pub fn use_file_for_test(path: Option<PathBuf>) {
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
pub struct Record {
    /// 启用了指挥工具。
    pub leads: bool,
    /// 最后一次成功送达的指挥开关。关掉后要补发一次关闭说明。
    pub announced: bool,
    /// 最近分配的任务编号。
    pub last_task: u32,
    /// 是执行者时，它的任务。
    pub worker: Option<Box<super::lead::Worker>>,
    /// Codex 启动后、返回会话编号前，先记在 Claude 这边。
    pub unopened: Vec<super::lead::Worker>,
    /// 还没交给指挥会话的报告：显示的字和全文。
    pub reports: Vec<(String, String)>,
    /// 会话开过的 PR，见 [`crate::pulls`]。
    pub pulls: Vec<crate::pulls::Pull>,
    /// 会话的目录（作为键的写法，见 [`dir_key`]）。
    pub dir: String,
    /// 哪个 Agent。
    pub backend: Backend,
    /// Agent 的会话编号。
    pub session: String,
    /// 标题：第一个问题的第一行；不知道时为空。
    pub title: String,
    /// 用户起的名字。
    pub name: Option<String>,
    /// 最后一段回答的开头，见 `brief`。
    pub brief: Option<String>,
    /// 最后一轮对话的时刻（Unix 秒）；旧格式转来的为 0。
    pub updated: u64,
    /// 最近一轮使用的设置，旧记录没有时沿用该 Agent 的选择。
    pub settings: Option<Box<Settings>>,
    /// `settings` 里的权限模式只属于这段会话（换 Agent 时收紧的），续上时仍用它，见
    /// [`Session::restore_mode`]。
    pub own_mode: bool,
    /// `settings` 里的全自动是哪台设备开的，见 [`Session::raiser`]。和模式存在同一条里，一起写下，不会
    /// 只剩一半。
    pub raised_by: Option<String>,
    /// 上次打开或取消标记的时间（Unix 秒），只用于计算闲置天数。
    pub last_active: u64,
    /// 收藏的会话单列，不自动归档或淘汰。
    pub pinned: bool,
    /// 手动标为未读，打开时清除。
    pub unread: bool,
    /// 已归档，只在归档页列出。
    pub archived: bool,
    /// 工作树任务：仓库、分支、基准（见 `tasks::new`）。
    pub task: Option<TaskInfo>,
}

/// 记下来的全部内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Saved {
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
        let options = |s: &Settings| {
            Json::object([
                ("mode", opt(&s.mode)),
                ("model", opt(&s.model)),
                ("effort", opt(&s.effort)),
            ])
        };
        let settings = self
            .settings
            .iter()
            .map(|(b, s)| (key(*b).to_owned(), options(s)))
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
                    ("brief", opt(&r.brief)),
                    ("updated", Json::Number(r.updated as f64)),
                    ("lastActive", Json::Number(r.last_active as f64)),
                    ("pinned", Json::Bool(r.pinned)),
                    ("unread", Json::Bool(r.unread)),
                    ("archived", Json::Bool(r.archived)),
                    (
                        "settings",
                        r.settings.as_deref().map_or(Json::Null, options),
                    ),
                    ("ownMode", Json::Bool(r.own_mode)),
                    ("raisedBy", opt(&r.raised_by)),
                    ("task", task),
                    (
                        "pulls",
                        Json::Array(r.pulls.iter().map(crate::pulls::Pull::json).collect()),
                    ),
                    ("leads", Json::Bool(r.leads)),
                    ("leadAnnounced", Json::Bool(r.announced)),
                    ("lastTask", Json::Number(r.last_task.into())),
                    (
                        "unopened",
                        Json::Array(r.unopened.iter().map(super::lead::Worker::json).collect()),
                    ),
                    ("worker", r.worker.as_ref().map_or(Json::Null, |w| w.json())),
                    (
                        "reports",
                        Json::Array(
                            r.reports
                                .iter()
                                .map(|(label, body)| {
                                    Json::object([("label", text(label)), ("body", text(body))])
                                })
                                .collect(),
                        ),
                    ),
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
        let options = |s: &Json| Settings {
            mode: text(s, "mode"),
            model: text(s, "model"),
            effort: text(s, "effort"),
        };
        let settings = (Backend::ALL.into_iter())
            .filter_map(|b| {
                let s = json.get("settings")?.get(key(b))?;
                let settings = options(s);
                Some((b, settings))
            })
            .collect();
        let record = |r: &Json| {
            let backend = backend_of(&text(r, "backend")?)?;
            Some(Record {
                leads: backend == Backend::Claude
                    && r.get("leads").and_then(Json::as_bool) == Some(true),
                announced: backend == Backend::Claude
                    && r.get("leadAnnounced").and_then(Json::as_bool) == Some(true),
                last_task: super::lead::number(r, "lastTask").unwrap_or_default(),
                unopened: r
                    .get("unopened")
                    .and_then(Json::as_array)
                    .unwrap_or_default()
                    .iter()
                    .chain(r.get("openingWorker"))
                    .filter(|_| backend == Backend::Claude)
                    .filter_map(super::lead::Worker::parse)
                    .collect(),
                worker: r
                    .get("worker")
                    .filter(|_| backend == Backend::Codex)
                    .and_then(super::lead::Worker::parse)
                    .map(Box::new),
                reports: r
                    .get("reports")
                    .and_then(Json::as_array)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|j| Some((text(j, "label")?, text(j, "body")?)))
                    .collect(),
                pulls: crate::pulls::Pull::list(r),
                dir: text(r, "dir")?,
                backend,
                session: text(r, "session")?,
                settings: r
                    .get("settings")
                    .filter(|v| **v != Json::Null)
                    .map(|v| Box::new(options(v))),
                own_mode: r.get("ownMode").and_then(Json::as_bool).unwrap_or_default(),
                raised_by: text(r, "raisedBy"),
                title: text(r, "title").unwrap_or_default(),
                name: text(r, "name").filter(|n| !n.trim().is_empty()),
                brief: text(r, "brief"),
                updated: r.get("updated").and_then(Json::as_number).unwrap_or(0.0) as u64,
                last_active: r
                    .get("lastActive")
                    .and_then(Json::as_number)
                    .unwrap_or_default() as u64,
                pinned: r.get("pinned").and_then(Json::as_bool).unwrap_or_default(),
                unread: r.get("unread").and_then(Json::as_bool).unwrap_or_default(),
                archived: r
                    .get("archived")
                    .and_then(Json::as_bool)
                    .unwrap_or_default(),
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
        for r in &mut sessions {
            if let Some(w) = &r.worker {
                r.title.clone_from(&w.title);
                if w.integrated {
                    r.task = None;
                }
            }
        }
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
    pub fn load() -> Self {
        (file().and_then(|f| std::fs::read_to_string(f).ok()))
            .and_then(|text| Json::parse(&text))
            .map(|json| Self::from_json(&json))
            .unwrap_or_default()
    }

    /// 写下来；写不进去、或文件是更新的版本写的就算了。
    pub fn store(&self) {
        let _ = self.try_store();
    }

    /// 同 [`Self::store`]，写不进去时说明。
    fn try_store(&self) -> std::io::Result<()> {
        let Some(path) = file() else {
            return Ok(());
        };
        if self.newer {
            return Err(std::io::Error::other("written by a newer version"));
        }
        winc_config::files::write_atomic(&path, &self.to_json().compact())?;
        CHANGES.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// 目录 `dir` 的会话，最近用过的在前。
    pub(crate) fn sessions_in<'a>(&'a self, dir: &'a str) -> impl Iterator<Item = &'a Record> {
        self.sessions.iter().filter(move |r| r.dir == dir)
    }

    /// 记下 `record`，放到最前；它接替了会话 `replaces` 时一起去掉那一条。标题空着、不知道是
    /// 哪个工作树任务时沿用原来的。
    fn put(&mut self, record: Record, replaces: Option<&str>) {
        self.insert(record, replaces, None);
    }

    fn insert(&mut self, mut record: Record, replaces: Option<&str>, source: Option<&str>) {
        let backend = record.backend;
        if backend == Backend::Claude
            && let Some(old) = replaces
        {
            for r in &mut self.sessions {
                if let Some(w) = &mut r.worker
                    && w.lead == old
                {
                    w.lead.clone_from(&record.session);
                }
            }
        }
        record.archived = false;
        let same = |r: &Record, id: &str| r.backend == record.backend && r.session == id;
        let old = (self.sessions.iter())
            .position(|r| same(r, &record.session) || replaces.is_some_and(|id| same(r, id)));
        if let Some(old) = old.map(|at| self.sessions.remove(at)) {
            record.last_active = record.last_active.max(old.last_active);
            if record.worker.is_some() {
                record.archived = old.archived;
            }
            record.unopened = old.unopened;
            for w in &mut record.unopened {
                w.lead.clone_from(&record.session);
            }
            record.pulls = crate::pulls::joined(old.pulls, record.pulls);
            record.reports = old.reports;
            record.last_task = record.last_task.max(old.last_task);
            record.pinned = old.pinned;
            record.unread = old.unread;
            if record.title.is_empty() {
                record.title = old.title;
            }
            record.brief = record.brief.or(old.brief);
            // 续上的工作树任务不带着 `task`。
            if record.task.is_none()
                && record.dir == old.dir
                && !record.worker.as_ref().is_some_and(|w| w.integrated)
            {
                record.task = old.task;
            }
        }
        self.sessions
            .retain(|r| !(same(r, &record.session) || replaces.is_some_and(|id| same(r, id))));
        if let Some(w) = &record.worker
            && let Some(parent) = self
                .sessions
                .iter_mut()
                .find(|r| r.backend == Backend::Claude && r.session == w.lead)
        {
            parent.unopened.retain(|p| p.id != w.id);
        }
        self.sessions.insert(0, record);
        // 保留收藏和工作树任务。
        while self.sessions.len() > LIMIT {
            let ordinary = |r: &Record| {
                !self.protected(r)
                    && !r.unopened.iter().any(|w| w.tree_root().is_some())
                    && !r.pinned
                    && r.task.is_none()
                    && !(backend == r.backend && source == Some(&r.session))
            };
            match self
                .sessions
                .iter()
                .rposition(|r| ordinary(r) && r.archived)
                .or_else(|| self.sessions.iter().rposition(ordinary))
            {
                Some(at) => {
                    let removed = self.sessions.remove(at);
                    self.detach(removed.backend, &removed.session);
                }
                None => break,
            };
        }
    }

    /// 还有任务或报告的会话留着。
    pub fn protected(&self, r: &Record) -> bool {
        r.pending_cleanup()
            || r.unopened.iter().any(|w| w.running)
            || !r.reports.is_empty()
            || r.worker.as_ref().is_some_and(|w| w.running)
            || (r.backend == Backend::Claude
                && self.sessions.iter().any(|s| {
                    s.worker
                        .as_ref()
                        .is_some_and(|w| w.lead == r.session && w.running)
                }))
    }
    fn detach(&mut self, backend: Backend, id: &str) {
        if backend == Backend::Claude {
            for r in &mut self.sessions {
                if r.worker
                    .as_ref()
                    .is_some_and(|w| w.lead == id && w.cleanup.is_none() && w.tree_root().is_none())
                {
                    r.worker = None;
                }
            }
        }
    }
    fn drop_session(&mut self, backend: Backend, id: &str) {
        if self
            .sessions
            .iter()
            .any(|r| r.backend == backend && r.session == id && r.pending_cleanup())
        {
            return;
        }
        self.detach(backend, id);
        self.sessions
            .retain(|r| !(r.backend == backend && r.session == id));
    }
}

/// 记下会话 `session`（它有 Agent 的会话编号时）；它接替了 Agent 的会话 `replaces` 时换掉那一条。
pub fn remember(session: &Session, replaces: Option<&str>) {
    let Some(id) = session.session.clone() else {
        return;
    };
    if !crate::data::testing()
        && let Some((_, start)) = &session.workspace_start
    {
        let _ = start.save_session(&session.dir, session.backend.key(), &id);
    }
    let mut saved = Saved::load();
    let record = Record {
        leads: session.links.leads,
        announced: session.links.announced,
        last_task: session.links.last_task,
        unopened: Vec::new(),
        worker: session.links.worker.clone(),
        reports: Vec::new(),
        pulls: session.new_pulls(),
        dir: dir_key(&session.dir),
        backend: session.backend,
        session: id,
        title: session.default_title().unwrap_or_default(),
        name: session.name.clone(),
        brief: session.last_said(),
        updated: session.touched.unwrap_or_else(now),
        settings: Some(Box::new(session.fork_settings())),
        own_mode: session.own_mode.is_some(),
        raised_by: session.kept_raiser(),
        last_active: 0,
        pinned: false,
        archived: false,
        unread: false,
        task: session.task.clone(),
    };
    saved.insert(record, replaces, session.flow.fork_source.as_deref());
    saved.store();
}

impl Record {
    /// 有并入以后还没清理完的工作树。
    pub fn pending_cleanup(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.cleanup.is_some())
            || self.unopened.iter().any(|w| w.cleanup.is_some())
    }

    /// 取消收藏后重新计算闲置时间。
    pub fn set_pinned(&mut self, on: bool) {
        self.pinned = on;
        if !on {
            self.last_active = now();
        }
    }

    /// 手动已读也适用于刚答完的会话，此时记录里的未读标记可能本来就是关的。
    pub fn set_unread(&mut self, on: bool) {
        self.unread = on;
        if !on {
            self.last_active = now();
        }
    }

    /// 取消归档后留足一个闲置周期。
    pub fn set_archived(&mut self, on: bool) {
        self.archived = on;
        if !on {
            self.last_active = now();
        }
    }
}

/// 原地修改记录，返回是否找到，不改变列表顺序。
pub fn edit(backend: Backend, id: &str, change: impl FnOnce(&mut Record)) -> bool {
    let mut saved = Saved::load();
    let Some(record) = saved
        .sessions
        .iter_mut()
        .find(|r| r.backend == backend && r.session == id)
    else {
        return false;
    };
    let old = record.clone();
    change(record);
    if *record != old {
        saved.store();
    }
    true
}

/// `backend` 的会话 `id` 是否收藏；没有记录时为 `None`。
pub fn pinned(backend: Backend, id: &str) -> Option<bool> {
    (Saved::load().sessions.iter())
        .find(|r| r.backend == backend && r.session == id)
        .map(|r| r.pinned)
}

/// `backend` 的会话 `id` 是否归档；没有记录时为 `None`。
pub fn archived(backend: Backend, id: &str) -> Option<bool> {
    (Saved::load().sessions.iter())
        .find(|r| r.backend == backend && r.session == id)
        .map(|r| r.archived)
}

/// 打开时取消归档、标为已读，重新计算闲置时间。
pub fn opened(backend: Backend, id: &str) {
    edit(backend, id, |r| {
        r.archived = false;
        r.set_unread(false);
    });
}

/// 接入命令行会话时补一条本地记录，已有的保留。
pub fn import(record: &Record) {
    let mut saved = Saved::load();
    if !saved
        .sessions
        .iter()
        .any(|r| r.backend == record.backend && r.session == record.session)
    {
        saved.put(record.clone(), None);
        saved.store();
    }
}

/// 工作树已移除，同目录下的分叉和归档记录也不能再续。
pub fn forget_dir(dir: &Path) {
    let mut saved = Saved::load();
    let before = saved.sessions.len();
    let removed = |w: &super::lead::Worker| {
        w.tree_root()
            .is_some_and(|root| winc_editor::same_folder(root, dir))
    };
    let mut changed = false;
    for r in &mut saved.sessions {
        let n = r.unopened.len();
        r.unopened.retain(|w| !removed(w));
        changed |= n != r.unopened.len();
    }
    saved.sessions.retain(|r| {
        r.pending_cleanup()
            || (!winc_editor::same_folder(Path::new(&r.dir), dir)
                && !r.worker.as_deref().is_some_and(removed))
    });
    if changed || before != saved.sessions.len() {
        saved.store();
    }
}

/// 从本地列表移除。
pub fn forget(backend: Backend, id: &str) {
    let mut saved = Saved::load();
    saved.drop_session(backend, id);
    saved.store();
}

/// `backend` 的会话 `id` 改名（`None` 是去掉名字），次序和时刻不变。
pub fn rename(backend: Backend, id: &str, name: Option<String>) {
    let mut saved = Saved::load();
    let record = (saved.sessions.iter_mut()).find(|r| r.backend == backend && r.session == id);
    if let Some(record) = record {
        record.name = name;
        saved.store();
    }
}

/// 记录里 `backend` 的会话 `id` 的名字。
pub(crate) fn saved_name(backend: Backend, id: &str) -> Option<String> {
    let saved = Saved::load();
    (saved.sessions.into_iter())
        .find(|r| r.backend == backend && r.session == id)
        .and_then(|r| r.name)
}

/// `record` 在文件里现在的样子；没有这条时是它自己。
pub(super) fn current(record: &Record) -> Record {
    (Saved::load().sessions.into_iter())
        .find(|r| r.backend == record.backend && r.session == record.session)
        .unwrap_or_else(|| record.clone())
}

/// 测试用：添一条记录。
#[cfg(any(test, feature = "test-support"))]
pub fn add_for_test(record: Record) {
    let mut saved = Saved::load();
    saved.sessions.push(record);
    saved.store();
}

/// 测试用：全部记录。
#[cfg(any(test, feature = "test-support"))]
pub fn load_saved() -> Vec<Record> {
    Saved::load().sessions
}

/// 记录里由设备开到全自动的会话：Agent、会话编号、设备。
pub fn raised() -> Vec<(Backend, String, String)> {
    (Saved::load().sessions.into_iter())
        .filter_map(|r| Some((r.backend, r.session, r.raised_by?)))
        .collect()
}

/// 把记录里由设备 `device`（`None` 是任何一台）开到全自动的会话切回去，没打开的、归档的也算。
///
/// # Errors
///
/// 写不进去时返回错误，记录没有变。
pub fn take_back(device: Option<&str>) -> std::io::Result<()> {
    let mut saved = Saved::load();
    let usual = saved.settings.clone();
    let mut changed = false;
    for record in &mut saved.sessions {
        let by = record.raised_by.as_deref();
        if by.is_none() || device.is_some() && by != device {
            continue;
        }
        let usual = usual.iter().find(|(b, _)| *b == record.backend);
        let usual = usual.and_then(|(_, settings)| settings.mode.clone());
        record.settings.get_or_insert_default().mode =
            super::unasked::safe_mode(record.backend, usual, false);
        record.own_mode = true;
        record.raised_by = None;
        changed = true;
    }
    if changed { saved.try_store() } else { Ok(()) }
}

/// 现在的 Unix 秒。
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Session {
    /// 续上 `record`：换 Agent 时收紧过的权限模式接着用，不换回平时给这个 Agent 选的。
    pub fn restore_mode(&mut self, record: &Record) {
        if !crate::data::testing()
            && record.task.is_none()
            && let Some(start) = alula_workspace::Snapshot::load_session(
                Path::new(&record.dir),
                record.backend.key(),
                &record.session,
            )
        {
            self.workspace_start = Some((start.root.clone(), start.into()));
        }
        self.own_mode = (record.settings.as_ref())
            .filter(|_| record.own_mode)
            .map(|s| s.mode.clone());
        self.raised_by = (record.raised_by.clone()).filter(|_| record.own_mode);
    }

    /// 要记进记录里的 [`Session::raiser`]：只有这段会话自己的模式会记下来。
    fn kept_raiser(&self) -> Option<String> {
        let raiser = self.raiser().filter(|_| self.own_mode.is_some());
        raiser.map(str::to_owned)
    }

    /// 设备 `device` 要把它切到全自动的 `mode`：先写进它的记录。还没有记录时不用写，以后和模式一起记。
    ///
    /// # Errors
    ///
    /// 写不进去时返回错误。
    pub(super) fn save_raise(&self, mode: Option<&str>, device: &str) -> std::io::Result<()> {
        let mut saved = Saved::load();
        let record = self.record_id().and_then(|id| {
            (saved.sessions.iter_mut()).find(|r| r.backend == self.backend && r.session == id)
        });
        let Some(record) = record else {
            return Ok(());
        };
        let mut settings = self.fork_settings();
        settings.mode = mode.map(str::to_owned);
        record.settings = Some(Box::new(settings));
        record.own_mode = true;
        record.raised_by = Some(device.to_owned());
        saved.try_store()
    }

    /// 用记下来的选择：Agent 和各 Agent 的设置。
    pub fn apply_saved(&mut self, saved: &Saved) {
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

    /// 写下现在的选择；`usual` 时也记成平时用的，否则只改这段会话的记录。
    pub fn save_choices(&self, usual: bool) {
        if self.side || usual && !self.saved_loaded {
            return;
        }
        let mut saved = Saved::load();
        if usual {
            saved = self.to_saved(saved);
        }
        // 只改过模型、还没再提问时，分叉也要沿用最后一次选择。
        if let Some(id) = self.record_id()
            && let Some(record) = saved
                .sessions
                .iter_mut()
                .find(|r| r.backend == self.backend && r.session == id)
        {
            record.settings = Some(Box::new(self.fork_settings()));
            record.own_mode = self.own_mode.is_some();
            record.raised_by = self.kept_raiser();
        }
        saved.store();
    }
}

impl AgentHub {
    /// 目录 `dir` 最近的一段会话，给座位是 `seat` 的窗口续上：Agent 是座位上选的那个，又没有停放着或
    /// 正被别的窗口看着时。
    pub fn latest_record(&self, dir: &Path, seat: &Seat) -> Option<Record> {
        let here = self.seated(seat);
        let backend = here.backend;
        let saved = Saved::load();
        let dir = dir_key(dir);
        saved
            .sessions_in(&dir)
            .find(|r| {
                r.worker.is_none()
                    && !r.archived
                    && r.backend == backend
                    && !self.has_agent_session(backend, &r.session, here.id)
                    && !self.deleting(backend, &r.session)
            })
            .cloned()
    }
}

/// 目录作为键的写法。
pub fn dir_key(dir: &Path) -> String {
    dir.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(dir: &str, session: &str, title: &str) -> Record {
        Record {
            leads: false,
            announced: false,
            last_task: 0,
            unopened: Vec::new(),
            worker: None,
            reports: Vec::new(),
            pulls: Vec::new(),
            dir: dir.into(),
            backend: Backend::Claude,
            session: session.into(),
            title: title.into(),
            name: None,
            brief: None,
            updated: 7,
            settings: None,
            own_mode: false,
            raised_by: None,
            last_active: 0,
            pinned: false,
            archived: false,
            unread: false,
            task: None,
        }
    }

    #[test]
    fn opening_history_preserves_activity_until_a_message_is_sent() {
        use alula_agent::chat::Event;

        let dir = tempfile::tempdir().unwrap();
        use_file_for_test(Some(dir.path().join("agent-chat.json")));
        let old = record("F:/a", "x", "first");
        import(&old);
        assert_eq!(Saved::load().sessions[0].updated, old.updated);
        let mut chat = Session::default().resuming(&old);
        chat.apply(Event::Session(old.session.clone()));
        chat.apply(Event::History(Vec::new()));
        chat.apply(Event::Ready { model: "m".into() });
        chat.apply(Event::Commands(Vec::new()));
        assert_eq!(chat.row(None).touched, Some(old.updated));
        remember(&chat, None);
        assert_eq!(Saved::load().sessions[0].updated, old.updated);

        chat.queue_for_test("next");
        assert!(chat.send_next(|_, _, _| true));
        assert!(chat.touched.unwrap() > old.updated);
        chat.apply(Event::TurnDone {
            status: "completed".into(),
            error: None,
        });
        remember(&chat, None);
        assert_eq!(Saved::load().sessions[0].updated, chat.touched.unwrap());
        use_file_for_test(None);
    }

    #[test]
    fn cleanup_survives_limit_and_detaches_when_done() {
        let tmp = tempfile::tempdir().unwrap();
        let mut data = Saved::default();
        let mut child = record("dir", "worker", "worker");
        child.backend = Backend::Codex;
        let path = |name: &str| Json::String(tmp.path().join(name).display().to_string());
        let cleanup = Json::object([
            ("root", path("repo")),
            ("dir", path("tree")),
            ("removing", path("winc-snapshot-1-1")),
            ("branch", Json::String("agent/a".into())),
            ("identity", Json::String("test".into())),
            ("head", Json::String("a".repeat(40))),
            ("tree", Json::String("a".repeat(40))),
            ("done", Json::Bool(false)),
        ]);
        let mut w = super::super::lead::Worker::parse(
            &Json::parse(
                r#"{"lead":"lead","id":1,"title":"work","integrated":true,"running":false}"#,
            )
            .unwrap(),
        )
        .unwrap();
        w.cleanup = Some(winc_editor::git::SnapshotCleanup::parse(&cleanup).unwrap());
        let mut parent = record("dir", "lead", "parent");
        parent.unopened.push(w.clone());
        data.put(parent, None);
        data.drop_session(Backend::Claude, "lead");
        assert!(data.protected(&data.sessions[0]));
        child.worker = Some(Box::new(w));
        data.put(child, None);
        data.drop_session(Backend::Claude, "lead");
        data.drop_session(Backend::Codex, "worker");
        assert_eq!(data.sessions.len(), 1);
        assert!(data.protected(&data.sessions[0]));
        for i in 0..LIMIT {
            data.put(record("dir", &i.to_string(), "other"), None);
        }
        data.detach(Backend::Claude, "lead");
        data.sessions
            .last_mut()
            .unwrap()
            .worker
            .as_mut()
            .unwrap()
            .cleanup = None;
        data.detach(Backend::Claude, "lead");
        assert!(data.sessions.last().unwrap().worker.is_none());
    }

    #[test]
    fn unfinished_pairs_survive_the_limit() {
        let mut data = Saved::default();
        let mut parent = record("dir", "lead", "parent");
        parent.leads = true;
        data.put(parent, None);
        let mut child = record("dir", "worker", "worker");
        child.backend = Backend::Codex;
        child.worker = super::super::lead::Worker::parse(
            &Json::parse(r#"{"lead":"lead","id":1,"title":"work","running":true}"#).unwrap(),
        )
        .map(Box::new);
        data.put(child, None);
        for i in 0..LIMIT {
            data.put(record("dir", &i.to_string(), "other"), None);
        }
        assert_eq!(data.sessions.len(), LIMIT);
        assert_eq!(
            data.sessions.iter().filter(|r| data.protected(r)).count(),
            2
        );
    }

    #[test]
    fn malformed_delegation_fields_do_not_lose_old_records() {
        let j=Json::parse(r#"{"version":2,"sessions":[{"dir":"a","backend":"claude","session":"old"},{"dir":"a","backend":"codex","session":"new","leads":"yes","lastTask":-1,"worker":{"id":1.5},"reports":[false]}]}"#).unwrap();
        let data = Saved::from_json(&j);
        assert_eq!(data.sessions.len(), 2);
        assert!(
            data.sessions.iter().all(|r| !r.leads
                && r.worker.is_none()
                && r.last_task == 0
                && r.reports.is_empty())
        );
        assert_eq!(Saved::from_json(&data.to_json()), data);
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
        assert!(
            saved
                .sessions
                .iter()
                .all(|r| !r.pinned && !r.unread && !r.archived && r.last_active == 0)
        );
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

    #[test]
    fn flags_survive_storage_and_follow_a_replacement() {
        let mut saved = Saved::default();
        let mut a = record("dir", "a", "title");
        a.last_active = 123;
        a.pinned = true;
        a.archived = true;
        a.unread = true;
        saved.sessions.push(a);
        let json = saved.to_json();
        assert_eq!(json.get("version").unwrap().as_number(), Some(2.));
        assert_eq!(Saved::from_json(&json), saved);
        for (id, old) in [("a", None), ("b", Some("a"))] {
            saved.sessions[0].archived = true;
            saved.put(record("dir", id, ""), old);
            assert_eq!(saved.sessions.len(), 1);
            let row = &saved.sessions[0];
            assert_eq!(row.last_active, 123);
            assert!(row.pinned && row.unread && !row.archived);
        }
    }

    #[test]
    fn trim_prefers_archives_and_protects_pins_and_worktrees() {
        let mut saved = Saved::default();
        for i in 0..LIMIT {
            saved.put(record("dir", &i.to_string(), ""), None);
        }
        let rows = &mut saved.sessions;
        rows[LIMIT - 1].pinned = true;
        rows[LIMIT - 2].task = Some(TaskInfo {
            repo: "repo".into(),
            base: "main".into(),
            branch: "b".into(),
        });
        for i in [0, 1, 4, 5] {
            rows[LIMIT - 1 - i].archived = true;
        }
        for (new, removed) in [("a", "4"), ("b", "5"), ("c", "2")] {
            saved.put(record("dir", new, ""), None);
            assert!(!saved.sessions.iter().any(|r| r.session == removed));
            assert_eq!(saved.sessions.last().unwrap().session, "0");
            assert_eq!(saved.sessions[LIMIT - 2].session, "1");
        }
    }
}

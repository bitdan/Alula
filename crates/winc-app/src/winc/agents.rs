//! 各窗口和停放的 Agent 会话（见 `crate::app::agent::hub`）在应用这一层的事：把事件交给会话现在的
//! 主人、告诉用户后台的进展、结束闲着的进程。

mod tray;

use std::time::Instant;

use alula_agent::chat::Backend;
use winc_i18n::t;
use winit::application::ApplicationHandler;
use winit::event_loop::ActiveEventLoop;

use super::{Envelope, Recipient, Winc, WindowKey, WindowProxy};
use crate::app::agent::chat::Session;
use crate::app::agent::chat::lead::{InWindow, Windows};
use crate::app::agent::chat::remote::{Done, Launcher, Op, Refused};
use crate::app::agent::hub::NoticeKind;
use crate::app::agent::tasks::{COMPARE_WAIT, Overview, TaskAction, WindowId};
use crate::app::agent::{AgentEvent, AgentSettings, Waker};
use crate::app::{App, UserEvent};

impl WindowProxy {
    /// 会话有事件时用它叫醒主线程。
    pub(crate) fn agent_waker(self) -> Waker {
        let proxy = std::sync::Mutex::new(self);
        Waker::new(move |id| {
            if let Ok(proxy) = proxy.lock() {
                let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Session(id)));
            }
        })
    }
}

impl From<WindowKey> for WindowId {
    fn from(key: WindowKey) -> Self {
        Self(key.0)
    }
}

impl From<WindowId> for WindowKey {
    fn from(id: WindowId) -> Self {
        Self(id.0)
    }
}

impl Winc {
    // ---- 启动设置 ----

    /// 加入第一个窗口 `app` 时取它的设置；之后的窗口和它的配置一样，改了时见
    /// [`Winc::adopt_agent_settings`]。
    pub(super) fn first_agent_settings(&mut self, app: &App) {
        if self.windows.is_empty() {
            self.agent_settings = app.agent_settings();
        }
    }

    /// 某个窗口改了设置，`config` 是改后的配置。
    pub(super) fn adopt_agent_settings(&mut self, config: &winc_config::Config) {
        self.agent_settings.reconfigure(config);
    }

    /// 用户目录和信任过的仓库不是设置，跟着第一个窗口走；没有窗口时当作都没设置。
    fn refresh_agent_settings(&mut self) {
        match self.windows.first() {
            Some(slot) => slot.app.copy_agent_settings(&mut self.agent_settings),
            None => self.agent_settings = AgentSettings::default(),
        }
    }

    /// Agent 开着，且有事件循环（测试中没有）。
    fn agents_wanted(&self) -> bool {
        self.agent_settings.enabled && self.proxy.is_some()
    }

    /// 手机远程应该开在哪个端口上；关着时为 `None`。
    pub(super) fn phone_port_wanted(&self) -> Option<u16> {
        (self.agent_settings.phone_port()).filter(|_| self.agents_wanted())
    }

    /// 停放的会话叫醒主线程的办法。
    pub(super) fn agent_waker(&self) -> Option<Waker> {
        let inner = self.proxy.clone()?;
        let to = Recipient::Active;
        Some(WindowProxy { to, inner }.agent_waker())
    }

    /// 启动停放着的会话用的；`denied` 是现在不许启动的原因。
    fn parked_launcher(&self, denied: Option<Refused>) -> Launcher {
        Launcher::parked(self.agent_settings.clone(), self.agent_waker(), denied)
    }

    // ---- 会话 ----

    /// 分派 Agent 的事件：会话的交给它现在的主人，删除的结果由应用一层处理（发起的窗口关掉了
    /// 也要更新列表），其余交给收件的窗口 `to`；那个窗口已经关掉时丢弃。
    pub(super) fn agent_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        to: Recipient,
        event: AgentEvent,
    ) {
        match event {
            AgentEvent::Phone => self.phone_event(),
            AgentEvent::Tray(action) => self.tray_action(action),
            AgentEvent::Session(id) => self.agent_session(id),
            AgentEvent::SessionDeleted(backend, id, result) => {
                self.agent_session_deleted(backend, &id, result);
            }
            AgentEvent::SessionSynced(job, result) => {
                let failed = self.shared.agents.borrow_mut().synced(&job, result);
                if let Some(message) = failed {
                    self.tell(NoticeKind::Warning, message);
                }
            }
            event => {
                if let Some(app) = self.recipient(to) {
                    app.user_event(event_loop, UserEvent::Agent(event));
                }
            }
        }
    }

    /// 会话 `id` 来了事件：看着它的窗口处理，没有时由停放它的 `AgentHub` 处理。
    pub(super) fn agent_session(&mut self, id: u64) {
        let mut windows = self.windows.iter_mut();
        if let Some(slot) = windows.find(|slot| slot.app.agent.chat.id == id) {
            slot.app.poll_agent_chat();
            return;
        }
        let news = self.shared.agents.borrow_mut().poll(id);
        if news.is_some() {
            // 追问不在总览里，它的状态变了也要重画会话列表。
            for slot in &mut self.windows {
                if slot.app.agent_tasks_shown() {
                    slot.app.request_redraw();
                }
            }
        }
        if let Some(news) = news.flatten() {
            match (self.recent_editor_key(true)).and_then(|key| self.by_key(key)) {
                Some(app) => app.tell_agent_news(id, news),
                None => self.shared.agents.borrow_mut().tray.notify(&news.1),
            }
        }
    }

    /// 对会话 `id` 做 `op`，不管它在哪个窗口里还是停放着。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub(crate) fn agent_op(&mut self, id: u64, op: Op) -> Result<Done, Refused> {
        let denied = self.agent_start_denied(id);
        let window = (self.windows.iter()).position(|slot| slot.app.agent.chat.id == id);
        let launcher = self.parked_launcher(denied.clone());
        let started = match window {
            Some(at) => (self.windows[at].app).open_agent_by_id(&op, denied.clone())?,
            None => (self.shared.agents.borrow_mut()).open_parked(id, &op, &launcher)?,
        };
        if started {
            // Claude 的历史随启动送到：先放回对话里，新消息才排在它后面。
            self.agent_session(id);
        }
        match window {
            Some(at) => self.windows[at].app.run_agent_op_by_id(op, denied),
            None => (self.shared.agents.borrow_mut()).run_op(id, op, &launcher),
        }
    }

    /// 停放着的会话 `id` 没有进程时启动它，把以前的对话读回来。
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    pub(super) fn warm_agent_session(&mut self, id: u64) -> Result<(), Refused> {
        let denied = self.agent_start_denied(id);
        let launcher = self.parked_launcher(denied);
        (self.shared.agents.borrow_mut()).warm_parked(id, &launcher)?;
        self.agent_session(id);
        Ok(())
    }

    /// 现在不能为会话 `id` 启动进程的原因。
    pub(super) fn agent_start_denied(&self, id: u64) -> Option<Refused> {
        if self.shared.agents.borrow().is_removing(id) {
            return Some(Refused::Unavailable);
        }
        let enabled = self.quitting.is_none() && !self.left_screen && self.agents_wanted();
        (!enabled).then_some(Refused::Off)
    }

    /// 后台永久删除会话有了结果：成功时去掉记录，失败时说明原因，列表不变。
    pub(crate) fn agent_session_deleted(
        &mut self,
        backend: Backend,
        id: &str,
        result: Result<(), String>,
    ) {
        (self.shared.agents.borrow_mut()).deleted(backend, id, result.is_ok());
        match result {
            Ok(()) => {
                crate::app::agent::chat::handoff_file::forget(backend, id);
                self.tell(
                    NoticeKind::Info,
                    t!("agent-session-deleted", agent = backend.name()),
                );
            }
            Err(error) => self.tell(
                NoticeKind::Error,
                t!("agent-session-delete-failed", error = error),
            ),
        }
        for slot in &mut self.windows {
            slot.app.request_redraw();
        }
    }

    /// 处理完一个事件后：做窗口在总览里点的事，刷新总览和没做完的会话数；刚关掉的窗口留下了
    /// 会话时说一声。
    pub(super) fn settle_agents(&mut self) {
        self.refresh_agent_settings();
        self.settle_tray();
        let actions = self.shared.agents.borrow_mut().take_actions();
        for action in actions {
            self.task_action(action);
        }
        let asked = std::mem::take(&mut self.shared.agents.borrow_mut().phone_actions);
        for action in asked {
            self.phone_action(action);
        }
        self.sync_sessions();
        // 工作树已经移除的任务：会话不要了。
        let removed = self.shared.agents.borrow_mut().take_removed();
        for id in removed {
            let dropped = (self.windows.iter_mut()).any(|slot| slot.app.drop_agent_task(id));
            if !dropped {
                self.shared.agents.borrow_mut().drop_task(id);
            }
        }
        let waker = self.agent_waker();
        let enabled = self.quitting.is_none() && !self.left_screen && self.agents_wanted();
        for slot in &mut self.windows {
            slot.app.prepare_lead_calls();
        }
        if let Some(slot) = self.windows.first() {
            let mut hub = self.shared.agents.borrow_mut();
            hub.prepare_calls(&self.agent_settings, &slot.app);
        }
        let mut checks = Windows::default();
        if !self.shared.agents.borrow().integrations.is_empty()
            || self
                .windows
                .iter()
                .any(|slot| slot.app.agent.chat.integrating())
            || self
                .shared
                .agents
                .borrow()
                .parked()
                .any(Session::integrating)
        {
            for slot in &self.windows {
                checks.inspect(&slot.app);
            }
            let mut hub = self.shared.agents.borrow_mut();
            for s in self
                .windows
                .iter_mut()
                .map(|slot| &mut slot.app.agent.chat)
                .chain(hub.parked_mut())
            {
                checks.advance(s, enabled, false);
            }
            for integration in std::mem::take(&mut hub.integrations) {
                let mut live = self
                    .windows
                    .iter_mut()
                    .map(|slot| &mut slot.app.agent.chat)
                    .chain(hub.parked_mut())
                    .collect::<Vec<_>>();
                checks.request(
                    &mut live,
                    integration.id,
                    integration.cleanup,
                    integration.consent.as_ref(),
                );
            }
        }
        let notices = self.shared.agents.borrow_mut().settle_leads(
            self.windows.iter_mut().map(|slot| &mut slot.app.agent.chat),
            enabled,
            &self.agent_settings,
            waker.clone(),
        );
        {
            let mut hub = self.shared.agents.borrow_mut();
            for s in self
                .windows
                .iter_mut()
                .map(|slot| &mut slot.app.agent.chat)
                .chain(hub.parked_mut())
            {
                checks.start(s);
            }
        }
        for (kind, msg) in checks.notices.drain(..) {
            self.tell(kind, msg);
        }
        if checks.refresh {
            for slot in &mut self.windows {
                slot.app.refresh_integration();
            }
        }
        if let Some(slot) = self.windows.first_mut() {
            checks.dispatch(&self.agent_settings.tools, waker.as_ref());
            let mut hub = self.shared.agents.borrow_mut();
            hub.start_delegated_trees(&self.agent_settings, waker.as_ref(), &mut slot.app);
        }
        for notice in notices {
            self.tell(NoticeKind::Warning, notice);
        }
        let mut overview = Overview::default();
        for slot in &mut self.windows {
            slot.app.mark_agent_seen();
            overview.sessions.extend(slot.app.agent_task_row());
            overview.terminals.extend(slot.app.agent_terminal_rows());
        }
        let mut hub = self.shared.agents.borrow_mut();
        let changed = hub.set_overview(overview);
        let archived = hub.check_archive_due();
        drop(hub);
        if changed || archived {
            for slot in &mut self.windows {
                slot.app.request_redraw();
            }
        }
        self.count_active_agents();
        let left = self.shared.agents.borrow_mut().take_left();
        if let Some(count) = left {
            self.tell(NoticeKind::Info, t!("agent-chat-left", count = count));
        }
        self.settle_phone();
    }

    /// 数一遍各窗口里没做完的会话。
    pub(super) fn count_active_agents(&mut self) {
        let count = (self.windows.iter())
            .filter(|slot| slot.app.agent_active())
            .count();
        self.shared.agents.borrow_mut().set_in_windows(count);
    }

    /// 把用户改过的名字告诉 Agent，开始做排着的下一项同步（见 `crate::app::agent` 的 `sync`）。
    fn sync_sessions(&mut self) {
        let mut hub = self.shared.agents.borrow_mut();
        let mut renamed = Vec::new();
        for s in (self.windows.iter_mut())
            .map(|slot| &mut slot.app.agent.chat)
            .chain(hub.parked_mut())
        {
            let backend = s.backend;
            renamed.extend(s.sync_name().map(|(id, name)| (backend, id, name)));
        }
        for (backend, id, name) in renamed {
            hub.sync(backend, &id, alula_agent::sessions::Change::Rename(name));
        }
        let Some(inner) = self.proxy.clone() else {
            return;
        };
        let Some(job) = hub.next_sync() else {
            return;
        };
        drop(hub);
        let program = self.agent_settings.program(job.backend());
        job.run(program, move |job, result| {
            let event = AgentEvent::SessionSynced(Box::new(job), result);
            let _ = inner.send_event(Envelope {
                to: Recipient::Active,
                event: UserEvent::Agent(event),
            });
        });
    }

    /// 做窗口在总览里点的事（见 `crate::app::agent::tasks`）。
    fn task_action(&mut self, action: TaskAction) {
        match action {
            TaskAction::Show { id, dir } => {
                let slot = (self.windows.iter_mut()).find(|slot| slot.app.shows_agent_dir(&dir));
                match slot {
                    Some(slot) => {
                        slot.app.show_agent_task(id);
                    }
                    // 窗口还没建好：下次再做。
                    None => self
                        .shared
                        .agents
                        .borrow_mut()
                        .push_action(TaskAction::Show { id, dir }),
                }
            }
            TaskAction::Answer { id, card, decision } => {
                // 已经答过、换成了别的请求时不答，列表会跟着刷新。
                let _ = self.agent_op(id, Op::Approve { card, decision });
            }
            TaskAction::Stop { id } => {
                let _ = self.agent_op(id, Op::Stop);
            }
            TaskAction::Release { id } => {
                let slot = (self.windows.iter_mut()).find(|slot| slot.app.agent.chat.id == id);
                match slot {
                    Some(slot) => slot.app.stop_agent_session(),
                    None => {
                        let mut hub = self.shared.agents.borrow_mut();
                        hub.with_parked(id, Session::release);
                    }
                }
            }
            TaskAction::Fork { source, since } => {
                if let Some(slot) = self
                    .windows
                    .iter_mut()
                    .find(|s| s.app.shows_agent_dir(&source.dir))
                {
                    slot.app.begin_fork(*source);
                } else if since.elapsed() < COMPARE_WAIT {
                    self.shared
                        .agents
                        .borrow_mut()
                        .push_action(TaskAction::Fork { source, since });
                }
            }
            TaskAction::Resume { record, since } => {
                let dir = std::path::PathBuf::from(&record.dir);
                let slot = (self.windows.iter_mut()).find(|slot| slot.app.shows_agent_dir(&dir));
                match slot {
                    Some(slot) => slot.app.resume_agent_record(&record),
                    None if since.elapsed() < COMPARE_WAIT => {
                        let action = TaskAction::Resume { record, since };
                        self.shared.agents.borrow_mut().push_action(action);
                    }
                    None => {}
                }
            }
            TaskAction::Compare {
                dir,
                base,
                snapshot,
                since,
            } => {
                let mut windows = self.windows.iter_mut();
                let slot = windows.find(|slot| slot.app.can_compare_agent_task(&dir));
                match slot {
                    Some(slot) => slot.app.compare_agent_task(base, snapshot),
                    // 窗口还没建好，或者还没读好 Git 状态：下次再做，太久了就算了。
                    None if since.elapsed() < COMPARE_WAIT => {
                        let action = TaskAction::Compare {
                            dir,
                            base,
                            snapshot,
                            since,
                        };
                        self.shared.agents.borrow_mut().push_action(action);
                    }
                    None => {}
                }
            }
            TaskAction::Rename { id, name } => {
                let slot = (self.windows.iter_mut()).find(|slot| slot.app.agent.chat.id == id);
                match slot {
                    Some(slot) => {
                        slot.app.agent.chat.rename(&name);
                        slot.app.request_redraw();
                    }
                    None => {
                        let mut hub = self.shared.agents.borrow_mut();
                        hub.with_parked(id, |s| s.rename(&name));
                    }
                }
            }
            TaskAction::Terminal { window, tab } => {
                if let Some(app) = self.by_key(window.into()) {
                    app.show_terminal_by_id(tab);
                }
            }
        }
    }

    /// 在最近用过的编辑窗口里提示；都关着时由托盘图标提示，没有图标（macOS）时不提示。
    pub(super) fn tell(&mut self, kind: NoticeKind, text: String) {
        match (self.recent_editor_key(true)).and_then(|key| self.by_key(key)) {
            Some(app) => app.notify(kind.into(), text),
            None => self.shared.agents.borrow_mut().tray.notify(&text),
        }
    }

    /// 结束闲够久的会话的进程，返回下一次要看的时刻；设置关掉时停放的全部结束。
    pub(super) fn rest_agents(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let mut hub = self.shared.agents.borrow_mut();
        if !self.agents_wanted() {
            hub.stop_all();
        }
        let windows = (self.windows.iter_mut()).filter_map(|slot| slot.app.rest_agent(now));
        let wake = windows.chain(hub.rest(now)).min();
        drop(hub);
        wake.into_iter().chain(self.phone_tick(now)).min()
    }

    /// 退出：结束全部会话的进程。
    pub(super) fn stop_agents(&mut self) {
        self.quit_phone();
        self.shared.agents.borrow_mut().set_quitting(true);
        self.shared.agents.borrow_mut().stop_all();
        for slot in &mut self.windows {
            slot.app.stop_agent_session();
        }
    }
}

#[cfg(test)]
mod tests;

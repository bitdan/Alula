//! 核心要桌面帮忙的事：窗口里的会话、提示、开着的文件夹，和只有窗口才做得了的操作。

use std::cell::{RefCell, RefMut};
use std::ops::DerefMut;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use alula_host::host::{Bin, Lent, Post, Shell};

use crate::app::agent::chat::Session;
use crate::app::agent::chat::lead::{InWindow, Windows};
use crate::app::agent::chat::remote::{Done, Op, Refused};
use crate::app::agent::hub::{AgentHub, DeskHub, Notice};
use crate::app::agent::tasks::{COMPARE_WAIT, Overview, TaskAction};
use crate::app::agent::{AgentEvent, AgentSettings};
use crate::app::workspace::picker::home_dir;
use crate::app::{App, UserEvent};
use crate::winc::{Envelope, Recipient, Slot, Winc};

fn core(hub: &RefCell<DeskHub>) -> RefMut<'_, AgentHub> {
    RefMut::map(hub.borrow_mut(), |hub| &mut **hub)
}

impl Winc {
    /// 正在看会话 `id` 的窗口。
    fn watching(&mut self, id: u64) -> Option<&mut App> {
        let slot = (self.windows.iter_mut()).find(|slot| slot.app.agent.chat.get().id == id);
        slot.map(|slot| &mut slot.app)
    }

    /// 窗口还没建好：下次再做。
    fn act_later(&self, action: TaskAction) {
        self.shared.agents.borrow_mut().push_action(action);
    }
}

impl Shell for Winc {
    #[cfg(not(target_os = "macos"))]
    fn desktop_update(
        &mut self,
        action: alula_remote::desktop::Action,
    ) -> alula_remote::desktop::Status {
        self.phone_update(action)
    }

    /// 批准记录在状态里，每个窗口的都一样。
    type Approvals = App;

    fn lend(&mut self) -> Lent<'_, impl DerefMut<Target = AgentHub>> {
        Lent {
            hub: core(&self.shared.agents),
            settings: &self.agent_settings,
        }
    }

    /// 设置跟着第一个窗口走，一个窗口都没有时没有填好。
    fn approvals(
        &mut self,
    ) -> Option<(impl DerefMut<Target = AgentHub>, &AgentSettings, &mut App)> {
        let slot = self.windows.first_mut()?;
        Some((
            core(&self.shared.agents),
            &self.agent_settings,
            &mut slot.app,
        ))
    }

    fn post(&self) -> Option<Post> {
        let proxy = Mutex::new(self.proxy.clone()?);
        Some(Arc::new(move |event| {
            if let Ok(proxy) = proxy.lock() {
                let _ = proxy.send_event(Envelope {
                    to: Recipient::Active,
                    event: UserEvent::Agent(AgentEvent::Host(event)),
                });
            }
        }))
    }

    fn leaving(&self) -> bool {
        self.quitting.is_some() || self.left_screen
    }

    fn tell(&mut self, (kind, text): Notice) {
        self.tell_agent_notice(kind, text);
    }

    fn home(&self) -> Option<PathBuf> {
        home_dir()
    }

    fn system_present(&self) -> Option<bool> {
        if self.windows.is_empty() {
            Some(false)
        } else {
            super::presence::current()
        }
    }

    fn focused(&self) -> bool {
        (self.windows.iter()).any(|slot| slot.app.window.focused)
    }

    fn folders(&self) -> Vec<PathBuf> {
        (self.windows.iter())
            .filter_map(|slot| slot.app.editor.root().map(PathBuf::from))
            .collect()
    }

    fn shows_devices(&self) -> bool {
        (self.windows.iter()).any(|slot| slot.app.phone_panel_open())
    }

    fn redraw(&mut self) {
        for slot in &mut self.windows {
            slot.app.request_redraw();
        }
    }

    fn shows(&self, id: u64) -> bool {
        (self.windows.iter()).any(|slot| slot.app.agent.chat.get().id == id)
    }

    fn poll_shown(&mut self, id: u64) -> bool {
        let Some(app) = self.watching(id) else {
            return false;
        };
        app.poll_agent_chat();
        true
    }

    fn open_shown(&mut self, id: u64, op: &Op, denied: Option<Refused>) -> Result<bool, Refused> {
        let app = self.watching(id).ok_or(Refused::NoSession)?;
        app.open_agent_by_id(op, denied)
    }

    fn run_shown(&mut self, id: u64, op: Op, denied: Option<Refused>) -> Result<Done, Refused> {
        let app = self.watching(id).ok_or(Refused::NoSession)?;
        app.run_agent_op_by_id(op, denied)
    }

    fn parked_news(&mut self, id: u64, news: Option<Notice>) {
        // 追问不在总览里，它的状态变了也要重画会话列表。
        for slot in &mut self.windows {
            if slot.app.agent_tasks_shown() {
                slot.app.request_redraw();
            }
        }
        if let Some(news) = news {
            match (self.recent_editor_key(true)).and_then(|key| self.by_key(key)) {
                Some(app) => app.tell_agent_news(id, news),
                None => self.shared.agents.borrow_mut().tray.notify(&news.1),
            }
        }
    }

    /// 要在开着那个目录的窗口里做，窗口还没建好（或还没读好 Git 状态）时下次再做，太久了就算了。
    fn act(&mut self, action: TaskAction) -> Option<TaskAction> {
        match action {
            TaskAction::Forward {
                id,
                dir,
                content,
                since,
            } => {
                if let Some(app) = self.watching(id) {
                    app.receive_forward(id, content);
                } else if let Some(app) = showing(&mut self.windows, &dir) {
                    app.receive_forward(id, content);
                } else if since.elapsed() < COMPARE_WAIT {
                    self.act_later(TaskAction::Forward {
                        id,
                        dir,
                        content,
                        since,
                    });
                }
            }
            TaskAction::Show { id, dir } => {
                // 有窗口正在看的就在那里，它可能没打开文件夹。
                if let Some(app) = self.watching(id) {
                    app.show_agent_task(id);
                } else if let Some(app) = showing(&mut self.windows, &dir) {
                    app.show_agent_task(id);
                } else {
                    self.act_later(TaskAction::Show { id, dir });
                }
            }
            TaskAction::Fork { source, since } => {
                if let Some(app) = showing(&mut self.windows, &source.dir) {
                    app.begin_fork(*source);
                } else if since.elapsed() < COMPARE_WAIT {
                    self.act_later(TaskAction::Fork { source, since });
                }
            }
            TaskAction::Resume { record, since } => {
                let dir = PathBuf::from(&record.dir);
                match showing(&mut self.windows, &dir) {
                    Some(app) => app.resume_agent_record(&record),
                    None if since.elapsed() < COMPARE_WAIT => {
                        self.act_later(TaskAction::Resume { record, since });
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
                    None if since.elapsed() < COMPARE_WAIT => {
                        self.act_later(TaskAction::Compare {
                            dir,
                            base,
                            snapshot,
                            since,
                        });
                    }
                    None => {}
                }
            }
            TaskAction::Terminal { window, tab } => {
                if let Some(app) = self.by_key(window.into()) {
                    app.show_terminal_by_id(tab);
                }
            }
            TaskAction::RemoveTree {
                window,
                dir,
                branch,
                snapshot,
            } => {
                if let Some(app) = self.by_key(window.into()) {
                    app.remove_ended_tree(&dir, branch, snapshot);
                }
            }
            action => return Some(action),
        }
        None
    }

    fn drop_shown(&mut self, id: u64) -> bool {
        (self.windows.iter_mut()).any(|slot| slot.app.drop_agent_task(id))
    }

    fn take_shown(&mut self, id: u64) -> Option<Session> {
        Some(self.watching(id)?.leave_removed_session())
    }

    fn prepare_calls(&mut self) {
        for slot in &mut self.windows {
            slot.app.prepare_lead_calls();
        }
    }

    fn occupied(&self, checks: &mut Windows) {
        for slot in &self.windows {
            checks.inspect(&slot.app);
        }
    }

    fn trash(&self, dir: &Path) -> Option<Bin> {
        (!crate::system::has_no_trash(dir, cfg!(windows))).then_some(crate::system::move_to_trash)
    }

    fn integrated(&mut self) {
        for slot in &mut self.windows {
            slot.app.refresh_integration();
        }
    }

    fn overview(&mut self) -> Overview {
        let mut overview = Overview::default();
        for slot in &mut self.windows {
            if slot.app.window.focused
                && slot.app.agent.chat.get().unseen.is_some()
                && super::presence::current() != Some(false)
            {
                slot.app.mark_agent_seen();
            }
            overview.sessions.extend(slot.app.agent_task_row());
            overview.terminals.extend(slot.app.agent_terminal_rows());
        }
        overview
    }

    fn rest(&mut self, now: Instant) -> Option<Instant> {
        (self.windows.iter_mut())
            .filter_map(|slot| slot.app.rest_agent(now))
            .min()
    }
}

/// 开着目录 `dir` 的窗口。
fn showing<'a>(windows: &'a mut [Slot], dir: &std::path::Path) -> Option<&'a mut App> {
    let slot = windows
        .iter_mut()
        .find(|slot| slot.app.shows_agent_dir(dir));
    slot.map(|slot| &mut slot.app)
}

//! 手机上收藏、标未读、改名、归档、删除和分叉整段会话。
//!
//! 会话可能在三个地方：窗口正在看、停放着、只有记录。只有记录的直接改记录，不停放起来：停放算打开，会清掉未读，目录不在了也
//! 停放不了。能做哪些见 [`crate::phone::manage`]，送出去以后可能变了，做之前都再看一次。

use alula_agent::sessions::Change;
use alula_remote::{Call, Can, Code, Failure, Manage, Reply, RequestKey, Server};

use crate::chat::fork::record_source;
use crate::chat::phone::{phone_id, record_in, session_id};
use crate::chat::{Record, Session, saved};
use crate::host::{Event, Host, Lent, Shell, blank};
use crate::phone::shelf::RecordKey;
use crate::tasks::DeleteTarget;
use crate::tasks::delete::DeletePlace;

/// 会话在哪里。
enum Found {
    /// 窗口正在看，或停放着。
    Live(u64),
    Saved(Box<Record>),
}

fn gone() -> Failure {
    Failure::new(Code::NotFound, "no such session")
}

fn not_now() -> Failure {
    Failure::new(Code::NotPossible, "not possible now")
}

/// 有后台任务在跑，手机还没提醒过用户。
fn still_running() -> Failure {
    Failure::new(Code::BackgroundRunning, "background tasks are running")
}

/// 做到了，还是现在做不了。
fn check(done: bool) -> Result<(), Failure> {
    done.then_some(()).ok_or_else(not_now)
}

fn find_record((backend, session): &RecordKey) -> Result<Box<Record>, Failure> {
    (saved::Saved::load().sessions.into_iter())
        .find(|r| r.backend == *backend && r.session == *session)
        .map(Box::new)
        .ok_or_else(gone)
}

/// 编号是 `name` 的已归档的记录。
fn find_archived(name: &str) -> Result<Box<Record>, Failure> {
    let record = find_record(&record_in(name).ok_or_else(gone)?)?;
    Some(record).filter(|r| r.archived).ok_or_else(gone)
}

impl<S: Shell> Host<'_, S> {
    /// 做管理会话的 `call` 并答复；不是这一类的原样还回来。
    pub(super) fn phone_manage(
        &mut self,
        server: &Server,
        key: RequestKey,
        call: Call,
    ) -> Option<(RequestKey, Call)> {
        let done = |result: Result<(), Failure>| result.map(|()| Reply::Done);
        let deleting = match &call {
            Call::Manage {
                session,
                what: what @ Manage::Delete { forever, .. },
            } => {
                let found = self.found(session);
                let found = found.and_then(|found| self.warned(found, what));
                Some((found.and_then(|found| self.target(&found)), *forever))
            }
            Call::DeleteArchived { record, forever } => {
                let target = find_archived(record).map(|r| DeleteTarget::from(&*r));
                Some((target, *forever))
            }
            _ => None,
        };
        let result = if let Some((target, forever)) = deleting {
            match target.and_then(|target| self.phone_delete(&target, forever)) {
                // 等后台做完再答复，见 `phone_deleted`。
                Ok(Some(record)) => {
                    self.hub().phone.deleting.push((record, key));
                    self.publish_phone(true);
                    return None;
                }
                Ok(None) => Ok(Reply::Done),
                Err(why) => Err(why),
            }
        } else {
            match call {
                Call::Manage { session, what } => {
                    let found = self.found(&session);
                    let found = found.and_then(|found| self.warned(found, &what));
                    done(found.and_then(|found| self.phone_change(found, what)))
                }
                Call::Fork { session, at: None } => {
                    let found = self.found(&session);
                    found.and_then(|found| self.phone_fork_all(found))
                }
                Call::Archived => Ok(self.phone_archived()),
                Call::Restore { record } => self.phone_restore(&record),
                call => return Some((key, call)),
            }
        };
        self.0.redraw();
        self.publish_phone(true);
        server.reply(key, result);
        None
    }

    /// 约定里编号是 `id` 的会话在哪里。
    fn found(&mut self, id: &str) -> Result<Found, Failure> {
        if let Ok(id) = self.with_phone_session(id, |session| session.id) {
            return Ok(Found::Live(id));
        }
        let id = session_id(id).ok_or_else(gone)?;
        let key = self.hub().phone.shelf.key(id).cloned().ok_or_else(gone)?;
        // 列出以后可能刚在电脑上打开，那时它有新的编号。
        let Lent { hub, windows, .. } = self.0.lend();
        let open = (windows.iter().map(|session| &**session))
            .chain(hub.parked())
            .any(|session| session.record_key().as_ref() == Some(&key));
        if open || hub.deleting(key.0, &key.1) {
            return Err(gone());
        }
        find_record(&key).map(Found::Saved)
    }

    /// 做 `what` 会结束后台任务而没提醒过用户时不做：手机列出以后才开始跑的，它还不知道。
    fn warned(&mut self, found: Found, what: &Manage) -> Result<Found, Failure> {
        if let Found::Live(id) = found
            && what.unwarned()
            && self.live(id, |session| session.background_running())?
        {
            return Err(still_running());
        }
        Ok(found)
    }

    fn target(&mut self, found: &Found) -> Result<DeleteTarget, Failure> {
        match found {
            Found::Saved(record) => Ok((&**record).into()),
            Found::Live(id) => self.live(*id, |session| DeleteTarget::from(&*session)),
        }
    }

    /// 对开着的会话 `id` 做 `f`。
    fn live<R>(&mut self, id: u64, f: impl FnOnce(&mut Session) -> R) -> Result<R, Failure> {
        self.with_phone_session(&phone_id(id), f)
    }

    fn phone_change(&mut self, found: Found, what: Manage) -> Result<(), Failure> {
        match (found, what) {
            (Found::Live(id), Manage::Pin(on)) => {
                let key = self.live(id, |session| session.record_key())?;
                let (backend, id) = key.ok_or_else(not_now)?;
                check(saved::edit(backend, &id, |r| r.set_pinned(on)))
            }
            (Found::Live(id), Manage::Unread(on)) => {
                check(!self.0.shows(id))?;
                check(self.live(id, |session| session.mark_unread(on))?)
            }
            (Found::Live(id), Manage::Rename(name)) => self.live(id, |s| s.rename(&name)),
            (Found::Live(id), Manage::Archive { .. }) => self.archive_live(id),
            (Found::Saved(r), Manage::Pin(on)) => {
                check(saved::edit(r.backend, &r.session, |r| r.set_pinned(on)))
            }
            (Found::Saved(r), Manage::Unread(on)) => {
                check(saved::edit(r.backend, &r.session, |r| r.set_unread(on)))
            }
            (Found::Saved(r), Manage::Rename(name)) => {
                let mut hub = self.hub();
                hub.rename_record(r.backend, &r.session, &name, Some(&r.title));
                Ok(())
            }
            (Found::Saved(r), Manage::Archive { .. }) => {
                check(saved::edit(r.backend, &r.session, |r| r.set_archived(true)))?;
                (self.hub()).sync(r.backend, &r.session, Change::Archive(true));
                Ok(())
            }
            // 在 `phone_delete` 里做。
            (_, Manage::Delete { .. }) => Err(not_now()),
        }
    }

    /// 归档开着的会话 `id`：结束它的进程；窗口正在看它时，窗口换成新的一段。
    fn archive_live(&mut self, id: u64) -> Result<(), Failure> {
        check(self.live(id, |session| session.links.worker.is_none())?)?;
        if !self.0.shows(id) {
            return check(self.hub().archive_by_id(id));
        }
        let record = self.live(id, |session| session.archive())?;
        let record = record.ok_or_else(not_now)?;
        let mut old = self.0.take_shown(id).ok_or_else(gone)?;
        old.stop();
        (self.hub()).sync(old.backend, &record, Change::Archive(true));
        Ok(())
    }

    /// 从现在的末尾分叉，另开一段。
    fn phone_fork_all(&mut self, found: Found) -> Result<Reply, Failure> {
        let next = match found {
            Found::Live(id) => self.live(id, |session| session.forked_whole())?,
            Found::Saved(record) => Some(blank().forked(record_source(&record))),
        };
        let next = next.ok_or_else(not_now)?;
        if !winc_backend::fs::is_dir(&next.dir) {
            return Err(Failure::new(Code::NotFound, "the folder is gone"));
        }
        let id = self.hub().hold_started(next);
        // 启动不了时原因写在对话里，可以在那里重试。
        let _ = self.warm(id);
        self.publish_phone(true);
        Ok(Reply::Started(phone_id(id)))
    }

    // ---- 已归档的 ----

    fn phone_archived(&mut self) -> Reply {
        let mut archive = self.hub().phone_archive();
        self.place_phone(archive.sessions.iter_mut().map(|one| &mut one.project));
        Reply::Archive(archive)
    }

    fn phone_restore(&mut self, record: &str) -> Result<Reply, Failure> {
        let record = find_archived(record)?;
        let (backend, id) = (record.backend, record.session);
        check(saved::edit(backend, &id, |r| r.set_archived(false)))?;
        (self.hub()).sync(backend, &id, Change::Archive(false));
        // 先列出来再答复：设备收到编号就能打开。
        self.publish_phone(true);
        let listed = self.hub().phone.shelf.id(&(backend, id)).ok_or_else(gone)?;
        Ok(Reply::Started(phone_id(listed)))
    }

    // ---- 删除 ----

    /// 删除 `target`。永久删除在后台做，返回在等的是哪条记录。
    fn phone_delete(
        &mut self,
        target: &DeleteTarget,
        forever: bool,
    ) -> Result<Option<RecordKey>, Failure> {
        let record = (target.session.as_ref())
            .and_then(|id| find_record(&(target.backend, id.clone())).ok());
        let place = {
            let Lent { hub, windows, .. } = self.0.lend();
            let here = (windows.iter().map(|session| &**session)).find(|s| target.is(s));
            let can = hub.can_delete(target, here, record.as_deref());
            let need = match forever {
                true => Can::DeleteForever,
                false => Can::Delete,
            };
            check(can.contains(&need))?;
            let records = record.as_deref().map_or(&[][..], std::slice::from_ref);
            hub.delete_place(target, here, records)
        };
        let post = self.0.post();
        check(!forever || post.is_some())?;
        let old = match (place, target.id) {
            (Some(DeletePlace::Current), Some(id)) => Some(self.0.take_shown(id).ok_or_else(gone)?),
            (Some(DeletePlace::Parked(id)), _) => self.hub().take_id(id),
            (Some(DeletePlace::Saved), _) => None,
            _ => return Err(not_now()),
        };
        let job = self.hub().begin_delete(target, old, forever);
        let (Some(job), Some(post)) = (job, post) else {
            return Ok(None);
        };
        let program = self.0.lend().settings.program(job.backend);
        let waiting = (job.backend, job.session.clone());
        winc_editor::background::spawn_blocking(move || {
            let result = job.run(program);
            post(Event::Deleted(job.backend, job.session, result));
        });
        Ok(Some(waiting))
    }

    /// 后台永久删除有了结果：手机在等的就答复。
    pub(crate) fn phone_deleted(&mut self, record: &RecordKey, ok: bool) {
        let waiting: Vec<_> = {
            let mut hub = self.hub();
            (hub.phone.deleting)
                .extract_if(.., |(one, _)| one == record)
                .collect()
        };
        let Some(server) = self.phone_server().filter(|_| !waiting.is_empty()) else {
            return;
        };
        // 没删成的先列回去。
        self.publish_phone(true);
        for (_, key) in waiting {
            let result = match ok {
                true => Ok(Reply::Done),
                // 原因里可能有路径，只在电脑上显示。
                false => Err(Failure::new(Code::Failed, "the agent did not delete it")),
            };
            server.reply(key, result);
        }
    }
}

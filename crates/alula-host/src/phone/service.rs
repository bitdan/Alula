//! 手机远程的服务：按设置启动和停止，把会话的变化告诉它，在主线程上处理手机发来的请求（见
//! [`crate::phone`]）。
//!
//! 服务的线程不碰会话：它只发一个事件叫醒主线程（[`Event::Phone`]），请求在这里取、在这里答。

mod browse;
mod files;
mod finish;
mod issues;
mod manage;
mod progress;
mod quota;
mod schedules;
mod start;
mod transfer;

use std::io::{self, ErrorKind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alula_remote::{
    Access, Call, Code, Courier, Failure, Gallery, Options, PairingLink, Reason, Reply, Request,
    Server,
};
use winc_i18n::t;

use super::address::watch::Watch;
use super::address::{self, computer_name};
use super::awake::{self, Awake};
use super::images;
use super::store::Store;
use super::{Offer, Pairing, Phone, PhoneAction, Problem, Shown, Status};
use crate::Wake;
use crate::chat::phone::progress::pulls_summary;
use crate::chat::phone::{Talk, mode_in, phone_id, refused_out, sent_out, session_id};
use crate::chat::remote::{Op, Refused};
use crate::chat::{Session, raised, take_back};
use crate::data::testing;
use crate::host::{Event, Host, Post, Shell};
use crate::hub::NoticeKind;
use crate::media::Library;

/// 两次送状态至少隔这么久，中间的变化合并：流式回答每来几个字就有一个事件，不值得每次都把会话和
/// 条目比较一遍。约定里服务本来也隔 80 毫秒才发一次。
const PUBLISH: Duration = Duration::from_millis(80);

/// 这么久没有操作就当作人不在电脑前。
const AWAY: Duration = Duration::from_secs(2 * 60);

/// 只是「最近一次有动静」变了时，隔这么多毫秒才更新一次，免得回答时一直重发整个会话。
const TOUCHED: u64 = 10_000;

/// 设备没有切换到全自动的权限。
fn forbidden() -> Failure {
    Failure::new(Code::Forbidden, "full_auto access required")
}

fn problem(error: &io::Error) -> Problem {
    match error.kind() {
        ErrorKind::AddrInUse => Problem::PortInUse,
        ErrorKind::PermissionDenied => Problem::PortDenied,
        ErrorKind::InvalidData => Problem::Damaged,
        _ => Problem::Other(error.to_string()),
    }
}

impl<S: Shell> Host<'_, S> {
    // ---- 启动和停止 ----

    /// 现在应该在哪个端口上开着；不用开时为 `None`。
    fn phone_wanted(&mut self) -> Option<u16> {
        #[cfg(any(test, feature = "test-support"))]
        if self.hub().phone.test.is_some() {
            return Some(0);
        }
        self.phone_port_wanted()
    }

    fn phone_store(&mut self) -> Option<Store> {
        #[cfg(any(test, feature = "test-support"))]
        if testing() {
            return (self.hub().phone.test.clone()).map(Store::at);
        }
        Store::user()
    }

    /// 处理完一个事件后：让服务和设置一致，把变了的会话告诉它。
    pub(crate) fn settle_phone(&mut self) {
        let wanted = self.phone_wanted();
        let tried = self.hub().phone.tried;
        // 正在问能不能退出时不动它：用户可能取消。真的退出时见 `quit_phone`。
        if wanted != tried && !self.0.leaving() {
            self.stop_phone(Reason::Disabled);
            let stopping = {
                let phone = &mut self.hub().phone;
                (phone.stopping).take_if(|done| done.load(Ordering::Acquire));
                phone.stopping.is_some()
            };
            // 停好以后会再来一次。
            if let Some(port) = wanted.filter(|_| !stopping) {
                self.start_phone(port);
            }
        }
        let tailscale = self.0.lend().settings.phone_tailscale;
        if let Some(watch) = &mut self.hub().phone.watch {
            watch.set_tailscale(tailscale);
        }
        self.settle_transfers();
        self.answer_reverts();
        self.publish_phone(false);
        self.keep_awake();
    }

    /// 服务开着、有会话没做完时不让电脑休眠，都做完了就撤回。
    fn keep_awake(&mut self) {
        let mut hub = self.hub();
        let needed = hub.phone.server.is_some() && hub.open().any(awake::needs);
        if needed != hub.phone.awake.is_some() {
            hub.phone.awake = needed.then(Awake::new);
        }
    }

    /// 叫醒主线程的办法；还没来取时不重复叫。
    fn phone_waker(&mut self) -> Wake {
        let woken = Arc::clone(&self.hub().phone.woken);
        Box::new(waker(self.0.post(), woken))
    }

    fn start_phone(&mut self, port: u16) {
        let wake = self.phone_waker();
        let loopback = self.phone_loopback();
        let store = self.phone_store();
        let transfers = store.as_ref().map(transfer::open);
        // 设备一连上就可能发文件来。
        if let Some(transfers) = &transfers {
            transfers.set_folder(self.0.lend().settings.transfer_folder.clone());
        }
        let started = match store {
            Some(store) => {
                let options = Options {
                    port,
                    loopback,
                    name: computer_name(),
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                    too_large_text: t!("agent-phone-on-computer").to_owned(),
                    courier: (transfers.clone()).map(|all| Arc::new(all) as Arc<dyn Courier>),
                    gallery: (Library::user()).map(|all| Arc::new(all) as Arc<dyn Gallery>),
                };
                Server::start(options, Arc::new(store), wake)
            }
            None => Err(io::Error::other("no home directory")),
        };
        let failed = {
            let phone = &mut self.hub().phone;
            phone.tried = Some(port);
            match started {
                Ok(server) => {
                    phone.server = Some(Arc::new(server));
                    phone.transfers = transfers;
                    phone.status = Status::On;
                    None
                }
                Err(error) => {
                    let problem = problem(&error);
                    phone.status = Status::Failed(problem.clone());
                    Some(problem)
                }
            }
        };
        if let Some(problem) = failed {
            self.0.tell((NoticeKind::Error, problem.text(port)));
        }
        if !loopback {
            self.watch_addresses();
        }
        self.refresh_phone();
    }

    /// 服务开着时在后台看着本机的地址。
    fn watch_addresses(&mut self) {
        let Some(server) = self.phone_server() else {
            return;
        };
        let tailscale = self.0.lend().settings.phone_tailscale;
        let wake = self.phone_waker();
        self.hub().phone.watch = Watch::start(server.port(), tailscale, wake);
    }

    /// 停止服务。告诉各设备、等连接断开最多要一两秒，放在后台做。
    fn stop_phone(&mut self, reason: Reason) {
        let done = Arc::new(AtomicBool::new(false));
        let server = {
            let phone = &mut self.hub().phone;
            let server = phone.server.take();
            let stopping = match server {
                Some(_) => Some(Arc::clone(&done)),
                None => phone.stopping.take(),
            };
            let fresh = Phone {
                stopping,
                #[cfg(any(test, feature = "test-support"))]
                test: phone.test.take(),
                ..Phone::default()
            };
            *phone = fresh;
            server
        };
        let Some(server) = server.and_then(Arc::into_inner) else {
            return;
        };
        let wake = self.phone_waker();
        let stop = move || {
            server.stop(reason);
            done.store(true, Ordering::Release);
            wake();
        };
        let thread = std::thread::Builder::new().name("phone-stop".to_owned());
        // 开不了线程时闭包连同服务一起丢弃，照样会停止；只是没有人来说停好了，所以不用等。
        if thread.spawn(stop).is_err() {
            self.hub().phone.stopping = None;
        }
        self.0.redraw();
    }

    /// 应用要退出了：告诉各设备再走，最多等一秒左右。
    pub(crate) fn quit_phone(&mut self) {
        let server = self.hub().phone.server.take();
        if let Some(server) = server.and_then(Arc::into_inner) {
            server.stop(Reason::Quit);
        }
    }

    /// 只听回环地址。
    fn phone_loopback(&mut self) -> bool {
        testing() || self.0.lend().settings.phone_loopback
    }

    fn phone_server(&mut self) -> Option<Arc<Server>> {
        self.hub().phone.server.clone()
    }

    // ---- 送状态 ----

    fn refresh_presence(&mut self, server: &Server, at: Instant) {
        let present = self.0.system_present().unwrap_or_else(|| {
            self.0.focused()
                && self
                    .hub()
                    .phone
                    .touched
                    .is_some_and(|last| at < last + AWAY)
        });
        let mut hub = self.hub();
        hub.phone.probed = Some(at);
        hub.phone.present = present;
        server.set_present(present);
    }

    /// 把会话现在的样子告诉服务；离上次不到 [`PUBLISH`] 时先记着，到点再送。
    fn publish_phone(&mut self, now: bool) {
        let Some(server) = self.phone_server() else {
            return;
        };
        let at = Instant::now();
        let last = self.hub().phone.published;
        if let Some(next) = last
            .map(|last| last + PUBLISH)
            .filter(|next| at < *next && !now)
        {
            self.hub().phone.due = Some(next);
            return;
        }
        // 会话同时变了时，设备按新的在场状态决定要不要提醒。
        self.refresh_presence(&server, at);
        let post = self.0.post();
        let mut hub = self.hub();
        let hub = &mut *hub;
        (hub.phone.published, hub.phone.due) = (Some(at), None);
        let base = hub.phone.base;
        let live = (hub.open().filter_map(Session::record_key))
            .chain(hub.being_deleted().iter().cloned())
            .collect();
        let relisted = hub.phone.shelf.refresh(live);
        hub.phone.records.refresh();
        if relisted {
            hub.watch_phone_pulls();
        }
        let records = std::mem::take(&mut hub.phone.records);
        let mut known = std::mem::take(&mut hub.phone.shown);
        let mut homes = std::mem::take(&mut hub.phone.homes);
        let sessions: Vec<(&Session, bool)> = (hub.shown())
            .map(|session| (session, true))
            .chain(hub.parked().map(|session| (session, false)))
            .filter(|(session, _)| session.listed())
            .collect();
        let mut shown = std::collections::HashMap::with_capacity(sessions.len());
        let mut views: Vec<_> = (sessions.iter())
            .map(|(session, watched)| {
                let mut view = session.phone_view(&|at| Phone::millis(base, at));
                let record = session.record_key().and_then(|key| records.get(&key));
                view.can = hub.can_manage(session, *watched, record);
                view.pinned = record.is_some_and(|r| r.pinned);
                view.unread = record.is_some_and(|r| r.unread);
                view.pulls = record.and_then(|r| pulls_summary(&r.pulls));
                if let Some(old) = known.get(&session.id)
                    && view.touched.saturating_sub(old.touched) < TOUCHED
                {
                    view.touched = old.touched;
                }
                let talk = session.talk_stamp();
                let touched = view.touched;
                let done = session
                    .result_at
                    .filter(|_| view.state == alula_remote::State::Done)
                    .map(|end| {
                        let quiet = known
                            .get(&session.id)
                            .and_then(|old| old.done)
                            .filter(|(last, _)| *last == end)
                            .map_or(hub.phone.present, |(_, quiet)| quiet);
                        view.quiet_done = quiet;
                        (end, quiet)
                    });
                shown.insert(
                    session.id,
                    Shown {
                        touched,
                        talk,
                        done,
                    },
                );
                view
            })
            .chain(hub.phone.shelf.views().map(|(key, mut view)| {
                if let Some(record) = records.get(key) {
                    view.can = hub.can_manage_record(record);
                    (view.pinned, view.unread) = (record.pinned, record.unread);
                    view.pulls = pulls_summary(&record.pulls);
                }
                view
            }))
            .collect();
        let new = homes.place(views.iter_mut().filter_map(|view| view.project.as_mut()));
        if !new.is_empty() {
            let wake = waker(post, Arc::clone(&hub.phone.woken));
            homes.look_up(new, wake);
        }
        server.set_sessions(views);
        for (session, _) in sessions {
            let id = phone_id(session.id);
            if server.is_watched(&id) {
                let progress = session.phone_progress(&|at| Phone::millis(base, at));
                server.set_progress(&id, progress);
            }
            // 没有新内容的不用比较。
            let old = known.remove(&session.id).map(|old| old.talk);
            if old != Some(session.talk_stamp()) {
                server.update(&id, &Talk(session));
            }
        }
        (hub.phone.shown, hub.phone.homes) = (shown, homes);
        hub.phone.records = records;
    }

    /// 把 `projects` 从目录换成仓库；没查过的在后台查，查到了下次用。
    fn place_phone<'a>(&mut self, projects: impl Iterator<Item = &'a mut alula_remote::Project>) {
        let new = self.hub().phone.homes.place(projects);
        if !new.is_empty() {
            let wake = self.phone_waker();
            self.hub().phone.homes.look_up(new, wake);
        }
    }

    /// 每次等待事件之前：到点了就把攒着的变化送出去，返回下一次要来的时刻。
    pub(crate) fn phone_tick(&mut self, now: Instant) -> Option<Instant> {
        let next = |phone: &Phone| {
            let poll = phone
                .probed
                .filter(|_| phone.server.is_some())
                .map(|at| at + Duration::from_secs(2));
            phone.due.into_iter().chain(poll).min()
        };
        let due = next(&self.hub().phone)?;
        if now < due {
            return Some(due);
        }
        let publish = self.hub().phone.due.is_some_and(|at| at <= now);
        if publish {
            self.publish_phone(true);
        } else if let Some(server) = self.phone_server() {
            self.refresh_presence(&server, now);
        }
        next(&self.hub().phone)
    }

    // ---- 手机发来的 ----

    /// 服务叫了：处理完全部请求，刷新设备和配对的状态。
    pub(crate) fn phone_event(&mut self) {
        (self.hub().phone.woken).store(false, Ordering::Release);
        if let Some(server) = self.phone_server() {
            let addresses = (self.hub().phone.watch.as_ref()).and_then(Watch::take);
            if let Some(found) = addresses {
                // 一个也没找到多半是暂时断网：不告诉手机，它存着的留着。
                if let Ok(found) = &found {
                    server.set_addresses(found.iter().map(|a| a.text.clone()).collect());
                }
                self.hub().phone.addresses = Some(found);
                self.0.redraw();
            }
            self.answer_preview(&server);
            self.answer_browsed(&server);
            while let Some(request) = server.try_recv() {
                self.phone_request(&server, request);
            }
            self.publish_phone(true);
        }
        self.refresh_phone();
    }

    /// 会话 `id`，在窗口里或停放着；不给手机看的当作没有。
    fn with_phone_session<R>(
        &mut self,
        id: &str,
        f: impl FnOnce(&mut Session) -> R,
    ) -> Result<R, Failure> {
        let gone = || Failure::new(Code::NotFound, "no such session");
        let id = session_id(id).ok_or_else(gone)?;
        (self.hub().open_mut())
            .find(|session| session.id == id && session.listed())
            .map(f)
            .ok_or_else(gone)
    }

    /// `call` 是对一段只有记录的会话的：先停放起来；要看它时启动 Agent，由它送来以前的对话。
    fn open_record(&mut self, call: &Call) {
        let Some(id) = call.session().and_then(session_id) else {
            return;
        };
        let found = self.hub().unshelve(id);
        if found && matches!(call, Call::Load { .. }) {
            // 启动不了时原因写在对话里，手机上看得到。
            let _ = self.warm(id);
        }
    }

    fn phone_request(&mut self, server: &Server, request: Request) {
        let Request { key, device, call } = request;
        if let Call::PreviewArchived { record } = call {
            let wake = self.phone_waker();
            return self.phone_preview(server, key, device, &record, wake);
        }
        let Some((key, call)) = self.phone_manage(server, key, call) else {
            return;
        };
        let Some((key, call)) = self.phone_files(key, call) else {
            return;
        };
        let Some((key, call)) = self.phone_progress(key, call) else {
            return;
        };
        let Some((key, call)) = self.phone_finish(key, call) else {
            return;
        };
        let Some((key, call)) = self.phone_issues(key, call) else {
            return;
        };
        self.open_record(&call);
        if let Call::Load { session } = &call {
            // 找到了就在里面答复；没找到时编号还在，另外答复。
            let mut key = Some(key);
            let shown = self.with_phone_session(session, |session| {
                if let Some(key) = key.take() {
                    server.show(key, &Talk(session));
                }
            });
            if let (Err(why), Some(key)) = (shown, key) {
                server.reply(key, Err(why));
            }
            return;
        }
        if matches!(call, Call::Quota)
            && !testing()
            && quota::due(&mut self.hub().phone.quota_read, Instant::now())
        {
            return self.phone_quota(key);
        }
        if let Call::Folders { path } = call {
            return self.phone_browse(key, path);
        }
        let full_auto = || {
            let devices = server.devices();
            (devices.iter()).any(|d| d.id == device && d.access == Access::FullAuto)
        };
        let result = self.phone_call(call, &device, full_auto);
        server.reply(key, result);
    }

    /// 做一件设备 `device` 要做的事。`full_auto` 说它现在能不能切换到全自动。
    fn phone_call(
        &mut self,
        call: Call,
        device: &str,
        full_auto: impl Fn() -> bool,
    ) -> Result<Reply, Failure> {
        let id = call.session().unwrap_or_default().to_owned();
        let (op, mode) = match call {
            Call::Desktop(action) => {
                if action.installs() && !full_auto() {
                    return Err(forbidden());
                }
                self.count_active();
                return Ok(Reply::Desktop(self.0.desktop_update(action)));
            }
            Call::StartOptions => return Ok(self.phone_start_options()),
            Call::Schedule(command) => return self.phone_schedule(*command),
            Call::Quota => {
                return Ok(Reply::Quota(crate::quota::left(crate::chat::saved_now())));
            }
            Call::Start {
                start,
                sent,
                images,
            } => {
                let first = images::message(&start.text, images, false, sent);
                return self.phone_start(start, first, device, full_auto);
            }
            Call::Carry { agent, .. } => return self.phone_carry(&id, &agent),
            Call::Fork { at: Some(at), .. } => return self.phone_fork(&id, at),
            Call::Options { .. } => {
                let options = self.with_phone_session(&id, |s| s.phone_options())?;
                return Ok(Reply::Options(options));
            }
            Call::SetModel { model, effort, .. } => (Op::Model { model, effort }, None),
            Call::Load { .. }
            | Call::Folders { .. }
            | Call::Issues { .. }
            | Call::Issue { .. }
            | Call::Changes { .. }
            | Call::Diff { .. }
            | Call::File { .. }
            | Call::Output { .. }
            | Call::StopTask { .. }
            | Call::Pulls { .. }
            | Call::Finish { .. }
            | Call::Fork { .. }
            | Call::Manage { .. }
            | Call::PreviewArchived { .. }
            | Call::Archived
            | Call::Restore { .. }
            | Call::DeleteArchived { .. } => {
                return Err(Failure::new(Code::Failed, "not an operation"));
            }
            Call::Seen { .. } => {
                self.with_phone_session(&id, Session::seen_on_phone)?;
                return Ok(Reply::Done);
            }
            Call::Send {
                text,
                now,
                sent,
                images,
                ..
            } => {
                // 不能追加的 Agent 上，操作会悄悄改成排队：约定要求说明做不了。
                if now && !self.with_phone_session(&id, |session| session.can_steer())? {
                    return Err(Failure::new(Code::NotPossible, "this agent cannot steer"));
                }
                let message = images::message(&text, images, now, sent);
                (Op::Send(message), None)
            }
            Call::Stop { .. } => (Op::Stop, None),
            Call::SendNext { .. } => (Op::SendNext, None),
            Call::Answer { card, answer, .. } => {
                let op = self.with_phone_session(&id, |s| s.phone_answer(&card, answer))?;
                (op.map_err(|refused| refused_out(&refused, false))?, None)
            }
            Call::SetMode { mode, .. } => {
                // 服务按送出去的样子核对过；送出去以后 Agent 说的配置可能变了，再看一次现在的。
                let unasked = self.with_phone_session(&id, |s| s.phone_mode_unasked(&mode))?;
                if unasked && !full_auto() {
                    return Err(forbidden());
                }
                let op = match unasked {
                    true => Op::Raise {
                        mode: mode_in(&mode),
                        device: device.to_owned(),
                    },
                    false => Op::Mode(mode_in(&mode)),
                };
                (op, Some(mode))
            }
        };
        let sending = matches!(op, Op::Send(_));
        let release = matches!(op, Op::SendNext);
        let target = self.with_phone_session(&id, |session| session.id)?;
        match self.op(target, op) {
            Ok(done) => Ok(match mode {
                Some(mode) => Reply::Mode(mode),
                None if sending => Reply::Sent(sent_out(done)),
                None => Reply::Done,
            }),
            // 别处刚放行过：没有停着的了，约定里这是「现在做不了」。
            Err(Refused::Handled) if release => {
                Err(Failure::new(Code::NotPossible, "already released"))
            }
            Err(refused) => {
                let computer = self.with_phone_session(&id, |s| s.needs_computer());
                Err(refused_out(&refused, computer.unwrap_or(false)))
            }
        }
    }

    // ---- 电脑上点的 ----

    /// 做用户在电脑上（卡片里、终端里）要做的事。
    ///
    /// 发起配对的一方不再显示二维码时要用 [`PhoneAction::StopPairing`] 结束它；没有结束的五分钟后作废。
    pub fn phone_action(&mut self, action: PhoneAction) {
        match action {
            PhoneAction::Pair(access) => self.pair_phone(access),
            PhoneAction::Look => {}
            PhoneAction::StopPairing => {
                if let Some(server) = self.phone_server() {
                    server.cancel_pairing();
                }
                self.hub().phone.pairing = Pairing::Idle;
            }
            PhoneAction::Access(device, access) => {
                let saved = (self.phone_server()).map(|server| server.set_access(&device, access));
                if let Some(Err(error)) = saved {
                    let text = t!("agent-phone-access-unsaved", error = error.to_string());
                    self.0.tell((NoticeKind::Warning, text));
                }
            }
            PhoneAction::Revoke(device) => self.revoke_phone(&device),
            PhoneAction::Retry => self.hub().phone.tried = None,
            PhoneAction::Reset => {
                // 设备都不要了，由它们开启的也都切回去。
                let reset = (self.take_back_full_auto(None))
                    .and_then(|()| self.phone_store().map_or(Ok(()), |store| store.reset()));
                match reset {
                    Ok(()) => self.hub().phone.tried = None,
                    Err(error) => {
                        let text = t!("agent-phone-reset-failed", error = error.to_string());
                        self.0.tell((NoticeKind::Error, text));
                    }
                }
            }
        }
        self.refresh_phone();
        self.0.redraw();
    }

    fn pair_phone(&mut self, access: Access) {
        let Some(server) = self.phone_server() else {
            return;
        };
        let addresses = match self.phone_loopback() {
            true => Ok(vec![format!("127.0.0.1:{}", server.port())]),
            false => address::find(server.port(), self.0.lend().settings.phone_tailscale)
                .map(|found| found.into_iter().map(|a| a.text).collect()),
        };
        let pairing = match addresses {
            Err(why) => {
                server.cancel_pairing();
                Pairing::NoAddress(why)
            }
            Ok(addresses) => (server.begin_pairing(&addresses, access).ok())
                .and_then(|link| offer(&server, link, addresses))
                .map_or(Pairing::Failed, |offer| Pairing::Waiting(Box::new(offer))),
        };
        self.hub().phone.pairing = pairing;
    }

    /// 把由设备 `device`（`None` 是任何一台）开到全自动的会话切回去：开着的、停放的和只有记录的。
    ///
    /// # Errors
    ///
    /// 记录写不进去时返回错误；开着的已经切回。
    fn take_back_full_auto(&mut self, device: Option<&str>) -> io::Result<()> {
        let live: Vec<(u64, Op)> = (self.hub().open())
            .filter(|s| (s.raiser()).is_some_and(|by| device.is_none_or(|d| d == by)))
            .map(|s| (s.id, s.mode_after_revoke()))
            .collect();
        for (id, op) in live {
            // 进程已经结束的 Antigravity 会话切不了，它的全自动也随连接结束了。
            let _ = self.op(id, op);
        }
        take_back(device)
    }

    /// 撤销设备。先把由它开启的全自动切回去再撤销：中途退出时设备还在列表里，再撤销一次就行。
    fn revoke_phone(&mut self, device: &str) {
        let Some(server) = self.phone_server() else {
            return;
        };
        if let Err(error) = self.take_back_full_auto(Some(device)) {
            // 现在撤销的话，以后就不知道哪些会话是它开的了：先让它什么都做不了。
            let _ = server.set_access(device, Access::Read);
            let text = t!("agent-phone-revoke-failed", error = error.to_string());
            self.0.tell((NoticeKind::Error, text));
        } else if let Err(error) = server.revoke(device) {
            let text = t!("agent-phone-revoke-unsaved", error = error.to_string());
            self.0.tell((NoticeKind::Error, text));
        }
        self.publish_phone(true);
    }

    /// 各台设备开到全自动、现在仍是的会话有几段。
    fn count_raised(&mut self) -> std::collections::HashMap<String, usize> {
        let mut live = std::collections::HashSet::new();
        let mut found: Vec<String> = Vec::new();
        for session in self.hub().open() {
            found.extend(session.raiser().map(str::to_owned));
            live.extend(session.record_key());
        }
        for (backend, session, device) in raised() {
            if !live.contains(&(backend, session)) {
                found.push(device);
            }
        }
        let mut count = std::collections::HashMap::new();
        for device in found {
            *count.entry(device).or_default() += 1;
        }
        count
    }

    /// 重新读设备和配对的状态，变了就重画。
    fn refresh_phone(&mut self) {
        let Some(server) = self.phone_server() else {
            return;
        };
        let (devices, left) = (server.devices(), server.pairing());
        let open = self.0.shows_devices();
        let raised = if open {
            self.count_raised()
        } else {
            Default::default()
        };
        let changed = {
            let phone = &mut self.hub().phone;
            let mut changed = phone.devices != devices || phone.raised != raised;
            phone.raised = raised;
            if let (Pairing::Waiting(offer), None) = (&phone.pairing, left) {
                changed = true;
                phone.pairing = match devices.last() {
                    Some(device) if devices.len() > offer.known => {
                        Pairing::Paired(device.name.clone())
                    }
                    _ => Pairing::Expired,
                };
            }
            phone.devices = devices;
            changed
        };
        if changed {
            // 可能是连上了或都断开了：PR 的状态只在有设备连着时为手机查。
            self.hub().pull_checks.ask();
            self.0.redraw();
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
impl<S: Shell> Host<'_, S> {
    /// 测试用：同打开设置里的开关，端口是 `port`。
    pub fn start_phone_for_test(&mut self, port: u16) {
        self.start_phone(port);
    }

    /// 测试用：到了送状态的时刻就送，和 [`Host::tick`] 里的一样，不结束闲着的会话。
    pub fn phone_tick_for_test(&mut self) {
        self.phone_tick(Instant::now());
    }
}

/// 叫醒主线程的办法，见 [`Host::phone_waker`]。
fn waker(post: Option<Post>, woken: Arc<AtomicBool>) -> impl Fn() + Send + Sync {
    move || {
        if woken.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Some(post) = &post {
            post(Event::Phone);
        }
    }
}

/// 把配对链接画成二维码；放不下（不会发生：最多 8 个地址）或刚好过期时为 `None`。
fn offer(server: &Server, link: PairingLink, addresses: Vec<String>) -> Option<Offer> {
    let code = qrcodegen::QrCode::encode_text(link.as_str(), qrcodegen::QrCodeEcc::Medium).ok()?;
    Some(Offer {
        code,
        link,
        addresses,
        until: Instant::now() + server.pairing()?,
        known: server.devices().len(),
    })
}

#[cfg(test)]
mod tests;

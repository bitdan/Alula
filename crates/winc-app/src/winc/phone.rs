//! 手机远程在应用这一层的事：按设置启动和停止服务，把会话的变化告诉它，在界面线程上处理手机发来的
//! 请求（见 `crate::app::agent::phone`）。
//!
//! 服务的线程不碰会话：它只发一个事件叫醒界面线程（[`AgentEvent::Phone`]），请求在这里取、在这里答。

mod browse;
mod start;

use std::io::{self, ErrorKind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alula_remote::{
    Access, Call, Code, DEFAULT_PORT, Failure, Options, PairingLink, Reason, Reply, Request, Server,
};
use winc_i18n::t;
use winit::event::WindowEvent;
use winit::event_loop::EventLoopProxy;

use super::{Envelope, Recipient, Winc};
use crate::app::UserEvent;
use crate::app::agent::AgentEvent;
use crate::app::agent::chat::Session;
use crate::app::agent::chat::phone::{Talk, mode_in, phone_id, refused_out, sent_out, session_id};
use crate::app::agent::chat::remote::Op;
use crate::app::agent::chat::{raised, take_back};
use crate::app::agent::hub::NoticeKind;
use crate::app::agent::phone::address::{self, computer_name};
use crate::app::agent::phone::awake::{self, Awake};
use crate::app::agent::phone::images;
use crate::app::agent::phone::store::Store;
use crate::app::agent::phone::{Offer, Pairing, Phone, PhoneAction, Problem, Shown, Status};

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

impl Winc {
    // ---- 启动和停止 ----

    /// 现在应该在哪个端口上开着；不用开时为 `None`。
    fn phone_wanted(&self) -> Option<u16> {
        if self.left_screen {
            return None;
        }
        #[cfg(test)]
        if self.shared.agents.borrow().phone.test.is_some() {
            return Some(0);
        }
        let slot = (self.windows.iter())
            .find(|slot| slot.app.agent_wanted() && slot.app.config.agent.phone == Some(true))?;
        Some(slot.app.config.agent.phone_port.unwrap_or(DEFAULT_PORT))
    }

    fn phone_store(&self) -> Option<Store> {
        #[cfg(test)]
        return (self.shared.agents.borrow().phone.test.clone()).map(Store::at);
        #[cfg(not(test))]
        Store::user()
    }

    /// 处理完一个事件后：让服务和设置一致，把变了的会话告诉它。
    pub(super) fn settle_phone(&mut self) {
        let wanted = self.phone_wanted();
        let tried = self.shared.agents.borrow().phone.tried;
        // 正在逐个问窗口能不能退出时不动它：用户可能取消。真的退出时见 `quit_phone`。
        if wanted != tried && self.quitting.is_none() {
            self.stop_phone(Reason::Disabled);
            let stopping = {
                let phone = &mut self.shared.agents.borrow_mut().phone;
                (phone.stopping).take_if(|done| done.load(Ordering::Acquire));
                phone.stopping.is_some()
            };
            // 停好以后会再来一次。
            if let Some(port) = wanted.filter(|_| !stopping) {
                self.start_phone(port);
            }
        }
        let paired = matches!(
            self.shared.agents.borrow().phone.pairing,
            Pairing::Waiting(_)
        );
        // 显示二维码的卡片或窗口关掉了：一次性密码跟着作废。
        if paired && !(self.windows.iter()).any(|slot| slot.app.phone_panel_open()) {
            self.phone_action(PhoneAction::StopPairing);
        }
        self.publish_phone(false);
        self.keep_awake();
    }

    /// 服务开着、有会话没做完时不让电脑休眠，都做完了就撤回。
    fn keep_awake(&self) {
        let hub = &mut *self.shared.agents.borrow_mut();
        let needed = hub.phone.server.is_some()
            && (self.windows.iter())
                .map(|slot| &slot.app.agent.chat)
                .chain(hub.parked())
                .any(awake::needs);
        if needed != hub.phone.awake.is_some() {
            hub.phone.awake = needed.then(Awake::new);
        }
    }

    /// 叫醒界面线程的办法；还没来取时不重复叫。
    fn phone_waker(&self) -> impl Fn() + Send + Sync + use<> {
        let woken = Arc::clone(&self.shared.agents.borrow().phone.woken);
        waker(self.proxy.clone(), woken)
    }

    fn start_phone(&mut self, port: u16) {
        let wake = self.phone_waker();
        let started = match self.phone_store() {
            Some(store) => {
                let options = Options {
                    port,
                    loopback: cfg!(test),
                    name: computer_name(),
                    version: env!("CARGO_PKG_VERSION").to_owned(),
                    too_large_text: t!("agent-phone-on-computer").to_owned(),
                };
                Server::start(options, Arc::new(store), wake)
            }
            None => Err(io::Error::other("no home directory")),
        };
        let failed = {
            let phone = &mut self.shared.agents.borrow_mut().phone;
            phone.tried = Some(port);
            match started {
                Ok(server) => {
                    phone.server = Some(Arc::new(server));
                    phone.status = Status::On;
                    #[cfg(not(test))]
                    images::clean_later();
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
            self.tell(NoticeKind::Error, problem.text(port));
        }
        self.refresh_phone();
    }

    /// 停止服务。告诉各设备、等连接断开最多要一两秒，放在后台做。
    fn stop_phone(&mut self, reason: Reason) {
        let done = Arc::new(AtomicBool::new(false));
        let server = {
            let phone = &mut self.shared.agents.borrow_mut().phone;
            let server = phone.server.take();
            let stopping = match server {
                Some(_) => Some(Arc::clone(&done)),
                None => phone.stopping.take(),
            };
            let fresh = Phone {
                stopping,
                #[cfg(test)]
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
            self.shared.agents.borrow_mut().phone.stopping = None;
        }
        self.redraw_phone();
    }

    /// 应用要退出了：告诉各设备再走，最多等一秒左右。
    pub(super) fn quit_phone(&mut self) {
        let server = self.shared.agents.borrow_mut().phone.server.take();
        if let Some(server) = server.and_then(Arc::into_inner) {
            server.stop(Reason::Quit);
        }
    }

    fn phone_server(&self) -> Option<Arc<Server>> {
        self.shared.agents.borrow().phone.server.clone()
    }

    // ---- 送状态 ----

    /// 把会话现在的样子告诉服务；离上次不到 [`PUBLISH`] 时先记着，到点再送。
    fn publish_phone(&mut self, now: bool) {
        let Some(server) = self.phone_server() else {
            return;
        };
        let at = Instant::now();
        let hub = &mut *self.shared.agents.borrow_mut();
        if let Some(next) = (hub.phone.published)
            .map(|last| last + PUBLISH)
            .filter(|next| at < *next && !now)
        {
            hub.phone.due = Some(next);
            return;
        }
        (hub.phone.published, hub.phone.due) = (Some(at), None);
        // 先说人在不在：会话同时变了时，设备按新的决定要不要提醒。
        let focused = (self.windows.iter()).any(|slot| slot.app.window.focused);
        hub.phone.present = focused && (hub.phone.touched).is_some_and(|last| at < last + AWAY);
        server.set_present(hub.phone.present);
        let base = hub.phone.base;
        let open = (self.windows.iter()).map(|slot| &slot.app.agent.chat);
        let live = (open.chain(hub.parked()).filter_map(Session::record_key))
            .chain(hub.being_deleted().iter().cloned())
            .collect();
        hub.phone.shelf.refresh(live);
        let mut known = std::mem::take(&mut hub.phone.shown);
        let mut homes = std::mem::take(&mut hub.phone.homes);
        let sessions: Vec<&Session> = (self.windows.iter())
            .map(|slot| &slot.app.agent.chat)
            .chain(hub.parked())
            .filter(|session| session.listed())
            .collect();
        let mut shown = std::collections::HashMap::with_capacity(sessions.len());
        let mut views: Vec<_> = (sessions.iter())
            .map(|session| {
                let mut view = session.phone_view(&|at| Phone::millis(base, at));
                if let Some(old) = known.get(&session.id)
                    && view.touched.saturating_sub(old.touched) < TOUCHED
                {
                    view.touched = old.touched;
                }
                let talk = session.talk_stamp();
                let touched = view.touched;
                shown.insert(session.id, Shown { touched, talk });
                view
            })
            .chain(hub.phone.shelf.views())
            .collect();
        let new = homes.place(&mut views);
        if !new.is_empty() {
            let wake = waker(self.proxy.clone(), Arc::clone(&hub.phone.woken));
            homes.look_up(new, wake);
        }
        server.set_sessions(views);
        for session in sessions {
            // 没有新内容的不用比较。
            let old = known.remove(&session.id).map(|old| old.talk);
            if old != Some(session.talk_stamp()) {
                server.update(&phone_id(session.id), &Talk(session));
            }
        }
        (hub.phone.shown, hub.phone.homes) = (shown, homes);
    }

    /// 每次等待事件之前：到点了就把攒着的变化送出去，返回下一次要来的时刻。
    pub(super) fn phone_tick(&mut self, now: Instant) -> Option<Instant> {
        let next = |phone: &Phone| {
            let away = phone.touched.filter(|_| phone.present);
            phone.due.into_iter().chain(away.map(|at| at + AWAY)).min()
        };
        let due = next(&self.shared.agents.borrow().phone)?;
        if now < due {
            return Some(due);
        }
        self.publish_phone(true);
        next(&self.shared.agents.borrow().phone)
    }

    /// 记下最近一次操作键盘或鼠标的时刻，用来判断人在不在电脑前。
    pub(crate) fn note_presence(&mut self, event: &WindowEvent) {
        if matches!(
            event,
            WindowEvent::Focused(true)
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::Ime(_)
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::Touch(_)
        ) {
            self.shared.agents.borrow_mut().phone.touched = Some(Instant::now());
        }
    }

    // ---- 手机发来的 ----

    /// 服务叫了：处理完全部请求，刷新设备和配对的状态。
    pub(super) fn phone_event(&mut self) {
        (self.shared.agents.borrow().phone.woken).store(false, Ordering::Release);
        if let Some(server) = self.phone_server() {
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
        let mut hub = self.shared.agents.borrow_mut();
        (self.windows.iter_mut())
            .map(|slot| &mut slot.app.agent.chat)
            .chain(hub.parked_mut())
            .find(|session| session.id == id && session.listed())
            .map(f)
            .ok_or_else(gone)
    }

    /// `call` 是对一段只有记录的会话的：先停放起来；要看它时启动 Agent，由它送来以前的对话。
    fn open_record(&mut self, call: &Call) {
        let Some(id) = call.session().and_then(session_id) else {
            return;
        };
        let open: Vec<_> = (self.windows.iter())
            .filter_map(|slot| slot.app.agent.chat.record_key())
            .collect();
        let found = self.shared.agents.borrow_mut().unshelve(id, &open);
        if found && matches!(call, Call::Load { .. }) {
            // 启动不了时原因写在对话里，手机上看得到。
            let _ = self.warm_agent_session(id);
        }
    }

    fn phone_request(&mut self, server: &Server, request: Request) {
        let Request { key, device, call } = request;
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
            Call::StartOptions => return Ok(self.phone_start_options()),
            Call::Start { start, sent } => return self.phone_start(start, sent, device, full_auto),
            Call::Carry { agent, .. } => return self.phone_carry(&id, &agent),
            Call::Options { .. } => {
                let options = self.with_phone_session(&id, |s| s.phone_options())?;
                return Ok(Reply::Options(options));
            }
            Call::SetModel { model, effort, .. } => (Op::Model { model, effort }, None),
            Call::Load { .. } | Call::Folders { .. } => {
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
        match self.agent_op(target, op) {
            Ok(done) => Ok(match mode {
                Some(mode) => Reply::Mode(mode),
                None if sending => Reply::Sent(sent_out(done)),
                None => Reply::Done,
            }),
            // 别处刚放行过：没有停着的了，约定里这是「现在做不了」。
            Err(crate::app::agent::chat::remote::Refused::Handled) if release => {
                Err(Failure::new(Code::NotPossible, "already released"))
            }
            Err(refused) => {
                let computer = self.with_phone_session(&id, |s| s.needs_computer());
                Err(refused_out(&refused, computer.unwrap_or(false)))
            }
        }
    }

    // ---- 窗口里点的 ----

    /// 做窗口里点的事。
    pub(super) fn phone_action(&mut self, action: PhoneAction) {
        match action {
            PhoneAction::Pair(access) => self.pair_phone(access),
            PhoneAction::Look => {}
            PhoneAction::StopPairing => {
                if let Some(server) = self.phone_server() {
                    server.cancel_pairing();
                }
                self.shared.agents.borrow_mut().phone.pairing = Pairing::Idle;
            }
            PhoneAction::Access(device, access) => {
                let saved = (self.phone_server()).map(|server| server.set_access(&device, access));
                if let Some(Err(error)) = saved {
                    let text = t!("agent-phone-access-unsaved", error = error.to_string());
                    self.tell(NoticeKind::Warning, text);
                }
            }
            PhoneAction::Revoke(device) => self.revoke_phone(&device),
            PhoneAction::Retry => self.shared.agents.borrow_mut().phone.tried = None,
            PhoneAction::Reset => {
                // 设备都不要了，由它们开启的也都切回去。
                let reset = (self.take_back_full_auto(None))
                    .and_then(|()| self.phone_store().map_or(Ok(()), |store| store.reset()));
                match reset {
                    Ok(()) => self.shared.agents.borrow_mut().phone.tried = None,
                    Err(error) => {
                        let text = t!("agent-phone-reset-failed", error = error.to_string());
                        self.tell(NoticeKind::Error, text);
                    }
                }
            }
        }
        self.refresh_phone();
        self.redraw_phone();
    }

    fn pair_phone(&mut self, access: Access) {
        let Some(server) = self.phone_server() else {
            return;
        };
        let addresses = match cfg!(test) {
            true => Ok(vec![format!("127.0.0.1:{}", server.port())]),
            false => address::find(server.port()),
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
        self.shared.agents.borrow_mut().phone.pairing = pairing;
    }

    /// 把由设备 `device`（`None` 是任何一台）开到全自动的会话切回去：开着的、停放的和只有记录的。
    ///
    /// # Errors
    ///
    /// 记录写不进去时返回错误；开着的已经切回。
    fn take_back_full_auto(&mut self, device: Option<&str>) -> io::Result<()> {
        let live: Vec<(u64, Op)> = {
            let hub = self.shared.agents.borrow();
            (self.windows.iter())
                .map(|slot| &slot.app.agent.chat)
                .chain(hub.parked())
                .filter(|s| (s.raiser()).is_some_and(|by| device.is_none_or(|d| d == by)))
                .map(|s| (s.id, s.mode_after_revoke()))
                .collect()
        };
        for (id, op) in live {
            // 进程已经结束的 Antigravity 会话切不了，它的全自动也随连接结束了。
            let _ = self.agent_op(id, op);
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
            self.tell(NoticeKind::Error, text);
        } else if let Err(error) = server.revoke(device) {
            let text = t!("agent-phone-revoke-unsaved", error = error.to_string());
            self.tell(NoticeKind::Error, text);
        }
        self.publish_phone(true);
    }

    /// 各台设备开到全自动、现在仍是的会话有几段。
    fn count_raised(&self) -> std::collections::HashMap<String, usize> {
        let mut live = std::collections::HashSet::new();
        let mut found: Vec<String> = Vec::new();
        let hub = self.shared.agents.borrow();
        let windows = self.windows.iter().map(|slot| &slot.app.agent.chat);
        for session in windows.chain(hub.parked()) {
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
        let open = (self.windows.iter()).any(|slot| slot.app.phone_panel_open());
        let raised = if open {
            self.count_raised()
        } else {
            Default::default()
        };
        let changed = {
            let phone = &mut self.shared.agents.borrow_mut().phone;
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
            self.redraw_phone();
        }
    }

    fn redraw_phone(&mut self) {
        for slot in &mut self.windows {
            slot.app.request_redraw();
        }
    }
}

/// 叫醒界面线程的办法，见 [`Winc::phone_waker`]。
fn waker(
    proxy: Option<EventLoopProxy<Envelope>>,
    woken: Arc<AtomicBool>,
) -> impl Fn() + Send + Sync {
    let proxy = std::sync::Mutex::new(proxy);
    move || {
        if woken.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(proxy) = proxy.lock()
            && let Some(proxy) = proxy.as_ref()
        {
            let _ = proxy.send_event(Envelope {
                to: Recipient::Active,
                event: UserEvent::Agent(AgentEvent::Phone),
            });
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

//! 服务的启动和停止，以及调用方用的接口。

use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token, Waker};

use crate::conn;
use crate::device::{Access, Device, Storage};
use crate::hub::{Hub, Line, Reason, Reply, Request, RequestKey, Timing};
use crate::media::Gallery;
use crate::message::Failure;
use crate::mirror::Conversation;
use crate::pairing::PairingLink;
use crate::progress::Progress;
use crate::session::Session;
use crate::transfer::Courier;

/// 接受连接出错（例如句柄用完了）以后，隔这么久再试。
const RETRY: Duration = Duration::from_millis(200);

/// 启动服务的参数。
#[derive(Debug, Clone)]
pub struct Options {
    /// 端口，默认 [`crate::DEFAULT_PORT`]；0 是随便一个空闲的，只适合测试。
    pub port: u16,
    /// 只听本机的回环地址，测试用：不会弹出防火墙的提示。
    pub loopback: bool,
    /// 电脑的名字，显示在 App 上。
    pub name: String,
    /// Alula 的版本号。
    pub version: String,
    /// 卡片太大、放不进消息时显示的说明，例如「内容太长，请到电脑上处理」。
    pub too_large_text: String,
    /// 设备互传由谁来做；没有时不支持，设备上没有入口。
    pub courier: Option<Arc<dyn Courier>>,
    /// 对话里的图片由谁来给；没有时取图回 `unknown_op`。
    pub gallery: Option<Arc<dyn Gallery>>,
}

/// 运行中的服务；丢弃时按 [`Reason::Quit`] 停止。
///
/// 除了 [`Server::stop`]（最多等一两秒）和改设备列表的几个（要写文件），都很快，可以在界面线程上
/// 调用。
pub struct Server {
    port: u16,
    hub: Arc<Hub>,
    waker: Arc<Waker>,
    accept: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl Server {
    /// 启动服务。第一次启动时生成电脑的私钥并存下来。
    ///
    /// 有请求要处理，或设备、配对的状态变了时，在后台线程上调用 `wake`；它只能通知界面线程，不能
    /// 等界面线程，也不能调用这个服务。界面线程随后调用 [`Server::try_recv`] 取完全部请求，需要时
    /// 重新读 [`Server::devices`] 和 [`Server::pairing`]。
    ///
    /// # Errors
    ///
    /// 端口被占用（[`ErrorKind::AddrInUse`]）、私钥或设备列表读写失败时返回错误。
    pub fn start(
        options: Options,
        storage: Arc<dyn Storage>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Server> {
        Self::start_with(options, storage, Box::new(wake), Timing::default())
    }

    pub(crate) fn start_with(
        options: Options,
        storage: Arc<dyn Storage>,
        wake: Box<dyn Fn() + Send + Sync>,
        timing: Timing,
    ) -> io::Result<Server> {
        let mut listeners = bind(options.port, options.loopback)?;
        let port = match listeners.first() {
            Some(listener) => listener.local_addr()?.port(),
            None => return Err(ErrorKind::AddrNotAvailable.into()),
        };
        let hub = Arc::new(Hub::new(storage, wake, &options, timing)?);
        hub.begin_transfers()?;
        let poll = Poll::new()?;
        for (n, listener) in listeners.iter_mut().enumerate() {
            (poll.registry()).register(listener, Token(n), Interest::READABLE)?;
        }
        let waker = Arc::new(Waker::new(poll.registry(), Token(listeners.len()))?);
        let accept = {
            let hub = hub.clone();
            Builder::new()
                .name("remote-accept".to_owned())
                .spawn(move || accept(&hub, &listeners, poll))?
        };
        Ok(Server {
            port,
            hub,
            waker,
            accept: Some(accept),
        })
    }

    /// 监听的端口。
    pub fn port(&self) -> u16 {
        self.port
    }

    /// 各连接一共停下来等过几次。
    #[cfg(test)]
    pub(crate) fn waits(&self) -> u64 {
        self.hub.waits.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 停止：告诉各设备原因，断开，等全部线程结束。对方不配合时最多等一秒左右。
    pub fn stop(mut self, reason: Reason) {
        self.shut_down(reason);
    }

    fn shut_down(&mut self, reason: Reason) {
        let Some(accept) = self.accept.take() else {
            return;
        };
        self.hub.stop(reason);
        let _ = self.waker.wake();
        let _ = accept.join();
        if let Some(courier) = &self.hub.courier {
            courier.end();
        }
        self.hub.save_seen();
    }

    /// 开始配对，返回画成二维码的链接；以前的一次性密码作废。`addresses` 是「主机:端口」，按推荐
    /// 顺序，最多用前 8 个；`access` 是配上以后给的权限。
    ///
    /// # Errors
    ///
    /// 系统随机源不可用时返回错误。
    pub fn begin_pairing(&self, addresses: &[String], access: Access) -> io::Result<PairingLink> {
        self.hub.begin_pairing(addresses, access)
    }

    /// 关掉了二维码的窗口：一次性密码作废。
    pub fn cancel_pairing(&self) {
        self.hub.cancel_pairing();
    }

    /// 一次性密码还能用多久。配上了、过期了、输错太多次或没在配对时返回 `None`。
    pub fn pairing(&self) -> Option<Duration> {
        self.hub.pairing()
    }

    /// 配过对的设备，按配对的先后。
    pub fn devices(&self) -> Vec<Device> {
        self.hub.devices()
    }

    /// 改设备的权限，马上生效；没有这台设备时什么也不做。
    ///
    /// # Errors
    ///
    /// 设备列表没存下时返回错误：这次已经生效，下次启动会变回去。
    pub fn set_access(&self, device: &str, access: Access) -> io::Result<()> {
        self.hub.set_access(device, access)
    }

    /// 撤销设备，马上断开；它发来的、还没取走的请求也不再送出。
    ///
    /// 由它开启的全自动会话要由调用方先切回去：哪台设备开的（[`Request::device`]）要和会话的权限模式
    /// 存在一起才不会漏，服务不记。
    ///
    /// # Errors
    ///
    /// 设备列表没存下时返回错误：这次已经断开，但下次启动它又能连，要告诉用户。
    pub fn revoke(&self, device: &str) -> io::Result<()> {
        self.hub.revoke(device)
    }

    /// 有没有人正在用电脑上的 Alula：在的时候设备不用提醒。没变时不会送出。
    pub fn set_present(&self, present: bool) {
        self.hub.set_present(present);
    }

    /// 电脑现在的地址，写成「主机:端口」，按推荐顺序，最多用前 8 个：告诉各设备，以后换了地址不用重新
    /// 配对。空的不送，设备接着用原来的；没变时也不会送出。只听回环地址时不要调用。
    pub fn set_addresses(&self, addresses: Vec<String>) {
        self.hub.set_addresses(addresses);
    }

    /// 会话列表现在的样子：全部会话都要给，不在里面的就是没了。先后没有含义。没变的不会送出。
    pub fn set_sessions(&self, sessions: Vec<Session>) {
        self.hub.set_sessions(sessions);
    }

    /// 对话有变化时调用，`now` 是它现在的样子。没有设备在看时马上返回，所以每次有变化都可以调用。
    pub fn update(&self, session: &str, now: &dyn Conversation) {
        self.hub.update(session, now);
    }

    /// 有没有设备打开着这段会话：没有时不用算它的进度。
    pub fn is_watched(&self, session: &str) -> bool {
        self.hub.is_watched(session)
    }

    /// 计划、子代理和后台任务现在的样子，只送给打开着这段会话、要进度的设备。没变的不会送出。
    pub fn set_progress(&self, session: &str, now: Progress) {
        self.hub.set_progress(session, now);
    }

    /// 取一个等着处理的请求。
    pub fn try_recv(&self) -> Option<Request> {
        self.hub.next_request()
    }

    /// 答复 [`crate::Call::Load`]：交回对话现在的样子。会话不在了时用 [`Server::reply`] 答复
    /// [`crate::Code::NotFound`]。
    pub fn show(&self, key: RequestKey, now: &dyn Conversation) {
        self.hub.show(key, now);
    }

    /// 答复请求。可以隔一会儿再答复，例如等 Agent 确认；设备断开了也要答复，它重连后会来问结果。
    pub fn reply(&self, key: RequestKey, result: Result<Reply, Failure>) {
        self.hub.reply(key, result);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shut_down(Reason::Quit);
    }
}

/// 监听 IPv4 和 IPv6。系统没有 IPv6 时只听 IPv4。
fn bind(port: u16, loopback: bool) -> io::Result<Vec<TcpListener>> {
    let at = |ip: IpAddr, port| TcpListener::bind(SocketAddr::new(ip, port));
    if loopback {
        return Ok(vec![at(Ipv4Addr::LOCALHOST.into(), port)?]);
    }
    let v6 = match at(Ipv6Addr::UNSPECIFIED.into(), port) {
        Ok(listener) => listener,
        Err(e) if e.kind() == ErrorKind::AddrInUse => return Err(e),
        Err(_) => return Ok(vec![at(Ipv4Addr::UNSPECIFIED.into(), port)?]),
    };
    let port = v6.local_addr()?.port();
    match at(Ipv4Addr::UNSPECIFIED.into(), port) {
        Ok(v4) => Ok(vec![v6, v4]),
        // Windows 以外，IPv6 的监听默认也收 IPv4，再听一次会说端口被占用。
        Err(e) if e.kind() == ErrorKind::AddrInUse && !cfg!(windows) => Ok(vec![v6]),
        Err(e) => Err(e),
    }
}

/// 来源地址能不能连：只有回环、局域网和 Tailscale。
pub(crate) fn allowed(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

/// 接受连接的线程；停止时等全部连接的线程结束再返回。
fn accept(hub: &Arc<Hub>, listeners: &[TcpListener], mut poll: Poll) {
    let mut events = Events::with_capacity(8);
    let mut threads: Vec<JoinHandle<()>> = Vec::new();
    let mut retry = None;
    while hub.stopping().is_none() {
        // 出错时先歇一会儿：没接下来的连接不会再通知一次。
        if poll.poll(&mut events, retry).is_err() {
            std::thread::sleep(RETRY);
        }
        retry = None;
        threads.retain(|thread| !thread.is_finished());
        for listener in listeners {
            while hub.stopping().is_none() {
                match listener.accept() {
                    Ok((stream, from)) => {
                        if allowed(from.ip()) {
                            threads.extend(serve(hub, stream, from.ip().to_canonical()));
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    // 还没接下来对方就断开了。
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::ConnectionAborted
                                | ErrorKind::ConnectionReset
                                | ErrorKind::Interrupted
                        ) => {}
                    Err(_) => {
                        retry = Some(RETRY);
                        break;
                    }
                }
            }
        }
    }
    for thread in threads {
        let _ = thread.join();
    }
}

/// 给一个连接开线程；连接太多或系统资源不够时直接断开。
fn serve(hub: &Arc<Hub>, stream: TcpStream, ip: IpAddr) -> Option<JoinHandle<()>> {
    let poll = Poll::new().ok()?;
    let line = Arc::new(Line::new(Waker::new(poll.registry(), conn::WAKE).ok()?));
    let id = hub.join(ip, line.clone())?;
    let thread = {
        let hub = hub.clone();
        Builder::new()
            .name("remote-conn".to_owned())
            .spawn(move || conn::run(&hub, stream, &line, poll, id))
    };
    if thread.is_err() {
        hub.leave(id);
    }
    thread.ok()
}

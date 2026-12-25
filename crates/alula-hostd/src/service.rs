//! 没有窗口的外壳和主循环，照 [`alula_host::host`] 说的转。
//!
//! 日志写到标准错误，只有服务自己的事：启动、退出、配对和撤销。核心给用户的提示里可能有会话的名字，
//! 也就是对话的开头，所以不写出来；命令行发起的事引起的提示交给那个终端。

use std::ops::DerefMut;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use alula_host::AgentSettings;
use alula_host::host::{Event, Host, Lent, Post, Shell};
use alula_host::hub::{AgentHub, Notice};
use alula_host::phone::{Offer, Pairing, PhoneAction, Status};
use alula_remote::{Access, Device};
use winc_config::Json;
use winc_i18n::t;

use crate::cli::Ask;
use crate::control::{Answer, Said};
use crate::log;
use crate::setup::Approvals;

/// 送回主线程的。
pub enum Message {
    /// 核心的事件。
    Host(Event),
    /// 编号为参数的命令连接上的事。
    Control(u64, Said),
    /// 要退出了。
    Quit,
}

/// 外壳：核心的状态、设置和批准记录。
struct Core {
    hub: AgentHub,
    settings: AgentSettings,
    approvals: Approvals,
    post: Post,
    /// 还没处理的提示。
    told: Vec<Notice>,
}

impl Shell for Core {
    type Approvals = Approvals;

    fn lend(&mut self) -> Lent<'_, impl DerefMut<Target = AgentHub>> {
        Lent {
            hub: &mut self.hub,
            settings: &self.settings,
            windows: Vec::new(),
        }
    }

    fn approvals(
        &mut self,
    ) -> Option<(
        impl DerefMut<Target = AgentHub>,
        &AgentSettings,
        &mut Approvals,
    )> {
        Some((&mut self.hub, &self.settings, &mut self.approvals))
    }

    fn post(&self) -> Option<Post> {
        Some(Arc::clone(&self.post))
    }

    fn leaving(&self) -> bool {
        false
    }

    fn tell(&mut self, notice: Notice) {
        self.told.push(notice);
    }

    /// 会话有了新情况：手机上看得到，不用再说。
    fn parked_news(&mut self, _id: u64, _news: Option<Notice>) {}

    fn home(&self) -> Option<PathBuf> {
        self.settings.home.clone()
    }
}

/// 正在等手机扫码的命令。
struct Waiting {
    id: u64,
    answer: Answer,
    /// 二维码什么时候作废。
    until: Instant,
}

/// 运行中的服务。
pub struct Service {
    core: Core,
    messages: Receiver<Message>,
    waiting: Option<Waiting>,
}

impl Service {
    /// 启动手机服务。
    ///
    /// # Errors
    ///
    /// 手机服务没能启动时返回原因。
    pub fn start(
        settings: AgentSettings,
        approvals: Approvals,
        (sender, messages): (Sender<Message>, Receiver<Message>),
    ) -> Result<Self, String> {
        let wanted = settings.phone_port().unwrap_or_default();
        let mut service = Self {
            core: Core {
                hub: AgentHub::default(),
                settings,
                approvals,
                // 主循环结束以后没有人收，不要紧。
                post: Arc::new(move |event| _ = sender.send(Message::Host(event))),
                told: Vec::new(),
            },
            messages,
            waiting: None,
        };
        service.host().settle();
        let phone = &service.core.hub.phone;
        match (&phone.status, &phone.server) {
            (Status::Failed(problem), _) => return Err(problem.text(wanted)),
            (_, Some(server)) => log(&t!(
                "host-started",
                port = server.port().to_string(),
                count = phone.devices.len()
            )),
            _ => {}
        }
        Ok(service)
    }

    fn host(&mut self) -> Host<'_, Core> {
        Host::new(&mut self.core)
    }

    /// 主循环，直到要退出。
    pub fn run(mut self) {
        while self.turn() {}
        log(t!("host-stopping"));
        if let Some(mut waiting) = self.waiting.take() {
            (waiting.answer)(&error(t!("host-stopping")));
        }
        self.host().stop();
        log(t!("host-stopped"));
    }

    /// 等一次、做一轮，返回假时该退出了。
    fn turn(&mut self) -> bool {
        let wake = self.host().tick();
        let until = self.waiting.as_ref().map(|waiting| waiting.until);
        let first = match wake.into_iter().chain(until).min() {
            None => (self.messages.recv()).map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => (self.messages).recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        let first = match first {
            Ok(first) => first,
            Err(RecvTimeoutError::Disconnected) => return false,
            Err(RecvTimeoutError::Timeout) => {
                self.check_code();
                return true;
            }
        };
        let messages: Vec<Message> = std::iter::once(first)
            .chain(self.messages.try_iter())
            .collect();
        for message in messages {
            match message {
                Message::Host(event) => self.host().event(event),
                Message::Control(id, Said::Ask(ask, answer)) => self.asked(id, ask, answer),
                Message::Control(id, Said::Gone) => self.gone(id),
                Message::Quit => return false,
            }
            self.follow_pairing();
        }
        self.host().settle();
        self.drop_notices();
        true
    }

    /// 提示的文字不进日志，只说有过。
    fn drop_notices(&mut self) {
        if !std::mem::take(&mut self.core.told).is_empty() {
            log(t!("host-notice-hidden"));
        }
    }

    // ---- 命令 ----

    fn asked(&mut self, id: u64, ask: Ask, mut answer: Answer) {
        // 之前的提示和这条命令无关。
        self.drop_notices();
        let reply = match ask {
            Ask::Pair(access) => return self.pair(id, access, answer),
            Ask::Devices => {
                // 在线的变化随事件来，这时已经是新的。
                let devices = self.core.hub.phone.devices.iter().map(device_out);
                Json::object([("devices", Json::Array(devices.collect()))])
            }
            Ask::Revoke(name) => match self.revoke(&name) {
                Ok(name) => Json::object([("revoked", Json::String(name))]),
                Err(why) => error(&why),
            },
            Ask::Access(name, access) => match self.change_access(&name, access) {
                Ok(name) => Json::object([
                    ("changed", Json::String(name)),
                    ("access", Json::String(access_text(access).to_owned())),
                ]),
                Err(why) => error(&why),
            },
            Ask::Status => {
                let phone = &self.core.hub.phone;
                let port = phone.server.as_ref().map_or(0, |server| server.port());
                let version = winc_version::product::BUILD_VERSION;
                Json::object([
                    ("version", Json::String(version.to_owned())),
                    ("port", Json::Number(port.into())),
                    ("paired", Json::Number(phone.devices.len() as f64)),
                    ("online", Json::Number(phone.online() as f64)),
                ])
            }
        };
        answer(&reply);
    }

    fn pair(&mut self, id: u64, access: Access, mut answer: Answer) {
        // 一次只有一个二维码，后来的换掉先来的。
        self.end_pairing();
        self.host().phone_action(PhoneAction::Pair(access));
        let why = match &self.core.hub.phone.pairing {
            Pairing::Waiting(offer) => {
                let until = offer.until;
                if answer(&offer_out(offer)) {
                    log(t!("host-pair-started"));
                    self.waiting = Some(Waiting { id, answer, until });
                } else {
                    self.host().phone_action(PhoneAction::StopPairing);
                }
                return;
            }
            Pairing::NoAddress(why) => why.text().to_owned(),
            _ => t!("agent-phone-pair-failed").to_owned(),
        };
        answer(&error(&why));
    }

    /// 结束正在进行的配对，一次性密码作废。
    fn end_pairing(&mut self) {
        if let Some(mut waiting) = self.waiting.take() {
            self.host().phone_action(PhoneAction::StopPairing);
            (waiting.answer)(&error(t!("agent-phone-expired")));
            log(t!("host-pair-ended"));
        }
    }

    /// 连接 `id` 断开了：是它在配对时就不配了。
    fn gone(&mut self, id: u64) {
        if self.waiting.as_ref().is_some_and(|w| w.id == id) {
            // 可能刚好配上。
            self.follow_pairing();
            self.end_pairing();
        }
    }

    /// 二维码到期了，让核心再看一次。
    fn check_code(&mut self) {
        let now = Instant::now();
        let Some(waiting) = self.waiting.as_mut().filter(|w| w.until <= now) else {
            return;
        };
        // 核心的钟差一点点时过一会儿再来。
        waiting.until = now + Duration::from_secs(1);
        self.host().event(Event::Phone);
        self.follow_pairing();
    }

    /// 配上了或作废了就告诉等着的命令。
    fn follow_pairing(&mut self) {
        let done = match &self.core.hub.phone.pairing {
            _ if self.waiting.is_none() => return,
            Pairing::Waiting(_) => return,
            Pairing::Paired(name) => {
                log(&t!("host-paired", name = name.as_str()));
                Json::object([("paired", Json::String(name.clone()))])
            }
            _ => {
                log(t!("host-pair-ended"));
                error(t!("agent-phone-expired"))
            }
        };
        if let Some(mut waiting) = self.waiting.take() {
            (waiting.answer)(&done);
        }
        // 连同链接一起丢掉。
        self.core.hub.phone.pairing = Pairing::Idle;
    }

    /// 把名字或编号是 `given` 的设备的权限改成 `access`，马上生效，返回它的名字。
    fn change_access(&mut self, given: &str, access: Access) -> Result<String, String> {
        let device = find(&self.core.hub.phone.devices, given)?;
        let (id, name) = (device.id.clone(), device.name.clone());
        self.host().phone_action(PhoneAction::Access(id, access));
        let told: Vec<String> = (std::mem::take(&mut self.core.told).into_iter())
            .map(|(_, text)| text)
            .collect();
        if !told.is_empty() {
            return Err(told.join("\n"));
        }
        let access = access_text(access);
        log(&t!(
            "host-access-changed",
            name = name.as_str(),
            access = access
        ));
        Ok(name)
    }

    /// 撤销名字或编号是 `given` 的设备，返回它的名字。
    fn revoke(&mut self, given: &str) -> Result<String, String> {
        let device = find(&self.core.hub.phone.devices, given)?;
        let (id, name) = (device.id.clone(), device.name.clone());
        self.host().phone_action(PhoneAction::Revoke(id.clone()));
        // 没做成的原因说给发起的终端。
        let told = std::mem::take(&mut self.core.told);
        let left = self.core.hub.phone.devices.iter().any(|d| d.id == id);
        if !left {
            log(&t!("host-revoked", name = name.as_str()));
        }
        if left || !told.is_empty() {
            let why = told.into_iter().map(|(_, text)| text);
            let failed = left.then(|| t!("host-revoke-failed", name = name.as_str()));
            return Err(failed.into_iter().chain(why).collect::<Vec<_>>().join("\n"));
        }
        Ok(name)
    }
}

/// 名字或编号（可以只写开头几位）是 `given` 的那台设备。
fn find<'a>(devices: &'a [Device], given: &str) -> Result<&'a Device, String> {
    /// 编号至少写这么多位，免得名字打错时撤错。
    const SHORTEST: usize = 6;
    let by_id = |d: &&Device| given.len() >= SHORTEST && d.id.starts_with(given);
    let named: Vec<&Device> = devices.iter().filter(|d| d.name == given).collect();
    let found = match named.is_empty() {
        true => devices.iter().filter(by_id).collect(),
        false => named,
    };
    match found[..] {
        [device] => Ok(device),
        [] => Err(t!("host-device-unknown", name = given)),
        _ => Err(t!("host-device-ambiguous", name = given)),
    }
}

fn error(why: &str) -> Json {
    Json::object([("error", Json::String(why.to_owned()))])
}

fn device_out(device: &Device) -> Json {
    Json::object([
        ("id", Json::String(device.id.clone())),
        ("name", Json::String(device.name.clone())),
        ("platform", Json::String(device.platform.clone())),
        (
            "access",
            Json::String(access_text(device.access).to_owned()),
        ),
        ("online", Json::Bool(device.online)),
    ])
}

fn access_text(access: Access) -> &'static str {
    match access {
        Access::Read => t!("agent-phone-access-read"),
        Access::Operate => t!("agent-phone-access-operate"),
        Access::FullAuto => t!("agent-phone-access-full"),
    }
}

/// 后面还有一行，说配上了没有。
fn offer_out(offer: &Offer) -> Json {
    let addresses = offer.addresses.iter().cloned().map(Json::String);
    Json::object([
        ("more", Json::Bool(true)),
        ("code", Json::String(drawing(offer))),
        ("link", Json::String(offer.link.as_str().to_owned())),
        ("addresses", Json::Array(addresses.collect())),
    ])
}

/// 二维码画成文字：一个字符是上下两格，深色的格子画出来，四周留白。
fn drawing(offer: &Offer) -> String {
    /// 四周留几格。
    const MARGIN: i32 = 2;
    let size = offer.code.size();
    let mut drawn = String::new();
    for y in (-MARGIN..size + MARGIN).step_by(2) {
        for x in -MARGIN..size + MARGIN {
            let dark = |y| offer.code.get_module(x, y);
            drawn.push(match (dark(y), dark(y + 1)) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        drawn.push('\n');
    }
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_found_only_when_there_is_no_doubt() {
        let device = |id: &str, name: &str| Device {
            id: id.to_owned(),
            name: name.to_owned(),
            platform: "android".to_owned(),
            access: Access::Read,
            paired: 0,
            online: false,
            via: None,
            seen: None,
        };
        let devices = [
            device("abcdef1", "phone"),
            device("abcdef2", "tablet"),
            device("xyz1234", "tablet"),
        ];
        let id = |given: &str| find(&devices, given).map(|d| d.id.as_str()).ok();
        assert_eq!(id("phone"), Some("abcdef1"));
        assert_eq!(id("xyz123"), Some("xyz1234"));
        assert_eq!(id("abcdef2"), Some("abcdef2"));
        for given in ["tablet", "abcdef", "xyz", "", "Phone"] {
            assert_eq!(id(given), None, "{given}");
        }
    }
}

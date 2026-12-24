//! 用 XDG 桌面门户的 `Inhibit`，GNOME、KDE 等都支持。

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, Value};

/// 门户的标志：不要休眠。
const SUSPEND: u32 = 4;

/// 丢弃时后台线程断开连接，门户随之撤回请求。
#[derive(Debug)]
pub(super) struct Request(#[allow(dead_code, reason = "只为了丢弃时叫醒线程")] Sender<()>);

impl Request {
    /// 门户可能很慢，放在后台问。
    pub(super) fn new() -> Option<Self> {
        let (held, dropped) = channel();
        std::thread::Builder::new()
            .name("keep-awake".to_owned())
            .spawn(move || {
                let _ = hold(&dropped);
            })
            .ok()?;
        Some(Self(held))
    }
}

/// 提出请求，一直等到 [`Request`] 被丢弃。
fn hold(dropped: &Receiver<()>) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let portal = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Inhibit",
    )?;
    let options = HashMap::from([("reason", Value::from("Agent sessions are running"))]);
    let request: OwnedObjectPath = portal.call("Inhibit", &("", SUSPEND, options))?;
    // 从不发送，只会因为另一头被丢弃而返回。
    let _ = dropped.recv();
    let request = Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        request,
        "org.freedesktop.portal.Request",
    )?;
    request.call("Close", &())
}

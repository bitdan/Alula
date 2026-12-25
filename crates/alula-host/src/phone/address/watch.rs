//! 在后台看着本机的地址，变了就说一声：由服务告诉各手机，换了地址不用重新配对；也显示在卡片上。
//!
//! 读网卡可能要等系统，不能放在界面线程或连接线程上。各系统的通知方式都不一样，这里隔一会儿读一次。

use std::net::IpAddr;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use super::{LocalAddress, NoAddress, find};

/// 本机的地址，或者为什么没有。
pub(crate) type Found = Result<Vec<LocalAddress>, NoAddress>;

/// 隔这么久读一次。
const INTERVAL: Duration = Duration::from_secs(10);

/// 后台线程；丢弃时它就结束，不等它。
#[derive(Debug)]
pub(crate) struct Watch {
    /// 用户填写的 Tailscale 地址。
    tailscale: Option<IpAddr>,
    changed: Sender<Option<IpAddr>>,
    found: Arc<Mutex<Option<Found>>>,
}

impl Watch {
    /// 开始看着；端口是 `port`。第一次读到和以后变了时调用 `wake`，再用 [`Watch::take`] 取。
    /// 开不了线程时返回 `None`：手机接着用原来的地址。
    pub(crate) fn start(
        port: u16,
        tailscale: Option<IpAddr>,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        let (changed, changes) = mpsc::channel();
        let found = Arc::<Mutex<Option<Found>>>::default();
        let out = Arc::clone(&found);
        let watch = move || {
            let (mut tailscale, mut last) = (tailscale, None);
            loop {
                let now = Some(find(port, tailscale));
                if now != last {
                    last.clone_from(&now);
                    *out.lock().unwrap_or_else(PoisonError::into_inner) = now;
                    wake();
                }
                match changes.recv_timeout(INTERVAL) {
                    Ok(new) => tailscale = new,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        };
        let thread = std::thread::Builder::new().name("phone-addresses".to_owned());
        thread.spawn(watch).ok()?;
        Some(Self {
            tailscale,
            changed,
            found,
        })
    }

    /// 用户填写的 Tailscale 地址现在是 `tailscale`；变了就马上再读一次。
    pub(crate) fn set_tailscale(&mut self, tailscale: Option<IpAddr>) {
        if std::mem::replace(&mut self.tailscale, tailscale) != tailscale {
            let _ = self.changed.send(tailscale);
        }
    }

    /// 上次取走以后变了的话，现在的地址。
    pub(crate) fn take(&self) -> Option<Found> {
        (self.found.lock().unwrap_or_else(PoisonError::into_inner)).take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_tells_the_addresses_and_follows_the_setting() {
        let (wake, woken) = mpsc::channel();
        let ip = |text: &str| Some(text.parse().unwrap());
        let start = ip("100.101.2.3");
        let mut watch = Watch::start(27866, start, move || wake.send(()).unwrap()).unwrap();
        let next = |watch: &Watch| {
            woken.recv_timeout(Duration::from_secs(30)).unwrap();
            let found = watch.take().unwrap().unwrap();
            found.into_iter().map(|a| a.text).collect::<Vec<_>>()
        };
        assert!(next(&watch).contains(&"100.101.2.3:27866".to_owned()));
        assert_eq!(watch.take(), None);
        // 设置改了马上再读，不用等到下一次。
        watch.set_tailscale(ip("100.101.2.4"));
        let now = next(&watch);
        assert!(now.contains(&"100.101.2.4:27866".to_owned()));
        assert!(!now.contains(&"100.101.2.3:27866".to_owned()));
    }
}

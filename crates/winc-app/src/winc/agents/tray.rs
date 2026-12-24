//! 托盘图标在应用这一层的事（见 `crate::app::agent::tray`）：窗口都关掉时放上，有窗口打开时去掉，
//! 处理在图标上点的「打开」和「退出」。

use alula_host::host::Host;
use winc_i18n::t;

use crate::app::agent::hub::NoticeKind;
use crate::app::agent::tray::TrayAction;
use crate::winc::{Recipient, Winc, WindowKey, WindowProxy};

impl Winc {
    /// 关着的编辑窗口；还有编辑窗口开着时为 `None`。
    fn closed_editor(&self) -> Option<WindowKey> {
        let mut editors = (self.windows.iter()).filter(|slot| !slot.app.is_settings_window());
        let first = editors.next().filter(|slot| slot.app.window.hidden)?;
        editors
            .all(|slot| slot.app.window.hidden)
            .then_some(first.key)
    }

    /// 处理完一个事件后：让图标和窗口的情况一致。
    pub(super) fn settle_tray(&mut self) {
        let closed = self.closed_editor().filter(|_| !self.left_screen);
        if closed.is_none() {
            self.shared.agents.borrow_mut().tray.hide();
            if !self.left_screen {
                // 窗口已经用别的方式打开了。
                for slot in &mut self.windows {
                    slot.app.agent.left = None;
                }
            }
            return;
        }
        let proxy = self.proxy.clone().map(|inner| WindowProxy {
            to: Recipient::Active,
            inner,
        });
        let failed = {
            let mut hub = self.shared.agents.borrow_mut();
            if hub.tray.shown() || !hub.tray.usable() {
                return;
            }
            let shown = hub.tray.show(proxy);
            let left = hub.active() > 0;
            hub.tray.introduce(left);
            !shown
        };
        // 没有图标就没有办法回来：窗口重新打开，下次关闭照旧退出。
        if failed && self.reopen_closed() {
            self.tell_agent_notice(NoticeKind::Warning, t!("agent-tray-failed").to_owned());
        }
    }

    /// 留在托盘时重新打开窗口，返回是否打开了；不在托盘里时什么也不做。
    pub(in crate::winc) fn return_from_tray(&mut self) -> bool {
        let shown = self.shared.agents.borrow().tray.shown();
        shown && self.reopen_closed()
    }

    /// 重新打开关着的窗口；有编辑窗口开着时返回假。
    fn reopen_closed(&mut self) -> bool {
        let Some(key) = self.closed_editor() else {
            return false;
        };
        if let Some(app) = self.by_key(key) {
            app.return_from_tray();
        }
        self.shared.agents.borrow_mut().tray.hide();
        self.activate(key);
        self.refresh_shared();
        true
    }

    /// 在图标上点了 `action`。
    pub(in crate::winc) fn tray_action(&mut self, action: TrayAction) {
        match action {
            TrayAction::Open => {
                if !self.return_from_tray()
                    && let Some(app) = (self.recent_editor_key(true)).and_then(|k| self.by_key(k))
                {
                    app.raise();
                }
            }
            TrayAction::Quit => {
                // 有 Agent 没做完时要先问：把窗口照原样打开，在上面问，取消了就留在那里。
                if self.shared.agents.borrow().active() > 0 {
                    self.return_from_tray();
                    Host::new(self).count_active();
                }
                if let Some(app) = self.active_editor_key().and_then(|key| self.by_key(key)) {
                    app.request_quit();
                }
            }
        }
    }
}

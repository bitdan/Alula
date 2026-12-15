//! 各窗口和停放的 Agent 会话（见 `crate::app::agent::hub`）在应用这一层的事：把事件交给会话现在的
//! 主人、告诉用户后台的进展、结束闲着的进程。

use std::time::Instant;

use winc_i18n::t;

use super::Winc;
use crate::app::agent::hub::NoticeKind;

impl Winc {
    /// 会话 `id` 来了事件：看着它的窗口处理，没有时由停放它的 `AgentHub` 处理。
    pub(super) fn agent_session(&mut self, id: u64) {
        let mut windows = self.windows.iter_mut();
        if let Some(slot) = windows.find(|slot| slot.app.agent.chat.id == id) {
            slot.app.poll_agent_chat();
            return;
        }
        let news = self.shared.agents.borrow_mut().poll(id);
        if news.is_some() {
            // 开着的会话菜单里有停放着的会话的状态。
            for slot in &mut self.windows {
                slot.app.refresh_agent_sessions_menu();
            }
        }
        if let Some((kind, text)) = news.flatten() {
            self.tell(kind, text);
        }
    }

    /// 处理完一个事件后：刷新没做完的会话数；刚关掉的窗口留下了会话时说一声。
    pub(super) fn settle_agents(&mut self) {
        let count = (self.windows.iter())
            .filter(|slot| slot.app.agent_active())
            .count();
        let left = {
            let mut hub = self.shared.agents.borrow_mut();
            hub.set_in_windows(count);
            hub.take_left()
        };
        if let Some(count) = left {
            self.tell(NoticeKind::Info, t!("agent-chat-left", count = count));
        }
    }

    /// 在最近用过的编辑窗口里提示；都关着（macOS）时不提示。
    fn tell(&mut self, kind: NoticeKind, text: String) {
        if let Some(app) = (self.recent_editor_key(true)).and_then(|key| self.by_key(key)) {
            app.notify(kind, text);
        }
    }

    /// 结束闲够久的会话的进程，返回下一次要看的时刻；设置关掉时停放的全部结束。
    pub(super) fn rest_agents(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let mut hub = self.shared.agents.borrow_mut();
        if !self.windows.iter().any(|slot| slot.app.agent_wanted()) {
            hub.stop_all();
        }
        let windows = (self.windows.iter_mut()).filter_map(|slot| slot.app.rest_agent(now));
        windows.chain(hub.rest(now)).min()
    }

    /// 退出：结束全部会话的进程。
    pub(super) fn stop_agents(&mut self) {
        self.shared.agents.borrow_mut().stop_all();
        for slot in &mut self.windows {
            slot.app.stop_agent_session();
        }
    }
}

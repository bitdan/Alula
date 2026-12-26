//! 窗口自己的按钮和按编号的操作怎么落到窗口的会话上，见 [`super`]。

use super::{Done, Launcher, Op, Refused};
use crate::app::App;
use crate::app::agent::chat::options::OptionKind;
use crate::app::lifecycle::notice::NoticeKind;

impl App {
    pub(in crate::app::agent::chat) fn agent_launcher(&self) -> Launcher {
        Launcher {
            waker: self.agent_waker(),
            settings: self.agent_settings(),
            cwd: Some(self.agent_cwd()),
            follow_record: false,
            usual: true,
            denied: None,
        }
    }

    /// 启动选中的 Agent，`resume` 是要续上的历史会话；失败时提示，返回是否启动了。
    pub(in crate::app::agent) fn start_agent_chat(&mut self, resume: Option<&str>) -> bool {
        let launcher = self.agent_launcher();
        let started = launcher.start(&mut self.agent.chat.get_mut(), resume);
        self.tell_agent_not_started(&started);
        started.is_ok()
    }

    /// 上次没打开成，再打开一次。
    pub(in crate::app::agent::chat) fn reopen_agent_chat(&mut self) {
        let launcher = self.agent_launcher();
        let started = self.agent.chat.get_mut().retry_open(&launcher);
        self.tell_agent_not_started(&started);
    }

    /// 启动失败时提示；面板开着时卡片已经说了。
    pub(in crate::app::agent::chat) fn tell_agent_not_started<T>(
        &mut self,
        result: &Result<T, Refused>,
    ) {
        if let Err(Refused::NotStarted(message)) = result
            && !self.agent_chat_shown()
        {
            self.notify(NoticeKind::Error, message.clone());
        }
    }

    /// 窗口自己的按钮和输入框：对正在看的会话做 `op`。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub(in crate::app::agent::chat) fn run_agent_op(&mut self, op: Op) -> Result<Done, Refused> {
        let launcher = self.agent_launcher();
        let result = self.agent.chat.get_mut().run(op, &launcher);
        self.tell_agent_not_started(&result);
        self.request_redraw();
        result
    }

    /// 在菜单里选了 `kind` 的第 `index` 项。执行者的权限是固定的，点了没有反应。
    pub(in crate::app::agent::chat) fn choose_agent_setting(
        &mut self,
        kind: OptionKind,
        index: usize,
    ) {
        let launcher = self.agent_launcher();
        let _ = self
            .agent
            .chat
            .get_mut()
            .choose_option(kind, index, &launcher);
        self.request_redraw();
    }

    /// 按编号的操作落在这个窗口的会话上。不动输入框、附件和滚动位置。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub(crate) fn run_agent_op_by_id(
        &mut self,
        op: Op,
        denied: Option<Refused>,
    ) -> Result<Done, Refused> {
        if matches!(op, Op::Mode(_)) {
            self.load_agent_saved_if_blank();
        }
        let launcher = self.agent_launcher_by_id(denied);
        let result = self.agent.chat.get_mut().run_by_id(op, &launcher);
        self.request_redraw();
        result
    }

    /// 窗口的会话要做 `op`，进程没在运行时先按它的记录启动，返回是否刚启动。
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    pub(crate) fn open_agent_by_id(
        &mut self,
        op: &Op,
        denied: Option<Refused>,
    ) -> Result<bool, Refused> {
        if !self.agent.chat.get().needs_process(op) {
            return Ok(false);
        }
        self.load_agent_saved_if_blank();
        let launcher = self.agent_launcher_by_id(denied);
        self.request_redraw();
        self.agent.chat.get_mut().ensure_open(&launcher)
    }

    fn agent_launcher_by_id(&self, denied: Option<Refused>) -> Launcher {
        Launcher {
            follow_record: true,
            usual: false,
            denied,
            ..self.agent_launcher()
        }
    }

    /// 面板还没打开过的空白会话：先读出记下来的 Agent 和权限，不然会用上默认的。
    fn load_agent_saved_if_blank(&mut self) {
        let chat = self.agent.chat.get();
        if chat.entries.is_empty() && chat.chat.is_none() && chat.record_id().is_none() {
            drop(chat);
            self.load_agent_saved();
        }
    }
}

//! 会话提供的动态选项只在本连接生效，尤其不能用上次的授权范围覆盖新会话。
use super::{
    EntryKind, Session,
    flow::Submission,
    options::{MenuItem, OptionKind, effort_label, mode_text},
    remote::{Done, Refused},
    wording,
};
use alula_agent::chat::{Backend, Capability, Choice, FULL_AUTO, Input, SessionOptions, Settings};
use winc_i18n::t;

/// 登录 `backend` 的命令。设置里指定了程序时用它；路径里有空格时各种终端的写法不一样，只写程序名。
pub fn login_command(backend: Backend, program: Option<&std::path::Path>) -> String {
    let (name, login) = match backend {
        Backend::Claude => ("claude", "auth login"),
        Backend::Codex => ("codex", "login"),
        Backend::Antigravity => ("agy", "login"),
    };
    let program = (program.and_then(std::path::Path::to_str))
        .filter(|p| !p.contains(char::is_whitespace))
        .unwrap_or(name);
    format!("{program} {login}")
}

fn label(kind: OptionKind, choices: &[Choice], value: Option<&str>) -> Option<String> {
    let value = value?;
    Some(
        choices
            .iter()
            .find(|item| item.value == value)
            .map_or_else(|| value.into(), |item| option_text(kind, item).0),
    )
}

/// 选项的名字和说明。「全自动」是应用自己加的，用和 Claude 一样的文案；认识的模式和思考强度
/// 用界面语言，其余照服务端的。
pub fn option_text(kind: OptionKind, choice: &Choice) -> (String, String) {
    if choice.value == FULL_AUTO {
        return mode_text(FULL_AUTO);
    }
    let detail = wording::describe(&choice.description);
    let own = match kind {
        _ if wording::english() => None,
        OptionKind::Mode => Some(mode_text(&choice.value).0),
        OptionKind::Effort => Some(effort_label(&choice.value)),
        OptionKind::Model => None,
    };
    // 不认识的值原样返回：用服务端起的名字。
    let name = own.filter(|name| *name != choice.value);
    (name.unwrap_or_else(|| choice.name.clone()), detail)
}

impl Session {
    /// 选项由 Agent 在会话开始时给出，不是固定的。
    pub fn dynamic_options(&self) -> bool {
        self.backend.supports(Capability::SessionOptions)
    }

    /// 忘掉 Agent 给的选项、标题和要登录的状态，换会话时用。
    pub fn reset_session_options(&mut self) {
        self.options = SessionOptions::default();
        self.agent_title = None;
        self.login_required = false;
    }

    pub(super) fn install_options(&mut self, options: SessionOptions) {
        self.model.clone_from(&options.current.model);
        self.agent_mode.clone_from(&options.current.mode);
        self.agent_effort.clone_from(&options.current.effort);
        self.options = options;
    }

    pub(super) fn protocol_failure(&mut self, message: &str) {
        self.stop();
        self.flow.failed = true;
        self.unseen = Some(true);
        self.push(EntryKind::Error, message);
    }

    pub(super) fn require_login(&mut self, input: Option<Vec<Input>>) {
        if let Some(input) = input {
            let shown = input
                .iter()
                .find_map(|item| match item {
                    Input::Text(s) => Some(s.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            self.flow.waiting.push_front(Submission {
                shown,
                input,
                sent: None,
            });
        }
        self.protocol_failure(t!("agent-acp-auth"));
        self.login_required = true;
    }

    /// 菜单里可以列命令；选项由 Agent 给出时，要它真的给了命令。
    pub fn offers_commands(&self) -> bool {
        !self.dynamic_options()
            || self
                .commands
                .as_ref()
                .is_some_and(|(backend, items)| *backend == self.backend && !items.is_empty())
    }

    /// 现在能选 `kind` 这种选项。
    pub fn offers_option(&self, kind: OptionKind) -> bool {
        // 追问不切换只读模式。
        if self.side && kind == OptionKind::Mode {
            return false;
        }
        if !self.dynamic_options() {
            return true;
        }
        match kind {
            OptionKind::Model => {
                !self.options.models.is_empty() || !self.options.efforts.is_empty()
            }
            OptionKind::Mode => !self.options.modes.is_empty(),
            OptionKind::Effort => !self.options.efforts.is_empty(),
        }
    }

    /// Agent 给的权限模式里现在这个的名字；没有时为 `None`。
    pub fn session_mode_label(&self) -> Option<String> {
        label(
            OptionKind::Mode,
            &self.options.modes,
            self.options.current.mode.as_deref(),
        )
    }

    pub(super) fn session_model_button(&self) -> String {
        let options = &self.options;
        let model = label(
            OptionKind::Model,
            &options.models,
            options.current.model.as_deref(),
        )
        .unwrap_or_else(|| t!("agent-chat-model-default").into());
        match label(
            OptionKind::Effort,
            &options.efforts,
            options.current.effort.as_deref(),
        ) {
            Some(effort) => format!("{model} · {effort}"),
            None => model,
        }
    }

    fn choices(&self, kind: OptionKind) -> Option<(&[Choice], Option<&str>)> {
        if !self.dynamic_options() {
            return None;
        }
        let options = &self.options;
        Some(match kind {
            OptionKind::Mode => (&options.modes, options.current.mode.as_deref()),
            OptionKind::Model => (&options.models, options.current.model.as_deref()),
            OptionKind::Effort => (&options.efforts, options.current.effort.as_deref()),
        })
    }

    /// `kind` 能选的各项；不能选时为 `None`。
    pub fn option_items(&self, kind: OptionKind) -> Option<Vec<MenuItem>> {
        let (choices, current) = self.choices(kind)?;
        let mut items: Vec<_> = choices
            .iter()
            .map(|choice| {
                let (name, detail) = option_text(kind, choice);
                MenuItem::new(name, detail, Some(choice.value.as_str()) == current)
            })
            .collect();
        if kind == OptionKind::Model && self.offers_option(OptionKind::Effort) {
            let mut effort = MenuItem::new(t!("agent-chat-effort").into(), String::new(), false);
            effort.value = label(
                OptionKind::Effort,
                &self.options.efforts,
                self.options.current.effort.as_deref(),
            )
            .unwrap_or_default();
            effort.submenu = true;
            effort.separator = !items.is_empty();
            items.push(effort);
        }
        Some(items)
    }

    /// 选 `kind` 的第 `index` 项，返回是否选了。
    pub fn pick_option(&mut self, kind: OptionKind, index: usize) -> bool {
        let Some((choices, _)) = self.choices(kind) else {
            return false;
        };
        let Some(choice) = choices.get(index) else {
            return true;
        };
        // 菜单上勾着的要等 Agent 确认才变，是不是同一个由协议层判断。
        let value = Some(choice.value.clone());
        let mut settings = Settings::default();
        match kind {
            OptionKind::Mode => {
                let _ = self.choose_session_mode(value.as_deref());
                return true;
            }
            OptionKind::Model => settings.model = value,
            OptionKind::Effort => settings.effort = value,
        }
        if let Some(chat) = &self.chat {
            chat.configure(&settings);
        }
        true
    }

    /// 换成 Agent 在这次连接里给的权限模式 `mode`。
    pub(super) fn choose_session_mode(&mut self, mode: Option<&str>) -> Result<Done, Refused> {
        let mode = mode.ok_or(Refused::Invalid)?;
        let Some(chat) = &self.chat else {
            return Err(Refused::Unavailable);
        };
        if !self.options.modes.iter().any(|choice| choice.value == mode) {
            return Err(Refused::Invalid);
        }
        let settings = Settings {
            mode: Some(mode.to_owned()),
            ..Settings::default()
        };
        // 改了授权范围后，已排队的消息要让用户重新确认发送。
        if chat.configure(&settings) {
            self.flow.pause();
        }
        Ok(Done::Applied)
    }
}

#[cfg(test)]
mod tests;

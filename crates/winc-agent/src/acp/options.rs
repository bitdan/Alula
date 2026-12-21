//! 菜单只使用当前会话报告的选项。切换模型后思考强度列表也会改变。
use super::{Event, Handled, Json, Pending, Session, Settings, array, string, text};

/// 「全自动」在菜单里的值，和 Claude 的同名模式一致。Agent 不认识它，只在本地处理：Agent 那边
/// 切到 [`ACCEPT_EDITS`]，其余审批由协议层自动允许一次。
pub const FULL_AUTO: &str = "bypassPermissions";

/// 全自动时 Agent 实际所在的模式；它没有这个模式时不提供全自动。
const ACCEPT_EDITS: &str = "accept-edits";

/// 由服务端命名的一个选项。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// 线上发送的值。
    pub value: String,
    /// 显示名。
    pub name: String,
    /// 说明。
    pub description: String,
}

/// 当前会话的菜单内容。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionOptions {
    /// 可以列出并加载历史。
    pub history: bool,
    /// 服务端确认的值，未选时沿用服务端设置。
    pub current: Settings,
    /// 可选模型。
    pub models: Vec<Choice>,
    /// 当前模型的思考强度。
    pub efforts: Vec<Choice>,
    /// 权限模式。
    pub modes: Vec<Choice>,
    model_id: String,
    effort_id: String,
    /// Agent 报告的模式；`current.mode` 在全自动时与它不同。
    agent_mode: Option<String>,
    /// 用户最后选的是全自动。切换得到确认前不生效。
    wants_auto: bool,
    /// 全自动已经生效。
    auto: bool,
}

impl SessionOptions {
    pub(super) fn update(&mut self, result: &Json, out: &mut Handled) {
        if let Some(options) = result.get("configOptions").and_then(Json::as_array) {
            *self = Self {
                history: self.history,
                wants_auto: self.wants_auto,
                auto: self.auto,
                ..Self::default()
            };
            for option in options {
                if text(option, "type") != "select" {
                    continue;
                }
                let id = text(option, "id");
                if id.is_empty() {
                    continue;
                }
                let category = match id {
                    "model" | "thought_level" | "mode" => id,
                    _ => text(option, "category"),
                };
                let current = option
                    .get("currentValue")
                    .and_then(Json::as_str)
                    .map(str::to_owned);
                let mut choices = vec![];
                for item in array(option, "options") {
                    let value = text(item, "value");
                    if value.is_empty()
                        || matches!(
                            value.trim_start_matches('-'),
                            "bypassPermissions" | "dangerously-skip-permissions"
                        )
                    {
                        continue;
                    }
                    let name = text(item, "name");
                    choices.push(Choice {
                        value: value.into(),
                        name: if name.is_empty() { value } else { name }.into(),
                        description: text(item, "description").into(),
                    });
                }
                if category == "model" {
                    self.model_id = id.into();
                    self.models = choices;
                    self.current.model = current;
                } else if category == "thought_level" {
                    self.effort_id = id.into();
                    self.efforts = choices;
                    self.current.effort = current;
                } else if category == "mode" {
                    if choices.iter().any(|c| c.value == ACCEPT_EDITS) {
                        choices.push(Choice {
                            value: FULL_AUTO.into(),
                            name: FULL_AUTO.into(),
                            description: String::new(),
                        });
                    }
                    self.modes = choices;
                    self.agent_mode = current;
                }
            }
        }
        self.report(out);
    }

    /// Agent 所在的模式变了。
    pub(super) fn mode_changed(&mut self, mode: String, out: &mut Handled) {
        self.agent_mode = Some(mode);
        self.report(out);
    }

    /// Agent 确认切到了 [`ACCEPT_EDITS`]。等待期间用户又选了别的模式时，全自动不生效。
    pub(super) fn auto_confirmed(&mut self, out: &mut Handled) {
        self.auto = self.wants_auto;
        self.mode_changed(ACCEPT_EDITS.into(), out);
    }

    /// 没能切换模式：不留着没有生效的选择，菜单改回实际的模式。
    pub(super) fn mode_failed(&mut self, out: &mut Handled) {
        self.stop_auto();
        self.report(out);
    }

    fn stop_auto(&mut self) {
        self.auto = false;
        self.wants_auto = false;
    }

    /// 审批可以自动允许：用户选了全自动，而且 Agent 仍在相应的模式。
    pub(super) fn approves(&self) -> bool {
        self.auto && self.agent_mode.as_deref() == Some(ACCEPT_EDITS)
    }

    fn report(&mut self, out: &mut Handled) {
        // Agent 自己换了模式（例如进入规划），全自动随之结束，换回来也不恢复。
        if self.auto && !self.approves() {
            self.stop_auto();
        }
        self.current.mode = if self.auto {
            Some(FULL_AUTO.into())
        } else {
            self.agent_mode.clone()
        };
        out.events
            .push(Event::SessionOptions(Box::new(self.clone())));
    }
}

impl Session {
    pub(super) fn change_options(&mut self, settings: &Settings) -> Vec<String> {
        let Some(id) = self.id.clone() else {
            return vec![];
        };
        let mut send = Vec::new();
        let options = &self.options;
        let mut changes = Vec::new();
        for (key, value, choices, current) in [
            (
                &options.model_id,
                &settings.model,
                &options.models,
                &options.current.model,
            ),
            (
                &options.effort_id,
                &settings.effort,
                &options.efforts,
                &options.current.effort,
            ),
        ] {
            if value != current
                && let Some(value) = value
                && choices.iter().any(|c| c.value == *value)
            {
                changes.push(Json::object([
                    ("sessionId", string(&id)),
                    ("configId", string(key)),
                    ("value", string(value)),
                ]));
            }
        }
        for params in changes {
            send.push(self.request("session/set_config_option", params, Pending::Configure));
        }
        if let Some(mode) = &settings.mode
            && settings.mode != self.options.current.mode
            && self.options.modes.iter().any(|c| c.value == *mode)
        {
            // 离开全自动不等 Agent 确认，马上恢复审批。
            self.options.stop_auto();
            let (mode, pending) = if mode == FULL_AUTO {
                self.options.wants_auto = true;
                (ACCEPT_EDITS, Pending::FullAuto)
            } else {
                (mode.as_str(), Pending::Mode(mode.clone()))
            };
            let params = Json::object([("sessionId", string(&id)), ("modeId", string(mode))]);
            send.push(self.request("session/set_mode", params, pending));
        }
        send
    }
}

//! 菜单只使用当前会话报告的选项。切换模型后思考强度列表也会改变。
use super::{Event, Handled, Json, Pending, Session, Settings, array, string, text};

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
}

impl SessionOptions {
    pub(super) fn update(&mut self, result: &Json, out: &mut Handled) {
        if let Some(options) = result.get("configOptions").and_then(Json::as_array) {
            *self = Self {
                history: self.history,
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
                    self.modes = choices;
                    self.current.mode = current;
                }
            }
        }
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
            let params = Json::object([("sessionId", string(&id)), ("modeId", string(mode))]);
            send.push(self.request("session/set_mode", params, Pending::Mode(mode.clone())));
        }
        send
    }
}

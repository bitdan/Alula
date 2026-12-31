//! 菜单只使用当前会话报告的选项。切换模型后思考强度列表也会改变。
use std::collections::BTreeMap;

use super::{Event, Handled, Json, Pending, Session, Settings, array, string, text};

/// 「全自动」在菜单里的值，和 Claude 的同名模式一致。Agent 不认识它，只在本地处理：Agent 那边
/// 切到 [`ACCEPT_EDITS`]，其余审批由协议层自动允许一次。
pub const FULL_AUTO: &str = "bypassPermissions";

/// 全自动时 Agent 实际所在的模式；它没有这个模式时不提供全自动。
pub(super) const ACCEPT_EDITS: &str = "accept-edits";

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
    /// 用户最后选的模式，所有切换都答复以前有效。`current.mode` 这时还是旧的，不能拿来比较。
    wanted: Option<String>,
    /// 还没答复的切换。
    switching: usize,
    /// 全自动已经生效。
    auto: bool,
    /// 还没都答复的模型、思考强度切换：选项编号 → 用户最后选的值和没答复的次数。`current` 这时
    /// 还是旧的，不能拿来比较。
    asked: BTreeMap<String, (String, usize)>,
}

impl SessionOptions {
    pub(super) fn update(&mut self, result: &Json, out: &mut Handled) {
        if let Some(options) = result.get("configOptions").and_then(Json::as_array) {
            *self = Self {
                history: self.history,
                wanted: self.wanted.take(),
                switching: self.switching,
                auto: self.auto,
                asked: std::mem::take(&mut self.asked),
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

    /// 选项 `id` 的一次切换有了答复，成没成都算。
    pub(super) fn answered(&mut self, id: &str) {
        if let Some((_, left)) = self.asked.get_mut(id) {
            *left -= 1;
            if *left == 0 {
                self.asked.remove(id);
            }
        }
    }

    /// Agent 所在的模式变了。
    pub(super) fn mode_changed(&mut self, mode: String, out: &mut Handled) {
        self.agent_mode = Some(mode);
        self.report(out);
    }

    /// 用户选了模式 `mode`，返回要让 Agent 切到的模式；已经是它，或者正在切到它时为 `None`。
    fn choose_mode(&mut self, mode: &str) -> Option<String> {
        let chosen = self.wanted.as_ref().or(self.current.mode.as_ref());
        if chosen.is_some_and(|m| m == mode) || !self.modes.iter().any(|c| c.value == mode) {
            return None;
        }
        // 离开全自动不等 Agent 确认，马上恢复审批。
        self.auto = false;
        self.wanted = Some(mode.into());
        self.switching += 1;
        Some(
            if mode == FULL_AUTO {
                ACCEPT_EDITS
            } else {
                mode
            }
            .into(),
        )
    }

    /// 一次切换有了答复：`mode` 是 Agent 切到的模式，没切成时为 `None`，菜单改回实际的模式。
    ///
    /// 只看最后一次切换：它答复以前，前面的确认都不能打开全自动。
    pub(super) fn mode_answered(&mut self, mode: Option<String>, out: &mut Handled) {
        self.switching = self.switching.saturating_sub(1);
        let switched = mode.is_some();
        if switched {
            self.agent_mode = mode;
        }
        if self.switching == 0 {
            let wanted = self.wanted.take();
            // 菜单里没有这一项时用户关不掉，也不打开。
            self.auto = switched
                && wanted.as_deref() == Some(FULL_AUTO)
                && self.modes.iter().any(|c| c.value == FULL_AUTO);
        }
        self.report(out);
    }

    /// 审批可以自动允许：用户选了全自动，而且 Agent 仍在相应的模式。
    pub(super) fn approves(&self) -> bool {
        self.auto && self.agent_mode.as_deref() == Some(ACCEPT_EDITS)
    }

    fn report(&mut self, out: &mut Handled) {
        // Agent 自己换了模式（例如进入规划），全自动随之结束，换回来也不恢复。
        if self.auto && !self.approves() {
            self.auto = false;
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
            let chosen = (options.asked.get(key).map(|(v, _)| v)).or(current.as_ref());
            if value.as_ref() != chosen
                && let Some(value) = value
                && choices.iter().any(|c| c.value == *value)
            {
                changes.push((key.clone(), value.clone()));
            }
        }
        for (key, value) in changes {
            let params = Json::object([
                ("sessionId", string(&id)),
                ("configId", string(&key)),
                ("value", string(&value)),
            ]);
            let asked = self.options.asked.entry(key.clone()).or_default();
            *asked = (value, asked.1 + 1);
            let pending = Pending::Configure(key);
            send.push(self.request("session/set_config_option", params, pending));
        }
        if let Some(mode) = &settings.mode
            && let Some(mode) = self.options.choose_mode(mode)
        {
            let params = Json::object([("sessionId", string(&id)), ("modeId", string(&mode))]);
            send.push(self.request("session/set_mode", params, Pending::Mode(mode)));
        }
        send
    }
}

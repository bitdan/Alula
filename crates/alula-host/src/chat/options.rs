//! 聊天面板底部工具条上的选项：Agent、权限模式、模型和思考强度，以及顶栏的「更多」菜单。
//!
//! 每个 Agent 各记一份设置（[`Settings`]），换 Agent 时各用各的；改了马上交给运行中的会话
//! （Claude 马上生效，Codex 从下一轮起）。模型列表由 Agent 在会话开始时给出：还没有会话时，打开
//! 模型菜单会先启动会话（只握手，不提问）。
//!
//! 下拉菜单在点的按钮上方弹出，每项一个名字、一句说明，选中的打勾。点菜单外面或按 `Esc` 关掉。
//! 模型和思考强度在同一个菜单里：上面列模型，分隔线下一行「思考强度 高 ›」，点它在旁边弹出
//! 强度的二级菜单。

use alula_agent::chat::{Backend, Capability, ModelInfo, Settings};
use winc_i18n::t;

use super::remote::{Done, Launcher, Op, Refused};
use super::{Session, wording};

/// 会话的哪一种选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionKind {
    /// 权限模式。
    Mode,
    /// 模型。
    Model,
    /// 思考强度。
    Effort,
}

/// 菜单里的一项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    /// 名字。
    pub label: String,
    /// 一句说明；没有时为空。
    pub detail: String,
    /// 是现在选的。
    pub checked: bool,
    /// 右边灰字显示的现值（二级菜单那一行用）；没有时为空。
    pub value: String,
    /// 点它弹出二级菜单，而不是选中。
    pub submenu: bool,
    /// 上面画一条分隔线。
    pub separator: bool,
    /// 现在不能选。
    pub disabled: bool,
    /// 名字前面画哪家 Agent 的图标。
    pub icon: Option<Backend>,
}

impl MenuItem {
    /// 只有名字、说明和是否选中的一项。
    pub fn new(label: String, detail: String, checked: bool) -> Self {
        MenuItem {
            label,
            detail,
            checked,
            value: String::new(),
            submenu: false,
            separator: false,
            disabled: false,
            icon: None,
        }
    }
}

impl Session {
    /// 现在这个 Agent 的设置。
    pub fn settings(&self) -> Settings {
        if self.dynamic_options() {
            return Settings::default();
        }
        let mut settings = (self.settings.get(&self.backend))
            .cloned()
            .unwrap_or_default();
        if let Some(own) = &self.own_mode {
            settings.mode.clone_from(own);
        }
        if self.links.worker.is_some() {
            settings.mode = Some("auto".into());
        } else if self.side {
            // 用户平时可能选了「全自动」「只规划」：追问里都不用。
            settings.mode = Some("default".to_owned());
        }
        settings
    }

    /// 现在这个 Agent 的设置，没有时先建一份。
    pub fn settings_mut(&mut self) -> &mut Settings {
        self.settings.entry(self.backend).or_default()
    }

    /// 按菜单里的顺序选 `kind` 的第 `index` 项。
    ///
    /// # Errors
    ///
    /// 没有这一项，或者现在不能换时返回原因。
    pub fn choose_option(
        &mut self,
        kind: OptionKind,
        index: usize,
        launcher: &Launcher,
    ) -> Result<Done, Refused> {
        if self.pick_option(kind, index) {
            return Ok(Done::Applied);
        }
        let op = match kind {
            OptionKind::Mode => {
                let modes = self.modes();
                let mode = |i: usize| modes.get(i).map(|m| (*m).to_owned());
                // Codex 的第一项是「按配置」。
                Op::Mode(match self.backend.supports(Capability::ConfiguredMode) {
                    true if index == 0 => None,
                    true => Some(mode(index - 1).ok_or(Refused::Invalid)?),
                    false => Some(mode(index).ok_or(Refused::Invalid)?),
                })
            }
            // 新模型不支持原来的思考强度时改回它的默认，见 `Op::Model`。
            OptionKind::Model => Op::Model {
                model: Some(self.models.get(index).ok_or(Refused::Invalid)?.id.clone()),
                effort: None,
            },
            OptionKind::Effort => {
                let efforts = self.model_info().map(|m| &m.efforts);
                let effort = efforts.and_then(|efforts| efforts.get(index));
                Op::Model {
                    model: None,
                    effort: Some(effort.ok_or(Refused::Invalid)?.clone()),
                }
            }
        };
        self.run(op, launcher)
    }

    /// Agent 的权限模式变了（例如批准计划后离开规划模式）：选过的跟着变，返回选项是否变了。
    pub(super) fn mode_changed(&mut self, mode: String) -> bool {
        self.agent_mode = Some(mode.clone());
        if !super::unasked::is_full_auto(self.backend, &mode) {
            self.raised_by = None;
        }
        if self.links.worker.is_some() {
            return false;
        }
        let chosen = match &mut self.own_mode {
            Some(own) => own,
            None => &mut self.settings_mut().mode,
        };
        let changed = chosen.as_ref().is_some_and(|m| *m != mode);
        if changed {
            *chosen = Some(mode);
        }
        changed
    }

    /// 现在的权限模式：选了的，否则 Agent 说的；都没有时为 `None`（用 Agent 自己的设置）。
    pub fn mode(&self) -> Option<String> {
        self.settings().mode.or_else(|| self.agent_mode.clone())
    }

    /// 现在的模型：选了的、Agent 说的、列表里默认的。
    pub fn model_info(&self) -> Option<&ModelInfo> {
        let chosen = self.settings().model;
        let id = chosen.as_deref().or(self.model.as_deref());
        (id.and_then(|id| self.models.iter().find(|m| m.id == id)))
            .or_else(|| self.models.iter().find(|m| m.is_default))
    }

    /// 工具条上模型按钮的字：模型名，能选思考强度时后面跟着强度。
    pub fn model_button(&self) -> String {
        if self.dynamic_options() {
            return self.session_model_button();
        }
        let model = self.model_label();
        match self.effort().filter(|_| self.has_efforts()) {
            Some(effort) => format!("{model} · {}", effort_label(&effort)),
            None => model,
        }
    }

    /// 现在的模型能选思考强度。
    pub fn has_efforts(&self) -> bool {
        self.model_info().is_some_and(|m| !m.efforts.is_empty())
    }

    /// 模型名。
    pub fn model_label(&self) -> String {
        match (self.model_info(), self.settings().model, &self.model) {
            (Some(info), _, _) if !info.name.is_empty() => wording::model_name(&info.name),
            (_, Some(id), _) => id,
            (_, None, Some(model)) => model.clone(),
            _ => t!("agent-chat-model-default").to_owned(),
        }
    }

    /// 现在的思考强度：选了的、Agent 说的、模型默认的。
    pub fn effort(&self) -> Option<String> {
        (self.settings().effort)
            .or_else(|| self.agent_effort.clone())
            .or_else(|| self.model_info().and_then(|m| m.default_effort.clone()))
    }
}

/// 权限模式的名字和说明。
pub fn mode_text(mode: &str) -> (String, String) {
    let (name, detail) = match mode {
        "default" => (t!("agent-mode-default"), t!("agent-mode-default-detail")),
        "plan" => (t!("agent-mode-plan"), t!("agent-mode-plan-detail")),
        "acceptEdits" | "accept-edits" => (t!("agent-mode-edits"), t!("agent-mode-edits-detail")),
        "bypassPermissions" => (t!("agent-mode-bypass"), t!("agent-mode-bypass-detail")),
        "read-only" => (
            t!("agent-mode-read-only"),
            t!("agent-mode-read-only-detail"),
        ),
        "auto" => (t!("agent-mode-auto"), t!("agent-mode-auto-detail")),
        "full-access" => (t!("agent-mode-full"), t!("agent-mode-full-detail")),
        other => return (other.to_owned(), String::new()),
    };
    (name.to_owned(), detail.to_owned())
}

/// 工具条上权限模式按钮的字。
pub fn mode_label(mode: Option<&str>) -> String {
    match mode {
        Some(mode) => mode_text(mode).0,
        None => t!("agent-mode-config").to_owned(),
    }
}

/// 思考强度的名字。
pub fn effort_label(effort: &str) -> String {
    match effort {
        "minimal" => t!("agent-effort-minimal").to_owned(),
        "low" => t!("agent-effort-low").to_owned(),
        "medium" => t!("agent-effort-medium").to_owned(),
        "high" => t!("agent-effort-high").to_owned(),
        "none" => t!("agent-effort-none").to_owned(),
        "xhigh" => t!("agent-effort-xhigh").to_owned(),
        "max" => t!("agent-effort-max").to_owned(),
        "ultra" => t!("agent-effort-ultra").to_owned(),
        "persistent" => t!("agent-effort-persistent").to_owned(),
        other => other.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, efforts: &[&str], default: bool) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            name: id.to_uppercase(),
            description: String::new(),
            efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
            default_effort: (!efforts.is_empty()).then(|| "medium".to_owned()),
            is_default: default,
        }
    }

    #[test]
    fn the_choice_falls_back_to_what_the_agent_said_then_the_default() {
        let mut chat = Session {
            backend: Backend::Codex,
            models: vec![model("a", &["low", "medium"], true), model("b", &[], false)],
            ..Default::default()
        };
        // 没选、Agent 也没说：用默认的模型和它默认的强度。
        assert_eq!(chat.model_label(), "A");
        assert_eq!(chat.effort().as_deref(), Some("medium"));
        assert_eq!(chat.model_button(), "A · 中");
        // Agent 说了。
        chat.model = Some("b".into());
        chat.agent_effort = None;
        assert_eq!(chat.model_label(), "B");
        assert_eq!(chat.model_button(), "B");
        // 选了的优先。
        chat.settings_mut().model = Some("a".into());
        chat.settings_mut().effort = Some("low".into());
        assert_eq!(chat.model_label(), "A");
        assert_eq!(chat.effort().as_deref(), Some("low"));
        // 各 Agent 各一份。
        chat.backend = Backend::Claude;
        assert_eq!(chat.settings(), Settings::default());
        assert_eq!(chat.mode(), None);
    }
}

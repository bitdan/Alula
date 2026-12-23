//! 新建对话和换模型时能选什么（约定第 7 节「选项」）：调用方给的样子，和写成 JSON 的样子。

use crate::session::Mode;
use crate::write::Object;

/// 一档思考强度。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effort {
    /// 选它时用的编号。
    pub id: String,
    /// 显示的名字，已经是界面语言。
    pub name: String,
}

/// 一个模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// 选它时用的编号。
    pub id: String,
    /// 显示的名字。
    pub name: String,
    /// 一句说明；没有时为空。
    pub detail: String,
    /// 能选的思考强度；不能选时为空。
    pub efforts: Vec<Effort>,
}

/// 能选的模型，和现在选的。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelOptions {
    /// 能选的模型；Agent 还没给出时为空。
    pub models: Vec<Model>,
    /// 现在的模型，[`Model::id`]；不知道时为 `None`。
    pub model: Option<String>,
    /// 现在的思考强度，[`Effort::id`]；不知道或不能选时为 `None`。
    pub effort: Option<String>,
}

/// 能在里面新建对话的项目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    /// 目录，新建时原样送回。
    pub path: String,
    /// 显示的名字。
    pub name: String,
}

/// 能新建对话的一家 Agent。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// `claude`、`codex` 或 `antigravity`。
    pub id: String,
    /// 电脑上找不到它的程序。
    pub missing: bool,
    /// 模型和思考强度，以及平时用的。
    pub options: ModelOptions,
    /// 能选的权限模式；启动以后才知道的为空。
    pub modes: Vec<Mode>,
    /// 平时用的权限模式，[`Mode::id`]；不知道时为空。
    pub mode: String,
}

/// 新建对话时能选的。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartOptions {
    /// 项目，最近用过的在前。
    pub projects: Vec<Project>,
    /// 各家 Agent。
    pub agents: Vec<Agent>,
    /// 平时用的 Agent，[`Agent::id`]。
    pub agent: String,
}

/// 要新建的对话，见 [`crate::Call::Start`]。
#[derive(Clone, PartialEq, Eq)]
pub struct Start {
    /// [`Project::path`]。设备送来的，要核对是给过它的。
    pub project: String,
    /// [`Agent::id`]。
    pub agent: String,
    /// 选的模型；没选时用平时的。
    pub model: Option<String>,
    /// 选的思考强度；没选时用平时的。
    pub effort: Option<String>,
    /// 选的权限模式；没选时用平时的。
    pub mode: Option<String>,
    /// 第一条消息。
    pub text: String,
}

impl Mode {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .text("id", &self.id)
            .text("name", &self.name)
            .flag("full_auto", self.full_auto)
            .done()
    }
}

impl Model {
    fn json(&self) -> String {
        let efforts = self.efforts.iter().map(|effort| {
            Object::new()
                .text("id", &effort.id)
                .text("name", &effort.name)
                .done()
        });
        Object::new()
            .text("id", &self.id)
            .text("name", &self.name)
            .text("detail", &self.detail)
            .list("efforts", efforts)
            .done()
    }
}

impl ModelOptions {
    fn write(&self, out: Object) -> Object {
        out.list("models", self.models.iter().map(Model::json))
            .maybe_text("model", self.model.as_deref())
            .maybe_text("effort", self.effort.as_deref())
    }

    pub(crate) fn json(&self) -> String {
        self.write(Object::new()).done()
    }
}

impl StartOptions {
    pub(crate) fn json(&self) -> String {
        let projects = self.projects.iter().map(|project| {
            Object::new()
                .text("path", &project.path)
                .text("name", &project.name)
                .done()
        });
        let agents = self.agents.iter().map(|agent| {
            let out = Object::new()
                .text("id", &agent.id)
                .flag("missing", agent.missing);
            (agent.options.write(out))
                .list("modes", agent.modes.iter().map(Mode::json))
                .text("mode", &agent.mode)
                .done()
        });
        Object::new()
            .list("projects", projects)
            .list("agents", agents)
            .text("agent", &self.agent)
            .done()
    }
}

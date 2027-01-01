//! 新建对话和换模型时能选什么（约定第 7 节「选项」）：调用方给的样子，和写成 JSON 的样子。

use crate::issues::StartIssue;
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

/// 一个目录里的子目录，用来逐层选项目。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    /// 列的是哪个目录；最上面一层（主目录和各个盘）为 `None`。
    pub path: Option<String>,
    /// 上一层目录；再往上就是最上面一层时为 `None`。
    pub parent: Option<String>,
    /// 子目录，已经排好。
    pub folders: Vec<Project>,
    /// 太多，没有列全。
    pub more: bool,
}

/// 能新建对话的一家 Agent。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// `claude`、`codex` 或 `antigravity`。
    pub id: String,
    /// 电脑上找不到它的程序。
    pub missing: bool,
    /// 没装时，要在电脑上做什么。
    pub help: Option<String>,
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
    /// 能不能在新工作树里做（[`Start::worktree`]）。
    pub worktree: bool,
    /// 可通过已有会话编号复用工作树。
    pub reuse: bool,
    /// 第一条消息能不能带图片（[`crate::Call::Start`] 的 `images`）。
    pub images: bool,
    /// 能不能从 Issue 新建（[`Start::issue`]、[`crate::Call::Issues`]）。
    pub issues: bool,
}

/// 要新建的对话，见 [`crate::Call::Start`]。
#[derive(Clone, PartialEq, Eq)]
pub struct Start {
    /// [`Project::path`]。设备送来的，没核对过。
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
    /// 在新工作树里做，不在 `project` 里直接开始。
    pub worktree: bool,
    /// 复用这段会话的工作树，不能和新工作树或 Issue 同时指定。
    pub reuse: Option<String>,
    /// 处理一个 Issue：`text` 是用户写的要求，一定在新工作树里做。
    pub issue: Option<StartIssue>,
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

impl Project {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .text("path", &self.path)
            .text("name", &self.name)
            .done()
    }
}

impl Folders {
    pub(crate) fn json(&self) -> String {
        Object::new()
            .maybe_text("path", self.path.as_deref())
            .maybe_text("parent", self.parent.as_deref())
            .list("folders", self.folders.iter().map(Project::json))
            .flag("more", self.more)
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
        let agents = self.agents.iter().map(|agent| {
            let out = Object::new()
                .text("id", &agent.id)
                .flag("missing", agent.missing)
                .maybe_text("help", agent.help.as_deref());
            (agent.options.write(out))
                .list("modes", agent.modes.iter().map(Mode::json))
                .text("mode", &agent.mode)
                .done()
        });
        Object::new()
            .list("projects", self.projects.iter().map(Project::json))
            .list("agents", agents)
            .text("agent", &self.agent)
            .flag("worktree", self.worktree)
            .flag("reuse", self.reuse)
            .flag("images", self.images)
            .flag("issues", self.issues)
            .done()
    }
}

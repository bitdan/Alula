//! 会话做到哪一步（约定第 8 节「进度」），后台任务的输出和开过的 PR（第 5 节）。
//!
//! 列多少、截多长由这里决定，调用方给全就行；文字里的控制字符由调用方去掉。

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::limits::{COMMAND_TEXT, PROGRESS_ITEMS, PROGRESS_TEXT, PULLS, TASK_OUTPUT};
use crate::write::{Object, clip, clip_line};

/// 计划、子代理和后台任务现在的样子。
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Progress {
    /// 计划的各步，按顺序。
    pub plan: Vec<Step>,
    /// 子代理，先开始的在前。
    pub agents: Vec<Helper>,
    /// 后台任务：运行中的在前，结束的在后。
    pub tasks: Vec<Task>,
}

/// 计划的一步。
#[derive(Clone, PartialEq, Eq)]
pub struct Step {
    /// 做什么。
    pub text: String,
    /// 到哪里了。
    pub state: StepState,
}

/// 计划的一步到哪里了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    /// 做完了。
    Done,
    /// 正在做。
    Active,
    /// 还没做。
    Pending,
}

impl StepState {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            StepState::Done => "done",
            StepState::Active => "active",
            StepState::Pending => "pending",
        }
    }
}

/// 一个子代理。
#[derive(Clone, PartialEq, Eq)]
pub struct Helper {
    /// 交给它的事。
    pub title: String,
    /// 怎么样了；只会是运行中、成功和失败。
    pub state: TaskState,
    /// 什么时候开始和用了多久。
    pub span: Span,
}

/// 一个后台任务。
#[derive(Clone, PartialEq, Eq)]
pub struct Task {
    /// 编号，在这段会话里不重复使用。
    pub id: String,
    /// 标题。
    pub title: String,
    /// 怎么样了。
    pub state: TaskState,
    /// 什么时候开始和用了多久。
    pub span: Span,
    /// 退出码。
    pub exit: Option<i64>,
    /// 失败的说明。
    pub error: Option<String>,
    /// 请 Agent 停止了，还没有结果。
    pub stopping: bool,
    /// 没停成的说明，已经是界面语言。
    pub stop_error: Option<String>,
}

/// 从什么时候开始，用了多久。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// 开始的时间，Unix 毫秒。
    pub since: u64,
    /// 一共用了多少毫秒；还在运行时为 `None`。
    pub took: Option<u64>,
}

/// 子代理或后台任务怎么样了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    /// 运行中。
    Running,
    /// 成功。
    Done,
    /// 失败。
    Failed,
    /// 被停止了。
    Stopped,
    /// Agent 的进程先结束了。
    Interrupted,
    /// 结束了，没说结果。
    Unknown,
}

impl TaskState {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            TaskState::Running => "running",
            TaskState::Done => "done",
            TaskState::Failed => "failed",
            TaskState::Stopped => "stopped",
            TaskState::Interrupted => "interrupted",
            TaskState::Unknown => "unknown",
        }
    }
}

/// 一个后台任务的命令和输出的末尾。
#[derive(Clone, PartialEq, Eq)]
pub struct TaskOutput {
    /// 哪一个，[`Task::id`]。
    pub task: String,
    /// 命令全文；不是命令时为空。
    pub command: String,
    /// 输出的末尾，太长时由这里再截。
    pub output: String,
    /// `output` 前面还有。
    pub cut: bool,
    /// 输出读不了。
    pub unreadable: bool,
    /// 设备手里的是哪一份，[`crate::Call::Output`] 里的 `mark`；一样时不再送一遍。
    pub known: Option<String>,
}

/// PR 的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullState {
    /// 开着。
    Open,
    /// 草稿。
    Draft,
    /// 已合并。
    Merged,
    /// 没合并就关了。
    Closed,
}

impl PullState {
    /// 约定里的名字。
    pub fn name(self) -> &'static str {
        match self {
            PullState::Open => "open",
            PullState::Draft => "draft",
            PullState::Merged => "merged",
            PullState::Closed => "closed",
        }
    }
}

/// 会话列表里的 PR：几个，合起来什么状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PullSummary {
    /// 有几个。
    pub count: usize,
    /// 合起来的状态；都还没查到时为 `None`。
    pub state: Option<PullState>,
}

/// 会话开过的一个 PR。
#[derive(Clone, PartialEq, Eq)]
pub struct Pull {
    /// 编号。
    pub number: u64,
    /// 仓库：`<owner>/<repo>`。
    pub repo: String,
    /// 网页的地址。
    pub url: String,
    /// 查到的情况；还没查到时为 `None`。
    pub info: Option<PullInfo>,
}

/// 查到的一个 PR 的情况。
#[derive(Clone, PartialEq, Eq)]
pub struct PullInfo {
    /// 标题，是别处来的文字。
    pub title: String,
    /// 状态。
    pub state: PullState,
    /// 增加了多少行。
    pub added: u64,
    /// 删掉了多少行。
    pub deleted: u64,
}

/// 内容是对话、命令和别人写的标题，`Debug` 不显示。
macro_rules! hide {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "(..)"))
            }
        }
    )*};
}
hide!(Progress, Step, Helper, Task, TaskOutput, Pull, PullInfo);

impl Span {
    fn write(self, out: Object) -> Object {
        out.number("since", self.since)
            .maybe_number("took", self.took)
    }
}

/// 真的才写。
fn if_so(out: Object, key: &str, on: bool) -> Object {
    match on {
        true => out.flag(key, true),
        false => out,
    }
}

impl Progress {
    /// 写成 `progress` 事件的内容，不含是哪段会话。
    pub(crate) fn json(&self, session: &str) -> String {
        let line = |text: &str| clip_line(text, PROGRESS_TEXT).into_owned();
        let plan = (self.plan.iter().take(PROGRESS_ITEMS)).map(|step| {
            Object::new()
                .text("text", &line(&step.text))
                .text("state", step.state.name())
                .done()
        });
        // 太多时去掉最早结束的，运行中的留着。
        let mut extra = self.agents.len().saturating_sub(PROGRESS_ITEMS);
        let agents = (self.agents.iter())
            .filter(|one| {
                let drop = extra > 0 && one.state != TaskState::Running;
                extra -= usize::from(drop);
                !drop
            })
            .map(|one| {
                let out = Object::new()
                    .text("title", &line(&one.title))
                    .text("state", one.state.name());
                one.span.write(out).done()
            });
        let agents: Vec<String> = agents.take(PROGRESS_ITEMS).collect();
        let tasks = (self.tasks.iter().take(PROGRESS_ITEMS)).map(|task| {
            let out = Object::new()
                .text("id", &task.id)
                .text("title", &line(&task.title))
                .text("state", task.state.name());
            let out = (task.span.write(out))
                .maybe_raw("exit", task.exit.map(|code| code.to_string()))
                .maybe_text("error", task.error.as_deref().map(line).as_deref());
            if_so(out, "stopping", task.stopping)
                .maybe_text(
                    "stop_error",
                    task.stop_error.as_deref().map(line).as_deref(),
                )
                .done()
        });
        let most = (self.plan.len())
            .max(self.agents.len())
            .max(self.tasks.len());
        Object::new()
            .text("session", session)
            .list("plan", plan)
            .list("agents", agents)
            .list("tasks", tasks)
            .flag("more", most > PROGRESS_ITEMS)
            .done()
    }
}

/// `text` 的末尾，最多 [`TASK_OUTPUT`] 字节，从一行的开头开始；一行就超过上限时截在字符之间。
fn clip_end(text: &str) -> &str {
    let Some(mut from) = text.len().checked_sub(TASK_OUTPUT).filter(|&from| from > 0) else {
        return text;
    };
    // 正好从一行的开头截。
    if text.as_bytes()[from - 1] == b'\n' {
        return &text[from..];
    }
    while !text.is_char_boundary(from) {
        from += 1;
    }
    match text[from..].find('\n') {
        Some(at) if from + at + 1 < text.len() => &text[from + at + 1..],
        _ => &text[from..],
    }
}

impl TaskOutput {
    pub(crate) fn json(&self) -> String {
        let shown = clip_end(&self.output);
        let command = clip(&self.command, COMMAND_TEXT);
        let cut = self.cut || shown.len() < self.output.len();
        let mut hasher = DefaultHasher::new();
        (shown, cut, self.unreadable).hash(&mut hasher);
        let mark = format!("{:016x}", hasher.finish());
        let out = Object::new().text("task", &self.task).text("mark", &mark);
        if self.known.as_deref() == Some(mark.as_str()) {
            return out.flag("same", true).done();
        }
        let out = out.maybe_text("command", Some(command).filter(|text| !text.is_empty()));
        let out = if_so(out, "command_cut", command.len() < self.command.len());
        let out = if_so(out.text("output", shown), "cut", cut);
        if_so(out, "unreadable", self.unreadable).done()
    }
}

impl PullSummary {
    pub(crate) fn json(self) -> String {
        Object::new()
            .number("count", self.count as u64)
            .maybe_text("state", self.state.map(PullState::name))
            .done()
    }
}

impl Pull {
    fn json(&self) -> String {
        let out = Object::new()
            .number("number", self.number)
            .text("repo", &self.repo)
            .text("url", &self.url);
        match &self.info {
            Some(info) => out
                .text("title", &clip_line(&info.title, PROGRESS_TEXT))
                .text("state", info.state.name())
                .number("added", info.added)
                .number("deleted", info.deleted),
            None => out,
        }
        .done()
    }
}

/// `pull.list` 的答复；`pulls` 最新的在前。
pub(crate) fn pulls_json(pulls: &[Pull]) -> String {
    Object::new()
        .list("pulls", pulls.iter().take(PULLS).map(Pull::json))
        .flag("more", pulls.len() > PULLS)
        .done()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_long_output_begins_with_a_whole_line() {
        assert_eq!(clip_end("a\nb"), "a\nb");
        let long = format!("{}\nlast", "x\n".repeat(TASK_OUTPUT));
        let end = clip_end(&long);
        assert!(end.len() <= TASK_OUTPUT && end.starts_with("x\n") && end.ends_with("\nlast"));
        // 一整行就太长：截在字符之间。
        let line = "字".repeat(TASK_OUTPUT);
        let end = clip_end(&line);
        assert!(end.len() <= TASK_OUTPUT && end.len() + 3 > TASK_OUTPUT);
        assert!(clip_end(&format!("{line}\n")).starts_with('字'));
    }

    #[test]
    fn what_runs_is_never_left_out() {
        let helper = |at: usize| Helper {
            title: format!("a{at}"),
            state: match at {
                0 => TaskState::Running,
                _ => TaskState::Done,
            },
            span: Span {
                since: at as u64,
                took: None,
            },
        };
        let progress = Progress {
            agents: (0..PROGRESS_ITEMS + 5).map(helper).collect(),
            ..Progress::default()
        };
        let json = progress.json("s1");
        assert!(json.contains("\"a0\"") && !json.contains("\"a5\"") && json.contains("\"a6\""));
        assert!(json.ends_with("\"more\":true}"));
    }
}

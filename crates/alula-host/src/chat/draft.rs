//! 停放的会话留着的草稿：没发出去的字和附件，只有数据，不含输入框。
//!
//! 光标、选区、撤销、输入历史和滚动量都留着，接回窗口时恢复成原来的输入框（见 `winc_app::field` 的
//! `kept`）。上一帧画出来的位置不留，下一帧重新量。

use std::path::PathBuf;

use alula_agent::chat::Backend;

/// 一个附件。
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(missing_docs, reason = "各字段是什么写在每一项的说明里")]
pub enum Attachment {
    /// 选中的代码：文件、首末行（从 1 起）和代码。
    Selection {
        path: PathBuf,
        first: usize,
        last: usize,
        code: String,
    },
    /// 文件或文件夹（完整路径），Agent 需要时自己读。
    File(PathBuf),
    /// 图片，作为图片发给 Agent。
    Image(PathBuf),
    /// 「追问」里的一问一答，见 `review::side`。
    Answer { question: String, answer: String },
    /// 换 Agent 时写的交接摘要，已带上说明它是什么的话，见 `summary`。
    Summary { from: Backend, text: String },
}

/// 没发出去的内容：输入框和附件。
pub type Draft = (DraftText, Vec<Attachment>);

/// 输入框里的字，和用户感觉得到的状态。位置都是 UTF-8 字节偏移。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DraftText {
    /// 现在的字、光标和选区。
    pub now: DraftStep,
    /// 能撤销到的各步，最近的在末尾。
    pub undo: Vec<DraftStep>,
    /// 能重做到的各步，最近撤销的在末尾。
    pub redo: Vec<DraftStep>,
    /// 刚键入过一个字，接着键入的并进同一步撤销。
    pub typing: bool,
    /// 输入历史，最旧的在前。
    pub history: Vec<String>,
    /// 正在看第几条历史。
    pub recalled: Option<usize>,
    /// 光标在折行处时显示在上一行的末尾。
    pub upstream: bool,
    /// 连续上下移动时保持的横坐标。
    pub goal_x: Option<f32>,
    /// 滚动量。
    pub scroll: f32,
    /// 按哪个光标位置和字数滚的：没变时留在用户滚到的地方。
    pub scrolled_for: Option<(usize, usize)>,
}

/// 某一时刻的字、光标和选区的另一端。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftStep {
    /// 字。
    pub text: String,
    /// 光标。
    pub caret: usize,
    /// 选区的另一端；没有选区时和光标相同。
    pub anchor: usize,
}

impl DraftText {
    /// 现在的字。
    pub fn text(&self) -> &str {
        &self.now.text
    }

    /// 换成 `text` 并全选，可以撤销；和输入框的 `TextField::set_text` 做的一样。
    pub fn set_text(&mut self, text: &str) {
        self.now.anchor = 0;
        self.now.caret = self.now.text.len();
        self.typing = false;
        self.upstream = false;
        self.goal_x = None;
        if text == self.now.text {
            return;
        }
        let next = DraftStep {
            text: text.to_owned(),
            caret: text.len(),
            anchor: 0,
        };
        self.undo.push(std::mem::replace(&mut self.now, next));
        self.redo.clear();
        self.recalled = None;
    }
}

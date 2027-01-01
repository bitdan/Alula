//! 聊天面板在一个窗口里的显示状态：输入框、滚动、菜单、选中的字，以及上一帧画出来的位置。
//!
//! 会话本身在 [`super::Session`]，这里的东西丢了也不影响 Agent 在做的事。

use cpui_render::Rect;

use super::draft::Draft;
use super::{Attachment, ChatHit, ChatMenu, ChatPoint, ChatRun, Strip, mention};
use crate::field::TextField;

/// 滚动只属于当前审批。
#[derive(Debug, Clone)]
pub(crate) struct DelegationScroll {
    /// 审批编号。
    pub id: winc_config::Json,
    /// 整张卡片都接收滚轮。
    pub card: Rect,
    /// 正文滚动上限。
    pub max: f32,
    /// 正文距顶部的像素数。
    pub offset: f32,
}

/// 聊天面板的显示状态。
#[derive(Debug)]
pub(crate) struct ChatView {
    /// 辅助栏里有这个标签。
    pub open: bool,
    /// 输入框下面选了「新工作树」：第一个问题发出时建工作树，见 `tasks::new`。
    pub place_session: Option<u64>,
    pub new_worktree: bool,
    /// 这一次不运行准备命令（在确认框里选了跳过），见 `tasks::setup`。
    pub(in crate::app::agent) skip_setup: bool,
    /// 标签正在显示。
    pub in_panel: bool,
    /// 在右侧（否则在下方）的辅助栏。
    pub right: bool,
    /// 输入框。
    pub input: TextField,
    pub(super) suggestion: Option<super::suggestion::Suggestion>,
    /// 对话的滚动量（距顶部的逻辑像素）。
    pub scroll: f32,
    /// 审批编号、卡片范围、滚动上限和当前位置。
    pub delegation: Option<DelegationScroll>,
    /// 跟着最新的内容：对话滚到底部时为真。
    pub follow: bool,
    /// 上一帧画出的可点的地方。
    pub hits: Vec<(Rect, ChatHit)>,
    /// 画 `hits` 时会话的 [`super::Session::cards`]。
    pub cards: u64,
    /// 上一帧的对话区域（滚轮用）。
    pub transcript: Rect,
    /// 上一帧整个面板的区域。
    pub area: Rect,
    /// 上一帧图标栏里 Agent 按钮的位置；没画时为 `None`。
    pub button: Option<Rect>,
    /// 开着的下拉菜单。
    pub menu: Option<ChatMenu>,
    /// 加上的附件。
    pub attachments: Vec<Attachment>,
    /// 点了 `×` 的跟着编辑器的附件：编辑器里的选区还是它时不再带上。
    pub live_dismissed: Option<Attachment>,
    /// 正在补全的 `@文件`。
    pub mention: Option<mention::Mention>,
    /// 按 `Esc` 关掉了补全的 `@` 的位置：光标离开这个 `@` 之前不再弹出。
    pub mention_closed: Option<usize>,
    /// 状态条上展开着的一项。
    pub strip: Option<Strip>,
    /// 上一帧状态条上方的整张卡片，包括没有按钮的正文和留白。
    pub strip_card: Option<Rect>,
    pub subagents: super::status::Subagents,
    /// 「后台任务」列表的滚动和展开状态。
    pub background: super::background::BackgroundView,
    /// 点了一次「全部丢弃」，等再点一次确认。
    pub confirm_discard: bool,
    /// 上下文面板的滚动和展开状态。
    pub context: super::context::Panel,
    /// 对话里选中的字：（起点，拖到的地方）。
    pub sel: Option<(ChatPoint, ChatPoint)>,
    /// 上一帧画出来的各行字（按位置找字用）。
    pub runs: Vec<ChatRun>,
    /// 上一帧画出来的文件引用和网址，包括打不开的。
    pub seen_refs: Vec<super::refs::SeenRef>,
    /// 查过的文件引用。
    pub refs: super::refs::Refs,
    /// 打开着的搜索条。
    pub find: Option<super::find::ChatFind>,
    pub media: Option<super::message::Media>,
    /// 解码好的缩略图。
    pub pictures: super::pictures::ChatPictures,
    /// 折好的行的缓存，归绘制代码管。
    pub layout: crate::view::agent_chat::LayoutCache,
}

impl Default for ChatView {
    fn default() -> Self {
        let nowhere = Rect::new(0.0, 0.0, 0.0, 0.0);
        Self {
            open: false,
            place_session: None,
            new_worktree: false,
            skip_setup: false,
            in_panel: false,
            right: true,
            input: TextField::multiline(),
            scroll: 0.0,
            delegation: None,
            follow: true,
            hits: Vec::new(),
            cards: 0,
            transcript: nowhere,
            area: nowhere,
            button: None,
            menu: None,
            attachments: Vec::new(),
            live_dismissed: None,
            suggestion: None,
            mention: None,
            mention_closed: None,
            strip: None,
            strip_card: None,
            subagents: Default::default(),
            background: Default::default(),
            confirm_discard: false,
            context: Default::default(),
            sel: None,
            runs: Vec::new(),
            seen_refs: Vec::new(),
            refs: Default::default(),
            find: None,
            media: None,
            pictures: Default::default(),
            layout: Default::default(),
        }
    }
}

impl ChatView {
    /// 换成看另一段会话：输入框和附件换成它的草稿，属于上一段的显示状态都清掉（面板开在哪里
    /// 不变）。返回换下来的草稿，空的为 `None`。
    pub(in crate::app::agent) fn replace_draft(&mut self, next: Option<Draft>) -> Option<Draft> {
        let (input, attachments) = next.unwrap_or_default();
        let old = std::mem::replace(
            self,
            Self {
                open: self.open,
                in_panel: self.in_panel,
                right: self.right,
                transcript: self.transcript,
                area: self.area,
                button: self.button,
                input: input.into(),
                attachments,
                ..Self::default()
            },
        );
        let kept = !old.input.text().is_empty() || !old.attachments.is_empty();
        kept.then(|| (old.input.into(), old.attachments))
    }

    /// 换了一段对话：收起属于上一段的列表和确认。
    pub(super) fn forget_conversation(&mut self) {
        self.suggestion = None;
        self.layout = Default::default();
        self.delegation = None;
        self.menu = None;
        self.strip = None;
        self.strip_card = None;
        self.subagents = Default::default();
        self.background = Default::default();
        self.find = None;
        self.media = None;
        self.confirm_discard = false;
    }
}

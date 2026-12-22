//! 在对话里搜索：对话上方的搜索条，记住当前是哪一处，把它露出来。
//!
//! 找字和绘制在 `view::agent_chat::find`。换当前一处要看各段排好的行，所以按键和按钮只记下要往
//! 后还是往前几处，绘制时再定。

use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use crate::app::agent::AgentFocus;
use crate::app::{App, Focus};
use crate::field::TextField;

/// 打开着的搜索条。
#[derive(Debug, Default)]
pub(crate) struct ChatFind {
    pub field: TextField,
    /// 当前一处：第几段里的第几处。后面的内容增加时不变。
    pub current: Option<(usize, usize)>,
    /// 当前一处是全部里的第几处，从 0 数。
    pub index: Option<usize>,
    /// 共几处。
    pub total: usize,
    /// 让当前一处留在原来的高度：回答增加时不跟着滚到底。自己滚动后放开。
    pub hold: bool,
    /// 上一帧当前一处离对话区上边多远。
    pub at: Option<f32>,
    /// 已经找过的字。
    query: String,
    /// 还要往后（负数往前）走几处。
    steps: isize,
    /// 换搜索词时从哪里找起：第几段里的第几个字。没有时从看得见的地方找起。
    anchor: Option<(usize, u32)>,
}

impl ChatFind {
    /// 按各段的命中 `starts`（各处在段里的位置，共 `entries` 段）定下当前一处；`top` 是看得见的
    /// 第一段。返回要不要把它露出来。
    pub(crate) fn settle<'a>(
        &mut self,
        starts: impl Fn(usize) -> &'a [u32],
        entries: usize,
        top: usize,
    ) -> bool {
        self.total = (0..entries).map(|i| starts(i).len()).sum();
        let before = |(entry, nth): (usize, usize)| -> usize {
            (0..entry).map(|i| starts(i).len()).sum::<usize>() + nth
        };
        // 全部里的第几处是哪一处。
        let spot = |mut index: usize| {
            for e in 0..entries {
                let n = starts(e).len();
                if index < n {
                    return Some((e, index));
                }
                index -= n;
            }
            None
        };
        // 从 `from` 起的第一处；后面没有了就取最后一处，也就是离得最近的。
        let from = |(entry, ch): (usize, u32)| {
            let skipped: usize = (0..entry.min(entries)).map(|i| starts(i).len()).sum();
            let here = (entry < entries).then(|| starts(entry).partition_point(|&s| s < ch));
            spot((skipped + here.unwrap_or(0)).min(self.total.checked_sub(1)?))
        };

        let mut reveal = false;
        if self.query != self.field.text() {
            self.query = self.field.text().to_owned();
            self.current = from(self.anchor.unwrap_or((top, 0)));
            reveal = self.current.is_some();
        }
        // 内容改过以后这一处没有了：换成最近的，不滚动。
        if let Some((e, n)) = self.current
            && (e >= entries || starts(e).len() <= n)
        {
            let last = (e < entries).then(|| starts(e).last()).flatten();
            self.current = from((e, last.copied().unwrap_or(0)));
        }
        let steps = std::mem::take(&mut self.steps);
        if steps != 0 && self.total > 0 {
            let next = match self.current {
                Some(at) => before(at) as isize + steps,
                // 还没有当前一处（打字之后才出现的命中）：往后的第一步就到看得见的那处。
                None => from((top, 0)).map_or(0, before) as isize + steps - steps.max(0).signum(),
            };
            self.current = spot(next.rem_euclid(self.total as isize) as usize);
            reveal = true;
        }
        self.index = self.current.map(before);
        if reveal && let Some((e, n)) = self.current {
            self.anchor = Some((e, starts(e)[n]));
            self.hold = true;
        }
        reveal
    }
}

impl super::Session {
    /// 新的版本号：段改过以后记上它，绘制时重新排。
    pub(crate) fn bump_revision(&mut self) -> u64 {
        self.next_revision += 1;
        self.next_revision
    }
}

impl super::ChatView {
    /// 自己滚动、点开或收起了什么：不再把对话留在当前那一处。
    pub(super) fn release_find(&mut self) {
        if let Some(find) = &mut self.find {
            find.hold = false;
            find.anchor = None;
        }
    }
}

impl App {
    /// 焦点在 Agent 面板里：查找命令找的是对话。
    pub(in crate::app) fn agent_find_target(&self) -> bool {
        matches!(self.focus, Focus::Agent(focus) if focus.in_chat()) && self.agent_chat_shown()
    }

    /// 打开对话的搜索条，已经开着时焦点回到它里面。对话里选中了不到一行的字时就找这些字。
    pub(in crate::app) fn open_agent_find(&mut self) {
        if !self.agent_chat_shown() {
            return;
        }
        self.close_agent_menu();
        let picked = (self.agent_selected_text())
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.contains('\n'));
        let find = self.agent.view.find.get_or_insert_default();
        if let Some(text) = picked {
            find.field.set_text(&text);
        }
        find.field.select_all();
        self.set_focus(Focus::Agent(AgentFocus::Find));
        self.reset_blink();
        self.request_redraw();
    }

    /// 关掉搜索条，焦点回到输入框。
    pub(super) fn close_agent_find(&mut self) {
        self.agent.view.find = None;
        if self.focus == Focus::Agent(AgentFocus::Find) {
            self.set_focus(Focus::Agent(AgentFocus::Input));
        }
        self.request_redraw();
    }

    /// 走到下一处（`next` 为假时是上一处），到头绕回去。
    pub(in crate::app) fn step_agent_find(&mut self, next: bool) {
        if let Some(find) = &mut self.agent.view.find {
            find.steps += if next { 1 } else { -1 };
            self.request_redraw();
        }
    }

    /// 搜索条里的按键：Enter、F3 到下一处，加 Shift 到上一处，Esc 关闭；其余的交给输入框。
    pub(in crate::app) fn on_key_agent_find(&mut self, event: &KeyEvent, base: &str, cmd: bool) {
        if !self.agent_find_key(&event.logical_key) {
            self.on_key_field(event, base, cmd);
        }
    }

    /// 搜索条自己处理的键，返回是否处理了。
    fn agent_find_key(&mut self, key: &Key) -> bool {
        match key {
            Key::Named(NamedKey::Escape) => self.close_agent_find(),
            Key::Named(NamedKey::Enter | NamedKey::F3) => {
                self.step_agent_find(!self.pointer.modifiers.shift_key());
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests;

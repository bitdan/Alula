//! 从某条提问处重来：分叉出一段只有它之前的历史的新会话，或者把这段会话回退到它之前。两种都把那条
//! 提问放回输入框，改了再发。入口在提问的右键菜单里。
//!
//! 也能从某条回答处分叉，带走它和它之前的历史，入口在回答的末尾。Codex 没有「到这条回答为止」，用
//! 下一条提问的编号。
//!
//! 靠的是 Agent 给每一轮的编号，记在开始这一轮的提问上（[`super::Entry`] 的 `turn`）。途中追加的
//! 提问、没有编号的老记录都没有入口。回退只去掉对话，改过的文件一律不动，所以先确认。

use winc_i18n::t;

use alula_agent::chat::{Capability, Cut};

use super::{Effect, EntryKind, Session};

/// 分叉到哪条提问之前。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Before {
    /// 它开始的那一轮的编号。
    pub turn: String,
    /// 提问的文字，放进新会话的输入框。
    pub question: String,
}

/// 分叉出去的新会话从哪里开始。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Start {
    /// 只带走一部分历史；没有时带走全部。
    pub cut: Option<Cut>,
    /// 放进新会话输入框的提问。
    pub question: Option<String>,
}

impl From<Before> for Start {
    fn from(before: Before) -> Self {
        Self {
            cut: Some(Cut::Before(before.turn)),
            question: Some(before.question),
        }
    }
}

/// `question` 放回输入框以后的字，写到一半的草稿 `draft` 接在后面。
pub fn put_back(draft: &str, question: &str) -> String {
    let draft = draft.trim();
    if draft.is_empty() {
        question.to_owned()
    } else {
        format!("{}\n\n{draft}", question.trim_end())
    }
}

impl Session {
    /// 刚发出的提问开始的一轮编号是 `turn`。
    pub(super) fn turn_named(&mut self, turn: String) {
        if let Some(entry) = (self.flow.asking.take())
            .and_then(|at| self.entries.get_mut(at))
            .filter(|e| e.kind == EntryKind::User)
        {
            entry.turn = Some(turn);
        }
    }

    /// 第 `index` 段是能从它重来的提问。执行者的会话由指挥会话安排，不给。
    pub fn rewind_at(&self, index: usize) -> Option<Before> {
        if self.side || self.links.worker.is_some() || self.session.is_none() {
            return None;
        }
        let entry = (self.entries.get(index)).filter(|e| e.kind == EntryKind::User)?;
        Some(Before {
            turn: entry.turn.clone()?,
            question: entry.text.clone(),
        })
    }

    /// 从第 `index` 段回答处分叉；它不是一轮的末尾，或者这个 Agent 停不到这里时没有。
    pub fn fork_after(&self, index: usize) -> Option<Start> {
        if self.side || self.links.worker.is_some() {
            return None;
        }
        self.record_id()?;
        let end = self.entries.get(index)?.end.as_ref()?;
        let later = (self.entries[index + 1..].iter())
            .find(|e| e.kind == EntryKind::User || e.end.is_some());
        let cut = match later {
            None => None,
            Some(_) if self.backend.supports(Capability::ForkAtAnswer) => {
                Some(Cut::After(end.id.clone()?))
            }
            // 紧接着的一轮没有编号（老记录、审查）时，停到更后面就不对了。
            Some(next) if self.backend.supports(Capability::ForkAtQuestion) => {
                Some(Cut::Before(next.turn.clone()?))
            }
            Some(_) => return None,
        };
        Some(Start {
            cut,
            question: None,
        })
    }

    /// 现在能不能重来：没在回答，也没有等着答复的。
    pub fn can_rewind_now(&self) -> bool {
        !self.active() && !self.flow.opening && !self.flow.failed
    }

    /// 现在能不能回退：还要 Agent 开着。
    pub fn can_revert_now(&self) -> bool {
        self.can_rewind_now() && self.chat.is_some()
    }

    /// 开始一轮的提问里，编号是 `turn` 的那一段。
    pub fn turn_entry(&self, turn: &str) -> Option<usize> {
        (self.entries.iter()).position(|e| e.turn.as_deref() == Some(turn))
    }

    /// 请 Agent 回退到 `turn` 之前；现在不能回退、没有发出去时返回假。
    pub fn revert(&self, turn: &str) -> bool {
        self.can_revert_now()
            && self.turn_entry(turn).is_some()
            && self.chat.as_ref().is_some_and(|c| c.revert(turn))
    }

    /// Agent 回退好了：去掉 `turn` 的提问和它以后的各段。
    pub(super) fn reverted(&mut self, turn: &str) -> Vec<Effect> {
        let Some(at) = self.turn_entry(turn) else {
            return Vec::new();
        };
        let question = self.entries[at].text.clone();
        self.close_fault();
        self.entries.truncate(at);
        self.flow.forget_after(at);
        self.thinking = None;
        self.live_commands.clear();
        self.plan.clear();
        self.agents.clear();
        // 用量要等下一轮才知道。
        self.context = None;
        self.unseen = None;
        self.push(EntryKind::Note, t!("agent-chat-reverted"));
        vec![Effect::PutBack(question), Effect::Follow]
    }

    /// 没有窗口在看时，提问放回留着的草稿里。
    pub fn put_back(&mut self, question: &str) {
        let (draft, _) = self.draft.get_or_insert_default();
        draft.set_text(&put_back(draft.text(), question));
    }
}

#[cfg(test)]
#[path = "rewind/tests.rs"]
mod tests;

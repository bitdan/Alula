//! 输入框和停放的会话留着的草稿（[`DraftText`]）互相换。
//!
//! 草稿只给聊天的输入框用，它总是多行的、不过滤字符，所以这几项不存。

use super::*;
use crate::app::agent::chat::draft::{DraftStep, DraftText};

/// 撤销栈里的一步换成草稿的一步；等待图片判定的粘贴占位（`Snapshot::Paste`）没有文字，
/// 草稿里不留。
fn kept_step(step: Snapshot) -> Option<DraftStep> {
    matches!(step, Snapshot::Edit { .. }).then(|| step.into())
}

impl From<Snapshot> for DraftStep {
    fn from(step: Snapshot) -> Self {
        // 等待图片判定的粘贴占位（`Snapshot::Paste`）没有文字，草稿里不留。
        let Snapshot::Edit {
            text,
            caret,
            anchor,
            ..
        } = step
        else {
            return Self {
                text: String::new(),
                caret: 0,
                anchor: 0,
            };
        };
        Self {
            text: text.to_string(),
            caret,
            anchor,
        }
    }
}

impl From<DraftStep> for Snapshot {
    fn from(step: DraftStep) -> Self {
        let DraftStep {
            text,
            caret,
            anchor,
        } = step;
        Self::Edit {
            text: Buffer::Local(text),
            _charge: None,
            caret,
            anchor,
        }
    }
}

impl From<TextField> for DraftText {
    fn from(field: TextField) -> Self {
        Self {
            now: DraftStep {
                text: field.text.to_string(),
                caret: field.caret,
                anchor: field.anchor,
            },
            undo: field.undo.into_iter().filter_map(kept_step).collect(),
            redo: field.redo.into_iter().filter_map(kept_step).collect(),
            typing: field.typing,
            history: field.history.entries,
            recalled: field.history.cursor,
            upstream: field.upstream,
            goal_x: field.goal_x,
            scroll: field.view.scroll,
            scrolled_for: field.view.follow,
        }
    }
}

impl From<DraftText> for TextField {
    fn from(draft: DraftText) -> Self {
        let mut undo: Vec<Snapshot> = draft.undo.into_iter().map(Into::into).collect();
        // 停放期间放回的提问也占一步，上限和 `replace_selection` 的一样。
        let mut bytes: usize = undo.iter().map(Snapshot::bytes).sum();
        while undo.len() > 1 && (undo.len() > UNDO_LIMIT || bytes > UNDO_BYTES) {
            bytes -= undo.remove(0).bytes();
        }
        Self {
            text: Buffer::Local(draft.now.text),
            caret: draft.now.caret,
            anchor: draft.now.anchor,
            undo,
            redo: draft.redo.into_iter().map(Into::into).collect(),
            typing: draft.typing,
            history: History {
                entries: draft.history,
                cursor: draft.recalled,
            },
            upstream: draft.upstream,
            goal_x: draft.goal_x,
            view: FieldView {
                scroll: draft.scroll,
                follow: draft.scrolled_for,
                ..FieldView::default()
            },
            ..Self::multiline()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 存成草稿再恢复。
    fn kept(field: &TextField) -> TextField {
        DraftText::from(field.clone()).into()
    }

    /// 除了上一帧的几何，两个输入框一样。
    fn assert_same(a: &TextField, b: &TextField) {
        let plain = |field: &TextField| {
            let mut field = field.clone();
            field.view = FieldView {
                scroll: field.view.scroll,
                follow: field.view.follow,
                ..FieldView::default()
            };
            format!("{field:?}")
        };
        assert_eq!(plain(a), plain(b));
    }

    #[test]
    fn a_draft_brings_back_everything_but_the_last_frame() {
        let mut field = TextField::multiline();
        field.set_history(["旧的一条".to_owned(), "新的一条".to_owned()]);
        field.insert("第一行\n第二行");
        for c in ["a", "b"] {
            field.insert(c);
        }
        field.undo();
        field.insert("c");
        field.insert("d");
        (field.upstream, field.goal_x) = (true, Some(12.5));
        field.view.scroll = 40.0;
        field.view.follow = Some((3, 9));
        field.view.stops = vec![(0, 0.0)];
        let mut back = kept(&field);
        assert_same(&field, &back);
        assert!(back.is_multiline() && back.view.stops.is_empty());

        // 接着做同样的事，结果也一样：键入并进同一步，撤销、重做、历史都还在。
        let steps: [fn(&mut TextField) -> bool; 6] = [
            |f| f.insert("e"),
            |f| f.undo(),
            |f| f.redo(),
            |f| {
                f.set_caret(3, false);
                true
            },
            |f| {
                f.set_caret(9, true);
                true
            },
            |f| f.recall(true),
        ];
        for step in steps {
            assert_eq!(step(&mut field), step(&mut back));
            assert_same(&field, &back);
            back = kept(&back);
        }
        assert!(back.recalling());
        assert_same(&field, &back);
    }

    #[test]
    fn text_put_into_a_draft_is_the_same_as_put_into_the_field() {
        let mut field = TextField::multiline();
        let mut draft = DraftText::from(field.clone());
        let long = "长".repeat(UNDO_BYTES / 4);
        let many: Vec<String> = (0..UNDO_LIMIT + 5).map(|i| i.to_string()).collect();
        let texts = (["", "问", "问", "", long.as_str(), "短", long.as_str(), "x"].into_iter())
            .chain(many.iter().map(String::as_str));
        for text in texts {
            field.set_text(text);
            draft.set_text(text);
            // 恢复时才按上限去掉旧的，再换回草稿来比。
            let restored = DraftText::from(TextField::from(draft.clone()));
            assert_eq!(restored, DraftText::from(field.clone()));
        }
        assert_eq!(draft.text(), field.text());
    }
}

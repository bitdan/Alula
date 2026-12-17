//! 合并差异标签显示 Agent 一轮里的改动：左侧是这一轮开始时的内容，右侧是工作区的文件。
//!
//! 内容由 `crate::app::agent::review` 给出，不经过 Git，目录不是仓库时也能看。与「未提交的更改」
//! 共用预览标签和全部绘制、折叠、查找。

use super::*;

/// 显示的是哪一轮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TurnSource {
    /// 哪一段会话。
    pub(crate) session: u64,
    /// 会话里第几次改动之后的样子。
    pub(crate) revision: u64,
}

/// 一轮里改过的一个文件。
pub(crate) struct TurnSection {
    pub(crate) path: PathBuf,
    pub(crate) created: bool,
    pub(crate) deleted: bool,
    /// 差异；不知道改之前的内容时为原因。
    pub(crate) view: Result<DiffView, String>,
}

impl App {
    /// 合并差异标签正在显示的那一轮；没有打开、显示的是别的内容时为 `None`。
    pub(crate) fn combined_turn(&self) -> Option<TurnSource> {
        self.combined_index()?;
        match self.combined_tab()?.source {
            Source::Turn(source) => Some(source),
            _ => None,
        }
    }

    /// 在预览标签中显示一轮的改动 `sections`；已经在显示 Agent 的改动时换成新的内容。
    pub(in crate::app) fn open_turn_changes(
        &mut self,
        source: TurnSource,
        sections: Vec<TurnSection>,
    ) {
        if self
            .combined_turn()
            .is_some_and(|t| t.session == source.session)
            && let Some(index) = self.combined_index()
        {
            self.activate_tab(index);
            self.update_turn_changes(source, sections);
            return;
        }
        let preview = |id| self.editor.documents.iter().position(|d| d.id == id);
        let index = (self.combined_index())
            .or_else(|| self.git.commit.preview.and_then(preview))
            .unwrap_or_else(|| self.editor.show_output(t!("agent-turn-title"), ""));
        self.activate_tab(index);
        self.start_combined_in(index);
        set_scroll_line(&mut self.editor.documents[index], 0.0);
        self.update_turn_changes(source, sections);
        self.set_focus(Focus::Editor);
        self.relayout();
    }

    /// 换上新的内容：折叠的段、展开的未改动内容和视口顶边的位置不变。
    pub(in crate::app) fn update_turn_changes(
        &mut self,
        source: TurnSource,
        sections: Vec<TurnSection>,
    ) {
        let anchor = self.combined_anchor();
        let (unified, collapse) = (self.editor.diff_unified, self.editor.diff_collapse);
        let Some(tab) = self.git.combined.as_mut() else {
            return;
        };
        tab.source = Source::Turn(source);
        tab.generation += 1;
        let mut old = std::mem::take(&mut tab.sections);
        for section in sections {
            let was = (old.iter().position(|s| s.path == section.path)).map(|i| old.remove(i));
            let body = match section.view {
                Ok(view) if view.is_identical() => {
                    Body::Skipped(t!("git-combined-no-text-change").to_owned())
                }
                Ok(mut view) => {
                    arrange(&mut view, unified, collapse);
                    self.editor.apply_file_types(&mut view);
                    if let Some(Body::Ready(old)) = was.as_ref().map(|s| &s.body) {
                        view.inherit(old);
                    }
                    Body::Ready(Box::new(view))
                }
                Err(reason) => Body::Skipped(reason),
            };
            let change = match (section.deleted, section.created) {
                (true, _) => Change::Deleted,
                (false, true) => Change::Added,
                (false, false) => Change::Modified,
            };
            let id = was.as_ref().map(|s| s.id).unwrap_or_else(|| {
                tab.next_id += 1;
                tab.next_id
            });
            tab.sections.push(Section {
                id,
                path: section.path,
                from: None,
                kind: DiffKind::Whole,
                change,
                body,
                folded: was.is_some_and(|s| s.folded),
                stale: false,
                running: false,
                revision: None,
                stamp: None,
            });
        }
        let count = tab.sections.len();
        // 文件只增不减，顺序不变：按下标记的状态仍然对得上，超出的去掉。
        for at in [&mut tab.current, &mut tab.pressed, &mut tab.hovered] {
            *at = at.filter(|&i| i < count);
        }
        if let Some(anchor) = anchor {
            self.combined_restore(anchor);
        }
        self.sync_combined_title();
        self.clamp_scroll();
        self.request_redraw();
    }

    /// 在单独的差异标签中打开一轮改动的第 `i` 段。
    pub(super) fn open_turn_section(&mut self, i: usize) {
        let Some(Section { path, body, .. }) = self.combined_tab().and_then(|t| t.sections.get(i))
        else {
            return;
        };
        let Body::Ready(view) = body else {
            return;
        };
        let name = winc_editor::display_name(path).into_owned();
        let side = |side: &winc_editor::diff_view::DiffSide| {
            winc_editor::diff_view::DiffSide::new(
                side.title.clone(),
                &side.text.to_string(),
                side.path.clone(),
                winc_syntax::detect(&name),
            )
        };
        let mut single = DiffView::new_with(
            side(&view.old),
            side(&view.new),
            self.editor.diff_indent_heuristic,
        );
        single.source = view.source;
        single.snapshot_path.clone_from(&view.snapshot_path);
        let title = t!("agent-turn-file-title", name = name.as_str());
        self.show_compare(&title, single);
    }
}

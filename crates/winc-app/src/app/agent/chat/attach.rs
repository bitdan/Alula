//! 随问题一起发给 Agent 的附件：选中的代码、文件或文件夹、图片。输入框上方每个附件一个小标签，
//! 点 `×` 拿掉。
//!
//! 附件有两种来路：
//! - 加上的：右键「发送到 Agent」、`Ctrl+Alt+J`、`@` 补全里选的文件。发送后清空。
//! - 跟着编辑器的：编辑区当前标签里选中的代码（或当前的图片）自动带上，标签画得淡一些；点 `×`
//!   以后这一处选区不再带，选区一变又会带上。

use std::path::{Path, PathBuf};

use alula_agent::chat::Backend;
use winc_i18n::t;

use super::CONTEXT_LIMIT;
use crate::app::agent::AgentFocus;
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};
use crate::app::{App, Focus};

/// 一个附件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Attachment {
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

impl App {
    /// 标签上写的字：`lock.rs:12–30`、`docs/`、`a.png`。
    pub(crate) fn attachment_label(&self, attachment: &Attachment) -> String {
        match attachment {
            Attachment::Selection {
                path, first, last, ..
            } => {
                let name = winc_editor::display_name(path);
                if first == last {
                    format!("{name}:{first}")
                } else {
                    format!("{name}:{first}–{last}")
                }
            }
            Attachment::File(path) if winc_backend::fs::is_dir(path) => {
                format!("{}/", self.agent_display_path(path))
            }
            Attachment::File(path) | Attachment::Image(path) => {
                winc_editor::display_name(path).into_owned()
            }
            Attachment::Answer { question, .. } => {
                let short: String = question.chars().take(20).collect();
                t!("agent-side-answer-label", question = short)
            }
            Attachment::Summary { from, .. } => {
                t!("agent-chat-summary-label", from = from.name())
            }
        }
    }

    /// 编辑区当前标签带给 Agent 的内容：选中的代码，或当前的图片；都没有时为 `None`。
    pub(crate) fn agent_live_attachment(&self) -> Option<Attachment> {
        let doc = self.editor.active()?;
        let path = doc.path.clone()?;
        if doc.picture.is_some() {
            return Some(Attachment::Image(path));
        }
        let rope = doc.text().rope()?;
        let len = rope.len_chars();
        let (from, to) = (doc.selection.from().min(len), doc.selection.to().min(len));
        if from == to {
            return None;
        }
        let code = rope.slice(from..to.min(from + CONTEXT_LIMIT)).to_string();
        Some(Attachment::Selection {
            path,
            first: rope.char_to_line(from) + 1,
            last: rope.char_to_line(to) + 1,
            code,
        })
    }

    /// 跟着编辑器、这次要带上的附件：没被 `×` 掉，也不和加上的重复。
    pub(crate) fn agent_shown_live(&self) -> Option<Attachment> {
        let live = self.agent_live_attachment()?;
        let view = &self.agent.view;
        let hidden =
            view.live_dismissed.as_ref() == Some(&live) || view.attachments.contains(&live);
        (!hidden).then_some(live)
    }

    /// 加一个附件（重复的不加），打开聊天面板，焦点放进输入框。
    pub(in crate::app) fn attach_to_agent(&mut self, attachment: Attachment) {
        if !self.agent_wanted() {
            self.flash(t!("agent-chat-disabled"));
            return;
        }
        if !self.agent.view.attachments.contains(&attachment) {
            self.agent.view.attachments.push(attachment);
        }
        if self.agent_chat_shown() {
            self.set_focus(Focus::Agent(AgentFocus::Input));
        } else {
            self.open_agent_chat();
        }
        self.request_redraw();
    }

    /// 命令「添加到 Agent 对话」：当前标签有选区时加选区，图片加图片，否则加整个文件。
    pub(in crate::app) fn attach_current_to_agent(&mut self) {
        let attachment = self.agent_live_attachment().or_else(|| {
            let path = self.editor.active()?.path.clone()?;
            Some(Attachment::File(path))
        });
        match attachment {
            Some(attachment) => self.attach_to_agent(attachment),
            None => self.flash(t!("agent-chat-nothing-to-attach")),
        }
    }

    /// 把路径作为附件：图片文件作为图片，其余（含文件夹）作为文件。
    pub(in crate::app) fn attach_path_to_agent(&mut self, path: &Path) {
        let attachment = if crate::app::preview::images::is_picture_file(path) {
            Attachment::Image(path.to_path_buf())
        } else {
            Attachment::File(path.to_path_buf())
        };
        self.attach_to_agent(attachment);
    }

    /// 拿掉第 `index` 个加上的附件。
    pub(super) fn detach_agent(&mut self, index: usize) {
        let view = &mut self.agent.view;
        if index < view.attachments.len() {
            view.attachments.remove(index);
        }
        self.request_redraw();
    }

    /// 这一处选区（或图片）不再自动带上。
    pub(super) fn dismiss_agent_live(&mut self) {
        self.agent.view.live_dismissed = self.agent_live_attachment();
        self.request_redraw();
    }

    /// 这次要发的全部附件：加上的，加上跟着编辑器的。
    pub(super) fn agent_attachments_to_send(&self) -> Vec<Attachment> {
        let mut all = self.agent.view.attachments.clone();
        all.extend(self.agent_shown_live());
        all
    }

    /// 右键菜单：Agent 接入开着时，文件树、标签、编辑区和图片的菜单末尾加「发送到 Agent」。
    pub(in crate::app) fn with_agent_menu_item(
        &self,
        target: &MenuTarget,
        mut entries: Vec<MenuEntry>,
    ) -> Vec<MenuEntry> {
        if !self.agent_wanted() {
            return entries;
        }
        if matches!(target, MenuTarget::Diff(..)) {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Item(MenuCommand::AskAgent, true));
            entries.push(MenuEntry::Item(MenuCommand::CommentOnDiff, true));
            return entries;
        }
        let offered = match target {
            MenuTarget::Tree(path) => path.is_some() || self.tree_has_selection(),
            MenuTarget::Tab(id) => self.document_file_target(*id).is_some(),
            MenuTarget::Editor(id) => (self.editor.document(*id)).is_some_and(|d| d.path.is_some()),
            MenuTarget::Picture => true,
            _ => false,
        };
        if offered {
            entries.push(MenuEntry::Separator);
            entries.push(MenuEntry::Item(MenuCommand::AttachToAgent, true));
        }
        entries
    }

    /// 执行菜单里的「发送到 Agent」。
    pub(in crate::app) fn attach_menu_target_to_agent(&mut self, target: &MenuTarget) {
        match target {
            MenuTarget::Tree(_) => {
                for path in self.tree_targets() {
                    self.attach_path_to_agent(&path);
                }
            }
            MenuTarget::Tab(id) => {
                if let Some(path) = self.document_file_target(*id).map(Path::to_path_buf) {
                    self.attach_path_to_agent(&path);
                }
            }
            _ => self.attach_current_to_agent(),
        }
    }

    /// 文件树里有选中的行。
    fn tree_has_selection(&self) -> bool {
        !self.tree_targets().is_empty()
    }
}

/// 按附件拼出发给 Agent 的问题：提到的文件列在后面，选中的代码附上，图片另外发。返回问题文字
/// 和图片。
pub(super) fn compose(
    app: &App,
    text: &str,
    attachments: &[Attachment],
    mentioned: Vec<String>,
) -> (String, Vec<PathBuf>) {
    let mut files = mentioned;
    let mut code = Vec::new();
    let mut images = Vec::new();
    let mut summary = None;
    for attachment in attachments {
        match attachment {
            Attachment::File(path) => {
                let mut shown = app.agent_display_path(path);
                if winc_backend::fs::is_dir(path) {
                    shown.push('/');
                }
                if !files.contains(&shown) {
                    files.push(shown);
                }
            }
            Attachment::Selection {
                path,
                first,
                last,
                code: text,
            } => {
                let label = t!(
                    "agent-chat-context",
                    path = app.agent_display_path(path),
                    first = *first,
                    last = *last
                );
                code.push(format!("{label}\n```\n{text}\n```"));
            }
            Attachment::Image(path) => images.push(path.clone()),
            Attachment::Answer { question, answer } => code.push(t!(
                "agent-side-answer-context",
                question = question.as_str(),
                answer = answer.as_str()
            )),
            Attachment::Summary { text, .. } => summary = Some(text.as_str()),
        }
    }
    let mut message = match summary {
        // 斜杠命令只有在开头才认得出来。
        Some(summary) if text.starts_with('/') => format!("{text}\n\n{summary}"),
        Some(summary) => format!("{summary}\n\n---\n\n{text}"),
        None => text.to_owned(),
    };
    if !files.is_empty() {
        let list: Vec<String> = files.iter().map(|f| format!("- {f}")).collect();
        message.push_str(&format!(
            "\n\n{}\n{}",
            t!("agent-chat-mentioned"),
            list.join("\n")
        ));
    }
    for block in code {
        message.push_str("\n\n");
        message.push_str(&block);
    }
    (message, images)
}

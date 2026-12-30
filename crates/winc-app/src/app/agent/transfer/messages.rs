//! 设备消息菜单和两类聊天共用的转发目标。菜单打开后只按稳定编号投递。
use super::*;
use crate::app::agent::tasks::{ForwardContent, TaskAction, TaskCommand};
use crate::app::input::context_menu::{MenuCommand, MenuEntry, MenuTarget};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatTarget {
    Entry(Option<usize>),
    Picture(usize, usize),
    File(usize),
    Device(String, String),
    Forward,
}
impl From<Option<usize>> for ChatTarget {
    fn from(value: Option<usize>) -> Self {
        Self::Entry(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Quote,
    Copy,
    Path,
    Forward,
    SaveOriginal,
    Save,
    Open,
    Reveal,
    Hand,
    Cancel,
    Send(usize),
}

impl Action {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Quote => t!("menu-quote-to-agent"),
            Self::Copy => t!("agent-transfer-copy"),
            Self::Path => t!("agent-message-copy-path"),
            Self::Forward | Self::Send(_) => t!("agent-message-forward"),
            Self::SaveOriginal => t!("agent-transfer-save-original"),
            Self::Save => t!("agent-message-save"),
            Self::Open => t!("agent-transfer-open"),
            Self::Reveal => t!("agent-transfer-reveal"),
            Self::Hand => t!("agent-transfer-hand"),
            Self::Cancel => t!("common-cancel"),
        }
    }
}

#[derive(Debug)]
enum Destination {
    Device(String),
    Agent(u64),
}

#[derive(Debug, Default)]
pub(crate) struct Forwarding {
    content: Option<ForwardContent>,
    choices: Vec<(String, Destination)>,
}

fn item(action: Action) -> MenuEntry {
    MenuEntry::Item(MenuCommand::AgentTask(TaskCommand::Message(action)), true)
}

impl App {
    pub(in crate::app) fn message_label(&self, action: Action) -> &str {
        if let Action::Send(i) = action
            && let Some((label, _)) = self.agent.forwarding.choices.get(i)
        {
            return label;
        }
        action.label()
    }

    pub(in crate::app::agent) fn transfer_context_target(
        &self,
        x: f32,
        y: f32,
    ) -> Option<ChatTarget> {
        if !self.agent_panel_shown() || self.agent.overview.is_some() {
            return None;
        }
        let panel = self.agent.transfer.as_ref()?;
        let id = hit_at(&panel.bubbles, x, y)?;
        Some(ChatTarget::Device(panel.device.clone()?, id))
    }

    pub(super) fn open_transfer_menu(&mut self, id: String) {
        if let Some(device) = self.agent.transfer.as_ref().and_then(|p| p.device.clone()) {
            self.open_context_menu(
                MenuTarget::AgentChat(ChatTarget::Device(device, id)),
                self.mouse_position(),
            );
        }
    }

    fn transfer_record(&self, device: &str, id: &str) -> Option<&Record> {
        let panel = self.agent.transfer.as_ref()?;
        if panel.device.as_deref() != Some(device) {
            return None;
        }
        panel.records.iter().find(|r| r.id == id)
    }

    pub(in crate::app::agent) fn transfer_message_menu(
        &self,
        target: &ChatTarget,
    ) -> Option<Vec<MenuEntry>> {
        if *target == ChatTarget::Forward {
            return Some(
                (0..self.agent.forwarding.choices.len())
                    .map(|i| item(Action::Send(i)))
                    .collect(),
            );
        }
        let ChatTarget::Device(device, id) = target else {
            return None;
        };
        let mut menu = vec![];
        if let Some(record) = self.transfer_record(device, id) {
            menu.push(item(Action::Quote));
            match record.goods {
                Goods::Text(_) => menu.extend([Action::Copy, Action::Forward].map(item)),
                Goods::File { ref name, .. }
                    if record.leg == Leg::Done && record.path.is_some() =>
                {
                    menu.extend(
                        [
                            Action::Open,
                            Action::Reveal,
                            Action::Path,
                            Action::Forward,
                            if winc_preview::image::is_image(Path::new(name)) {
                                Action::SaveOriginal
                            } else {
                                Action::Save
                            },
                            Action::Hand,
                        ]
                        .map(item),
                    )
                }
                _ => {}
            }
            if !record.leg.is_over() {
                menu.push(item(Action::Cancel));
            }
        }
        Some(menu)
    }

    pub(in crate::app::agent) fn run_transfer_message(
        &mut self,
        target: &ChatTarget,
        command: MenuCommand,
    ) -> bool {
        let MenuCommand::AgentTask(TaskCommand::Message(action)) = command else {
            return false;
        };
        match (target, action) {
            (ChatTarget::Forward, Action::Send(i)) => self.deliver_forward(i),
            (ChatTarget::Device(device, id), _) => self.device_action(device, id, action),
            _ => {}
        }
        self.request_redraw();
        true
    }

    fn device_action(&mut self, device: &str, id: &str, action: Action) {
        let Some(record) = self.transfer_record(device, id) else {
            return;
        };
        match action {
            Action::Quote => {
                let text = match &record.goods {
                    Goods::Text(t) => t,
                    Goods::File { name, .. } => name,
                };
                let quote = text
                    .trim_end()
                    .lines()
                    .map(|s| format!("> {s}"))
                    .collect::<Vec<_>>()
                    .join("\n");
                if let Some(panel) = &mut self.agent.transfer {
                    panel.media = false;
                    panel.reply = Some((id.to_owned(), quote.clone()));
                    append(&mut panel.input, &format!("{quote}\n\n"));
                    self.set_focus(Focus::Agent(AgentFocus::Transfer));
                }
            }
            Action::Cancel if !record.leg.is_over() => {
                self.press_transfer(TransferHit::Cancel(id.to_owned()))
            }
            Action::Copy => self.copy_transfer(id.to_owned()),
            Action::Forward if matches!(record.goods, Goods::Text(_)) => {
                if let Goods::Text(text) = &record.goods {
                    self.forward_chat_text(text.clone());
                }
            }
            _ if record.leg == Leg::Done && matches!(record.goods, Goods::File { .. }) => {
                let Some(path) = record.path.clone() else {
                    return;
                };
                if !fs::is_file(&path) {
                    return self.unavailable_forward();
                }
                match action {
                    Action::Open => self.press_transfer(TransferHit::Open(path)),
                    Action::Reveal => self.press_transfer(TransferHit::Reveal(path)),
                    Action::Hand => self.press_transfer(TransferHit::Hand(path)),
                    Action::Path => self.set_clipboard(path.display().to_string(), false),
                    Action::Save | Action::SaveOriginal => {
                        self.pick(Pick::Agent(AgentPick::SaveChatFile(path)))
                    }
                    Action::Forward => self.forward_chat_file(path),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub(crate) fn forward_chat_text(&mut self, text: String) {
        self.choose_forward(ForwardContent::Text(text));
    }
    pub(crate) fn forward_chat_file(&mut self, path: PathBuf) {
        self.choose_forward(ForwardContent::File(path));
    }

    fn choose_forward(&mut self, content: ForwardContent) {
        let source = self
            .agent
            .transfer
            .as_ref()
            .and_then(|p| p.device.as_deref());
        let mut choices = Vec::new();
        if let Some(transfers) = self.transfers() {
            for d in self.device_lines() {
                if source != Some(&d.id) && transfers.is_able(&d.id) != Some(false) {
                    choices.push((
                        format!("{} · {}", t!("agent-transfer-to-device"), d.name),
                        Destination::Device(d.id),
                    ));
                }
            }
        }
        let current = self.agent.chat.get().id;
        let draft = t!("agent-transfer-to-draft");
        if source.is_some() {
            choices.push((
                format!("{draft} · {}", t!("agent-transfer-current")),
                Destination::Agent(current),
            ));
        }
        for row in &self.link.shared.agents.borrow().overview().sessions {
            if row.id != current {
                choices.push((
                    format!("{draft} · {} · {}", row.backend.name(), row.title),
                    Destination::Agent(row.id),
                ));
            }
        }
        if choices.is_empty() {
            return self.transfer_trouble(t!("agent-transfer-no-target").to_owned());
        }
        self.agent.forwarding = Forwarding {
            content: Some(content),
            choices,
        };
        self.open_context_menu(
            MenuTarget::AgentChat(ChatTarget::Forward),
            self.mouse_position(),
        );
    }

    fn unavailable_forward(&mut self) {
        self.notify(
            crate::app::NoticeKind::Error,
            t!("agent-transfer-unavailable").to_owned(),
        );
    }

    fn deliver_forward(&mut self, i: usize) {
        let pending = std::mem::take(&mut self.agent.forwarding);
        let Some(content) = pending.content else {
            return;
        };
        if let ForwardContent::File(path) = &content
            && !fs::is_file(path)
        {
            return self.unavailable_forward();
        }
        let Some((_, target)) = pending.choices.get(i) else {
            return;
        };
        match target {
            Destination::Device(device) => {
                let Some(transfers) = self.transfers() else {
                    return self.unavailable_forward();
                };
                if !self.device_lines().iter().any(|d| d.id == *device)
                    || transfers.is_able(device) == Some(false)
                {
                    return self.unavailable_forward();
                }
                self.open_device_chat(device.clone());
                match content {
                    ForwardContent::Text(text) => {
                        if let Err(error) = self.send_text_to(&transfers, device, &text, None) {
                            self.transfer_trouble(error);
                        }
                    }
                    ForwardContent::File(path) => self.send_files_to(device.clone(), vec![path]),
                }
            }
            Destination::Agent(id) => {
                if self.agent.chat.get().id == *id {
                    return self.receive_forward(*id, content);
                }
                let row = self
                    .link
                    .shared
                    .agents
                    .borrow()
                    .overview()
                    .sessions
                    .iter()
                    .find(|r| r.id == *id)
                    .cloned();
                let Some(row) = row else {
                    return self.unavailable_forward();
                };
                let request = match row.window {
                    Some(window) if Some(window) != self.agent_window() => {
                        crate::winc::Request::Focus(window.into(), None)
                    }
                    None if !winc_editor::same_folder(&row.dir, &self.agent_cwd()) => {
                        crate::winc::Request::NewWindow(Some(row.dir.clone()))
                    }
                    _ => return self.receive_forward(*id, content),
                };
                self.link
                    .shared
                    .agents
                    .borrow_mut()
                    .push_action(TaskAction::Forward {
                        id: *id,
                        dir: row.dir,
                        content,
                        since: Instant::now(),
                    });
                self.link.shared.request(request);
            }
        }
    }

    pub(crate) fn receive_forward(&mut self, id: u64, content: ForwardContent) {
        if !self.show_agent_task(id) {
            return self.unavailable_forward();
        }
        self.agent.view.media = None;
        match content {
            ForwardContent::Text(text) => {
                append(&mut self.agent.view.input, &text);
                self.set_focus(Focus::Agent(AgentFocus::Input));
            }
            ForwardContent::File(path) => self.attach_path_to_agent(&path),
        }
        self.request_redraw();
    }
}

fn append(input: &mut TextField, text: &str) {
    let mut draft = input.text().to_owned();
    if !draft.is_empty() {
        draft.push_str("\n\n");
    }
    draft.push_str(text);
    input.set_text(&draft);
    input.set_caret(draft.len(), false);
}

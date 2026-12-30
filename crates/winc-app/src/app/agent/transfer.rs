//! 和一台设备的聊天：和配对过的手机互相发文字和文件。绘制在 `crate::view::agent_transfer`。
//!
//! 从侧栏「聊天」里的设备打开，显示在 Agent 面板里（见 [`super::pane`]），记录照时间排。发出的只到设备，
//! 不会交给 Agent。规则和记录都在 `alula_host::phone::transfer`，这里只读它；要读写磁盘的放到后台做，做完由 [`AgentEvent::Transfer`] 送回来。

pub(crate) mod messages;
mod paste;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use alula_host::phone::Status;
use alula_host::phone::transfer::{Record, Transfers, Unsent, folder};
use alula_remote::{Goods, Leg, Lost, TRANSFER_TEXT};
use cpui_render::Rect;
use winc_backend::fs;
use winc_i18n::t;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::overview::Moving;
use super::pane::hit_at;
use super::tasks::{DeviceLine, TaskState};
use super::{AgentEvent, AgentFocus, AgentPick};
use crate::app::workspace::files::Pick;
use crate::app::{App, Focus, UserEvent};
use crate::field::TextField;
use crate::system;

/// 一次多显示这么多条记录。
const PAGE: usize = 60;
/// 接收文件夹至少隔这么久才再查一次。
const LOOK: Duration = Duration::from_secs(5);
/// 太长的文字存成的文件留这么久，比互传最多等的 7 天长一些。
const KEEP: Duration = Duration::from_secs(9 * 24 * 60 * 60);

/// 设备聊天里能点的地方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransferHit {
    Latest,
    Link(String),
    /// 回到会话。
    Close,
    Media,
    Menu(String),
    /// 打开手机远程的开关。
    TurnOn,
    /// 到「手机远程」卡片看出了什么事，或连接新设备。
    Phone,
    Pair,
    OpenFolder,
    ChooseFolder,
    /// 接着显示更早的。
    Earlier,
    /// 复制这一条的文字。
    Copy(String),
    Cancel(String),
    Open(PathBuf),
    Reveal(PathBuf),
    /// 作为附件加到当前对话。
    Hand(PathBuf),
    Choose(bool),
    Send,
}

/// 后台做完了。
#[derive(Debug)]
pub enum TransferAnswer {
    /// 接收文件夹在哪里，或者为什么不能用。
    Folder(Result<PathBuf, String>),
    /// 要用这个文件夹，试过能不能用了。
    Chosen(PathBuf, Result<(), String>),
    /// 没发成的。
    Unsent(Vec<String>),
}

/// 开着的设备聊天。
#[derive(Debug, Default)]
pub(crate) struct TransferPanel {
    /// 哪一台设备。
    pub device: Option<String>,
    pub media: bool,
    pub media_search: TextField,
    pub media_query: String,
    pub media_groups: Option<[Vec<usize>; 5]>,
    pub media_scroll: f32,
    pub media_max: f32,
    pub bubbles: Vec<(Rect, String)>,
    pub input: TextField,
    reply: Option<(String, String)>,
    pub pasted: Option<paste::Pasted>,
    /// 接收文件夹，还没查好时为 `None`。
    pub folder: Option<Result<PathBuf, String>>,
    looked: Option<Instant>,
    looking: bool,
    /// 选中的设备的记录，和它们是第几版。
    pub records: Vec<Record>,
    pub row_heights: HashMap<String, f32>,
    version: Option<(String, u64)>,
    /// 显示最近的多少条。
    pub shown: usize,
    /// 刚复制的是哪一条。
    pub copied: Option<String>,
    /// 没做成的原因。
    pub error: Option<String>,
    /// 上一帧画出的能点的地方。
    pub hits: Vec<(Rect, TransferHit)>,
    /// 上一帧记录的位置。
    pub list: Rect,
    /// 从最新的一条往上滚动了多少，和最多能滚动多少。
    pub up: f32,
    pub most: f32,
    /// 第一条可见记录及其顶部离列表内容末尾的距离。
    pub anchor: Option<(String, f32)>,
    pub newer: bool,
}

/// 各台设备的收发记录的汇总，各窗口共用；记录变了才重新算。
#[derive(Debug, Default)]
pub(crate) struct DeviceChats {
    version: Option<u64>,
    each: HashMap<String, Tally>,
}

#[derive(Debug, Default)]
struct Tally {
    /// 收好了的有几条，其中看到过的有几条。
    done: usize,
    seen: usize,
    /// 最近一条。
    last: Option<Record>,
    /// 正在传的文件。
    moving: Vec<Record>,
}

/// 不能发的原因。
fn unsent_text(unsent: &Unsent) -> String {
    match unsent {
        Unsent::Empty => t!("agent-transfer-unsent-empty").to_owned(),
        Unsent::TooLarge => t!("agent-transfer-lost-too-large").to_owned(),
        Unsent::NotFile => t!("agent-transfer-unsent-not-file").to_owned(),
        Unsent::TooMany => t!("agent-transfer-unsent-too-many").to_owned(),
        Unsent::Unsaved(error) => t!("agent-transfer-unsent-unsaved", error = error.as_str()),
    }
}

/// 没传成的原因。`incoming` 时接收方是这台电脑。
fn lost_text(lost: Lost, incoming: bool) -> &'static str {
    match (lost, incoming) {
        (Lost::NoSpace, true) => t!("agent-transfer-lost-no-space"),
        (Lost::NoSpace, false) => t!("agent-transfer-lost-no-space-there"),
        (Lost::NoFolder, true) => t!("agent-transfer-lost-no-folder"),
        (Lost::NoFolder, false) => t!("agent-transfer-lost-no-folder-there"),
        (Lost::Unwritable, true) => t!("agent-transfer-lost-unwritable"),
        (Lost::Unwritable, false) => t!("agent-transfer-lost-unwritable-there"),
        (Lost::TooLarge, _) => t!("agent-transfer-lost-too-large"),
        (Lost::Changed, true) => t!("agent-transfer-lost-changed-there"),
        (Lost::Changed, false) => t!("agent-transfer-lost-changed"),
        (Lost::Mismatch, _) => t!("agent-transfer-lost-mismatch"),
        (Lost::Other, _) => t!("agent-transfer-lost-other"),
    }
}

/// 传了百分之几；还没传完时不显示 100。
fn percent(record: &Record) -> u64 {
    let done = u128::from(record.have) * 100 / u128::from(record.size().max(1));
    u64::try_from(done).unwrap_or(0).min(99)
}

/// 一条记录传到哪一步了。
pub(crate) fn state_text(record: &Record) -> String {
    let percent = percent(record);
    match record.leg {
        Leg::Waiting if record.preparing => t!("agent-transfer-preparing").to_owned(),
        Leg::Waiting if record.have > 0 => t!("agent-transfer-paused", percent = percent),
        Leg::Waiting => t!("agent-transfer-waiting").to_owned(),
        Leg::Moving => t!("agent-transfer-moving", percent = percent),
        Leg::Done if record.incoming => t!("agent-transfer-received").to_owned(),
        Leg::Done => t!("agent-transfer-sent").to_owned(),
        Leg::Cancelled => t!("agent-transfer-cancelled").to_owned(),
        Leg::Expired => t!("agent-transfer-expired").to_owned(),
        Leg::Failed(lost) => lost_text(lost, record.incoming).to_owned(),
    }
}

/// 列表里说最近一条：文字的开头，或者文件和它传到哪一步。
fn last_text(record: &Record, online: bool) -> String {
    match &record.goods {
        Goods::Text(text) => {
            let line = text.lines().find(|line| !line.trim().is_empty());
            let line: String = line.unwrap_or_default().trim().chars().take(120).collect();
            match record.incoming {
                true => line,
                false => t!("agent-chats-you", text = line),
            }
        }
        Goods::File { name, .. } if record.leg == Leg::Waiting && !online => {
            t!("agent-chats-waiting-device", name = name.as_str())
        }
        Goods::File { name, .. } => format!("{name} · {}", state_text(record)),
    }
}

/// 传了几分之几，0 到 1。
pub(crate) fn share(record: &Record) -> f32 {
    let done = record.have as f64 / record.size().max(1) as f64;
    (done as f32).clamp(0.0, 1.0)
}

/// `1.2 MiB` 这样的大小。
pub(crate) fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        (value, unit) = (value / 1024.0, unit + 1);
    }
    match unit {
        0 => format!("{bytes} B"),
        _ => format!("{value:.1} {}", UNITS[unit]),
    }
}

/// 建好用户要用的接收文件夹，试试能不能写；不能用时返回说明。
pub(in crate::app) fn prepare_folder(path: &Path) -> Result<(), String> {
    folder::prepare(path).map_err(|problem| problem.text())
}

/// 太长的文字存成一个文件再发，返回它在哪里。顺便删掉存放太久的。
fn save_text(dir: &Path, text: &str) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    // 只给本人看。
    #[cfg(unix)]
    fs::set_mode(dir, 0o700)?;
    let now = SystemTime::now();
    let before = fs::Stamp::from(now.checked_sub(KEEP).unwrap_or(UNIX_EPOCH));
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        let modified = fs::metadata(&path).ok().and_then(|meta| meta.modified);
        if entry.kind.is_file() && modified.is_some_and(|stamp| stamp < before) {
            let _ = fs::remove_file(path);
        }
    }
    let stamp = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let path = dir.join(format!("{}-{stamp}.txt", t!("agent-transfer-text-name")));
    fs::write(&path, text.as_bytes())?;
    Ok(path)
}

impl App {
    /// 互传的记录；手机远程没开时为 `None`。
    fn transfers(&self) -> Option<Transfers> {
        let hub = self.link.shared.agents.borrow();
        hub.phone.transfers.clone()
    }

    /// 记录变了时重新汇总；`seen` 是正看着的设备，它收到的都算看过了。
    fn tally_transfers(&self, seen: Option<&str>) {
        let mut hub = self.link.shared.agents.borrow_mut();
        let Some(transfers) = hub.phone.transfers.clone() else {
            return;
        };
        let ids: Vec<String> = hub.phone.devices.iter().map(|d| d.id.clone()).collect();
        let version = transfers.version();
        let chats = &mut hub.device_chats;
        let known = ids.iter().all(|id| chats.each.contains_key(id));
        if chats.version != Some(version) || !known || chats.each.len() != ids.len() {
            // 刚启动时已经有的不算新的。
            let first = chats.version.is_none();
            let mut old = std::mem::take(&mut chats.each);
            for id in ids {
                let mut records = transfers.records(&id);
                let received = |r: &&Record| r.incoming && r.leg == Leg::Done;
                let done = records.iter().filter(received).count();
                let seen = match old.remove(&id) {
                    Some(tally) => tally.seen.min(done),
                    None if first => done,
                    None => 0,
                };
                let is_file = |r: &&Record| matches!(r.goods, Goods::File { .. });
                let moving = (records.iter())
                    .filter(|r| r.leg == Leg::Moving)
                    .filter(is_file)
                    .cloned()
                    .collect();
                let tally = Tally {
                    done,
                    seen,
                    last: records.pop(),
                    moving,
                };
                chats.each.insert(id, tally);
            }
            chats.version = Some(version);
        }
        if let Some(tally) = seen.and_then(|id| chats.each.get_mut(id)) {
            tally.seen = tally.done;
        }
    }

    /// 列表里的各台设备。
    pub(crate) fn device_lines(&self) -> Vec<DeviceLine> {
        self.tally_transfers(None);
        let hub = self.link.shared.agents.borrow();
        (hub.phone.devices.iter())
            .map(|device| {
                let tally = hub.device_chats.each.get(&device.id);
                let last = tally.and_then(|tally| tally.last.as_ref());
                DeviceLine {
                    id: device.id.clone(),
                    name: device.name.clone(),
                    online: device.online,
                    text: last.map_or_else(
                        || t!("agent-chats-nothing-sent").to_owned(),
                        |record| last_text(record, device.online),
                    ),
                    state: match last.map(|record| record.leg) {
                        Some(Leg::Moving) => TaskState::Running,
                        Some(Leg::Failed(_)) => TaskState::Failed,
                        _ => TaskState::Idle,
                    },
                    at: last.map_or(0, |record| record.at / 1000),
                    new: tally.map_or(0, |tally| tally.done - tally.seen),
                }
            })
            .collect()
    }

    /// 正在传的文件。
    pub(in crate::app::agent) fn moving_files(&self) -> Vec<Moving> {
        self.tally_transfers(None);
        let hub = self.link.shared.agents.borrow();
        let mut files = Vec::new();
        for device in &hub.phone.devices {
            let tally = hub.device_chats.each.get(&device.id);
            files.extend(
                tally
                    .into_iter()
                    .flat_map(|tally| &tally.moving)
                    .map(|r| Moving {
                        device: device.id.clone(),
                        name: device.name.clone(),
                        record: r.clone(),
                    }),
            );
        }
        files
    }

    /// 在面板里打开和 `device` 的聊天。
    pub(crate) fn open_device_chat(&mut self, device: String) {
        self.agent.tasks.pull_card = None;
        self.close_agent_menu();
        self.agent.overview = None;
        self.show_transfer_device(device);
        self.reveal_agent_pane();
        self.request_redraw();
    }

    /// 换成看 `device`，没发出的字各留各的。
    fn show_transfer_device(&mut self, device: String) {
        self.keep_transfer_draft();
        let draft = self.agent.transfer_drafts.get(&device).cloned();
        let panel = self.agent.transfer.get_or_insert_with(|| TransferPanel {
            input: TextField::multiline(),
            reply: None,
            ..TransferPanel::default()
        });
        (panel.device, panel.shown, panel.up) = (Some(device), PAGE, 0.0);
        (panel.error, panel.copied) = (None, None);
        panel.pasted = None;
        panel.anchor = None;
        panel.newer = false;
        panel.media = false;
        panel.media_search = TextField::default();
        panel.media_groups = None;
        panel.media_scroll = 0.0;
        panel.hits.clear();
        panel.bubbles.clear();
        panel.reply = None;
        panel.input.set_text(&draft.unwrap_or_default());
        self.ime.field_preedit.clear();
    }

    pub(in crate::app::agent) fn keep_transfer_draft(&mut self) {
        let Some(panel) = &self.agent.transfer else {
            return;
        };
        if let Some(device) = &panel.device {
            let (device, text) = (device.clone(), panel.input.text().to_owned());
            match text.is_empty() {
                true => self.agent.transfer_drafts.remove(&device),
                false => self.agent.transfer_drafts.insert(device, text),
            };
        }
    }

    /// 每帧画设备聊天之前：记录变了就换上新的，设备撤销了就回到会话，隔一会儿看看接收文件夹。
    pub(crate) fn settle_transfer_panel(&mut self) {
        let Some(panel) = &self.agent.transfer else {
            return;
        };
        let gone = {
            let hub = self.link.shared.agents.borrow();
            let known = |id: &String| hub.phone.devices.iter().any(|d| d.id == *id);
            // 没开着时不知道有哪些设备。
            hub.phone.status == Status::On && !panel.device.as_ref().is_some_and(known)
        };
        if gone {
            return self.show_talk();
        }
        self.tally_transfers(panel.device.as_deref());
        let transfers = self.transfers();
        let Some(panel) = &mut self.agent.transfer else {
            return;
        };
        let (Some(transfers), Some(device)) = (&transfers, &panel.device) else {
            panel.media_groups = None;
            panel.row_heights.clear();
            (panel.records, panel.version) = (Vec::new(), None);
            return;
        };
        let version = Some((device.clone(), transfers.version()));
        let changed = panel.version != version;
        if changed {
            let records = transfers.records(device);
            if panel.up > 0.0
                && let Some(last) = panel.records.last()
                && let Some(index) = records.iter().rposition(|r| r.id == last.id)
            {
                let added = records.len() - index - 1;
                panel.newer |= added > 0;
                panel.shown = (panel.shown + added).min(records.len().max(PAGE));
            }
            panel.media_groups = None;
            if panel.row_heights.len() > records.len().saturating_mul(2) {
                panel.row_heights.clear();
            }
            (panel.records, panel.version) = (records, version);
        }
        let due = panel.looked.is_none_or(|last| last.elapsed() >= LOOK);
        if (changed || panel.folder.is_none()) && due {
            self.look_at_transfer_folder();
        }
    }

    /// 在后台做 `job`，做完送回来；测试里没有事件循环，就地做。
    fn transfer_job(&mut self, job: impl FnOnce() -> TransferAnswer + Send + 'static) {
        match self.link.proxy.clone() {
            Some(proxy) => winc_editor::background::spawn_blocking(move || {
                let answer = Box::new(job());
                let _ = proxy.send_event(UserEvent::Agent(AgentEvent::Transfer(answer)));
            }),
            None => {
                let answer = job();
                self.transfer_answered(answer);
            }
        }
    }

    fn look_at_transfer_folder(&mut self) {
        let Some(transfers) = self.transfers() else {
            return;
        };
        let Some(panel) = &mut self.agent.transfer else {
            return;
        };
        if std::mem::replace(&mut panel.looking, true) {
            return;
        }
        panel.looked = Some(Instant::now());
        self.transfer_job(move || {
            TransferAnswer::Folder(transfers.check_folder().map_err(|p| p.text()))
        });
    }

    /// 后台做完了。
    pub(in crate::app::agent) fn transfer_answered(&mut self, answer: TransferAnswer) {
        match answer {
            TransferAnswer::Folder(found) => {
                if let Some(panel) = &mut self.agent.transfer {
                    (panel.folder, panel.looking) = (Some(found), false);
                }
            }
            TransferAnswer::Chosen(path, Ok(())) => {
                self.config.agent.transfer_folder = Some(path.to_string_lossy().into_owned());
                self.save_config();
                // 核心要等这个事件处理完才跟上配置，先告诉它，才查得到新的。
                if let Some(transfers) = self.transfers() {
                    transfers.set_folder(Some(path));
                }
                if let Some(panel) = &mut self.agent.transfer {
                    panel.error = None;
                }
                self.look_at_transfer_folder();
            }
            TransferAnswer::Chosen(_, Err(problem)) => self.transfer_trouble(problem),
            TransferAnswer::Unsent(problems) if problems.is_empty() => {}
            TransferAnswer::Unsent(problems) => self.transfer_trouble(problems.join("\n")),
        }
        self.request_redraw();
    }

    /// 说明没做成的原因：设备聊天开着时写在它的输入框上面。
    fn transfer_trouble(&mut self, text: String) {
        match &mut self.agent.transfer {
            Some(panel) => panel.error = Some(text),
            None => self.notify(crate::app::NoticeKind::Error, text),
        }
    }

    /// 选文件夹的对话框从哪里开始。
    pub(in crate::app::agent) fn transfer_folder_shown(&self) -> Option<PathBuf> {
        let panel = self.agent.transfer.as_ref()?;
        panel.folder.as_ref()?.as_ref().ok().cloned()
    }

    /// 用户选了接收文件夹：试过能用才设。
    pub(in crate::app::agent) fn set_transfer_folder(&mut self, path: PathBuf) {
        self.transfer_job(move || {
            let ready = prepare_folder(&path);
            TransferAnswer::Chosen(path, ready)
        });
    }

    /// 把文件发给选中的设备。
    pub(in crate::app::agent) fn send_transfer_files(&mut self, files: Vec<PathBuf>) {
        let device = self.agent.transfer.as_ref().and_then(|p| p.device.clone());
        if let Some(device) = device {
            self.send_files_to(device, files);
        }
    }

    /// 把文件发给 `device`：读磁盘在后台做。
    pub(in crate::app::agent) fn send_files_to(&mut self, device: String, files: Vec<PathBuf>) {
        self.send_selected_files(device, files, false);
    }

    pub(in crate::app::agent) fn send_selected_files(
        &mut self,
        device: String,
        files: Vec<PathBuf>,
        as_file: bool,
    ) {
        let Some(transfers) = self.transfers() else {
            return self.transfer_trouble(t!("agent-transfer-off").to_owned());
        };
        if let Some(panel) = &mut self.agent.transfer {
            (panel.error, panel.up) = (None, 0.0);
        }
        self.transfer_job(move || {
            let sent = transfers.send_with_mode(&device, &files, as_file);
            let failed = files.iter().zip(sent).filter_map(|(file, sent)| {
                let why = unsent_text(&sent.err()?);
                let name = winc_editor::display_name(file);
                Some(t!("agent-transfer-unsent", name = name, why = why))
            });
            TransferAnswer::Unsent(failed.collect())
        });
    }

    /// 优先确认粘贴的图片，保留文字草稿；太长的文字存成文件再发。
    fn send_transfer_input(&mut self) {
        let transfers = self.transfers();
        let Some(panel) = &mut self.agent.transfer else {
            return;
        };
        let (Some(transfers), Some(device)) = (transfers, panel.device.clone()) else {
            return;
        };
        if let Some(image) = panel.pasted.take() {
            (panel.error, panel.up) = (None, 0.0);
            return self.send_pasted_image(transfers, device, image);
        }
        let text = panel.input.text().to_owned();
        if text.trim().is_empty() {
            return;
        }
        (panel.error, panel.up) = (None, 0.0);
        let reply = panel
            .reply
            .as_ref()
            .filter(|(_, quote)| text.contains(quote))
            .map(|(id, _)| id.clone());
        if let Err(problem) = self.send_text_to(&transfers, &device, &text, reply) {
            return self.transfer_trouble(problem);
        }
        if let Some(panel) = &mut self.agent.transfer {
            panel.input.set_text("");
            panel.reply = None;
        }
        self.agent.transfer_drafts.remove(&device);
    }

    fn send_text_to(
        &mut self,
        transfers: &Transfers,
        device: &str,
        text: &str,
        reply: Option<String>,
    ) -> Result<(), String> {
        if text.len() > TRANSFER_TEXT {
            let dir = crate::app::terminal::local_paste::paste_dir().with_file_name("transfer");
            let file = save_text(&dir, text)
                .map_err(|error| t!("agent-transfer-unsent-unsaved", error = error.to_string()))?;
            self.send_files_to(device.to_owned(), vec![file]);
            Ok(())
        } else {
            transfers
                .send_reply(device, text, reply)
                .map(|_| ())
                .map_err(|error| unsent_text(&error))
        }
    }

    // ---- 点击和按键 ----

    /// 在设备聊天上按下：按钮、输入框，其余的地方把焦点给输入框。
    pub(in crate::app::agent) fn click_transfer(&mut self, x: f32, y: f32) {
        let Some(panel) = &self.agent.transfer else {
            return;
        };
        if let Some(hit) = hit_at(&panel.hits, x, y) {
            return self.press_transfer(hit);
        }
        let field = if panel.media {
            &panel.media_search
        } else {
            &panel.input
        };
        let typing = field.view.area.contains(x, y);
        self.set_focus(Focus::Agent(AgentFocus::Transfer));
        if typing {
            self.click_field(x, y);
        }
    }

    /// 焦点在设备聊天的输入框里时的按键：`Enter` 发送，`Shift+Enter` 换行，`Esc` 回到会话。
    pub(in crate::app::agent) fn on_key_transfer(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        let Some(panel) = &mut self.agent.transfer else {
            return;
        };
        let shift = self.pointer.modifiers.shift_key();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) if panel.media => {
                return self.press_transfer(TransferHit::Media);
            }
            Key::Named(NamedKey::Escape) if panel.pasted.is_some() => panel.pasted = None,
            Key::Named(NamedKey::Escape) => return self.show_talk(),
            Key::Named(NamedKey::PageDown) => self.wheel_transfer_list(300.0),
            Key::Named(NamedKey::PageUp) => self.wheel_transfer_list(-300.0),
            Key::Named(NamedKey::Enter) if panel.media => return,
            _ if panel.media => self.on_key_field(event, base, cmd),
            Key::Named(NamedKey::Enter) if shift => self.edit_field(|f| f.insert("\n")),
            Key::Named(NamedKey::Enter) if event.repeat => return,
            Key::Named(NamedKey::Enter) => self.send_transfer_input(),
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if !cmd => {
                let down = *key == NamedKey::ArrowDown;
                panel.input.move_vertical(down, shift);
            }
            _ => self.on_key_field(event, base, cmd),
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 在设备聊天上滚动；鼠标在放不下的输入框上时滚动它。
    pub(in crate::app::agent) fn wheel_transfer(&mut self, (x, y): (f32, f32), dy: f32) {
        let Some(panel) = &mut self.agent.transfer else {
            return;
        };
        let view = &mut panel.input.view;
        if !panel.media && view.area.contains(x, y) {
            let rows = view.rows.last().map_or(1, |last| last + 1) as f32 * view.line_height;
            let most = (rows - view.area.h).max(0.0);
            let next = (view.scroll + dy).clamp(0.0, most);
            if next != view.scroll {
                view.scroll = next;
                return;
            }
        }
        self.wheel_transfer_list(dy);
    }

    fn wheel_transfer_list(&mut self, dy: f32) {
        if let Some(panel) = &mut self.agent.transfer {
            if panel.media {
                panel.media_scroll = (panel.media_scroll + dy).clamp(0.0, panel.media_max);
            } else {
                panel.up = (panel.up - dy).clamp(0.0, panel.most);
                if dy < 0.0 && panel.up == panel.most && panel.shown < panel.records.len() {
                    panel.shown += PAGE;
                }
            }
            self.request_redraw();
        }
    }

    fn press_transfer(&mut self, hit: TransferHit) {
        match hit {
            TransferHit::Link(url) => self.transfer_opened(system::open_url(&url)),
            TransferHit::Menu(id) => self.open_transfer_menu(id),
            TransferHit::Media => {
                if let Some(panel) = &mut self.agent.transfer {
                    panel.media = !panel.media;
                    panel.hits.clear();
                    panel.bubbles.clear();
                    self.set_focus(Focus::Agent(AgentFocus::Transfer));
                }
            }
            TransferHit::Close => return self.show_talk(),
            TransferHit::TurnOn => self.settings_set_phone(true),
            TransferHit::Phone | TransferHit::Pair => {
                return self.open_phone_panel(hit == TransferHit::Pair);
            }
            TransferHit::OpenFolder => {
                // 默认的那个收第一个文件时才建，先建好才打得开。
                if let Some(path) = self.transfer_folder_shown() {
                    let opened = fs::create_dir_all(&path)
                        .and_then(|()| system::open_with_default_app(&path));
                    self.transfer_opened(opened);
                }
            }
            TransferHit::ChooseFolder => self.pick(Pick::Agent(AgentPick::TransferFolder)),
            TransferHit::Latest => {
                if let Some(panel) = &mut self.agent.transfer {
                    panel.up = 0.0;
                    panel.shown = PAGE;
                }
            }
            TransferHit::Earlier => {
                if let Some(panel) = &mut self.agent.transfer {
                    panel.shown += PAGE;
                }
            }
            TransferHit::Copy(id) => self.copy_transfer(id),
            TransferHit::Cancel(id) => {
                let device = self.agent.transfer.as_ref().and_then(|p| p.device.clone());
                if let Some((transfers, device)) = self.transfers().zip(device) {
                    transfers.cancel_item(&device, &id);
                }
            }
            TransferHit::Open(path) => {
                let opened = system::open_with_default_app(&path);
                self.transfer_opened(opened);
            }
            TransferHit::Reveal(path) => {
                let shown = system::reveal_in_file_manager(&path);
                self.transfer_opened(shown);
            }
            TransferHit::Hand(path) => {
                self.show_talk();
                return self.attach_path_to_agent(&path);
            }
            TransferHit::Choose(as_file) => {
                let device = self.agent.transfer.as_ref().and_then(|p| p.device.clone());
                if let Some(device) = device {
                    self.pick(Pick::Agent(AgentPick::Transfer(device, as_file)));
                }
            }
            TransferHit::Send => self.send_transfer_input(),
        }
        self.request_redraw();
    }

    fn transfer_opened(&mut self, result: std::io::Result<()>) {
        if let Err(error) = result {
            let error = error.to_string();
            self.transfer_trouble(t!("workspace-open-default-app-failed", error = error));
        }
    }

    fn copy_transfer(&mut self, id: String) {
        let Some(panel) = &self.agent.transfer else {
            return;
        };
        let found = panel.records.iter().find(|r| r.id == id);
        let Some(Goods::Text(text)) = found.map(|r| r.goods.clone()) else {
            return;
        };
        let copied = self.clipboard.set_text(text, false);
        if let Some(panel) = &mut self.agent.transfer {
            panel.copied = copied.then_some(id);
        }
    }
}

#[cfg(test)]
mod tests;

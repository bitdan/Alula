//! 「互传」卡片：和配对过的手机互相发文字和文件。绘制在 `crate::view::agent_transfer`。
//!
//! 从侧栏的「互传」打开，盖在窗口上，是模态的。左边是设备，右边是和它的收发记录，照时间排。规则和记录都在
//! `alula_host::phone::transfer`，这里只读它；要读写磁盘的放到后台做，做完由 [`AgentEvent::Transfer`] 送回来。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use alula_host::phone::transfer::{Record, Transfers, Unsent, folder};
use alula_remote::{Goods, Leg, Lost, TRANSFER_TEXT};
use cpui_render::Rect;
use winc_backend::fs;
use winc_i18n::t;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::{AgentEvent, AgentFocus, AgentPick};
use crate::app::workspace::files::Pick;
use crate::app::{App, Drag, Focus, Hover, UserEvent};
use crate::field::TextField;
use crate::system;

/// 一次多显示这么多条记录。
const PAGE: usize = 60;
/// 接收文件夹至少隔这么久才再查一次。
const LOOK: Duration = Duration::from_secs(5);
/// 太长的文字存成的文件留这么久，比互传最多等的 7 天长一些。
const KEEP: Duration = Duration::from_secs(9 * 24 * 60 * 60);

/// 卡片上能点的地方。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TransferHit {
    Close,
    /// 打开手机远程的开关。
    TurnOn,
    /// 到「手机远程」卡片看出了什么事，或连接新设备。
    Phone,
    Pair,
    /// 看和这台设备的记录。
    Device(String),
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
    Choose,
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

/// 开着的卡片。
#[derive(Debug, Default)]
pub(crate) struct TransferPanel {
    /// 打开以前的焦点，关掉时还回去。
    before: Option<Focus>,
    /// 选中的设备。
    pub device: Option<String>,
    pub input: TextField,
    /// 接收文件夹，还没查好时为 `None`。
    pub folder: Option<Result<PathBuf, String>>,
    looked: Option<Instant>,
    looking: bool,
    /// 选中的设备的记录，和它们是第几版。
    pub records: Vec<Record>,
    version: Option<(String, u64)>,
    /// 显示最近的多少条。
    pub shown: usize,
    /// 刚复制的是哪一条。
    pub copied: Option<String>,
    /// 没做成的原因。
    pub error: Option<String>,
    /// 上一帧画出的能点的地方。
    pub hits: Vec<(Rect, TransferHit)>,
    /// 上一帧卡片和记录的位置。
    pub card: Rect,
    pub list: Rect,
    /// 从最新的一条往上滚动了多少，和最多能滚动多少。
    pub up: f32,
    pub most: f32,
}

/// 收到了新的、还没打开「互传」看过；各窗口共用。
#[derive(Debug, Default)]
pub(crate) struct Unseen {
    version: Option<u64>,
    /// 看到过的、收好了的有几条。
    done: usize,
    pub new: bool,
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

/// `1.2 MB` 这样的大小。
pub(crate) fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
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

    /// 侧栏「互传」一行：没传完的一共几项，有没有还没看过的新东西。
    pub(crate) fn transfer_entry(&self) -> (usize, bool) {
        let mut hub = self.link.shared.agents.borrow_mut();
        let Some(transfers) = hub.phone.transfers.clone() else {
            return (0, false);
        };
        let ids: Vec<String> = hub.phone.devices.iter().map(|d| d.id.clone()).collect();
        let version = transfers.version();
        let open = self.overlays.transfer.is_some();
        let unseen = &mut hub.unseen_transfers;
        if unseen.version != Some(version) || open && unseen.new {
            let received = |r: &Record| r.incoming && r.leg == Leg::Done;
            let done = (ids.iter())
                .map(|id| transfers.records(id).iter().filter(|r| received(r)).count())
                .sum();
            // 刚启动时已经有的不算新的。
            let first = unseen.version.is_none();
            unseen.new = !open && (unseen.new || !first && done > unseen.done);
            (unseen.version, unseen.done) = (Some(version), done);
        }
        let new = unseen.new;
        let count = ids.iter().map(|id| transfers.unfinished(id)).sum();
        (count, new)
    }

    /// 打开卡片，先看在线的设备。
    pub(crate) fn open_transfer_panel(&mut self) {
        self.agent.tasks.pull_card = None;
        let device = {
            let hub = self.link.shared.agents.borrow();
            let devices = &hub.phone.devices;
            let waiting = |id: &str| {
                let transfers = hub.phone.transfers.as_ref();
                transfers.is_some_and(|all| all.unfinished(id) > 0)
            };
            (devices.iter().find(|d| d.online))
                .or_else(|| devices.iter().find(|d| waiting(&d.id)))
                .or(devices.first())
                .map(|d| d.id.clone())
        };
        self.overlays.transfer = Some(TransferPanel {
            before: Some(self.focus),
            input: TextField::multiline(),
            ..TransferPanel::default()
        });
        self.show_transfer_device(device);
        self.request_redraw();
    }

    /// 换成看 `device`，没发出的字各留各的。
    fn show_transfer_device(&mut self, device: Option<String>) {
        self.keep_transfer_draft();
        let draft = device
            .as_ref()
            .and_then(|id| self.agent.transfer_drafts.get(id));
        let draft = draft.cloned().unwrap_or_default();
        let Some(panel) = &mut self.overlays.transfer else {
            return;
        };
        let has = device.is_some();
        (panel.device, panel.shown, panel.up) = (device, PAGE, 0.0);
        (panel.error, panel.copied) = (None, None);
        panel.input.set_text(&draft);
        self.ime.field_preedit.clear();
        if has {
            self.set_focus(Focus::Agent(AgentFocus::Transfer));
        }
    }

    fn keep_transfer_draft(&mut self) {
        let Some(panel) = &self.overlays.transfer else {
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

    fn close_transfer_panel(&mut self) {
        self.keep_transfer_draft();
        let Some(panel) = self.overlays.transfer.take() else {
            return;
        };
        self.ime.field_preedit.clear();
        self.set_focus(panel.before.unwrap_or(Focus::Editor));
        self.refresh_pointer_hover();
        self.request_redraw();
    }

    /// 每帧画卡片之前：记录变了就换上新的，选中的设备撤销了就换一台，隔一会儿看看接收文件夹。
    pub(crate) fn settle_transfer_panel(&mut self) {
        let Some(panel) = &self.overlays.transfer else {
            return;
        };
        let (gone, first) = {
            let hub = self.link.shared.agents.borrow();
            let devices = &hub.phone.devices;
            let known = |id: &String| devices.iter().any(|d| d.id == *id);
            let gone = !panel.device.as_ref().is_some_and(known);
            (gone, devices.first().map(|d| d.id.clone()))
        };
        if gone && panel.device != first {
            self.show_transfer_device(first);
        }
        let transfers = self.transfers();
        let Some(panel) = &mut self.overlays.transfer else {
            return;
        };
        let (Some(transfers), Some(device)) = (&transfers, &panel.device) else {
            (panel.records, panel.version) = (Vec::new(), None);
            return;
        };
        let version = Some((device.clone(), transfers.version()));
        let changed = panel.version != version;
        if changed {
            (panel.records, panel.version) = (transfers.records(device), version);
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
        let Some(panel) = &mut self.overlays.transfer else {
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
                if let Some(panel) = &mut self.overlays.transfer {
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
                if let Some(panel) = &mut self.overlays.transfer {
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

    /// 说明没做成的原因：卡片开着时写在卡片上，提示会被它盖住。
    fn transfer_trouble(&mut self, text: String) {
        match &mut self.overlays.transfer {
            Some(panel) => panel.error = Some(text),
            None => self.notify(crate::app::NoticeKind::Error, text),
        }
    }

    /// 选文件夹的对话框从哪里开始。
    pub(in crate::app::agent) fn transfer_folder_shown(&self) -> Option<PathBuf> {
        let panel = self.overlays.transfer.as_ref()?;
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
        let device = self
            .overlays
            .transfer
            .as_ref()
            .and_then(|p| p.device.clone());
        if let Some(device) = device {
            self.send_files_to(device, files);
        }
    }

    /// 把文件发给 `device`：读磁盘在后台做。
    pub(in crate::app::agent) fn send_files_to(&mut self, device: String, files: Vec<PathBuf>) {
        let Some(transfers) = self.transfers() else {
            return self.transfer_trouble(t!("agent-transfer-off").to_owned());
        };
        if let Some(panel) = &mut self.overlays.transfer {
            (panel.error, panel.up) = (None, 0.0);
        }
        self.transfer_job(move || {
            let sent = transfers.send_files(&device, &files);
            let failed = files.iter().zip(sent).filter_map(|(file, sent)| {
                let why = unsent_text(&sent.err()?);
                let name = winc_editor::display_name(file);
                Some(t!("agent-transfer-unsent", name = name, why = why))
            });
            TransferAnswer::Unsent(failed.collect())
        });
    }

    /// 发出输入框里的字；太长的存成文件再发。
    fn send_transfer_text(&mut self) {
        let transfers = self.transfers();
        let Some(panel) = &mut self.overlays.transfer else {
            return;
        };
        let (Some(transfers), Some(device)) = (transfers, panel.device.clone()) else {
            return;
        };
        let text = panel.input.text().to_owned();
        if text.trim().is_empty() {
            return;
        }
        (panel.error, panel.up) = (None, 0.0);
        if text.len() > TRANSFER_TEXT {
            let dir = crate::app::terminal::local_paste::paste_dir().with_file_name("transfer");
            match save_text(&dir, &text) {
                Ok(file) => self.send_files_to(device.clone(), vec![file]),
                Err(error) => {
                    let error = error.to_string();
                    return self
                        .transfer_trouble(t!("agent-transfer-unsent-unsaved", error = error));
                }
            }
        } else if let Err(unsent) = transfers.send_text(&device, &text) {
            return self.transfer_trouble(unsent_text(&unsent));
        }
        if let Some(panel) = &mut self.overlays.transfer {
            panel.input.set_text("");
        }
        self.agent.transfer_drafts.remove(&device);
    }

    // ---- 点击和按键 ----

    /// 在卡片打开时按下鼠标，返回是否处理了：卡片是模态的，点外面关掉，没发出的字留着。
    pub(in crate::app::agent) fn click_transfer_panel(
        &mut self,
        left: bool,
        x: f32,
        y: f32,
    ) -> bool {
        let Some(panel) = &self.overlays.transfer else {
            return false;
        };
        if !left {
            return true;
        }
        let hit = (panel.hits.iter())
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| hit.clone());
        if let Some(hit) = hit {
            self.press_transfer(hit);
        } else if panel.device.is_some() && panel.input.view.area.contains(x, y) {
            self.set_focus(Focus::Agent(AgentFocus::Transfer));
            self.click_field(x, y);
            self.request_redraw();
        } else if !panel.card.contains(x, y) {
            self.close_transfer_panel();
        }
        true
    }

    /// 卡片打开时的按键，返回是否处理了：`Enter` 发送，`Shift+Enter` 换行，`Esc` 关掉。
    pub(in crate::app::agent) fn transfer_panel_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) -> bool {
        let Some(panel) = &mut self.overlays.transfer else {
            return false;
        };
        let shift = self.pointer.modifiers.shift_key();
        let typing = self.focus == Focus::Agent(AgentFocus::Transfer) && panel.device.is_some();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.close_transfer_panel();
                return true;
            }
            Key::Named(NamedKey::PageDown) => _ = self.wheel_transfer_list(300.0),
            Key::Named(NamedKey::PageUp) => _ = self.wheel_transfer_list(-300.0),
            _ if !typing => {}
            Key::Named(NamedKey::Enter) if shift => self.edit_field(|f| f.insert("\n")),
            Key::Named(NamedKey::Enter) => self.send_transfer_text(),
            Key::Named(key @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) if !cmd => {
                let down = *key == NamedKey::ArrowDown;
                panel.input.move_vertical(down, shift);
            }
            _ => self.on_key_field(event, base, cmd),
        }
        self.reset_blink();
        self.request_redraw();
        true
    }

    /// 在卡片上滚动，返回是否处理了；鼠标在放不下的输入框上时滚动它。
    pub(in crate::app::agent) fn wheel_transfer_panel(&mut self, dy: f32) -> bool {
        let (x, y) = self.mouse_position();
        let Some(panel) = &mut self.overlays.transfer else {
            return false;
        };
        let view = &mut panel.input.view;
        if panel.device.is_some() && view.area.contains(x, y) {
            let rows = view.rows.last().map_or(1, |last| last + 1) as f32 * view.line_height;
            let most = (rows - view.area.h).max(0.0);
            let next = (view.scroll + dy).clamp(0.0, most);
            if next != view.scroll {
                view.scroll = next;
                self.request_redraw();
                return true;
            }
        }
        self.wheel_transfer_list(dy)
    }

    fn wheel_transfer_list(&mut self, dy: f32) -> bool {
        if let Some(panel) = &mut self.overlays.transfer {
            panel.up = (panel.up - dy).clamp(0.0, panel.most);
            self.request_redraw();
        }
        true
    }

    /// 鼠标在卡片上移动，返回是否处理了：按钮的悬停样式在绘制时看鼠标的位置。
    pub(in crate::app::agent) fn hover_transfer_panel(&mut self) -> bool {
        if self.overlays.transfer.is_none() {
            return false;
        }
        let (x, y) = self.mouse_position();
        if self.pointer.drag == Drag::Field
            && let Some(field) = self.focused_field()
        {
            let pos = field.view.position_at_point(x, y);
            field.set_caret(pos, true);
        }
        self.set_hover(Hover::None);
        self.request_redraw();
        true
    }

    fn press_transfer(&mut self, hit: TransferHit) {
        match hit {
            TransferHit::Close => return self.close_transfer_panel(),
            TransferHit::TurnOn => self.settings_set_phone(true),
            TransferHit::Phone | TransferHit::Pair => {
                self.close_transfer_panel();
                return self.open_phone_panel(hit == TransferHit::Pair);
            }
            TransferHit::Device(id) => self.show_transfer_device(Some(id)),
            TransferHit::OpenFolder => {
                // 默认的那个收第一个文件时才建，先建好才打得开。
                if let Some(path) = self.transfer_folder_shown() {
                    let opened = fs::create_dir_all(&path)
                        .and_then(|()| system::open_with_default_app(&path));
                    self.transfer_opened(opened);
                }
            }
            TransferHit::ChooseFolder => self.pick(Pick::Agent(AgentPick::TransferFolder)),
            TransferHit::Earlier => {
                if let Some(panel) = &mut self.overlays.transfer {
                    panel.shown += PAGE;
                }
            }
            TransferHit::Copy(id) => self.copy_transfer(id),
            TransferHit::Cancel(id) => {
                let device = self
                    .overlays
                    .transfer
                    .as_ref()
                    .and_then(|p| p.device.clone());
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
                self.close_transfer_panel();
                return self.attach_path_to_agent(&path);
            }
            TransferHit::Choose => {
                let device = self
                    .overlays
                    .transfer
                    .as_ref()
                    .and_then(|p| p.device.clone());
                if let Some(device) = device {
                    self.pick(Pick::Agent(AgentPick::Transfer(device)));
                }
            }
            TransferHit::Send => self.send_transfer_text(),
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
        let Some(panel) = &self.overlays.transfer else {
            return;
        };
        let found = panel.records.iter().find(|r| r.id == id);
        let Some(Goods::Text(text)) = found.map(|r| r.goods.clone()) else {
            return;
        };
        let copied = self.clipboard.set_text(text, false);
        if let Some(panel) = &mut self.overlays.transfer {
            panel.copied = copied.then_some(id);
        }
    }
}

#[cfg(test)]
mod tests;

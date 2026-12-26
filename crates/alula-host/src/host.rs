//! 外壳推着核心走的入口。
//!
//! 核心不建主循环。外壳（桌面的窗口，或者没有窗口的后台服务）实现 [`Shell`]，然后照这样转：
//!
//! ```text
//! 等一个事件，或等到「下次叫我的时刻」
//!   → 把已经到的事件逐个交给 Host::event
//!   → 有过事件时做一次 Host::settle
//!   → Host::tick 做到点的事，返回下次叫我的时刻
//! ```
//!
//! 退出时用 [`Host::stop`]。窗口正在看的会话还归窗口（见 [`crate::hub`]），所以 [`Shell`] 里有一半是
//! 只有窗口才要实现的；没有窗口的外壳不用管它们，全部会话都停放着。

use std::ops::DerefMut;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use alula_agent::chat::{Backend, Decision};

use crate::chat::lead::Windows;
use crate::chat::remote::{Done, Launcher, Op, Refused};
use crate::chat::{Session, saved};
use crate::hub::{AgentHub, Notice};
use crate::sync::Job;
use crate::tasks::consent::{Reread, reread};
use crate::tasks::{Overview, SetupApprovals, TaskAction};
use crate::{AgentSettings, Waker};

/// 后台送回主循环的事件，外壳原样交给 [`Host::event`]。
#[derive(Debug)]
pub enum Event {
    /// 编号为参数的会话来了事件。
    Session(u64),
    /// 手机远程的服务有请求要处理，或者设备、配对的状态变了。
    Phone,
    /// 后台永久删除会话有了结果：Agent、会话编号、失败的原因。
    Deleted(Backend, String, Result<(), String>),
    /// PR 的情况在后台查完了，见 [`crate::pulls::check`]。
    Pulls(crate::pulls::check::Report),
    /// 手机要的工作树移除又做完了一步，见 [`crate::phone`]。
    Tree(Box<crate::phone::TreeStep>),
    /// 会话的名字或归档在后台同步给 Agent 有了结果，见 [`crate::sync`]。
    Synced(Box<Job>, Result<(), String>),
}

/// 把目录移到废纸篓的办法，见 [`Shell::trash`]。
pub type Bin = fn(&Path) -> std::io::Result<()>;

/// 把事件送回主循环的办法，可能在任何线程上被调用。
pub type Post = Arc<dyn Fn(Event) + Send + Sync>;

/// 外壳借给核心的，见 [`Shell::lend`]。
pub struct Lent<'a, H> {
    /// 核心的状态。
    pub hub: H,
    /// 启动 Agent 要用的设置。
    pub settings: &'a AgentSettings,
    /// 各窗口正在看的会话；没有窗口时是空的。
    pub windows: Vec<&'a mut Session>,
}

/// 核心要外壳帮忙的事。
///
/// 核心调用外壳时不会还借着状态，外壳的方法里可以放心地借。
pub trait Shell {
    /// 准备命令的批准记录。
    type Approvals: SetupApprovals;

    /// 借出核心的状态、设置和各窗口正在看的会话。
    fn lend(&mut self) -> Lent<'_, impl DerefMut<Target = AgentHub>>;

    /// 借出核心的状态、设置和准备命令的批准记录。
    ///
    /// 设置还没有填好（见 [`AgentSettings`]）时为 `None`：并入和建工作树都等着，不会用默认的设置去做。
    fn approvals(
        &mut self,
    ) -> Option<(
        impl DerefMut<Target = AgentHub>,
        &AgentSettings,
        &mut Self::Approvals,
    )>;

    /// 把事件送回主循环的办法；没有主循环（测试）时为 `None`，那时不启动 Agent。
    fn post(&self) -> Option<Post>;

    /// 正在退出，或者正在问能不能退出：不再启动 Agent，手机远程保持原样。
    fn leaving(&self) -> bool;

    /// 告诉用户一句话。
    fn tell(&mut self, notice: Notice);

    /// 用户的主目录，手机上选文件夹时列在最前。
    fn home(&self) -> Option<PathBuf>;

    // ---- 以下只有窗口才有 ----

    /// 有窗口正对着用户。没有窗口时始终不算有人在用这台电脑。
    fn focused(&self) -> bool {
        false
    }

    /// 各窗口开着的文件夹。
    fn folders(&self) -> Vec<PathBuf> {
        Vec::new()
    }

    /// 界面上正显示着已配对的设备，要数各台设备开的全自动。
    fn shows_devices(&self) -> bool {
        false
    }

    /// 界面要重画。
    fn redraw(&mut self) {}

    /// 有窗口正在看会话 `id`。
    fn shows(&self, _id: u64) -> bool {
        false
    }

    /// 窗口正在看的会话 `id` 来了事件，由窗口处理；没有窗口在看时返回假。
    fn poll_shown(&mut self, _id: u64) -> bool {
        false
    }

    /// 窗口正在看的会话 `id` 要做 `op`，进程没在运行时先启动，返回是否刚启动。
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    fn open_shown(
        &mut self,
        _id: u64,
        _op: &Op,
        _denied: Option<Refused>,
    ) -> Result<bool, Refused> {
        Err(Refused::NoSession)
    }

    /// 窗口正在看的会话 `id` 做 `op`。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    fn run_shown(&mut self, _id: u64, _op: Op, _denied: Option<Refused>) -> Result<Done, Refused> {
        Err(Refused::NoSession)
    }

    /// 停放着的会话 `id` 有了新情况；`news` 是要告诉用户的话。
    fn parked_news(&mut self, _id: u64, news: Option<Notice>) {
        if let Some(news) = news {
            self.tell(news);
        }
    }

    /// 做在会话列表里点的事；要由核心来做的原样还回来。
    fn act(&mut self, action: TaskAction) -> Option<TaskAction> {
        Some(action)
    }

    /// 窗口正在看的会话 `id` 的工作树没了：换成新的一段。没有窗口在看时返回假。
    fn drop_shown(&mut self, _id: u64) -> bool {
        false
    }

    /// 窗口正在看的会话 `id` 在手机上归档或删除了：换成新的一段，写到一半的草稿留在窗口里，把原来的交出来。没有窗口在看时
    /// 为 `None`。
    fn take_shown(&mut self, _id: u64) -> Option<Session> {
        None
    }

    /// 窗口正在看的会话要派活时，先算好新工作树放在哪里。
    fn prepare_calls(&mut self) {}

    /// 记下各窗口里没保存的文件和占着的目录。
    fn occupied(&self, _checks: &mut Windows) {}

    /// 目录 `dir` 能移到废纸篓时，怎么移；移除工作树时用，在后台线程上调用。没有时为 `None`：那时直接删掉，
    /// 会先告诉用户。
    fn trash(&self, _dir: &Path) -> Option<Bin> {
        None
    }

    /// 并入改了目标目录，或者移除了工作树，各窗口要刷新。
    fn integrated(&mut self) {}

    /// 各窗口正在看的会话和终端里的 Agent。
    fn overview(&mut self) -> Overview {
        Overview::default()
    }

    /// 结束窗口里闲够久的会话的进程，返回下一次要看的时刻。
    fn rest(&mut self, _now: Instant) -> Option<Instant> {
        None
    }
}

/// 核心的入口，借着外壳 `S` 做事。
#[derive(Debug)]
pub struct Host<'a, S>(pub(crate) &'a mut S);

impl<'a, S: Shell> Host<'a, S> {
    /// 借着 `shell` 做事。
    pub fn new(shell: &'a mut S) -> Self {
        Self(shell)
    }

    // ---- 借来的 ----

    pub(crate) fn hub(&mut self) -> impl DerefMut<Target = AgentHub> {
        self.0.lend().hub
    }

    /// Agent 开着，且有主循环（测试中没有）。
    fn wanted(&mut self) -> bool {
        self.0.lend().settings.enabled && self.0.post().is_some()
    }

    /// 手机远程应该开在哪个端口上；关着时为 `None`。
    pub(crate) fn phone_port_wanted(&mut self) -> Option<u16> {
        let port = self.0.lend().settings.phone_port();
        port.filter(|_| self.0.post().is_some())
    }

    /// 停放的会话叫醒主循环的办法。
    pub(crate) fn waker(&self) -> Option<Waker> {
        let post = self.0.post()?;
        Some(Waker::new(move |id| post(Event::Session(id))))
    }

    /// 启动停放着的会话用的；`denied` 是现在不许启动的原因。
    fn parked_launcher(&mut self, denied: Option<Refused>) -> Launcher {
        let settings = self.0.lend().settings.clone();
        Launcher::parked(settings, self.waker(), denied)
    }

    /// 核心送出来的提示逐条显示。
    fn tell_all(&mut self, notices: impl IntoIterator<Item = Notice>) {
        for notice in notices {
            self.0.tell(notice);
        }
    }

    // ---- 会话 ----

    /// 处理后台送回来的 `event`。
    pub fn event(&mut self, event: Event) {
        match event {
            Event::Session(id) => self.session(id),
            Event::Phone => self.phone_event(),
            Event::Pulls(report) => self.pulls_checked(report),
            Event::Tree(step) => self.phone_tree_step(*step),
            Event::Deleted(backend, id, result) => {
                let ok = result.is_ok();
                let done = self.hub().session_deleted(backend, &id, result);
                self.tell_all([done]);
                self.phone_deleted(&(backend, id), ok);
                self.0.redraw();
            }
            Event::Synced(job, result) => {
                let failed = self.hub().synced(&job, result);
                self.tell_all(failed);
            }
        }
    }

    /// 会话 `id` 来了事件：看着它的窗口处理，没有时由停放它的 [`AgentHub`] 处理。
    fn session(&mut self, id: u64) {
        if self.0.poll_shown(id) {
            return;
        }
        let news = self.hub().poll(id);
        if let Some(news) = news {
            self.0.parked_news(id, news);
        }
    }

    /// 对会话 `id` 做 `op`，不管它在哪个窗口里还是停放着。
    ///
    /// # Errors
    ///
    /// 没做时返回原因。
    pub fn op(&mut self, id: u64, op: Op) -> Result<Done, Refused> {
        if let Op::Approve {
            decision: Decision::Allow,
            ..
        } = &op
        {
            self.check_setup(id)?;
        }
        let denied = self.start_denied(id);
        let shown = self.0.shows(id);
        let launcher = self.parked_launcher(denied.clone());
        let started = match shown {
            true => self.0.open_shown(id, &op, denied.clone())?,
            false => self.hub().open_parked(id, &op, &launcher)?,
        };
        if started {
            // Claude 的历史随启动送到：先放回对话里，新消息才排在它后面。
            self.session(id);
        }
        match shown {
            true => self.0.run_shown(id, op, denied),
            false => self.hub().run_op(id, op, &launcher),
        }
    }

    /// 停放着的会话 `id` 没有进程时启动它，把以前的对话读回来。
    ///
    /// # Errors
    ///
    /// 启动不了时返回原因。
    pub(crate) fn warm(&mut self, id: u64) -> Result<(), Refused> {
        let denied = self.start_denied(id);
        let launcher = self.parked_launcher(denied);
        self.hub().warm_parked(id, &launcher)?;
        self.session(id);
        Ok(())
    }

    /// 现在不能为会话 `id` 启动进程的原因。
    pub fn start_denied(&mut self, id: u64) -> Option<Refused> {
        if self.hub().is_removing(id) {
            return Some(Refused::Unavailable);
        }
        (!self.enabled()).then_some(Refused::Off)
    }

    /// 现在能启动 Agent。
    fn enabled(&mut self) -> bool {
        !self.0.leaving() && self.wanted()
    }

    // ---- 处理完事件以后 ----

    /// 处理完事件后：做用户在会话列表里点的事，推进指挥、并入和工作树，刷新总览和没做完的会话数，
    /// 让手机远程和设置一致、把变了的会话送给它。各步的先后不能换。
    pub fn settle(&mut self) {
        let actions = self.hub().take_actions();
        for action in actions {
            self.task_action(action);
        }
        let asked = std::mem::take(&mut self.hub().phone_actions);
        for action in asked {
            self.phone_action(action);
        }
        self.sync_sessions();
        // 工作树已经移除的任务：会话不要了。
        self.drop_removed();
        let waker = self.waker();
        let enabled = self.enabled();
        self.0.prepare_calls();
        if let Some((mut hub, settings, approvals)) = self.0.approvals() {
            hub.prepare_calls(settings, approvals);
        }
        let mut checks = self.check_integrations(enabled);
        let notices = {
            let Lent {
                mut hub,
                settings,
                windows,
            } = self.0.lend();
            hub.settle_leads(windows.into_iter(), enabled, settings, waker.clone())
        };
        {
            let Lent {
                mut hub, windows, ..
            } = self.0.lend();
            for s in windows.into_iter().chain(hub.parked_mut()) {
                checks.start(s);
            }
        }
        self.tell_all(std::mem::take(&mut checks.notices));
        if checks.refresh {
            self.0.integrated();
        }
        if let Some((mut hub, settings, approvals)) = self.0.approvals() {
            checks.dispatch(&settings.tools, waker.as_ref());
            hub.start_delegated_trees(settings, waker.as_ref(), approvals);
        }
        self.settle_setups(enabled);
        self.tell_all(notices);
        let overview = self.0.overview();
        let changed = self.hub().set_overview(overview);
        let archived = self.hub().check_archive_due();
        if changed || archived {
            self.0.redraw();
        }
        self.count_active();
        let left = self.hub().take_left();
        self.tell_all(left);
        self.settle_phone();
    }

    /// 工作树已经没了的会话去掉。
    pub(crate) fn drop_removed(&mut self) {
        let removed = self.hub().take_removed();
        for id in removed {
            if !self.0.drop_shown(id) {
                self.hub().drop_task(id);
            }
        }
    }

    /// 要同意会话 `id` 问着的准备命令时先看一眼：和卡片上的不一样了就换一张卡片，这次答复随后会因为
    /// 卡片换了而不算。没在问时什么也不做。
    fn check_setup(&mut self, id: u64) -> Result<(), Refused> {
        let mut asked = None;
        self.with_session(id, |s| asked = s.asked_setup());
        let Some((repo, shown)) = asked else {
            return Ok(());
        };
        let found = {
            let (_, _, approvals) = self.0.approvals().ok_or(Refused::Unavailable)?;
            reread(approvals, &repo, &shown)
        };
        if let Reread::Changed(setup) = found {
            self.with_session(id, |s| s.ask_setup_again(&setup));
        }
        Ok(())
    }

    /// 用户答复了准备命令的卡片：同意的记下来、建工作树，拒绝的整段丢掉。
    fn settle_setups(&mut self, enabled: bool) {
        let answered: Vec<(u64, bool, PathBuf, _)> = {
            let Lent { hub, windows, .. } = self.0.lend();
            (windows.iter().map(|s| &**s))
                .chain(hub.parked())
                .filter_map(|s| {
                    let (repo, shown) = s.asked_setup()?;
                    Some((s.id, s.setup_answer()?, repo, shown))
                })
                .collect()
        };
        for (id, yes, repo, shown) in answered {
            if !yes {
                if !self.0.drop_shown(id) {
                    self.hub().drop_task(id);
                }
                self.0.redraw();
                continue;
            }
            if !enabled {
                continue;
            }
            // 运行的就是这里读到的这一份，不会在记下同意以后再读。
            let found = match self.0.approvals() {
                None => continue,
                Some((_, _, approvals)) => {
                    let found = reread(approvals, &repo, &shown);
                    if let Reread::Go(Some(setup)) = &found {
                        approvals.approve(&repo, setup.config());
                    }
                    found
                }
            };
            let settings = self.0.lend().settings.clone();
            let waker = self.waker();
            self.with_session(id, |s| match found {
                Reread::Go(setup) => s.begin_asked_tree(setup, &settings, waker),
                Reread::Changed(setup) => s.ask_setup_again(&setup),
            });
            self.0.redraw();
        }
    }

    /// 推进正在做的并入，开始用户在侧栏里点的。
    fn check_integrations(&mut self, enabled: bool) -> Windows {
        let mut checks = Windows::default();
        let wanted = {
            let Lent { hub, windows, .. } = self.0.lend();
            !hub.integrations.is_empty()
                || windows.iter().any(|s| s.integrating())
                || hub.parked().any(Session::integrating)
        };
        if !wanted {
            return checks;
        }
        self.0.occupied(&mut checks);
        let Lent {
            mut hub,
            mut windows,
            ..
        } = self.0.lend();
        for s in (windows.iter_mut().map(|s| &mut **s)).chain(hub.parked_mut()) {
            checks.advance(s, enabled, false);
        }
        for integration in std::mem::take(&mut hub.integrations) {
            let mut live = (windows.iter_mut().map(|s| &mut **s))
                .chain(hub.parked_mut())
                .collect::<Vec<_>>();
            checks.request(
                &mut live,
                integration.id,
                integration.cleanup,
                integration.consent.as_ref(),
            );
        }
        checks
    }

    /// 数一遍各窗口里没做完的会话。
    pub fn count_active(&mut self) {
        let Lent {
            mut hub, windows, ..
        } = self.0.lend();
        let count = windows.iter().filter(|s| s.has_work()).count();
        hub.set_in_windows(count);
    }

    /// 把用户改过的名字告诉 Agent，开始做排着的下一项同步（见 [`crate::sync`]）。
    fn sync_sessions(&mut self) {
        let job = {
            let post = self.0.post();
            let Lent {
                mut hub,
                settings,
                windows,
            } = self.0.lend();
            let mut renamed = Vec::new();
            for s in windows.into_iter().chain(hub.parked_mut()) {
                let backend = s.backend;
                renamed.extend(s.sync_name().map(|(id, name)| (backend, id, name)));
            }
            for (backend, id, name) in renamed {
                hub.sync(backend, &id, alula_agent::sessions::Change::Rename(name));
            }
            let Some(post) = post else {
                return;
            };
            let Some(job) = hub.next_sync() else {
                return;
            };
            (settings.program(job.backend()), job, post)
        };
        let (program, job, post) = job;
        job.run(program, move |job, result| {
            post(Event::Synced(Box::new(job), result));
        });
    }

    /// 做在会话列表里点的事（见 [`crate::tasks`]）。
    fn task_action(&mut self, action: TaskAction) {
        match action {
            TaskAction::StartIssue(order) => self.start_issue_and_show(*order),
            TaskAction::HandOver { to, handoff } => self.hand_over_and_tell(&to, *handoff),
            TaskAction::Answer { id, card, decision } => {
                // 已经答过、换成了别的请求时不答，列表会跟着刷新。
                let _ = self.op(id, Op::Approve { card, decision });
            }
            TaskAction::Stop { id } => {
                let _ = self.op(id, Op::Stop);
            }
            TaskAction::Release { id } => self.with_session(id, Session::release),
            TaskAction::Rename { id, name } => {
                self.with_session(id, |s| s.rename(&name));
                self.0.redraw();
            }
            action => {
                if let Some(action) = self.0.act(action) {
                    self.act_parked(action);
                }
            }
        }
    }

    /// 对会话 `id` 做 `f`，不管它在哪个窗口里还是停放着。
    fn with_session(&mut self, id: u64, f: impl FnOnce(&mut Session)) {
        let Lent {
            mut hub, windows, ..
        } = self.0.lend();
        let found = (windows.into_iter().chain(hub.parked_mut())).find(|s| s.id == id);
        if let Some(session) = found {
            f(session);
        }
    }

    /// 没有窗口来做的：新的一段停放着开始。显示、比较和终端没有窗口就做不了；换 Agent 的分叉要窗口
    /// 接着读原来的对话，也不做。
    fn act_parked(&mut self, action: TaskAction) {
        let next = match action {
            TaskAction::Fork { source, .. } if source.pass.is_none() => blank().forked(*source),
            TaskAction::Resume { record, .. } => {
                if self.hub().deleting(record.backend, &record.session) {
                    return;
                }
                let key = (record.backend, record.session.clone());
                let open = (self.hub().parked())
                    .find(|s| s.record_key().as_ref() == Some(&key))
                    .map(|s| s.id);
                if let Some(id) = open {
                    let _ = self.warm(id);
                    return;
                }
                saved::opened(record.backend, &record.session);
                blank().opening(&record, record.dir.clone().into())
            }
            _ => return,
        };
        let id = self.hub().hold_started(next);
        // 启动不了时原因写在对话里。
        let _ = self.warm(id);
    }

    // ---- 到点了 ----

    /// 每次等待之前：结束闲够久的会话的进程，送出攒着的变化，返回下一次要来的时刻。设置关掉时停放的
    /// 会话全部结束。
    pub fn tick(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if !self.wanted() {
            self.hub().stop_all();
        }
        let pulls = self.check_pulls(now);
        let parked = self.hub().rest(now);
        let shown = self.0.rest(now);
        let wake = shown.into_iter().chain(parked).chain(pulls).min();
        wake.into_iter().chain(self.phone_tick(now)).min()
    }

    /// 退出：等写到一半的并入收尾，告诉各设备，结束全部会话的进程。
    pub fn stop(&mut self) {
        // 写入期间原文件可能还在备份目录，等写回或回滚结束。
        {
            let Lent {
                mut hub, windows, ..
            } = self.0.lend();
            for s in windows.into_iter().chain(hub.parked_mut()) {
                Windows::default().advance(s, false, true);
            }
        }
        self.quit_phone();
        let Lent {
            mut hub, windows, ..
        } = self.0.lend();
        hub.set_quitting(true);
        hub.stop_all();
        for session in windows {
            session.release();
        }
    }
}

/// 空白的会话，用平时的 Agent 和设置。
pub(crate) fn blank() -> Session {
    let mut session = Session::default();
    session.apply_saved(&saved::Saved::load());
    session.saved_loaded = true;
    session.restore = crate::chat::Restore::Nothing;
    session
}

#[cfg(test)]
mod tests;

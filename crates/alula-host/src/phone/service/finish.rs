//! 手机上的收尾：开 PR、看检查结果和评审意见并交给 Agent、回退对话、移除工作树。
//!
//! 会等 Git、GitHub 和 Agent 的都在后台线程上做。动手的都分两步，见 [`crate::phone::finish`]。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use alula_remote::{
    Call, Code, Failure, Finish, Finished, HandOver, PullOrder, Reply, RequestKey, Why,
};

use crate::Tools;
use crate::chat::lead::Windows;
use crate::chat::phone::progress::pull_out;
use crate::chat::phone::{refused_out, sent_out, session_id};
use crate::host::{Event, Host, Shell, blank};
use crate::oneshot::OneShot;
use crate::phone::finish::{
    Shared, Step, ToOpen, TreeStep, detail_out, gh_out, lock, no_remove_out, ready_out, remove_out,
    stop_out, tree_out,
};
use crate::pulls::check::{Owner, Report};
use crate::pulls::handoff::{self, Addressee};
use crate::pulls::open::{self, Order, Stop};
use crate::pulls::{PullLink, status};
use crate::tasks::remove::{NoRemove, RemoveConsent, RemoveError, RemovePlan};

/// 一次只开一个 PR：两台设备同时来时，后一个看得到前一个开好的。
static OPENING: Mutex<()> = Mutex::new(());

fn gone() -> Failure {
    Failure::new(Code::NotFound, "no such session")
}

fn not_now() -> Failure {
    Failure::new(Code::NotPossible, "not possible now")
}

pub(super) fn halt(why: impl Into<alula_remote::Halt>) -> Reply {
    Reply::Finish(Finished::Halt(why.into()))
}

/// 会话在哪里、是谁的。
struct Place {
    dir: PathBuf,
    /// 工作树任务从哪个分支建的。
    base: Option<String>,
    owner: Owner,
}

/// 在后台做、做完就能答复的。
type Work = Box<dyn FnOnce() -> Result<Reply, Failure> + Send>;

/// 一个请求接下来怎么办。
enum Next {
    /// 在后台做。
    Later(Work),
    /// 已经做好了。
    Now(Reply),
    /// 等 Agent 退完，见 [`Host::answer_reverts`]。
    Revert,
    /// 正在移除，第几次；见 [`Host::phone_tree_step`]。
    Remove(u64),
}

fn later(job: impl FnOnce() -> Result<Reply, Failure> + Send + 'static) -> Result<Next, Failure> {
    Ok(Next::Later(Box::new(job)))
}

impl<S: Shell> Host<'_, S> {
    /// 做收尾的 `call`；不是这一类的原样还回来。
    pub(super) fn phone_finish(
        &mut self,
        key: RequestKey,
        call: Call,
    ) -> Option<(RequestKey, Call)> {
        let Call::Finish { session, what } = call else {
            return Some((key, call));
        };
        let id = session.as_str();
        let next = match what {
            Finish::ReadyPull => self.phone_ready_pull(id),
            Finish::WritePull { mark } => self.phone_write_pull(id, mark),
            Finish::CreatePull { mark, order } => self.phone_create_pull(id, mark, order),
            Finish::PullDetail { url } => self.phone_pull_detail(id, &url),
            Finish::PrepareHand { mark, what } => self.phone_prepare_hand(id, &mark, what),
            Finish::SendHand { hand } => self.phone_send_hand(id, hand),
            Finish::Revert { at } => self.phone_revert(id, at),
            Finish::CheckTree => self.phone_check_tree(id),
            Finish::RemoveTree {
                mark,
                delete_branch,
            } => self.phone_remove_tree(id, &mark, delete_branch),
        };
        match next {
            Ok(Next::Later(job)) => self.phone_later(key, job),
            Ok(Next::Now(reply)) => self.finished(key, Ok(reply)),
            Ok(Next::Revert) => lock(&self.desk()).reverting.push((key, session)),
            Ok(Next::Remove(turn)) => lock(&self.desk()).removing.push((turn, key)),
            Err(why) => self.finished(key, Err(why)),
        }
        None
    }

    pub(super) fn desk(&mut self) -> Shared {
        Arc::clone(&self.hub().phone.finish)
    }

    pub(super) fn tools(&mut self) -> Tools {
        self.0.lend().settings.tools.clone()
    }

    fn finished(&mut self, key: RequestKey, result: Result<Reply, Failure>) {
        self.0.redraw();
        if let Some(server) = self.phone_server() {
            server.reply(key, result);
        }
    }

    // ---- 开 PR ----

    /// 会话 `id` 在哪里；还没有记录的不能开 PR，开了也没处记。
    fn phone_pull_place(&mut self, id: &str) -> Result<Place, Failure> {
        let place = self.with_seen(id, |s| {
            Some(Place {
                dir: s.dir.clone(),
                base: s.task.as_ref().map(|task| task.base.clone()),
                owner: s.record_key()?,
            })
        })?;
        place.ok_or_else(not_now)
    }

    fn phone_ready_pull(&mut self, id: &str) -> Result<Next, Failure> {
        let Place { dir, base, owner } = self.phone_pull_place(id)?;
        let (tools, desk) = (self.tools(), self.desk());
        let session = id.to_owned();
        later(move || match open::look(&tools, &dir, base.as_deref()) {
            Ok(ready) => {
                let mut desk = lock(&desk);
                let mark = desk.ready.keep(&session, ToOpen::new(ready.clone()));
                Ok(Reply::Finish(ready_out(&ready, mark)))
            }
            Err(stop) => Ok(stopped(&desk, owner, stop)),
        })
    }

    /// 用平时的那家 Agent 写，和电脑上一样。
    fn phone_write_pull(&mut self, id: &str, mark: String) -> Result<Next, Failure> {
        let settings = self.0.lend().settings.clone();
        let desk = self.desk();
        let stop = Arc::new(AtomicBool::new(false));
        let ready = {
            let mut desk = lock(&desk);
            let Some(one) = desk.ready.get(id, &mark) else {
                return Ok(Next::Now(halt(Why::Changed)));
            };
            one.stop_writing();
            one.writing = Some(Arc::clone(&stop));
            one.ready.clone()
        };
        let usual = blank();
        let agent = OneShot {
            backend: usual.backend,
            settings: usual.settings(),
            program: settings.program(usual.backend),
        };
        let language = open::language();
        later(move || {
            let stopped = || stop.load(Ordering::Acquire);
            let written = open::write(&settings.tools, &agent, &ready, &language, stopped);
            Ok(match written {
                Ok((title, body)) => Reply::Finish(Finished::Written { title, body }),
                Err(why) => halt(alula_remote::Halt::because(
                    Why::Write,
                    handoff::clean(&why),
                )),
            })
        })
    }

    fn phone_create_pull(
        &mut self,
        id: &str,
        mark: String,
        order: PullOrder,
    ) -> Result<Next, Failure> {
        let owner = self.phone_pull_place(id)?.owner;
        let (tools, desk) = (self.tools(), self.desk());
        let session = id.to_owned();
        later(move || {
            let _one = OPENING.lock().unwrap_or_else(PoisonError::into_inner);
            let ready = {
                let mut desk = lock(&desk);
                let Some(one) = desk.ready.get(&session, &mark) else {
                    return Ok(halt(Why::Changed));
                };
                one.stop_writing();
                if let Some(made) = &one.made {
                    return Ok(Reply::Finish(Finished::Pull(pull_out(made))));
                }
                one.ready.clone()
            };
            let order = Order {
                title: order.title,
                body: order.body,
                base: order.base,
                draft: order.draft,
            };
            match open::create(&tools, &ready, &order) {
                Ok(pull) => {
                    let mut desk = lock(&desk);
                    if let Some(one) = desk.ready.get(&session, &mark) {
                        one.made = Some(pull.clone());
                    }
                    let out = pull_out(&pull);
                    desk.found.push(Report::of(owner, pull));
                    Ok(Reply::Finish(Finished::Pull(out)))
                }
                Err(stop) => Ok(stopped(&desk, owner, stop)),
            }
        })
    }

    /// 后台查到的、新开的 PR 写进会话的记录。
    pub(super) fn save_found_pulls(&mut self) {
        let found = std::mem::take(&mut lock(&self.desk()).found);
        if found.is_empty() {
            return;
        }
        for report in found {
            report.save();
        }
        self.0.redraw();
        self.publish_phone(true);
    }

    // ---- 检查结果和评审意见 ----

    fn phone_pull_detail(&mut self, id: &str, url: &str) -> Result<Next, Failure> {
        let owner = self.phone_pull_place(id)?.owner;
        let link = PullLink::parse(url).filter(|link| {
            // 只查这段会话自己的：不然能借电脑上的登录去看别的仓库。
            let mut hub = self.hub();
            hub.phone.records.refresh();
            let record = hub.phone.records.get(&owner);
            record.is_some_and(|r| r.pulls.iter().any(|pull| pull.link == *link))
        });
        let link = link.ok_or_else(|| Failure::new(Code::NotFound, "no such pull request"))?;
        let (tools, desk) = (self.tools(), self.desk());
        let session = id.to_owned();
        later(move || match status::look(&tools, &link) {
            Ok(detail) => {
                let mut desk = lock(&desk);
                let pull = detail.pull.clone();
                desk.found.push(Report::of(owner, pull));
                let mark = desk.details.keep(&session, detail.clone());
                Ok(Reply::Finish(detail_out(&detail, mark)))
            }
            Err(error) => Ok(halt(gh_out(&error))),
        })
    }

    fn phone_prepare_hand(
        &mut self,
        id: &str,
        mark: &str,
        what: HandOver,
    ) -> Result<Next, Failure> {
        let (tools, desk) = (self.tools(), self.desk());
        let Some(detail) = lock(&desk).details.get(id, mark).cloned() else {
            return Ok(Next::Now(halt(Why::Changed)));
        };
        let session = id.to_owned();
        let keep = move |hand: handoff::Handoff| {
            let text = hand.text.clone();
            let hand = lock(&desk).hands.keep(&session, hand);
            Reply::Finish(Finished::Hand { hand, text })
        };
        match what {
            HandOver::Opinions => {
                let hand = handoff::opinions(&detail).ok_or_else(not_now)?;
                Ok(Next::Now(keep(hand)))
            }
            HandOver::Checks => {
                let failed = detail.checks_in(status::CheckState::Failed).next();
                failed.ok_or_else(not_now)?;
                // 要取日志。
                later(move || {
                    Ok(match handoff::checks(&tools, &detail) {
                        Ok(hand) => keep(hand),
                        Err(error) => halt(gh_out(&error)),
                    })
                })
            }
        }
    }

    /// 发出去的就是手机上看过的那一份；没发出去时还留着。
    fn phone_send_hand(&mut self, id: &str, mark: String) -> Result<Next, Failure> {
        let to = Addressee {
            id: session_id(id),
            record: self.with_seen(id, |s| s.record_key())?,
        };
        let desk = self.desk();
        let hand = (lock(&desk).hands.take(id, &mark))
            .ok_or_else(|| Failure::new(Code::NotFound, "that is gone"))?;
        match self.hand_over(&to, hand.clone()) {
            Ok(done) => Ok(Next::Now(Reply::Sent(sent_out(done)))),
            Err(refused) => {
                lock(&desk).hands.put(mark, id, hand);
                Err(refused_out(&refused, false))
            }
        }
    }

    // ---- 回退 ----

    fn phone_revert(&mut self, id: &str, at: usize) -> Result<Next, Failure> {
        // 列出以后可能又开始回答了；只有记录的没有 Agent，也退不了。
        let sent = self.with_phone_session(id, |s| s.revert_for_phone(at));
        match sent.unwrap_or_default() {
            true => Ok(Next::Revert),
            false => Err(not_now()),
        }
    }

    /// Agent 退完了的答复；会话不在了的也不让手机一直等。
    pub(super) fn answer_reverts(&mut self) {
        let waiting = std::mem::take(&mut lock(&self.desk()).reverting);
        for (key, session) in waiting {
            let ended = self.with_phone_session(&session, |s| s.phone_reverted());
            let question = match ended {
                Ok(None) => {
                    lock(&self.desk()).reverting.push((key, session));
                    continue;
                }
                Ok(Some(question)) => question,
                Err(_) => None,
            };
            let result = question
                .map(|question| Reply::Finish(Finished::Question(question)))
                .ok_or_else(|| Failure::new(Code::Failed, "the agent did not go back"));
            // 先送出去掉以后的对话。
            self.publish_phone(true);
            self.finished(key, result);
        }
    }

    // ---- 移除工作树 ----

    /// 窗口和终端正开着的目录。
    fn occupied_dirs(&self) -> Vec<PathBuf> {
        let mut found = Windows::default();
        self.0.occupied(&mut found);
        found.open.extend(self.0.folders());
        found.open
    }

    fn phone_check_tree(&mut self, id: &str) -> Result<Next, Failure> {
        let session = session_id(id).ok_or_else(gone)?;
        let open = self.occupied_dirs();
        let check = match self.0.shows(session) {
            true => Err(NoRemove::Open),
            false => self.hub().ask_remove(session, &open),
        };
        let check = match check {
            Ok(check) => check,
            Err(why) => return Ok(Next::Now(halt(no_remove_out(why)))),
        };
        let trash = self.0.trash(check.dir()).is_some();
        let (tools, desk) = (self.tools(), self.desk());
        let id = id.to_owned();
        later(move || match check.run(&tools) {
            Ok(plan) => {
                let mut desk = lock(&desk);
                let mut out = tree_out(&plan, trash, String::new());
                let mark = desk.trees.keep(&id, plan);
                if let Finished::Tree(tree) = &mut out {
                    tree.mark = mark;
                }
                Ok(Reply::Finish(out))
            }
            Err(error) => Ok(halt(remove_out(&error))),
        })
    }

    fn phone_remove_tree(
        &mut self,
        id: &str,
        mark: &str,
        delete_branch: bool,
    ) -> Result<Next, Failure> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let post = self.0.post().ok_or_else(not_now)?;
        let Some(plan) = lock(&self.desk()).trees.take(id, mark) else {
            return Ok(Next::Now(halt(Why::Changed)));
        };
        let turn = NEXT.fetch_add(1, Ordering::Relaxed);
        let tools = self.tools();
        // 先看一眼有没有变，再结束里面的 Agent：变了的话什么都不能动。
        winc_editor::background::spawn_blocking(move || {
            let result = plan.unchanged(&tools);
            let what = Step::Checked {
                plan,
                delete_branch,
                result,
            };
            post(Event::Tree(Box::new(TreeStep { turn, what })));
        });
        Ok(Next::Remove(turn))
    }

    /// 移除工作树又做完了一步。
    pub(crate) fn phone_tree_step(&mut self, TreeStep { turn, what }: TreeStep) {
        let result = match what {
            Step::Checked {
                plan,
                delete_branch,
                result,
            } => match result.and_then(|()| self.phone_begin_remove(turn, plan, delete_branch)) {
                Ok(()) => return,
                Err(error) => Err(error),
            },
            Step::Removed { job, result } => {
                self.hub().remove_finished(&job);
                self.drop_removed();
                self.0.integrated();
                result
            }
        };
        self.publish_phone(true);
        let key = {
            let desk = self.desk();
            let mut desk = lock(&desk);
            let at = desk.removing.iter().position(|(one, _)| *one == turn);
            at.map(|at| desk.removing.remove(at).1)
        };
        // 关掉过手机远程：做完就行，没有人等答复了。
        if let Some(key) = key {
            let reply = result.map_or_else(|error| halt(remove_out(&error)), |_| Reply::Done);
            self.finished(key, Ok(reply));
        }
    }

    /// 和看过的一样：结束里面的 Agent，在后台移除。
    fn phone_begin_remove(
        &mut self,
        turn: u64,
        plan: RemovePlan,
        delete_branch: bool,
    ) -> Result<(), RemoveError> {
        let open = self.occupied_dirs();
        let trash = self.0.trash(plan.dir());
        let consent = RemoveConsent {
            seen: Some(plan.check),
            // 没有废纸篓时，看过的那一份里写明了。
            forever: trash.is_none(),
            delete_branch,
        };
        let failed = || RemoveError::Failed("no event loop".to_owned());
        let post = self.0.post().ok_or_else(failed)?;
        let job = self.hub().begin_remove(plan, consent, &open)?;
        let tools = self.tools();
        winc_editor::background::spawn_blocking(move || {
            let result = match trash {
                Some(trash) => job.run(&tools, Some(&trash)),
                None => job.run(&tools, None),
            };
            let what = Step::Removed { job, result };
            post(Event::Tree(Box::new(TreeStep { turn, what })));
        });
        Ok(())
    }
}

/// 没开成的答复；分支已经有的 PR 也记到会话上，手机接着去看它。
fn stopped(desk: &Shared, owner: Owner, stop: Stop) -> Reply {
    let out = stop_out(&stop);
    if let Stop::Exists(pull) = stop {
        lock(desk).found.push(Report::of(owner, *pull));
    }
    halt(out)
}

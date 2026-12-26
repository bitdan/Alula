//! 手机上看后台任务的输出、停止一个后台任务、看开过的 PR。计划、子代理和后台任务的列表随会话一起送，见
//! [`Host::publish_phone`](super)。

use alula_remote::{Call, Code, Failure, Reply, RequestKey, TaskOutput};

use crate::chat::phone::progress::pulls_out;
use crate::chat::phone::session_id;
use crate::host::{Host, Shell};

fn gone() -> Failure {
    Failure::new(Code::NotFound, "no such task")
}

impl<S: Shell> Host<'_, S> {
    /// 做这一类的 `call`；不是的原样还回来。
    pub(super) fn phone_progress(
        &mut self,
        key: RequestKey,
        call: Call,
    ) -> Option<(RequestKey, Call)> {
        let result = match call {
            Call::Output {
                session,
                task,
                mark,
            } => match self.with_seen(&session, |s| s.phone_task_source(&task)) {
                Ok(Some((command, source))) => {
                    self.phone_later(key, move || {
                        let tail = source.read();
                        Ok(Reply::Output(TaskOutput {
                            task,
                            command,
                            unreadable: tail.is_none(),
                            cut: tail.as_ref().is_some_and(|tail| tail.cut),
                            output: tail.map(|tail| tail.text).unwrap_or_default(),
                            known: mark,
                        }))
                    });
                    return None;
                }
                Ok(None) => Err(gone()),
                Err(why) => Err(why),
            },
            Call::StopTask { session, task } => self.phone_stop_task(&session, &task),
            Call::Pulls { session } => self.phone_pulls(&session),
            call => return Some((key, call)),
        };
        if let Some(server) = self.phone_server() {
            server.reply(key, result);
        }
        None
    }

    /// 只停这一个，和电脑上点「停止」一样。不启动 Agent：没有进程就没有任务在运行。
    fn phone_stop_task(&mut self, session: &str, task: &str) -> Result<Reply, Failure> {
        let sent = self.with_phone_session(session, |s| {
            let task = s.phone_task(task).ok_or_else(gone)?;
            if !task.running() {
                return Err(Failure::new(Code::AlreadyHandled, "the task has ended"));
            }
            let key = task.key;
            Ok(s.stop_background(key))
        });
        self.0.redraw();
        match sent?? {
            true => Ok(Reply::Done),
            // 原因写在任务上，随进度送出。
            false => Err(Failure::new(Code::Failed, "could not tell the agent")),
        }
    }

    /// PR 记在会话的记录里，还没有记录的没有。
    fn phone_pulls(&mut self, session: &str) -> Result<Reply, Failure> {
        let live = self.with_phone_session(session, |s| s.record_key());
        let hub = self.hub();
        let key = live.or_else(|why| {
            let saved = session_id(session).and_then(|id| hub.phone.shelf.key(id));
            saved.cloned().map(Some).ok_or(why)
        })?;
        let record = key.and_then(|key| hub.phone.records.get(&key));
        let pulls = record.map_or(&[][..], |record| &record.pulls);
        Ok(Reply::Pulls(pulls_out(pulls)))
    }
}

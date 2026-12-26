//! 手机上看改动和文件：主线程上记下会话现在的样子，读盘和 `git` 都在后台，见 [`crate::phone::files`]。

use alula_remote::{Call, Code, Failure, Reply, RequestKey};

use crate::chat::Session;
use crate::chat::phone::session_id;
use crate::host::{Host, Shell};
use crate::phone::files::Edits;

fn gone() -> Failure {
    // 不说是不在，还是在目录外面：不能用来打听别处有哪些文件。
    Failure::new(Code::NotFound, "no such file in the folder of the session")
}

impl<S: Shell> Host<'_, S> {
    /// 做看改动和文件的 `call`；不是这一类的原样还回来。
    pub(super) fn phone_files(
        &mut self,
        key: RequestKey,
        call: Call,
    ) -> Option<(RequestKey, Call)> {
        match call {
            Call::Changes { session } => {
                let git = self.0.lend().settings.tools.find_git();
                match self.with_seen(&session, |s| (s.phone_place(), Edits::all(s))) {
                    Ok((place, edits)) => {
                        self.phone_later(key, move || Ok(Reply::Changes(edits.list(&place, &git))));
                    }
                    Err(why) => self.phone_refuse(key, why),
                }
            }
            Call::Diff { session, path } => {
                let git = self.0.lend().settings.tools.find_git();
                match self.with_seen(&session, |s| (s.phone_place(), Edits::of(s, &path))) {
                    Ok((place, edits)) => self.phone_later(key, move || {
                        let diff = edits.diff(&place, &path, &git);
                        diff.map(Reply::Diff).ok_or_else(gone)
                    }),
                    Err(why) => self.phone_refuse(key, why),
                }
            }
            Call::File { session, path } => match self.with_seen(&session, Session::phone_place) {
                Ok(place) => self.phone_later(key, move || {
                    place.read(&path).map(Reply::File).ok_or_else(gone)
                }),
                Err(why) => self.phone_refuse(key, why),
            },
            call => return Some((key, call)),
        }
        None
    }

    fn phone_refuse(&mut self, key: RequestKey, why: Failure) {
        if let Some(server) = self.phone_server() {
            server.reply(key, Err(why));
        }
    }

    /// 只看一眼会话 `id`：只有记录的不停放起来，那样算打开过。
    pub(super) fn with_seen<R>(
        &mut self,
        id: &str,
        f: impl Fn(&Session) -> R,
    ) -> Result<R, Failure> {
        let live = self.with_phone_session(id, |session| f(session));
        live.or_else(|why| {
            let hub = self.hub();
            let saved = session_id(id).and_then(|id| hub.phone.shelf.session(id));
            saved.map(&f).ok_or(why)
        })
    }
}

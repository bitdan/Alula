//! 只有记录、没有打开的会话，也列给手机看。
//!
//! 每条记录做成一段没有进程的会话，编号在远程服务开着时不变。手机打开它、给它发消息时才停放到
//! [`DeskHub`] 里续上，和在电脑上点开这条记录一样（见 `crate::winc::phone`）。

use alula_agent::chat::Backend;
use alula_remote as remote;

use crate::app::agent::chat::phone::OnPhone;
use crate::app::agent::chat::{Session, saved};
use crate::app::agent::hub::DeskHub;

/// 最多列出最近用过的几条。
const MOST: usize = 100;

/// Agent 和它的会话编号。
pub(crate) type RecordKey = (Backend, String);

#[derive(Debug)]
struct Row {
    key: RecordKey,
    session: Session,
    view: remote::Session,
}

/// 列给手机看的记录。
#[derive(Debug, Default)]
pub(crate) struct Shelf {
    rows: Vec<Row>,
    /// 按哪一版记录、除去哪些会话列的；没变时不重新读文件。
    built: Option<(u64, Vec<RecordKey>)>,
}

impl Shelf {
    /// 照着现在的记录重新列；`except` 是开着的和正在删除的，不列。
    pub(crate) fn refresh(&mut self, except: Vec<RecordKey>) {
        let built = Some((saved::version(), except));
        if self.built == built {
            return;
        }
        self.built = built;
        let except = self.built.as_ref().map_or(&[][..], |(_, except)| except);
        let saved = saved::Saved::load();
        let mut base = Session::default();
        base.apply_saved(&saved);
        base.saved_loaded = true;
        let mut old = std::mem::take(&mut self.rows);
        self.rows = (saved.sessions.iter())
            .filter(|r| !r.archived && r.worker.is_none() && !r.pending_cleanup())
            .map(|r| ((r.backend, r.session.clone()), r))
            .filter(|(key, _)| !except.contains(key))
            .take(MOST)
            .map(|(key, record)| {
                let mut session = base.resuming(record);
                session.dir = record.dir.clone().into();
                if let Some(at) = old.iter().position(|row| row.key == key) {
                    session.id = old.swap_remove(at).session.id;
                }
                let mut view = session.phone_view(&|_| 0);
                view.touched = record.updated.saturating_mul(1000);
                // 它的权限只在一次连接里有效，没有连接时谈不上全自动。
                view.full_auto &= !session.dynamic_options();
                Row { key, session, view }
            })
            .collect();
    }

    /// 各条记录在手机上的样子。
    pub(crate) fn views(&self) -> impl Iterator<Item = remote::Session> {
        self.rows.iter().map(|row| row.view.clone())
    }
}

impl DeskHub {
    /// 正在后台永久删除的会话。
    pub(crate) fn being_deleted(&self) -> &[RecordKey] {
        &self.deleting
    }

    /// 把编号是 `id` 的记录停放起来，准备续上，返回有没有这条。`open` 是各窗口开着的：上次列出以后可能
    /// 刚在电脑上打开或删掉，那时不再开一份。
    pub(crate) fn unshelve(&mut self, id: u64, open: &[RecordKey]) -> bool {
        let shelf = &mut self.phone.shelf;
        let Some(at) = shelf.rows.iter().position(|row| row.session.id == id) else {
            return false;
        };
        let Row {
            key, mut session, ..
        } = shelf.rows.swap_remove(at);
        shelf.built = None;
        let taken = open.contains(&key)
            || self.deleting.contains(&key)
            || self.parked().any(|s| s.record_key().as_ref() == Some(&key));
        // 目录已经不在了的续不上。
        if taken || !winc_backend::fs::is_dir(&session.dir) {
            return false;
        }
        saved::opened(key.0, &key.1);
        session.load_cached_models();
        self.hold(session);
        true
    }
}

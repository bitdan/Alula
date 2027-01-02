//! 归档预览只读本地文件。整个服务一次只读一份，避免同时把多段完整历史装进内存。

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use alula_agent::carry::{self, Item};
use alula_agent::chat::Backend;
use alula_remote::{ArchivePreview, Code, Failure, Reply, RequestKey, Server};

use super::shelf::RecordKey;
use crate::Wake;
use crate::chat::Record;
use crate::chat::phone::record_in;
use crate::host::{Host, Shell};
use crate::hub::AgentHub;

#[derive(Debug)]
pub(super) struct Pending {
    key: RequestKey,
    device: String,
    record: RecordKey,
    dir: String,
    result: Receiver<Result<Reply, Failure>>,
}

fn unavailable() -> Failure {
    Failure::new(Code::NotPossible, "archive preview unavailable")
}

fn gone() -> Failure {
    Failure::new(Code::NotFound, "no such archived session")
}

pub(super) fn supported(r: &Record) -> bool {
    // Claude 把编号拼进文件名，Codex 用它匹配文件名后缀。只接受完整的会话 UUID。
    matches!(r.backend, Backend::Claude | Backend::Codex)
        && r.session.len() == 36
        && r.session.bytes().enumerate().all(|(at, b)| match at {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

impl AgentHub {
    pub(super) fn phone_archive_visible(&self, r: &Record) -> bool {
        r.archived
            && r.worker.is_none()
            && !r.pending_cleanup()
            && !self.deleting(r.backend, &r.session)
    }

    fn preview_dir(
        &mut self,
        server: &Server,
        device: &str,
        record: &RecordKey,
    ) -> Result<String, Failure> {
        // 所有配对权限都有 read；等文件读完时设备可能已经被移除。
        if !server.devices().iter().any(|d| d.id == device) {
            return Err(Failure::new(Code::Forbidden, "read access required"));
        }
        self.phone.records.refresh();
        let r = self
            .phone
            .records
            .get(record)
            .filter(|r| self.phone_archive_visible(r))
            .ok_or_else(gone)?;
        if !supported(r) {
            return Err(unavailable());
        }
        Ok(r.dir.clone())
    }
}

impl<S: Shell> Host<'_, S> {
    pub(super) fn phone_preview(
        &mut self,
        server: &Server,
        key: RequestKey,
        device: String,
        name: &str,
        wake: Wake,
    ) {
        let Some(record) = record_in(name) else {
            return server.reply(key, Err(gone()));
        };
        let mut hub = self.hub();
        let dir = match hub.preview_dir(server, &device, &record) {
            Ok(dir) => dir,
            Err(why) => return server.reply(key, Err(why)),
        };
        if hub.phone.preview.is_some() {
            return server.reply(key, Err(unavailable()));
        }
        let (send, result) = mpsc::channel();
        hub.phone.preview = Some(Pending {
            key,
            device,
            record: record.clone(),
            dir: dir.clone(),
            result,
        });
        #[cfg(test)]
        let test = hub.phone.test.clone();
        winc_editor::background::spawn_blocking(move || {
            let home = codex_home();
            #[cfg(test)]
            let home = test.or(home);
            let archived = home
                .as_deref()
                .filter(|_| record.0 == Backend::Codex)
                .and_then(|home| archived_codex(home, &record.1));
            let items = archived.or_else(|| {
                let read = || carry::read(record.0, &record.1, Path::new(&dir)).ok();
                if !crate::data::testing() {
                    return read();
                }
                #[cfg(test)]
                {
                    // 测试目录是线程局部的，读文件的线程也要设，读完还给线程池。
                    let home = home?;
                    carry::use_homes_for_test(Some(home.clone()), Some(home));
                    let result = read();
                    carry::use_homes_for_test(None, None);
                    result
                }
                #[cfg(not(test))]
                None
            });
            let _ = send.send(preview(items));
            wake();
        });
    }

    pub(super) fn answer_preview(&mut self, server: &Server) {
        let mut hub = self.hub();
        let Some(pending) = hub.phone.preview.take() else {
            return;
        };
        let found = match pending.result.try_recv() {
            Err(TryRecvError::Empty) => {
                hub.phone.preview = Some(pending);
                return;
            }
            Err(TryRecvError::Disconnected) => Err(unavailable()),
            Ok(found) => found,
        };
        let result = hub
            .preview_dir(server, &pending.device, &pending.record)
            .and_then(|dir| {
                if dir == pending.dir {
                    found
                } else {
                    Err(gone())
                }
            });
        server.reply(pending.key, result);
    }
}

fn codex_home() -> Option<PathBuf> {
    if crate::data::testing() {
        return None;
    }
    std::env::var_os("CODEX_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|home| home.join(".codex")))
}

// Codex 同步归档后把 rollout 移出 sessions，carry::read 只查原目录。
#[allow(
    clippy::disallowed_methods,
    reason = "只读本机 Codex 配置目录的归档文件"
)]
fn archived_codex(home: &Path, id: &str) -> Option<Vec<Item>> {
    let suffix = format!("-{id}.jsonl");
    let entries = std::fs::read_dir(home.join("archived_sessions")).ok()?;
    let file = entries.flatten().find(|entry| {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        name.starts_with("rollout-")
            && name.ends_with(&suffix)
            && entry.file_type().is_ok_and(|t| t.is_file())
    })?;
    carry::codex_items(&file.path()).ok()
}

fn preview(items: Option<Vec<Item>>) -> Result<Reply, Failure> {
    let messages = items
        .ok_or_else(unavailable)?
        .into_iter()
        .filter_map(|item| match item {
            Item::User { text, .. } if !text.trim().is_empty() => Some((true, text)),
            Item::Assistant(text) if !text.trim().is_empty() => Some((false, text)),
            _ => None,
        })
        .collect();
    Ok(Reply::ArchivePreview(ArchivePreview {
        messages,
        more: false,
    }))
}

//! 交接文件：把一段对话存成 Markdown，给 Alula 以外的 Agent 读。
//!
//! 放在本机状态目录的 `handoffs` 里（会话记录的旁边），不在用户的仓库里，不会弄脏 Git，也不随账户
//! 漫游。一段会话只有一份，再存就覆盖；总共留最近的 `KEEP` 份。永久删除会话时一起删。
#![allow(
    clippy::disallowed_methods,
    reason = "只访问本机：交接文件在本机的用户目录里"
)]

use std::path::{Path, PathBuf};

use alula_agent::carry::Item;
use alula_agent::chat::Backend;
use winc_i18n::t;

/// 最多留这么多份，多的从最旧的删起。
const KEEP: usize = 20;

fn path(dir: &Path, backend: Backend, id: &str) -> PathBuf {
    // 编号来自 Agent，只留能放进文件名的。
    let id: String = (id.chars())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(80)
        .collect();
    dir.join(format!("{}-{id}.md", backend.key()))
}

/// 把 `backend` 在目录 `cwd` 的会话 `id` 存下来，返回文件的路径。
///
/// # Errors
///
/// 没有内容可存，或者写不进文件时返回原因。
pub fn save(
    backend: Backend,
    id: &str,
    cwd: &Path,
    title: &str,
    items: Vec<Item>,
) -> Result<PathBuf, String> {
    let dir =
        super::saved::handoffs_dir().ok_or_else(|| t!("agent-handoff-no-folder").to_owned())?;
    let cwd = cwd.display().to_string();
    let text = alula_agent::carry::handoff_file(items, backend, title, &cwd)
        .ok_or_else(|| t!("agent-chat-carry-empty").to_owned())?;
    write(&dir, &path(&dir, backend, id), &text).map_err(|e| e.to_string())
}

fn write(dir: &Path, path: &Path, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    // 对话里可能有隐私：只有本人能进这个目录。Windows 的用户目录本来就是。
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    winc_config::files::write_atomic(path, text)?;
    trim(dir, path);
    Ok(path.to_path_buf())
}

/// 只留最近的 `KEEP` 份，刚写的 `new` 一定留着。
fn trim(dir: &Path, new: &Path) {
    let mut old: Vec<_> = (std::fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|p| p != new && p.extension().is_some_and(|x| x == "md"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).ok(), p))
        .collect();
    old.sort();
    let extra = (old.len() + 1).saturating_sub(KEEP);
    for (_, path) in old.into_iter().take(extra) {
        let _ = std::fs::remove_file(path);
    }
}

/// 会话永久删除了：它的交接文件也不留。
pub fn forget(backend: Backend, id: &str) {
    if let Some(dir) = super::saved::handoffs_dir() {
        let _ = std::fs::remove_file(path(&dir, backend, id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::saved::use_file_for_test;

    fn asked(text: &str) -> Vec<Item> {
        vec![Item::User {
            text: text.into(),
            images: Vec::new(),
        }]
    }

    #[test]
    fn one_file_per_session_outside_the_repository_and_only_the_latest_are_kept() {
        let (state, repo) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        use_file_for_test(Some(state.path().join("agent-chat.json")));
        let save = |id: &str, text: &str| {
            save(Backend::Codex, id, repo.path(), "标题", asked(text)).unwrap()
        };
        let first = save("a/../b", "第一次");
        assert_eq!(first, state.path().join("handoffs").join("codex-a----b.md"));
        assert_eq!(save("a/../b", "第二次"), first, "同一段只有一份");
        let text = std::fs::read_to_string(&first).unwrap();
        assert!(text.contains("第二次") && !text.contains("第一次"));
        assert_eq!(std::fs::read_dir(repo.path()).unwrap().count(), 0);

        let old = std::time::SystemTime::UNIX_EPOCH;
        let file = std::fs::File::options().write(true).open(&first).unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        let other = first.with_file_name("notes.txt");
        std::fs::write(&other, "别人的").unwrap();
        let paths: Vec<_> = (0..KEEP).map(|i| save(&format!("s{i}"), "问")).collect();
        assert!(!first.exists(), "最旧的让位");
        assert!(paths.iter().all(|p| p.exists()) && other.exists());

        forget(Backend::Codex, "s3");
        assert!(!paths[3].exists() && paths[4].exists());
        use_file_for_test(None);
    }

    #[test]
    fn a_session_without_a_question_is_not_saved() {
        let state = tempfile::tempdir().unwrap();
        use_file_for_test(Some(state.path().join("agent-chat.json")));
        let error = save(Backend::Claude, "a", state.path(), "", Vec::new()).unwrap_err();
        assert_eq!(error, t!("agent-chat-carry-empty"));
        assert!(!state.path().join("handoffs").exists());
        use_file_for_test(None);
    }
}

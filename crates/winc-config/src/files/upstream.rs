//! 首次运行时导入上游 Winc 的设置和状态。

use std::path::{Path, PathBuf};

use winc_version::product::UPSTREAM_DIR;

use super::{config_dir, user_config_dir};

/// 从配置目录导入的文件和目录。
const CONFIG: [&str; 4] = ["config.json", "themes", "snippets", "plugins"];

/// 从状态目录导入的文件。未保存内容的备份不导入：它们属于 Winc 还开着的窗口。
const STATE: [&str; 2] = ["state.json", "agent-chat.json"];

/// 首次运行时导入 Winc 用户目录中的设置、插件、最近打开的目录和 Agent 会话，返回是否导入了文件。
///
/// 已有自己的 `config.json` 或 `state.json` 时不做处理。只读取 Winc 的目录，不修改其中的文件；
/// 导入后两者各用各的，互不影响。
pub fn import_from_upstream() -> bool {
    let state = crate::state_path().and_then(|path| path.parent().map(Path::to_path_buf));
    let (Some(config), Some(state)) = (config_dir(), state) else {
        return false;
    };
    let sibling = |dir: Option<PathBuf>| Some(dir?.parent()?.join(UPSTREAM_DIR));
    let (Some(from_config), Some(from_state)) = (
        sibling(user_config_dir()),
        sibling(crate::state::user_state_dir()),
    ) else {
        return false;
    };
    import((&from_config, &config), (&from_state, &state))
}

/// [`import_from_upstream`]，显式指定配置目录和状态目录各自的（来源，目标）。
fn import(config: (&Path, &Path), state: (&Path, &Path)) -> bool {
    if config.1.join(CONFIG[0]).exists() || state.1.join(STATE[0]).exists() {
        return false;
    }
    let mut copied = false;
    for (from, into) in (CONFIG.iter().map(|name| (config, name)))
        .chain(STATE.iter().map(|name| (state, name)))
        .map(|((from, into), name)| (from.join(name), into.join(name)))
    {
        copied |= copy(&from, &into);
    }
    copied
}

/// 把文件或目录 `from` 复制到 `into`，返回是否复制了文件；已有的文件不覆盖，符号链接
/// 跳过。
fn copy(from: &Path, into: &Path) -> bool {
    let Ok(metadata) = std::fs::symlink_metadata(from) else {
        return false;
    };
    if metadata.is_file() {
        let made = into.parent().map(std::fs::create_dir_all);
        return made.is_some_and(|made| made.is_ok())
            && !into.exists()
            && std::fs::copy(from, into).is_ok();
    }
    if !metadata.is_dir() {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(from) else {
        return false;
    };
    let mut copied = false;
    for entry in entries.flatten() {
        copied |= copy(&entry.path(), &into.join(entry.file_name()));
    }
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 首次运行导入设置、插件和会话，不动来源，不带备份；再次运行不覆盖自己的设置。
    #[test]
    fn the_first_run_imports_and_later_runs_do_not() {
        let root = std::env::temp_dir().join(format!("winc-upstream-{}", std::process::id()));
        let at = |name: &str| root.join(name);
        let write = |name: &str, text: &str| {
            std::fs::create_dir_all(at(name).parent().unwrap()).unwrap();
            std::fs::write(at(name), text).unwrap();
        };
        write("old/config.json", "{}");
        write("old/plugins/a.b/plugin.json", "p");
        write("old-state/state.json", "s");
        write("old-state/agent-chat.json", "c");
        write("old-state/backups/x", "b");
        let dirs = [at("old"), at("new"), at("old-state"), at("new-state")];
        let run = || import((&dirs[0], &dirs[1]), (&dirs[2], &dirs[3]));
        assert!(run());
        assert!(at("new/plugins/a.b/plugin.json").is_file());
        assert!(at("new-state/agent-chat.json").is_file());
        assert!(!at("new-state/backups").exists());
        assert!(at("old/config.json").is_file());

        write("new/config.json", "mine");
        assert!(!run());
        assert_eq!(
            std::fs::read_to_string(at("new/config.json")).unwrap(),
            "mine"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

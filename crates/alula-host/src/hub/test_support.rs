//! 两个 crate 的测试共用的：假的 `claude`，和一段会话里说过的话。

use std::path::{Path, PathBuf};

use crate::chat::{EntryKind, Session};

/// 在目录 `dir` 里放一个假的 `claude`：启动约 1 秒后答「one」，再过约 2 秒答「two」，然后一直不退出。
pub fn fake_claude(dir: &Path) -> PathBuf {
    let text = |text: &str| {
        format!(
            r#"{{"type":"stream_event","event":{{"type":"content_block_start","content_block":{{"type":"text"}}}}}}
{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"{text}"}}}}}}
{{"type":"stream_event","event":{{"type":"content_block_stop"}}}}
{{"type":"result","subtype":"success","is_error":false}}"#
        )
    };
    let echo = |lines: String| -> String {
        let line = |l: &str| match cfg!(windows) {
            true => format!("echo {l}\r\n"),
            false => format!("echo '{l}'\n"),
        };
        lines.lines().map(line).collect()
    };
    let wait = |seconds: u32| match cfg!(windows) {
        true => format!("ping -n {} 127.0.0.1 >nul\r\n", seconds + 1),
        false => format!("sleep {seconds}\n"),
    };
    let head = match cfg!(windows) {
        true => "@echo off\r\n",
        false => "#!/bin/sh\n",
    };
    let script = [
        head.to_owned(),
        wait(1),
        echo(text("one")),
        wait(2),
        echo(text("two")),
        wait(60),
    ];
    let file = dir.join(if cfg!(windows) {
        "claude.cmd"
    } else {
        "claude"
    });
    // 已经有了就用它：另一段会话可能正在跑，`sh` 边读边执行，原地重写会让它读到一半就结束。
    if !winc_backend::fs::is_file(&file) {
        winc_backend::testing::write_script(&file, &script.concat());
    }
    file
}

/// 对话里用户和 Agent 说过的话。
pub fn says(session: &Session) -> Vec<(EntryKind, String)> {
    (session.entries.iter())
        .filter(|e| matches!(e.kind, EntryKind::User | EntryKind::Agent))
        .map(|e| (e.kind, e.text.clone()))
        .collect()
}

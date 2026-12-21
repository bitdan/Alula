use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("winc-carry-{name}-{}", hex(4)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample() -> Vec<Item> {
    vec![
        Item::User {
            text: "391 是质数吗".into(),
            images: vec!["data:image/png;base64,AAAA".into()],
        },
        Item::Assistant("先算一下。".into()),
        Item::Call(Call {
            name: "Bash".into(),
            input: r#"{"command":"echo 17*23"}"#.into(),
            shell: "echo 17*23".into(),
            result: Some(("17*23".into(), false)),
            ..Call::default()
        }),
        Item::Call(Call {
            name: "Read".into(),
            input: r#"{"file_path":"a.rs"}"#.into(),
            result: Some(("fn main() {}".into(), false)),
            ..Call::default()
        }),
        Item::Assistant("不是，391 = 17 × 23。".into()),
    ]
}

/// 写出去再读回来：说的话、图片、命令和结果都在；没有命令的工具变成一段话。
fn read_back(items: Vec<Item>) -> Vec<Item> {
    pair(items)
        .into_iter()
        .map(|item| match item {
            Item::Call(call) => Item::Call(Call {
                name: String::new(),
                input: String::new(),
                id: String::new(),
                workdir: String::new(),
                ..call
            }),
            other => other,
        })
        .collect()
}

#[test]
fn claude_to_codex_and_back_keeps_what_was_said() {
    let cwd = Path::new("F:\\project\\demo");
    let home = scratch("codex");
    let carried = write_codex(&home, cwd, &sample(), 1_765_600_000_123).unwrap();
    assert!(carried.command.starts_with("codex resume "));
    let name = carried
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with("rollout-2025-12-13T04-26-40-"), "{name}");
    assert!(name.ends_with(&format!("-{}.jsonl", carried.id)));
    assert_eq!(&carried.id[14..15], "7", "Codex ids are v7");

    let back = read_back(codex_items(&carried.path).unwrap());
    assert_eq!(back.len(), 5, "{back:#?}");
    assert_eq!(back[0], sample()[0]);
    assert_eq!(back[1], Item::Assistant("先算一下。".into()));
    let Item::Call(shell) = &back[2] else {
        panic!("{back:#?}")
    };
    assert_eq!(shell.shell, "echo 17*23");
    assert_eq!(shell.result, Some(("17*23".into(), false)));
    let Item::Assistant(note) = &back[3] else {
        panic!("{back:#?}")
    };
    assert!(
        note.starts_with("[Read]") && note.contains("fn main() {}"),
        "{note}"
    );

    // 再换回 Claude，又能读出同样的东西。
    let dir = scratch("claude");
    let again = write_claude(
        &dir,
        cwd,
        &pair(codex_items(&carried.path).unwrap()),
        1,
        "2.1.0",
    )
    .unwrap();
    assert!(again.command.starts_with("claude --resume "));
    assert_eq!(read_back(claude_items(&again.path).unwrap()), back);
    let _ = std::fs::remove_dir_all(home);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn claude_reading_follows_the_live_branch_and_skips_its_own_lines() {
    let dir = scratch("branch");
    let path = dir.join("s.jsonl");
    let lines = [
        r#"{"type":"user","uuid":"a","parentUuid":null,"message":{"role":"user","content":"第一问"}}"#,
        r#"{"type":"assistant","uuid":"b","parentUuid":"a","message":{"content":[{"type":"thinking","thinking":"..."},{"type":"text","text":"旧答"}]}}"#,
        r#"{"type":"assistant","uuid":"c","parentUuid":"a","message":{"content":[{"type":"text","text":"重试后的答"}]}}"#,
        r#"{"type":"user","uuid":"d","parentUuid":"c","isMeta":true,"message":{"content":"<system-reminder>x"}}"#,
        r#"{"type":"user","uuid":"e","parentUuid":"d","message":{"content":[{"type":"text","text":"<command-name>/clear</command-name>"}]}}"#,
        r#"{"type":"assistant","uuid":"f","parentUuid":"e","isSidechain":true,"message":{"content":[{"type":"text","text":"子代理"}]}}"#,
    ];
    std::fs::write(&path, lines.join("\n")).unwrap();
    let items = claude_items(&path).unwrap();
    assert_eq!(
        items,
        [
            Item::User {
                text: "第一问".into(),
                images: vec![]
            },
            Item::Assistant("重试后的答".into()),
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn codex_reading_skips_its_context_and_keeps_compacted_history() {
    let dir = scratch("compact");
    let path = dir.join("rollout-x.jsonl");
    let lines = [
        r#"{"type":"session_meta","payload":{"id":"x"}}"#,
        r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context>cwd</environment_context>"}]}}"#,
        r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"老问题"}]}}"#,
        r#"{"type":"compacted","payload":{"message":"","replacement_history":[{"type":"message","role":"user","content":[{"type":"input_text","text":"摘要后的问题"}]}]}}"#,
        r#"{"type":"response_item","payload":{"type":"reasoning","encrypted_content":"zzz"}}"#,
        r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"回答"}]}}"#,
    ];
    std::fs::write(&path, lines.join("\n")).unwrap();
    let items = codex_items(&path).unwrap();
    assert_eq!(
        items,
        [
            Item::User {
                text: "摘要后的问题".into(),
                images: vec![]
            },
            Item::Assistant("回答".into()),
        ]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn times_and_ids_have_the_right_shape() {
    assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(iso(1_765_600_000_123), "2025-12-13T04:26:40.123Z");
    assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
    let id = uuid(false);
    assert_eq!(id.len(), 36);
    assert_eq!(&id[14..15], "4");
    assert!("89ab".contains(&id[19..20]));
    assert_ne!(uuid(false), uuid(false));
    let long = cut("字".repeat(RESULT_MAX));
    assert!(long.ends_with("[…]") && long.len() < RESULT_MAX + 10);
    assert_eq!(fence("a ``` b"), "````\na ``` b\n````\n");
}

/// 真机：`WINC_CARRY=<claude|codex>:<会话编号>`、`WINC_CARRY_CWD=<工作目录>`，把这个会话换到另一边。
#[test]
#[ignore = "writes a real session file"]
fn carry_a_real_session() {
    let spec = std::env::var("WINC_CARRY").unwrap();
    let (from, id) = spec.split_once(':').unwrap();
    let (from, to) = match from {
        "claude" => (Backend::Claude, Backend::Codex),
        _ => (Backend::Codex, Backend::Claude),
    };
    let cwd = PathBuf::from(std::env::var("WINC_CARRY_CWD").unwrap());
    let carried = carry(from, id, &cwd, to).unwrap();
    println!("CARRIED {} {}", carried.id, carried.path.display());
}

#[test]
fn lead_note_stays_out_of_carried_messages() {
    use crate::chat::{Input, LeadNote, Protocol};
    let mut s = crate::claude::Session::default();
    for note in [LeadNote::Enabled, LeadNote::Disabled] {
        let sent = s.ask_with_note(vec![Input::Text("user text".into())], Some(note));
        let mut items = Vec::new();
        claude_line(&Json::parse(&sent[0]).unwrap(), &mut items);
        assert_eq!(
            items,
            [Item::User {
                text: "user text".into(),
                images: vec![]
            }]
        );
    }
}
#[test]
fn replayed_past_converts_to_items_and_survives_both_writers() {
    use crate::chat::{Past, ToolAction, ToolOutcome};

    let past = [
        Past::User("391 是质数吗".into()),
        Past::Assistant("先算一下。".into()),
        Past::Tool {
            action: ToolAction::Command("echo 17*23".into()),
            outcome: ToolOutcome {
                exit: None,
                status: "completed".into(),
                output: "391".into(),
            },
        },
        Past::Step {
            text: "Read".into(),
            ok: false,
            output: "no such file".into(),
        },
    ];
    let items = items_from_past(&past);
    assert_eq!(
        items,
        [
            Item::User {
                text: "391 是质数吗".into(),
                images: vec![]
            },
            Item::Assistant("先算一下。".into()),
            Item::Call(Call {
                name: "Bash".into(),
                shell: "echo 17*23".into(),
                result: Some(("391".into(), false)),
                ..Call::default()
            }),
            Item::Call(Call {
                name: "Read".into(),
                result: Some(("no such file".into(), true)),
                ..Call::default()
            }),
        ]
    );
    // 写出再读回：命令仍是命令，失败的工具变成带 [error] 的一段话。
    let cwd = Path::new("F:\\project\\demo");
    let home = scratch("past-codex");
    let carried = write_codex(&home, cwd, &items, 1).unwrap();
    let back = read_back(codex_items(&carried.path).unwrap());
    let Item::Call(shell) = &back[2] else {
        panic!("{back:#?}")
    };
    assert_eq!(shell.shell, "echo 17*23");
    assert_eq!(shell.result, Some(("391".into(), false)));
    let Item::Assistant(note) = &back[3] else {
        panic!("{back:#?}")
    };
    assert!(
        note.starts_with("[Read]") && note.contains("[error]"),
        "{note}"
    );
    let dir = scratch("past-claude");
    let again = write_claude(&dir, cwd, &pair(items), 1, "2.1.0").unwrap();
    assert_eq!(read_back(claude_items(&again.path).unwrap()), back);
    let _ = std::fs::remove_dir_all(home);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn carried_commands_are_errors_when_the_exit_code_says_so() {
    use crate::chat::{Past, ToolAction, ToolOutcome};

    // 状态 completed 但退出码非 0：带过去仍是出错；0 或没有退出码时按状态。
    for (status, exit, error) in [
        ("completed", Some(1), true),
        ("completed", Some(0), false),
        ("completed", None, false),
        ("failed", Some(0), true),
        ("failed", None, true),
    ] {
        let past = [
            Past::User("问".into()),
            Past::Tool {
                action: ToolAction::Command("run".into()),
                outcome: ToolOutcome {
                    exit,
                    status: status.into(),
                    output: "out".into(),
                },
            },
        ];
        let items = items_from_past(&past);
        let Item::Call(call) = &items[1] else {
            panic!("{items:#?}")
        };
        assert_eq!(
            call.result,
            Some(("out".into(), error)),
            "{status} {exit:?}"
        );
        // 写到 Claude 再读回：出错标记落在 tool_result 的 is_error 上。
        let dir = scratch("exit");
        let carried = write_claude(&dir, Path::new("."), &items, 1, "2.1.0").unwrap();
        let back = claude_items(&carried.path).unwrap();
        let Item::Call(result) = &back[2] else {
            panic!("{back:#?}")
        };
        assert_eq!(result.result, Some(("out".into(), error)));
        let _ = std::fs::remove_dir_all(dir);
    }
}

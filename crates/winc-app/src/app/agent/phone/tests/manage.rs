//! 手机上收藏、标未读、改名、归档、删除和分叉整段：窗口正在看的、停放的和只有记录的都一样。

use super::*;

fn can(session: &Json, what: &str) -> bool {
    list(session, "can")
        .iter()
        .any(|c| c.as_str() == Some(what))
}

/// 等到会话 `id` 从列表里去掉。
fn until_removed(client: &mut Client, id: &str) {
    while !(list(&client.event("sessions"), "removed").iter()).any(|gone| gone.as_str() == Some(id))
    {
    }
}

/// 会话记录现在的样子；没有时为 `None`。
fn record(session: &str) -> Option<Record> {
    let all = crate::app::agent::chat::load_saved();
    all.into_iter().find(|r| r.session == session)
}

#[test]
fn an_open_session_is_managed_wherever_it_is() {
    for parked in [false, true] {
        let _records = Records::new();
        let mut desk = Desk::new(parked, &[]);
        desk.recorded();
        let id = desk.session();
        let (_, mut client, hello) = desk.pair(Access::Operate);
        assert!(flag(&hello, "archive"));
        let session = &list(&hello, "sessions")[0];
        for what in ["fork_all", "pin", "rename", "archive", "delete"] {
            assert!(can(session, what), "{what}");
        }
        assert!(!can(session, "delete_forever"), "只有 Codex 有");
        assert_eq!(can(session, "unread"), parked, "窗口正在看的由窗口管");
        let set = |rest: &str| format!(r#"{{"session":"{id}",{rest}}}"#);

        desk.while_phone(|| {
            client.ok("session.pin", &set(r#""pinned":true"#));
            until(&mut client, &id, |s| flag(s, "pinned"));
            client.ok("session.rename", &set(r#""name":" 登录重试 \n""#));
            until(&mut client, &id, |s| text(s, "title") == "登录重试");
            client.ok("session.rename", &set(r#""name":"""#));
            until(&mut client, &id, |s| text(s, "title") == "以前问的");
        });
        assert!(record("rec1").unwrap().pinned);

        let unread = set(r#""unread":true"#);
        if parked {
            desk.while_phone(|| {
                client.ok("session.unread", &unread);
                // 标着未读的不算答完，手机不会为它提醒。
                until(&mut client, &id, |s| {
                    flag(s, "unread") && text(s, "state") == "idle"
                });
                client.ok("session.seen", &format!(r#"{{"session":"{id}"}}"#));
                until(&mut client, &id, |s| !flag(s, "unread"));
            });
        } else {
            let refused = desk.while_phone(|| client.err("session.unread", &unread));
            assert_eq!(refused, "not_possible");
        }

        // 正在回答的不能归档，也不能删除。
        desk.look(|s| s.flow.in_turn = true);
        desk.while_phone(|| {
            let only = format!(r#"{{"session":"{id}","warned":true}}"#);
            assert_eq!(client.err("session.archive", &only), "not_possible");
            let delete = set(r#""forever":false,"warned":false"#);
            assert_eq!(client.err("session.delete", &delete), "not_possible");
        });
        desk.look(|s| s.flow.in_turn = false);
        assert!(!record("rec1").unwrap().archived);
        desk.catch_up();

        let restored = desk.while_phone(|| {
            client.ok(
                "session.archive",
                &format!(r#"{{"session":"{id}","warned":true}}"#),
            );
            until_removed(&mut client, &id);
            let archive = client.ok("archive.list", "{}");
            let archived = list(&archive, "sessions");
            assert_eq!(archived.len(), 1);
            assert_eq!(text(&archived[0], "record"), "claude:rec1");
            assert_eq!(text(&archived[0], "title"), "以前问的");
            assert!(can(&archived[0], "delete"));
            let restore = r#"{"record":"claude:rec1"}"#;
            let back = client.ok("archive.restore", restore);
            assert_eq!(client.err("archive.restore", restore), "not_found");
            text(&back, "session").to_owned()
        });
        assert!(!record("rec1").unwrap().archived);
        assert_ne!(restored, id, "进程已经结束，从记录里重新列出");
        if !parked {
            // 窗口换成新的一段，写到一半的留着。
            let first = desk.first;
            let app = desk.winc.app(first);
            assert_eq!(app.agent.chat.get().record_id(), None);
            assert_eq!(app.agent.view.input.text(), "写到一半");
            desk.id = app.agent.chat.get().id;
        }

        // 现在只有记录，删掉。
        desk.while_phone(|| {
            let delete = format!(r#"{{"session":"{restored}","forever":true,"warned":false}}"#);
            assert_eq!(client.err("session.delete", &delete), "not_possible");
            client.ok("session.delete", &delete.replace("true", "false"));
            until_removed(&mut client, &restored);
        });
        assert!(record("rec1").is_none());
        // 会话已经不在，`Desk` 没有要结束的了。
        if parked {
            std::mem::forget(desk);
        }
    }
}

#[test]
fn an_open_session_is_deleted_wherever_it_is() {
    for parked in [false, true] {
        let _records = Records::new();
        let mut desk = Desk::new(parked, &[]);
        desk.recorded();
        let id = desk.session();
        let (_, mut client, _) = desk.pair(Access::Operate);
        desk.while_phone(|| {
            let delete = format!(r#"{{"session":"{id}","forever":false,"warned":false}}"#);
            client.ok("session.delete", &delete);
            until_removed(&mut client, &id);
            assert_eq!(client.err("session.delete", &delete), "not_found");
        });
        assert!(record("rec1").is_none());
        if parked {
            std::mem::forget(desk);
        } else {
            let first = desk.first;
            desk.id = desk.winc.app(first).agent.chat.get().id;
        }
    }
}

/// 手机列出以后才开始跑的后台任务，手机没提醒过用户就不做。
#[test]
fn background_tasks_are_ended_only_after_a_warning() {
    use alula_agent::chat::{Background, BackgroundKind, Event};
    let _records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let id = desk.session();
    let (_, mut client, hello) = desk.pair(Access::Operate);
    // 没有后台任务时不写这一项。
    let running = |s: &Json| s.get("background").and_then(Json::as_bool) == Some(true);
    assert!(!running(&list(&hello, "sessions")[0]));
    desk.look(|s| {
        s.apply(Event::Background(Background::Started {
            id: "dev".into(),
            kind: BackgroundKind::Command,
            title: "开发服务器".into(),
            command: "npm run dev".into(),
            ran: Duration::ZERO,
        }));
    });
    desk.while_phone(|| {
        let archive = format!(r#"{{"session":"{id}","warned":false}}"#);
        let delete = format!(r#"{{"session":"{id}","forever":false,"warned":false}}"#);
        assert_eq!(
            client.err("session.archive", &archive),
            "background_running"
        );
        assert_eq!(client.err("session.delete", &delete), "background_running");
    });
    assert!(!record("rec1").unwrap().archived);
    assert!(desk.look(|s| s.background_running()));

    desk.while_phone(|| {
        client.ok(
            "session.rename",
            &format!(r#"{{"session":"{id}","name":"还在"}}"#),
        );
        until(&mut client, &id, running);
        client.ok(
            "session.archive",
            &format!(r#"{{"session":"{id}","warned":true}}"#),
        );
        until_removed(&mut client, &id);
    });
    assert!(record("rec1").unwrap().archived);
    let first = desk.first;
    desk.id = desk.winc.app(first).agent.chat.get().id;
}

/// 只有记录的直接改记录：不停放起来，未读也留着。
#[test]
fn a_session_from_the_history_is_managed_without_opening_it() {
    let records = Records::new();
    let mut desk = Desk::new(false, &[]);
    desk.recorded();
    let mut old = records.only();
    (old.session, old.title) = ("old".to_owned(), "问过 old".to_owned());
    let mut away = old.clone();
    away.session = "away".to_owned();
    away.dir += "-没有这个目录";
    for one in [old, away] {
        saved::add_for_test(one);
    }
    let (_, mut client, hello) = desk.pair(Access::Operate);
    let find = |record: &str| {
        let found = list(&hello, "sessions").iter();
        let mut found = found.filter(|s| text(s, "record") == record);
        text(found.next().unwrap(), "id").to_owned()
    };
    let (old, away) = (find("claude:old"), find("claude:away"));
    desk.while_phone(|| {
        for (op, rest) in [
            ("session.pin", r#""pinned":true"#),
            ("session.rename", r#""name":"新名字""#),
            ("session.unread", r#""unread":true"#),
        ] {
            client.ok(op, &format!(r#"{{"session":"{old}",{rest}}}"#));
        }
        until(&mut client, &old, |s| {
            flag(s, "pinned") && flag(s, "unread") && text(s, "title") == "新名字"
        });
        // 目录不在了的也能改名，但不能分叉。
        let rename = format!(r#"{{"session":"{away}","name":"搬走了"}}"#);
        client.ok("session.rename", &rename);
        let fork = |id: &str| format!(r#"{{"session":"{id}"}}"#);
        assert_eq!(client.err("session.fork", &fork(&away)), "not_found");
    });
    assert_eq!(desk.hub(|hub| hub.parked().count()), 0, "没有打开");
    assert!(record("old").unwrap().unread);

    let forked = desk.while_phone(|| {
        let forked = client.ok("session.fork", &format!(r#"{{"session":"{old}"}}"#));
        text(&forked, "session").to_owned()
    });
    let from = desk.hub(|hub| {
        let fork = hub.parked().next().unwrap();
        assert_eq!(format!("s{}", fork.id), forked);
        fork.pending_fork().map(str::to_owned)
    });
    assert_eq!(from.as_deref(), Some("old"));

    desk.while_phone(|| {
        client.ok(
            "session.archive",
            &format!(r#"{{"session":"{old}","warned":true}}"#),
        );
        until_removed(&mut client, &old);
    });
    assert!(record("old").unwrap().archived);
}

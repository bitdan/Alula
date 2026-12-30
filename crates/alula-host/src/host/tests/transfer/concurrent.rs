use super::*;
use alula_remote::test_support::{Files, Got};

fn download(phone: &Handset, item: &str, at: usize) -> Files {
    let mut files = phone.dial_files().unwrap();
    let args = format!(r#"{{"item":"{item}","at":{at}}}"#);
    let reply = files.ask("transfer.get", &args);
    assert_eq!(reply.get("ok"), Some(&Json::Bool(true)), "{reply:?}");
    files
}

fn receive(files: &mut Files, bytes: &[u8], at: usize) -> usize {
    let Got::Bytes(chunk) = files.next().unwrap() else {
        panic!("expected file data")
    };
    let end = at + chunk.len();
    assert_eq!(chunk, &bytes[at..end]);
    end
}

#[test]
fn competing_answers_and_stop_during_a_resumable_download() {
    let mut service = Service::new(&[
        delta("before"),
        command("r1"),
        Step::Wait("stopped"),
        Step::Say(r#"{"type":"result","is_error":true}"#.to_owned()),
    ]);
    let folder = tempfile::tempdir().unwrap();
    let start = service.start(folder.path(), r#""text":"test""#);
    let (phone, mut first, _) = service.pair(Access::Operate);
    first.hello_with_transfer();
    let device = service.devices()[0].id.clone();
    let (_, mut second, _) = service.pair(Access::Operate);
    let transfers = service.shell.hub.phone.transfers.clone().unwrap();
    let path = service.dir.path().join("large.bin");
    let bytes: Vec<_> = (0..101 * 1024 * 1024).map(|n| (n % 251) as u8).collect();
    std::fs::write(&path, &bytes).unwrap();
    let item = transfers
        .send_files(&device, &[path])
        .pop()
        .unwrap()
        .unwrap();
    service.until(|_| {
        transfers
            .records(&device)
            .iter()
            .any(|r| r.id == item && !r.preparing)
    });

    // 不确认已收的文件块，让文件连接停在窗口上限。
    let mut files = download(&phone, &item, 0);
    let mut have = 0;
    while have < 8 * 1024 * 1024 {
        have = receive(&mut files, &bytes, have);
    }
    let (id, card) = service.serve(|| {
        let id = text(&first.ok("session.start", &start), "session").to_owned();
        let waiting = |s: &Json| !list(s, "cards").is_empty();
        let a = until(&mut first, &id, waiting);
        let b = until(&mut second, &id, waiting);
        assert_eq!(list(&a, "cards"), list(&b, "cards"));
        (id, list(&a, "cards")[0].clone())
    });

    // 两端都发出决定以后才让主线程处理，不能靠先等一方答复来串行化审批。
    first.send("yes", "card.answer", &answer(&id, &card, "allow"));
    second.send("no", "card.answer", &answer(&id, &card, "deny"));
    service.serve(|| {
        let replies = [first.answer("yes").unwrap(), second.answer("no").unwrap()];
        let mut successes = 0;
        for reply in replies {
            if reply.get("ok") == Some(&Json::Bool(true)) {
                successes += 1;
            } else {
                assert_eq!(code(&reply), "already_handled");
            }
        }
        assert_eq!(successes, 1);
        for client in [&mut first, &mut second] {
            until(client, &id, |s| list(s, "cards").is_empty());
        }
        first.ok("turn.stop", &format!(r#"{{"session":"{id}"}}"#));
    });
    // 旧版 Claude 用错误结果结束被打断的一轮，只有收到 interrupt 才会识别为中断。
    service.let_go("stopped");
    service.until(|s| {
        let chat = s.shell.hub.parked().next().unwrap();
        !chat.busy() && !chat.asking()
    });
    let chat = service.shell.hub.parked().next().unwrap();
    assert!(
        chat.entries
            .iter()
            .any(|e| e.text == winc_i18n::t!("agent-chat-interrupted"))
    );

    files.drop_line();
    first.drop_line();
    service.serve(|| {
        let mut back = phone.dial();
        back.hello_with_transfer();
        let mut files = download(&phone, &item, have);
        while have < bytes.len() {
            have = receive(&mut files, &bytes, have);
            files.send_have(have as u64);
        }
        let done = back.ok("transfer.finish", &format!(r#"{{"item":"{item}"}}"#));
        assert_eq!(text(done.get("item").unwrap(), "state"), "done");
    });
}

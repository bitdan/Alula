use super::*;
use alula_remote::test_support::Got;

#[test]
fn slow_file_download_leaves_controls_responsive() {
    const WINDOW: usize = 8 * 1024 * 1024;
    let mut service = Service::new(&[]);
    let (_repo, start) = asking_for_a_tree(&service);
    let (phone, mut client, _) = service.pair(Access::Operate);
    client.hello_with_transfer();
    let device = service.devices()[0].id.clone();
    let transfers = service.shell.hub.phone.transfers.clone().unwrap();
    let path = service.dir.path().join("report.bin");
    let bytes: Vec<_> = (0..WINDOW + 131_072).map(|n| (n % 251) as u8).collect();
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

    service.serve(|| {
        let mut files = phone.dial_files().unwrap();
        let args = format!(r#"{{"item":"{item}","at":0}}"#);
        let reply = files.ask("transfer.get", &args);
        assert_eq!(reply.get("ok"), Some(&Json::Bool(true)), "{reply:?}");
        let mut have = 0;
        while have < bytes.len() {
            let Got::Bytes(chunk) = files.next().unwrap() else {
                panic!("expected file data")
            };
            assert_eq!(chunk, &bytes[have..have + chunk.len()]);
            if have < WINDOW {
                assert!(have + chunk.len() <= WINDOW);
            }
            have += chunk.len();
            if have < WINDOW {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            if have == WINDOW {
                let ping = files.send("ping", "{}");
                let Got::Reply(reply) = files.next().unwrap() else {
                    panic!("exceeded window")
                };
                assert_eq!(text(&reply, "id"), ping);
                for op in ["card.answer", "turn.stop"] {
                    let (id, card) = setup_card(&mut client, &start);
                    let args = if op == "card.answer" {
                        answer(&id, &card, "deny")
                    } else {
                        format!(r#"{{"session":"{id}"}}"#)
                    };
                    let since = Instant::now();
                    client.ok(op, &args);
                    eprintln!(
                        "{op} returned in {:?} with {have} unacknowledged file bytes",
                        since.elapsed()
                    );
                }
            }
            files.send_have(have as u64);
        }
        assert_eq!(have, bytes.len());
    });
}

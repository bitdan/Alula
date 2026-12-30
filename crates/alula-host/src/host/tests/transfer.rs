//! 设备互传跟着没有窗口的服务走：接收文件夹跟设置，撤销时清掉，关掉远程控制再打开还在。

use super::*;

mod concurrent;
mod priority;

/// 发一段文字的参数。
fn said(item: &str) -> String {
    format!(r#"{{"item":"{item}","to":{{"kind":"computer"}},"text":"手机上的"}}"#)
}

/// 要发一个 5 字节的文件，返回电脑愿不愿意收。
fn offer(client: &mut Client, item: &str) -> String {
    const SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let args = format!(
        r#"{{"item":"{item}","to":{{"kind":"computer"}},"name":"a.txt","size":5,"sha256":"{SHA}"}}"#
    );
    let reply = client.ok("transfer.offer", &args);
    let item = reply.get("item").unwrap();
    format!("{} {}", text(item, "state"), text(item, "why"))
}

#[test]
fn transfers_follow_the_service_and_its_settings() {
    let mut service = Service::new(&[]);
    // 只能看的设备也能传。
    let (mut phone, mut client, hello) = service.pair(Access::Read);
    assert!(hello.get("transfer").is_some());
    let device = service.devices()[0].id.clone();
    client.hello_with_transfer();
    let transfers = |service: &Service| service.shell.hub.phone.transfers.clone().unwrap();
    let id = transfers(&service).send_text(&device, "电脑上的").unwrap();
    let news = client.event("transfers");
    assert_eq!(text(&list(&news, "items")[0], "text"), "电脑上的");
    client.ok("transfer.finish", &format!(r#"{{"item":"{id}"}}"#));
    client.ok("transfer.text", &said("t"));

    // 设的文件夹不在了：说明原因，不换地方。
    let inbox = service.dir.path().join("inbox");
    service.shell.settings.transfer_folder = Some(inbox.clone());
    service.host().settle();
    let problem = transfers(&service).folder().unwrap_err();
    assert!(problem.text().contains("inbox"), "{}", problem.text());
    assert_eq!(offer(&mut client, "a"), "failed no_folder");
    std::fs::create_dir(&inbox).unwrap();
    assert_eq!(offer(&mut client, "b"), "waiting ");
    let mut files = phone.dial_files().unwrap();
    files.ask("transfer.put", r#"{"item":"b"}"#);
    files.send_bytes(b"hello");
    while !matches!(files.next(), Ok(alula_remote::test_support::Got::Event(..))) {}
    assert_eq!(std::fs::read(inbox.join("a.txt")).unwrap(), b"hello");

    // 退出再打开。
    service.host().quit_phone();
    service.shell.hub.phone.tried = None;
    drop((client, files));
    service.host().settle();
    phone.move_to(service.shell.hub.phone.server.as_ref().unwrap().port());
    assert_eq!(transfers(&service).records(&device).len(), 4);
    let mut client = phone.dial();
    client.hello_with_transfer();
    let page = client.ok("transfer.list", "{}");
    assert_eq!(list(&page, "items").len(), 4);

    (service.host()).phone_action(PhoneAction::Revoke(device.clone()));
    assert_eq!(client.bye(), "revoked");
    assert!(transfers(&service).records(&device).is_empty());
    assert!(inbox.join("a.txt").exists());
}

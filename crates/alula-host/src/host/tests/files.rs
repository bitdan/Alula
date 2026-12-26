//! 手机上看改动和文件，整条走一遍。

use super::*;

#[test]
fn a_phone_sees_what_a_session_changed_and_nothing_outside() {
    let mut service = Service::new(&[]);
    let work = service.dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    std::fs::write(work.join("a.txt"), "one\n").unwrap();
    std::fs::write(service.dir.path().join("secret.txt"), "x").unwrap();
    let file = service.dir.path().join("agent-chat.json");
    let dir = Json::String(work.to_string_lossy().into()).compact();
    let record = format!(
        r#"{{"version":2,"sessions":[{{"dir":{dir},"backend":"claude","session":"one","title":"one","updated":5,"unread":true}}]}}"#
    );
    std::fs::write(&file, record).unwrap();
    saved::use_file_for_test(Some(file));
    let one = (Backend::Claude, "one".to_owned());
    service.until(|s| {
        s.host().settle();
        s.shell.hub.phone.shelf.id(&one).is_some()
    });

    let (_, mut client, hello) = service.pair(Access::Operate);
    assert_eq!(hello.get("files").and_then(Json::as_bool), Some(true));
    let id = text(&list(&hello, "sessions")[0], "id").to_owned();
    let secret = service.dir.path().join("secret.txt");
    let of = |path: &str| {
        let path = Json::String(path.to_owned()).compact();
        format!(r#"{{"session":"{id}","path":{path}}}"#)
    };
    service.serve(|| {
        let changes = client.ok("changes.list", &format!(r#"{{"session":"{id}"}}"#));
        assert!(list(&changes, "files").is_empty());
        assert_eq!(client.err("changes.diff", &of("a.txt")), "not_found");
        assert_eq!(text(&client.ok("file.read", &of("a.txt")), "text"), "one\n");
        for outside in ["../secret.txt", secret.to_str().unwrap(), "//host/share/x"] {
            assert_eq!(client.err("file.read", &of(outside)), "not_found");
        }
    });
    // 只是看一眼：没有打开，未读也还在。
    assert_eq!(service.shell.hub.parked().count(), 0);
    assert!(saved::load_saved()[0].unread);
}

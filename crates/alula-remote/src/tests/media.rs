//! 对话里的图片：按编号取，只取得到列着的，不打断互传，也不堵住对话。

mod priority;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use winc_config::Json;

use super::client::{Client, Files, Got, Phone, code, text};
use super::desk::{Desk, entry, options, quick, session};
use super::replica::{items, number};
use crate::hub::lock;
use crate::*;

const ID: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
const OTHER: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// 存在内存里的图片：编号和内容。
#[derive(Debug, Default)]
struct Wall(Mutex<HashMap<String, Vec<u8>>>);

impl Gallery for Wall {
    fn open(&self, image: &str, size: MediaSize) -> Result<Shot, Missing> {
        let whole = lock(&self.0).get(image).cloned().ok_or(Missing::Gone)?;
        let bytes = match size {
            MediaSize::Thumb => whole[..whole.len().min(4)].to_vec(),
            MediaSize::Full => whole,
        };
        Ok(Shot {
            bytes: bytes.len() as u64,
            kind: "image/jpeg",
            body: Box::new(std::io::Cursor::new(bytes)),
        })
    }
}

fn here(id: &str) -> EntryImage {
    EntryImage::Here {
        id: id.to_owned(),
        width: 40,
        height: 30,
        bytes: 9,
    }
}

/// 会话 `s1` 的第一条提问带着图片 `images`。
fn desk(images: Vec<EntryImage>) -> (Desk, Arc<Wall>) {
    let wall = Arc::new(Wall::default());
    let options = Options {
        gallery: Some(wall.clone()),
        ..options()
    };
    let desk = Desk::start(options, Arc::default(), quick());
    desk.change(move |fake| {
        fake.sessions = vec![session("s1")];
        let mut asked = entry(EntryKind::User, "看图");
        asked.images = images;
        fake.talk("s1").push(asked);
    });
    (desk, wall)
}

/// 打招呼，打开 `s1`，返回 `gen` 和第一条。
fn open(client: &mut Client) -> (String, Json) {
    client.hello();
    let opened = client.ok("session.open", r#"{"session":"s1"}"#);
    let first = items(&opened, "entries")[0].clone();
    (text(&opened, "gen").to_owned(), first)
}

fn ask(chain: &str, entry: &str, image: &str, size: &str) -> String {
    format!(
        r#"{{"session":"s1","gen":"{chain}","entry":"{entry}","image":"{image}","size":"{size}"}}"#
    )
}

/// 收下刚才那个答复后面的 `len` 个字节，照约定确认。
fn body(files: &mut Files, total: &mut u64, len: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while (out.len() as u64) < len {
        let Got::Bytes(bytes) = files.next().unwrap() else {
            panic!("应该是内容");
        };
        *total += bytes.len() as u64;
        out.extend(bytes);
        files.send_have(*total);
    }
    out
}

#[test]
fn entries_list_their_images() {
    let (desk, _) = desk(vec![here(ID), EntryImage::Missing(Missing::Gone)]);
    let (_, mut client) = desk.pair(Access::Read);
    let (chain, first) = open(&mut client);
    assert_eq!(text(&first, "text"), "看图");
    let images = items(&first, "images");
    assert_eq!(text(&images[0], "image"), ID);
    assert_eq!(number(&images[0], "width"), Some(40));
    assert_eq!(text(&images[1], "why"), "gone");
    // 取全文也一样。
    let args = format!(r#"{{"session":"s1","gen":"{chain}","entry":"e0"}}"#);
    let whole = client.ok("entry.get", &args);
    assert_eq!(items(whole.get("entry").unwrap(), "images"), images);
}

#[test]
fn images_that_are_not_ready_come_with_a_later_change() {
    let (desk, _) = desk(vec![EntryImage::Coming(Some((40, 30)))]);
    let (_, mut client) = desk.pair(Access::Read);
    let (_, first) = open(&mut client);
    let coming = &items(&first, "images")[0];
    assert_eq!(number(coming, "height"), Some(30));
    assert!(coming.get("image").is_none() && coming.get("why").is_none());
    desk.change(|fake| {
        fake.talk("s1")
            .edit(0, |entry| entry.images = vec![here(ID)])
    });
    let event = client.event("entries");
    let again = &items(&event, "entries")[0];
    assert_eq!(text(&items(again, "images")[0], "image"), ID);
}

#[test]
fn a_read_only_device_fetches_what_is_listed_one_after_another() {
    let (desk, wall) = desk(vec![here(ID), here(OTHER)]);
    // 比窗口大：要边收边确认。
    let large: Vec<u8> = (0..9_000_000u32).map(|n| (n % 251) as u8).collect();
    lock(&wall.0).insert(ID.to_owned(), large.clone());
    let (me, mut client) = desk.pair(Access::Read);
    let (chain, _) = open(&mut client);
    let phone = Phone::of(desk.port, desk.key, me);
    let mut files = phone.dial_files().unwrap();
    // 一次发几个，按顺序答。
    let asks = [
        files.send("media.get", &ask(&chain, "e0", ID, "full")),
        files.send("media.get", &ask(&chain, "e0", OTHER, "full")),
        files.send("media.get", &ask(&chain, "e0", ID, "thumb")),
    ];
    let mut total = 0;
    for (n, id) in asks.iter().enumerate() {
        let Got::Reply(reply) = files.next().unwrap() else {
            panic!("应该是答复");
        };
        assert_eq!(text(&reply, "id"), *id);
        let data = reply.get("data").unwrap();
        match n {
            0 => {
                assert_eq!(text(data, "type"), "image/jpeg");
                // 正在送图时，对话照常答复。
                client.ok("ping", "{}");
                assert!(body(&mut files, &mut total, number(data, "bytes").unwrap()) == large);
            }
            1 => assert_eq!(text(data, "why"), "gone"),
            _ => assert_eq!(body(&mut files, &mut total, 4), large[..4]),
        }
    }
    // 没有列着的、别的条目、别的一串、路径：都取不到，连接还在。
    let wrong = [
        ask(&chain, "e0", "../../secret", "full"),
        ask(&chain, "e1", ID, "full"),
        ask("old", "e0", ID, "full"),
        ask(&chain, "e0", ID, "full").replace("s1", "s2"),
    ];
    for args in wrong {
        assert_eq!(code(&files.ask("media.get", &args)), "not_found", "{args}");
    }
    // 这种连接只取图。
    assert_eq!(code(&files.ask("transfer.list", "{}")), "bad_request");
    files.ask("ping", "{}");
    // 对话的连接上不送内容。
    let args = ask(&chain, "e0", ID, "thumb");
    assert_eq!(client.err("media.get", &args), "bad_request");
}

#[test]
fn image_connections_do_not_push_out_the_ones_for_files() {
    let (desk, wall) = desk(vec![here(ID)]);
    lock(&wall.0).insert(ID.to_owned(), vec![7; 9]);
    let (me, mut client) = desk.pair(Access::Read);
    let (chain, _) = open(&mut client);
    let phone = Phone::of(desk.port, desk.key, me);
    let mut transfers: Vec<Files> = (0..2).map(|_| phone.dial_files().unwrap()).collect();
    for files in &mut transfers {
        files.ask("ping", "{}");
        let args = ask(&chain, "e0", ID, "thumb");
        assert_eq!(code(&files.ask("media.get", &args)), "bad_request");
    }
    let mut pictures = Vec::new();
    for _ in 0..3 {
        let mut files = phone.dial_files().unwrap();
        let reply = files.ask("media.get", &ask(&chain, "e0", ID, "full"));
        assert_eq!(number(reply.get("data").unwrap(), "bytes"), Some(9));
        pictures.push(files);
    }
    // 第三条取图的来了，最早的一条取图的让位，互传的都还在。
    let first = &mut pictures[0];
    let bye = loop {
        match first.next().unwrap() {
            Got::Event(name, data) => break (name, data),
            _ => continue,
        }
    };
    assert_eq!(
        (bye.0.as_str(), text(&bye.1, "reason")),
        ("bye", "replaced")
    );
    for files in &mut transfers {
        files.ask("ping", "{}");
    }
    // 撤销以后，取图的连接也断开。
    desk.run(|server, _| {
        let id = server.devices()[0].id.clone();
        server.revoke(&id).unwrap();
    });
    assert!(
        phone
            .dial_files()
            .map(|mut files| files.next().is_err())
            .unwrap_or(true)
    );
}

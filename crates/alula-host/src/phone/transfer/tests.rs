//! 用假手机整条走一遍：真的服务、真的加密、真的文件，只有时间和磁盘剩余是假的。

use std::sync::atomic::{AtomicU64, Ordering};

use alula_remote::test_support::{Client, Closed, Files, Got, Phone, code, text};
use alula_remote::{Access, Courier, Options, Server};
use sha2::{Digest, Sha256};
use winc_config::Json;

use super::incoming::hex;
use super::*;
use crate::phone::store::Store;

const DAY: u64 = 24 * 60 * 60 * 1000;
/// 等不到时让测试失败的上限，正常时用不到。
const PATIENCE: Duration = Duration::from_secs(30);

/// 一台电脑，能重启。
struct Computer {
    dir: tempfile::TempDir,
    clock: Arc<AtomicU64>,
    free: Arc<AtomicU64>,
    most: u64,
    server: Option<Server>,
    transfers: Transfers,
}

impl Computer {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(AtomicU64::new(1_798_000_000_000));
        let free = Arc::new(AtomicU64::new(u64::MAX));
        let mut computer = Self {
            transfers: Transfers::new(dir.path().to_path_buf(), None),
            dir,
            clock,
            free,
            most: TRANSFER_BYTES,
            server: None,
        };
        computer.start();
        computer
    }

    fn start(&mut self) {
        let store = Store::at(self.dir.path().join("state"));
        let (clock, free) = (Arc::clone(&self.clock), Arc::clone(&self.free));
        let world = World {
            clock: Box::new(move || clock.load(Ordering::SeqCst)),
            free: Box::new(move |_| Ok(free.load(Ordering::SeqCst))),
            most: self.most,
        };
        let downloads = Some(self.dir.path().join("Downloads"));
        self.transfers = Transfers::in_world(store.transfers(), downloads, world);
        let options = Options {
            port: 0,
            loopback: true,
            name: "PC".to_owned(),
            version: "0".to_owned(),
            too_large_text: String::new(),
            courier: Some(Arc::new(self.transfers.clone()) as Arc<dyn Courier>),
            gallery: None,
        };
        self.server = Some(Server::start(options, Arc::new(store), || {}).unwrap());
    }

    fn restart(&mut self, phone: &mut Handset) {
        self.server = None;
        self.start();
        phone.phone.move_to(self.server().port());
    }

    fn server(&self) -> &Server {
        self.server.as_ref().unwrap()
    }

    fn pair(&self, access: Access) -> Handset {
        let link = self.server().begin_pairing(&[], access).unwrap();
        let (phone, client, _) = Phone::pair(self.server().port(), link.as_str());
        client.drop_line();
        let id = self.server().devices().last().unwrap().id.clone();
        Handset { phone, id }
    }

    /// 收到的文件，名字和内容，不含没收完的。
    fn received(&self) -> Vec<(String, Vec<u8>)> {
        files(&self.inbox())
    }

    fn inbox(&self) -> PathBuf {
        self.dir.path().join("Downloads").join("Alula")
    }

    /// 没收完的文件有几个。
    fn partial(&self) -> usize {
        files(&self.inbox().join(name::PENDING)).len()
    }

    /// 电脑上的一个文件，用来发。
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn send_file(&self, phone: &Handset, path: &Path) -> String {
        let sent = self.transfers.send_files(&phone.id, &[path.to_path_buf()]);
        sent[0].clone().unwrap()
    }

    fn record(&self, phone: &Handset, id: &str) -> Record {
        let records = self.transfers.records(&phone.id);
        records.into_iter().find(|r| r.id == id).expect("有这一条")
    }

    fn until(&self, what: &str, ready: impl Fn() -> bool) {
        let since = Instant::now();
        while !ready() {
            assert!(since.elapsed() < PATIENCE, "没有等到：{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn until_leg(&self, phone: &Handset, id: &str, leg: Leg) {
        self.until(leg.name(), || self.record(phone, id).leg == leg);
    }

    fn pass(&self, millis: u64) {
        self.clock.fetch_add(millis, Ordering::SeqCst);
    }
}

fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found: Vec<_> = (std::fs::read_dir(dir).into_iter().flatten().flatten())
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| {
            let name = entry.file_name().to_str().unwrap().to_owned();
            (name, std::fs::read(entry.path()).unwrap())
        })
        .collect();
    found.sort();
    found
}

struct Handset {
    phone: Phone,
    /// 电脑给的编号。
    id: String,
}

impl Handset {
    fn online(&self) -> Client {
        let mut client = self.phone.dial();
        client.hello_with_transfer();
        client
    }

    fn files(&self) -> Files {
        self.phone.dial_files().expect("电脑支持互传")
    }
}

fn sha(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn quoted(text: &str) -> String {
    Json::String(text.to_owned()).compact()
}

/// `transfer.offer` 的参数。
fn offer(item: &str, name: &str, bytes: &[u8]) -> String {
    let (name, size, sha) = (quoted(name), bytes.len(), sha(bytes));
    format!(
        r#"{{"item":"{item}","to":{{"kind":"computer"}},"name":{name},"size":{size},"sha256":"{sha}"}}"#
    )
}

fn item(id: &str) -> String {
    format!(r#"{{"item":"{id}"}}"#)
}

fn number(json: &Json, key: &str) -> u64 {
    json.get(key).and_then(Json::as_number).unwrap() as u64
}

/// 答复或事件里那一条的状态，失败时带着原因。
fn state(item: &Json) -> String {
    match text(item, "why") {
        "" => text(item, "state").to_owned(),
        why => format!("{}:{why}", text(item, "state")),
    }
}

/// 请求的答复里那一条的状态。
fn done(client: &mut Client, op: &str, args: &str) -> String {
    state(client.ok(op, args).get("item").unwrap())
}

/// 问电脑收到哪里了。
fn start_put(files: &mut Files, id: &str) -> u64 {
    let reply = files.ask("transfer.put", &item(id));
    number(
        reply.get("data").unwrap_or_else(|| panic!("{reply:?}")),
        "have",
    )
}

/// 等这条连接上的结果，返回状态和最后一次说的「有了多少」。
fn result(files: &mut Files) -> (String, u64) {
    let mut have = 0;
    loop {
        match files.next().expect("没有断开") {
            Got::Have(now) => have = now,
            Got::Event(name, data) if name == "transfers" => {
                return (
                    state(&data.get("items").unwrap().as_array().unwrap()[0]),
                    have,
                );
            }
            _ => {}
        }
    }
}

/// 从头发完一个文件，返回结果。
fn put(files: &mut Files, id: &str, bytes: &[u8]) -> String {
    let have = start_put(files, id) as usize;
    files.send_bytes(&bytes[have..]);
    result(files).0
}

/// 把发给手机的文件从第 `at` 个字节收到 `end`。
fn get(files: &mut Files, id: &str, at: usize, end: usize) -> Vec<u8> {
    let args = format!(r#"{{"item":"{id}","at":{at}}}"#);
    let reply = files.ask("transfer.get", &args);
    assert_eq!(reply.get("ok"), Some(&Json::Bool(true)), "{reply:?}");
    let mut got = Vec::new();
    while at + got.len() < end {
        match files.next().expect("没有断开") {
            Got::Bytes(bytes) => {
                got.extend(bytes);
                files.send_have((at + got.len()) as u64);
            }
            other => panic!("没想到：{other:?}"),
        }
    }
    got
}

/// 等到编号是 `id` 的那一条变成 `wanted`。
fn told(client: &mut Client, id: &str, wanted: &str) -> Json {
    loop {
        let data = client.event("transfers");
        let items = data.get("items").unwrap().as_array().unwrap();
        let found = items
            .iter()
            .find(|i| text(i, "item") == id && state(i) == wanted);
        if let Some(found) = found {
            return found.clone();
        }
    }
}

/// 不重复的内容，接错了位置看得出来。
fn content(len: usize) -> Vec<u8> {
    let mut n = 1_u32;
    let mut next = || {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 24) as u8
    };
    (0..len).map(|_| next()).collect()
}

#[test]
fn a_phone_sends_files_and_the_computer_keeps_them_whole() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Read);
    let mut client = phone.online();
    let mut files = phone.files();
    // 一条连接接着传几个，空的也行；只能看的设备也能传。
    let big = content(3_000_000);
    for (id, name, bytes) in [
        ("a", "照片.jpg", &big[..]),
        ("b", "empty.txt", b""),
        ("c", "照片.jpg", b"another"),
    ] {
        assert_eq!(
            done(&mut client, "transfer.offer", &offer(id, name, bytes)),
            "waiting"
        );
        assert_eq!(put(&mut files, id, bytes), "done");
        told(&mut client, id, "done");
    }
    let received = computer.received();
    assert_eq!(
        received,
        [
            ("empty.txt".to_owned(), Vec::new()),
            ("照片 (1).jpg".to_owned(), b"another".to_vec()),
            ("照片.jpg".to_owned(), big.clone()),
        ]
    );
    assert_eq!(computer.partial(), 0);
    let kept = computer.record(&phone, "c");
    assert_eq!(kept.path.unwrap().file_name().unwrap(), "照片 (1).jpg");

    // 没收到答复，再问一次：还是那一个，不会收两遍。
    let again = offer("a", "照片.jpg", &big);
    assert_eq!(done(&mut client, "transfer.offer", &again), "done");
    let reply = files.ask("transfer.put", &item("a"));
    assert_eq!(code(&reply), "already_handled");
    // 编号用在别的东西上不行。
    let other = offer("a", "照片.jpg", b"x");
    assert_eq!(client.err("transfer.offer", &other), "bad_request");
    assert_eq!(computer.received().len(), 3);
}

#[test]
fn the_computer_sends_a_file_without_copying_it() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Read);
    let bytes = content(20_000_000);
    let path = computer.file("report.bin", &bytes);
    let id = computer.send_file(&phone, &path);
    // 连上以后自己知道。
    let mut client = phone.online();
    let waiting = told(&mut client, &id, "waiting");
    assert_eq!(text(&waiting, "name"), "report.bin");
    assert_eq!(text(&waiting, "sha256"), sha(&bytes));
    assert_eq!(text(waiting.get("from").unwrap(), "kind"), "computer");
    assert_eq!(text(waiting.get("to").unwrap(), "kind"), "me");
    let mut files = phone.files();
    let got = get(&mut files, &id, 0, bytes.len());
    assert!(got == bytes);
    // 手机说收好了才算。
    assert_eq!(computer.record(&phone, &id).leg, Leg::Moving);
    let reply = files.ask("transfer.finish", &item(&id));
    assert_eq!(
        state(reply.get("data").unwrap().get("item").unwrap()),
        "done"
    );
    told(&mut client, &id, "done");
    assert!(path.exists() && computer.partial() == 0);
    // 再说一次、改口说没收成，都不变。
    let late = format!(r#"{{"item":"{id}","why":"mismatch"}}"#);
    assert_eq!(done(&mut client, "transfer.finish", &late), "done");
}

#[test]
fn sequence_survives_clock_changes_updates_and_restart() {
    let mut computer = Computer::new();
    let mut phone = computer.pair(Access::Read);
    computer.pass(123);
    let first = computer.transfers.send_text(&phone.id, "一").unwrap();
    let mut client = phone.online();
    let event = told(&mut client, &first, "waiting");
    assert_eq!(number(&event, "seq"), 1);
    assert_eq!(number(&event, "at"), 1_798_000_000_123);

    let args = r#"{"item":"t","to":{"kind":"computer"},"text":"二"}"#;
    let ack = client.ok("transfer.text", args);
    let second = ack.get("item").unwrap();
    assert_eq!(number(second, "seq"), 2);
    assert_eq!(number(second, "at"), number(&event, "at"));
    computer.clock.fetch_sub(DAY, Ordering::SeqCst);
    let finished = client.ok("transfer.finish", &item(&first));
    assert_eq!(number(finished.get("item").unwrap(), "seq"), 1);

    computer.restart(&mut phone);
    let mut client = phone.online();
    assert_eq!(client.ok("transfer.text", args), ack);
    let third = computer.transfers.send_text(&phone.id, "三").unwrap();
    let newest = told(&mut client, &third, "waiting");
    assert_eq!(number(&newest, "at"), number(second, "at") - DAY);
    let list = client.ok("transfer.list", "{}");
    let items = list.get("items").unwrap().as_array().unwrap();
    let seq: Vec<_> = items.iter().map(|i| number(i, "seq")).collect();
    assert_eq!(seq, [3, 2, 1]);
}

#[test]
fn legacy_records_keep_insertion_order_and_sequence_gaps() {
    let old = r#"{"items":[
        {"id":"b","at":200,"touched":200,"state":"done","text":"b"},
        {"id":"a","at":100,"touched":100,"state":"done","text":"a"},
        {"id":"c","at":100,"touched":100,"state":"done","text":"c","seq":7}
    ]}"#;
    let records = record::read(old).unwrap();
    let restored = record::read(&record::write(&records)).unwrap();
    let order: Vec<_> = restored.iter().map(|r| (r.id.as_str(), r.seq)).collect();
    assert_eq!(order, [("b", 1), ("a", 2), ("c", 7)]);
}

#[test]
fn text_goes_both_ways() {
    let mut computer = Computer::new();
    let mut phone = computer.pair(Access::Read);
    let said = "第一行\n\"引号\" 😀";
    let id = computer.transfers.send_text(&phone.id, said).unwrap();
    let mut client = phone.online();
    assert_eq!(text(&told(&mut client, &id, "waiting"), "text"), said);
    assert_eq!(done(&mut client, "transfer.finish", &item(&id)), "done");

    let to = r#""to":{"kind":"computer"}"#;
    let args = format!(r#"{{"item":"t",{to},"replyTo":"{id}","text":"手机上的"}}"#);
    assert_eq!(done(&mut client, "transfer.text", &args), "done");
    assert_eq!(done(&mut client, "transfer.text", &args), "done");
    let empty = format!(r#"{{"item":"e",{to},"text":" "}}"#);
    assert_eq!(client.err("transfer.text", &empty), "bad_request");
    let long = "x".repeat(TRANSFER_TEXT + 1);
    let long = format!(r#"{{"item":"l",{to},"text":"{long}"}}"#);
    assert_eq!(client.err("transfer.text", &long), "bad_request");
    let send = |text: &str| computer.transfers.send_text(&phone.id, text);
    assert_eq!(send(" \n"), Err(Unsent::Empty));
    let long = "x".repeat(TRANSFER_TEXT + 1);
    assert_eq!(send(&long), Err(Unsent::TooLarge));

    // 重启以后记录还在，新的在前。
    computer.restart(&mut phone);
    let mut client = phone.online();
    let list = client.ok("transfer.list", "{}");
    assert_eq!(
        text(
            &list.get("items").unwrap().as_array().unwrap()[0],
            "replyTo"
        ),
        id
    );
    let texts: Vec<&str> = (list.get("items").unwrap().as_array().unwrap().iter())
        .map(|i| text(i, "text"))
        .collect();
    assert_eq!(texts, ["手机上的", said]);
    // 重启以后重发的也不会收两遍。
    assert_eq!(done(&mut client, "transfer.text", &args), "done");
    let changed = format!(r#"{{"item":"t",{to},"text":"另一条"}}"#);
    assert_eq!(client.err("transfer.text", &changed), "bad_request");
    assert_eq!(
        client.err("transfer.offer", &offer("t", "other.txt", b"file")),
        "bad_request"
    );
    assert_eq!(computer.transfers.records(&phone.id).len(), 2);
}

#[test]
fn an_upload_goes_on_after_a_break_and_after_a_restart() {
    let mut computer = Computer::new();
    let mut phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let bytes = content(4_000_000);
    client.ok("transfer.offer", &offer("a", "a.bin", &bytes));
    let mut files = phone.files();
    assert_eq!(start_put(&mut files, "a"), 0);
    files.send_bytes(&bytes[..1_500_000]);
    while !matches!(files.next(), Ok(Got::Have(have)) if have >= 1_000_000) {}
    files.drop_line();
    computer.until_leg(&phone, "a", Leg::Waiting);
    let first = computer.record(&phone, "a").have;
    assert!(first >= 1_000_000);

    let mut files = phone.files();
    let have = start_put(&mut files, "a") as usize;
    assert_eq!(have as u64, first);
    files.send_bytes(&bytes[have..2_500_000]);
    while !matches!(files.next(), Ok(Got::Have(have)) if have >= 2_000_000) {}

    // 传着的时候退出。改了文件夹，正在传的还放在原来的地方。
    computer.restart(&mut phone);
    let other = computer.dir.path().join("other");
    std::fs::create_dir(&other).unwrap();
    computer.transfers.set_folder(Some(other.clone()));
    let mut client = phone.online();
    let left = told(&mut client, "a", "waiting");
    assert!(number(&left, "have") >= 2_000_000);
    let mut files = phone.files();
    assert_eq!(put(&mut files, "a", &bytes), "done");
    assert_eq!(computer.received(), [("a.bin".to_owned(), bytes)]);
    client.ok("transfer.offer", &offer("b", "b.txt", b"b"));
    assert_eq!(put(&mut files, "b", b"b"), "done");
    assert_eq!(
        super::tests::files(&other),
        [("b.txt".to_owned(), b"b".to_vec())]
    );
}

#[test]
fn a_download_goes_on_after_a_break_and_after_a_restart() {
    let mut computer = Computer::new();
    let mut phone = computer.pair(Access::Operate);
    let bytes = content(3_000_000);
    let path = computer.file("b.bin", &bytes);
    let id = computer.send_file(&phone, &path);
    let mut client = phone.online();
    told(&mut client, &id, "waiting");
    let mut files = phone.files();
    let mut got = get(&mut files, &id, 0, 1_000_000);
    files.drop_line();
    computer.until_leg(&phone, &id, Leg::Waiting);

    let mut files = phone.files();
    let from = got.len();
    got.extend(get(&mut files, &id, from, 2_000_000));
    computer.restart(&mut phone);
    let mut client = phone.online();
    told(&mut client, &id, "waiting");
    let mut files = phone.files();
    let from = got.len();
    got.extend(get(&mut files, &id, from, bytes.len()));
    assert!(got == bytes);
    // 全收到了，说收好以前又断了：从末尾要也行。
    files.drop_line();
    assert!(get(&mut phone.files(), &id, bytes.len(), bytes.len()).is_empty());
    assert_eq!(done(&mut client, "transfer.finish", &item(&id)), "done");
}

#[test]
fn a_new_connection_takes_over_a_stale_one() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let bytes = content(2_000_000);
    client.ok("transfer.offer", &offer("a", "a.bin", &bytes));
    let mut old = phone.files();
    start_put(&mut old, "a");
    old.send_bytes(&bytes[..1_000_000]);
    while !matches!(old.next(), Ok(Got::Have(_))) {}
    // 旧的没有断开，新的接着传；旧的再写也不算。
    let mut new = phone.files();
    let have = start_put(&mut new, "a") as usize;
    old.send_bytes(&[0; 1000]);
    assert_eq!(result(&mut old).0, "moving");
    new.send_bytes(&bytes[have..]);
    assert_eq!(result(&mut new).0, "done");
    assert_eq!(computer.received(), [("a.bin".to_owned(), bytes)]);
    // 每台设备两条，再来一条时最早的让位。
    let mut third = phone.files();
    third.ask("ping", "{}");
    loop {
        match old.next() {
            Ok(Got::Event(name, data)) if name == "bye" => {
                assert_eq!(text(&data, "reason"), "replaced");
            }
            Ok(_) => {}
            Err(Closed) => break,
        }
    }
    new.ask("ping", "{}");
}

#[test]
fn what_does_not_match_is_thrown_away() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let mut files = phone.files();
    client.ok("transfer.offer", &offer("a", "a.txt", b"hello"));
    assert_eq!(put(&mut files, "a", b"jello"), "failed:mismatch");
    // 比说好的长。
    client.ok("transfer.offer", &offer("b", "b.txt", b"hello"));
    assert_eq!(put(&mut files, "b", b"hello world"), "failed:mismatch");
    // 以后还在路上的内容不会写到下一个文件里。
    client.ok("transfer.offer", &offer("c", "c.txt", b"hello"));
    files.send_bytes(b"late");
    assert_eq!(put(&mut files, "c", b"hello"), "done");
    assert_eq!(
        computer.received(),
        [("c.txt".to_owned(), b"hello".to_vec())]
    );
    assert_eq!(computer.partial(), 0);

    // 手机说收到的对不上：原文件没变就是路上的问题，变了就是变了。
    let path = computer.file("d.txt", b"hello");
    let (one, two) = (
        computer.send_file(&phone, &path),
        computer.send_file(&phone, &path),
    );
    let wrong = |id: &str| format!(r#"{{"item":"{id}","why":"mismatch"}}"#);
    told(&mut client, &one, "waiting");
    computer.until("算完", || !computer.record(&phone, &two).preparing);
    let finish = "transfer.finish";
    assert_eq!(done(&mut client, finish, &wrong(&one)), "failed:mismatch");
    std::fs::write(&path, "changed").unwrap();
    assert_eq!(done(&mut client, finish, &wrong(&two)), "failed:changed");
}

#[test]
fn either_side_can_cancel() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let mut files = phone.files();
    let bytes = content(2_000_000);
    // 手机发的，手机取消、电脑取消。
    for id in ["a", "b"] {
        client.ok("transfer.offer", &offer(id, "a.bin", &bytes));
        start_put(&mut files, id);
        files.send_bytes(&bytes[..1_000_000]);
        while !matches!(files.next(), Ok(Got::Have(_))) {}
        if id == "a" {
            assert_eq!(done(&mut client, "transfer.cancel", &item(id)), "cancelled");
        } else {
            assert!(computer.transfers.cancel_item(&phone.id, id));
        }
        assert_eq!(result(&mut files).0, "cancelled");
        told(&mut client, id, "cancelled");
        computer.until("删掉", || computer.partial() == 0);
        files.send_bytes(&bytes[1_000_000..]);
    }
    // 电脑发的，送到一半取消。
    let path = computer.file("big.bin", &content(30_000_000));
    let id = computer.send_file(&phone, &path);
    told(&mut client, &id, "waiting");
    get(&mut files, &id, 0, 1_000_000);
    assert!(computer.transfers.cancel_item(&phone.id, &id));
    assert_eq!(result(&mut files).0, "cancelled");
    let args = format!(r#"{{"item":"{id}","at":0}}"#);
    let reply = files.ask("transfer.get", &args);
    assert_eq!(code(&reply), "already_handled");
    // 结束了的不能再取消。
    assert!(!computer.transfers.cancel_item(&phone.id, &id));
    assert_eq!(
        done(&mut client, "transfer.finish", &item(&id)),
        "cancelled"
    );
    assert_eq!(client.err("transfer.cancel", &item("none")), "not_found");
    assert_eq!(computer.received(), []);
    assert!(path.exists());
}

#[test]
fn names_from_a_phone_stay_inside_the_folder() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let mut files = phone.files();
    let names = [
        "../../escape.txt",
        r"..\..\escape.txt",
        r"C:\Windows\escape.txt",
        r"\\server\share\escape.txt",
        "NUL",
        "a.txt:hidden",
        "gpj.\u{202e}exe",
        ".pending",
        "a\nb.txt",
    ];
    for (n, name) in names.iter().enumerate() {
        let id = n.to_string();
        client.ok("transfer.offer", &offer(&id, name, b"x"));
        assert_eq!(put(&mut files, &id, b"x"), "done", "{name:?}");
    }
    let received: Vec<String> = computer.received().into_iter().map(|f| f.0).collect();
    let mut wanted = [
        "_.pending",
        "_NUL",
        "a.txt_hidden",
        "ab.txt",
        "escape (1).txt",
        "escape (2).txt",
        "escape (3).txt",
        "escape.txt",
        "gpj.exe",
    ];
    wanted.sort_unstable();
    assert_eq!(received, wanted);
    // 外面只有电脑自己的东西。
    let outside: Vec<_> = files_and_folders(computer.dir.path());
    assert_eq!(outside, ["Downloads", "state"]);
    assert_eq!(
        files_and_folders(&computer.dir.path().join("Downloads")),
        ["Alula"]
    );
}

fn files_and_folders(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = (std::fs::read_dir(dir).unwrap())
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// 建一个指到 `to` 的目录链接；Windows 上是不用管理员权限的目录联接。
fn link_folder(at: &Path, to: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    {
        let done = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([at, to])
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    }
}

#[test]
fn links_do_not_lead_a_file_outside() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let mut files = phone.files();
    let outside = computer.dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::create_dir_all(computer.inbox()).unwrap();
    // 没收完的文件的目录是个链接。
    let pending = computer.inbox().join(name::PENDING);
    link_folder(&pending, &outside);
    let refused = done(&mut client, "transfer.offer", &offer("a", "a.txt", b"x"));
    assert_eq!(refused, "failed:no_folder");
    std::fs::remove_dir(&pending)
        .or_else(|_| std::fs::remove_file(&pending))
        .unwrap();

    // 同名的位置上是个链接：不经过它，另起名字。
    link_folder(&computer.inbox().join("b.txt"), &outside);
    client.ok("transfer.offer", &offer("b", "b.txt", b"x"));
    assert_eq!(put(&mut files, "b", b"x"), "done");
    assert_eq!(
        computer.received(),
        [("b (1).txt".to_owned(), b"x".to_vec())]
    );

    // 收到一半，整个文件夹被换成了链接。
    client.ok("transfer.offer", &offer("c", "c.txt", b"hello"));
    let moved = computer.dir.path().join("moved");
    std::fs::rename(computer.inbox(), &moved).unwrap();
    link_folder(&computer.inbox(), &outside);
    let reply = files.ask("transfer.put", &item("c"));
    assert_eq!(code(&reply), "failed");
    told(&mut client, "c", "failed:no_folder");
    assert_eq!(files_and_folders(&outside), Vec::<String>::new());
}

#[test]
fn too_large_no_space_and_no_folder_say_so() {
    let mut computer = Computer::new();
    computer.most = 1000;
    let mut phone = computer.pair(Access::Operate);
    computer.restart(&mut phone);
    let mut client = phone.online();
    let mut ask =
        |id: &str, bytes: &[u8]| done(&mut client, "transfer.offer", &offer(id, "a.bin", bytes));
    assert_eq!(ask("a", &[0; 1001]), "failed:too_large");
    // 答应过别的文件的也算上。
    computer.free.store(RESERVE + 1500, Ordering::SeqCst);
    assert_eq!(ask("b", &[0; 1000]), "waiting");
    assert_eq!(ask("c", &[0; 501]), "failed:no_space");
    assert_eq!(ask("d", &[0; 500]), "waiting");
    computer.free.store(u64::MAX, Ordering::SeqCst);

    // 设的文件夹不在了：说明，不换地方，也不替用户建。
    let gone = computer.dir.path().join("gone");
    computer.transfers.set_folder(Some(gone.clone()));
    assert_eq!(
        computer.transfers.folder(),
        Err(FolderProblem::Missing(gone.clone()))
    );
    assert_eq!(ask("e", b"x"), "failed:no_folder");
    assert!(!gone.exists());
    // 默认的位置上是个文件。
    computer.transfers.set_folder(None);
    std::fs::remove_dir_all(computer.inbox()).unwrap();
    std::fs::write(computer.inbox(), "").unwrap();
    assert_eq!(ask("f", b"x"), "failed:no_folder");
    assert_eq!(computer.received(), []);
    // 收不了的也在记录里。
    let failed = (computer.transfers.records(&phone.id).into_iter())
        .filter(|r| matches!(r.leg, Leg::Failed(_)))
        .count();
    assert_eq!(failed, 4);

    let big = computer.file("big", &[0; 1001]);
    let folder = computer.dir.path().to_path_buf();
    let sent = computer.transfers.send_files(&phone.id, &[big, folder]);
    assert_eq!(sent, [Err(Unsent::TooLarge), Err(Unsent::NotFile)]);
}

#[test]
fn nothing_waits_longer_than_a_week() {
    let mut computer = Computer::new();
    let mut phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let bytes = content(2_000_000);
    client.ok("transfer.offer", &offer("a", "a.bin", &bytes));
    let mut files = phone.files();
    start_put(&mut files, "a");
    files.send_bytes(&bytes[..1_000_000]);
    while !matches!(files.next(), Ok(Got::Have(_))) {}
    files.drop_line();
    client.drop_line();
    computer.until_leg(&phone, "a", Leg::Waiting);
    computer.pass(DAY);
    let sent = computer.transfers.send_text(&phone.id, "在吗").unwrap();
    let path = computer.file("b", b"b");
    let file = computer.send_file(&phone, &path);
    // 没算完就到期的，手机看不到。
    computer.until("算完", || !computer.record(&phone, &file).preparing);
    computer.pass(6 * DAY - 1);
    computer.transfers.sweep();
    assert_eq!(computer.transfers.unfinished(&phone.id), 3);
    computer.pass(1);
    computer.transfers.sweep();
    assert_eq!(computer.record(&phone, "a").leg, Leg::Expired);
    assert_eq!(computer.record(&phone, &sent).leg, Leg::Waiting);
    assert_eq!(computer.partial(), 0);
    // 电脑关着的时候到期的，启动时就不等了。
    computer.server = None;
    computer.pass(DAY);
    computer.restart(&mut phone);
    for id in [&sent, &file] {
        assert_eq!(computer.record(&phone, id).leg, Leg::Expired);
    }
    // 打招呼时只说还没结束的，结束了的在记录里。
    let mut client = phone.online();
    let list = client.ok("transfer.list", "{}");
    let items = list.get("items").unwrap().as_array().unwrap();
    assert!(items.len() == 3 && items.iter().all(|i| state(i) == "expired"));
    assert!(client.events.is_empty());
    assert!(path.exists());
}

#[test]
fn a_revoked_device_leaves_nothing_behind() {
    let mut computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut other = computer.pair(Access::Operate);
    let mut client = phone.online();
    let bytes = content(2_000_000);
    client.ok("transfer.offer", &offer("a", "a.bin", &bytes));
    client.ok("transfer.offer", &offer("b", "b.txt", b"kept"));
    let mut files = phone.files();
    assert_eq!(put(&mut files, "b", b"kept"), "done");
    start_put(&mut files, "a");
    files.send_bytes(&bytes[..1_000_000]);
    while !matches!(files.next(), Ok(Got::Have(_))) {}
    computer.transfers.send_text(&phone.id, "x").unwrap();
    computer.transfers.send_text(&other.id, "y").unwrap();

    computer.server().revoke(&phone.id).unwrap();
    assert_eq!(client.bye(), "revoked");
    while files.next().is_ok() {}
    computer.until("删掉", || computer.partial() == 0);
    assert!(computer.transfers.records(&phone.id).is_empty());
    assert_eq!(computer.transfers.records(&other.id).len(), 1);
    // 收好的留着。
    assert_eq!(
        computer.received(),
        [("b.txt".to_owned(), b"kept".to_vec())]
    );
    let mut stranger = phone.files();
    assert_eq!(
        code(&stranger.ask("transfer.put", &item("a"))),
        "not_paired"
    );
    assert_eq!(stranger.next(), Err(Closed));
    let state = computer.dir.path().join("state").join("transfers-v2");
    assert_eq!(files_and_folders(&state), [format!("{}.json", other.id)]);
    // 撤销到一半退出的，下次启动时清掉。
    std::fs::write(state.join(format!("{}.json", phone.id)), "{}").unwrap();
    let stray = computer
        .inbox()
        .join(name::PENDING)
        .join(format!("{}.part", "a".repeat(32)));
    std::fs::write(&stray, "x").unwrap();
    let new = stray.with_file_name(format!("{}.part", "b".repeat(32)));
    std::fs::write(&new, "x").unwrap();
    let old = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
    let file = std::fs::File::options().write(true).open(&stray).unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    computer.restart(&mut other);
    assert_eq!(files_and_folders(&state), [format!("{}.json", other.id)]);
    computer.until("清掉", || !stray.exists());
    assert!(new.exists(), "刚建的可能正要用");
}

#[test]
fn transfer_events_require_opt_in_and_are_scoped_to_the_device() {
    let computer = Computer::new();
    let device = computer.pair(Access::FullAuto);
    let other = computer.pair(Access::FullAuto);
    let path = computer.file("secret.txt", b"secret");
    let secret = computer.send_file(&other, &path);
    computer.until("算完", || !computer.record(&other, &secret).preparing);
    let mut client = device.phone.dial();
    let hello = client.hello();
    let limits = hello.get("transfer").expect("说明支持互传");
    assert_eq!(number(limits, "bytes"), TRANSFER_BYTES);
    computer
        .transfers
        .send_text(&device.id, "未启用互传")
        .unwrap();
    client.ok("ping", "{}");
    computer.until("记下", || {
        computer.transfers.is_able(&device.id).is_some()
    });
    assert_eq!(computer.transfers.is_able(&device.id), Some(false));
    client.ok("ping", "{}");
    assert!(client.events.is_empty(), "未声明互传能力时不发事件");
    // 声明互传能力后补发。
    let mut client = device.online();
    let news = client.event("transfers");
    assert_eq!(news.get("items").unwrap().as_array().unwrap().len(), 1);
    assert_eq!(computer.transfers.is_able(&device.id), Some(true));

    // 发给别人的，看不到也拿不到；也不能靠它读别的文件。
    let mut files = device.files();
    for (id, wanted) in [
        (&*secret, "not_found"),
        (path.to_str().unwrap(), "not_found"),
    ] {
        let args = format!(r#"{{"item":{},"at":0}}"#, quoted(id));
        assert_eq!(code(&files.ask("transfer.get", &args)), wanted);
    }
    assert_eq!(client.err("transfer.cancel", &item(&secret)), "not_found");
    let list = client.ok("transfer.list", "{}");
    assert_eq!(list.get("items").unwrap().as_array().unwrap().len(), 1);

    // 还不能发给另一台设备；文件的内容不能走对话的连接，别的事也不能走文件的连接。
    let to = format!(r#"{{"kind":"device","device":"{}"}}"#, other.id);
    let args = format!(r#"{{"item":"t","to":{to},"text":"x"}}"#);
    assert_eq!(client.err("transfer.text", &args), "not_possible");
    assert_eq!(client.err("transfer.put", &item("x")), "bad_request");
    let hello = files.ask("hello", r#"{"protocol":3}"#);
    assert_eq!(code(&hello), "bad_request");
}

#[test]
fn a_source_that_changed_is_not_sent() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let bytes = content(30_000_000);
    let (gone, grown, kept) = (
        computer.file("gone", b"1"),
        computer.file("grown", b"1"),
        computer.file("kept", &bytes),
    );
    let ids = [&gone, &grown, &kept].map(|path| computer.send_file(&phone, path));
    for id in &ids {
        computer.until("算完", || !computer.record(&phone, id).preparing);
    }
    std::fs::remove_file(&gone).unwrap();
    std::fs::write(&grown, "12").unwrap();
    let mut client = phone.online();
    told(&mut client, &ids[2], "waiting");
    for id in &ids[..2] {
        computer.until_leg(&phone, id, Leg::Failed(Lost::Changed));
    }
    // 送的时候变了。
    let mut files = phone.files();
    get(&mut files, &ids[2], 0, 100_000);
    std::fs::write(&kept, "short").unwrap();
    files.send_have(100_000);
    let mut have = 100_000;
    let end = loop {
        match files.next().unwrap() {
            Got::Bytes(more) => {
                have += more.len() as u64;
                files.send_have(have);
            }
            Got::Event(_, data) => break data,
            other => panic!("没想到：{other:?}"),
        }
    };
    let end = &end.get("items").unwrap().as_array().unwrap()[0];
    assert_eq!(state(end), "failed:changed");
}

#[test]
fn a_finished_file_is_not_received_twice_after_a_crash() {
    let mut computer = Computer::new();
    let mut phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    client.ok("transfer.offer", &offer("a", "a.txt", b"hello"));
    // 改好了名、还没记下就断电：磁盘上是这个样子。
    let record = computer.record(&phone, "a");
    let to = computer.inbox().join("a.txt");
    let part = computer.inbox().join(name::PENDING).join(&record.part);
    std::fs::rename(&part, &to).unwrap();
    std::fs::write(&to, "hello").unwrap();
    computer
        .transfers
        .book()
        .find_mut(&phone.id, "a")
        .unwrap()
        .path = Some(to);
    computer.transfers.save(&phone.id).unwrap();
    computer.restart(&mut phone);
    let mut client = phone.online();
    let again = offer("a", "a.txt", b"hello");
    assert_eq!(done(&mut client, "transfer.offer", &again), "done");
    assert_eq!(computer.received().len(), 1);

    // 记录坏了：放到一边，手机照样能连、能传。
    let file = computer.transfers.file_of(&phone.id).unwrap();
    std::fs::write(&file, "{").unwrap();
    computer.restart(&mut phone);
    assert!(computer.transfers.records(&phone.id).is_empty());
    assert!(file.with_extension("damaged").exists());
    let mut client = phone.online();
    client.ok("transfer.offer", &offer("b", "b.txt", b"b"));
    assert_eq!(put(&mut phone.files(), "b", b"b"), "done");
}

#[test]
fn records_come_in_pages_and_old_ones_go() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let kept = computer.transfers.send_text(&phone.id, "还没送到").unwrap();
    {
        let mut book = computer.transfers.book();
        for n in 0..RECORDS + 10 {
            let mut record = Record::new(n.to_string(), true, 1, Goods::Text(n.to_string()));
            record.leg = Leg::Done;
            book.add(&phone.id, record).unwrap();
        }
        let shelf = &book.shelves[&phone.id];
        assert_eq!((shelf.len(), &*shelf[0].id), (RECORDS, &*kept));
        // 文字太多时也一样。
        let big = Goods::Text("x".repeat(TEXTS - 100));
        let mut record = Record::new("big".to_owned(), true, 1, big);
        record.leg = Leg::Done;
        book.add("someone", record.clone()).unwrap();
        record.id = "big2".to_owned();
        book.add("someone", record).unwrap();
        assert_eq!(book.shelves["someone"].len(), 1);
    }
    let (mut seen, mut before) = (Vec::new(), String::new());
    let mut previous = u64::MAX;
    loop {
        let page = client.ok("transfer.list", &format!("{{{before}}}"));
        for one in page.get("items").unwrap().as_array().unwrap() {
            let seq = number(one, "seq");
            assert!(seq < previous);
            previous = seq;
            seen.push(text(one, "item").to_owned());
        }
        if page.get("more") == Some(&Json::Bool(false)) {
            break;
        }
        before = format!(
            r#""peer":{{"kind":"computer"}},"before":"{}""#,
            seen.last().unwrap()
        );
    }
    assert_eq!(seen.len(), RECORDS);
    assert_eq!(previous, 1);
    assert_eq!(
        (&*seen[0], seen.last()),
        (&*(RECORDS + 9).to_string(), Some(&kept))
    );
    assert_eq!(
        client.err("transfer.list", r#"{"before":"none"}"#),
        "not_found"
    );

    // 等着的太多时先不收新的。
    for n in 1..PENDING {
        let goods = Goods::Text(String::new());
        let record = Record::new(format!("w{n}"), false, 1, goods);
        computer.transfers.book().add(&phone.id, record).unwrap();
    }
    let args = offer("more", "a", b"a");
    assert_eq!(client.err("transfer.offer", &args), "not_possible");
    let more = computer.transfers.send_text(&phone.id, "x");
    assert_eq!(more, Err(Unsent::TooMany));
}

#[test]
fn a_large_file_does_not_hold_up_the_conversation() {
    let computer = Computer::new();
    let phone = computer.pair(Access::Operate);
    let mut client = phone.online();
    let bytes = content(150_000_000);
    client.ok("transfer.offer", &offer("a", "a.bin", &bytes));
    let path = computer.file("b.bin", &bytes);
    let down = computer.send_file(&phone, &path);
    computer.until("算完", || !computer.record(&phone, &down).preparing);
    let busy = std::sync::atomic::AtomicBool::new(true);
    let (mut slowest, mut asked) = (Duration::ZERO, 0);
    std::thread::scope(|scope| {
        let (phone, bytes, busy, down) = (&phone, &bytes, &busy, &down);
        scope.spawn(move || {
            let one = scope.spawn(|| put(&mut phone.files(), "a", bytes));
            let two = scope.spawn(|| get(&mut phone.files(), down, 0, bytes.len()).len());
            assert_eq!(one.join().unwrap(), "done");
            assert_eq!(two.join().unwrap(), bytes.len());
            busy.store(false, Ordering::SeqCst);
        });
        while busy.load(Ordering::SeqCst) {
            let since = Instant::now();
            client.ok("ping", "{}");
            slowest = slowest.max(since.elapsed());
            asked += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
    });
    // 两个方向一共 300 MB 传着，对话的请求照样马上答复。
    assert!(asked > 10, "传得太快，没有测到：{asked}");
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");
}

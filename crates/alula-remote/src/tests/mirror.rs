//! 同步的算法：不经过网络。

use std::borrow::Cow;
use std::cell::Cell;

use winc_config::Json;

use super::desk::{Talk, entry};
use super::replica::{Replica, items, number};
use crate::limits::*;
use crate::message::Since;
use crate::mirror::{Cursor, Mirror};
use crate::*;

fn json(text: &str) -> Json {
    Json::parse(text).unwrap()
}

/// 副本，加上生成 `gen` 的计数。
struct Side {
    mirror: Mirror,
    chains: u32,
}

impl Side {
    fn new() -> Self {
        Self {
            mirror: Mirror::new("g0".to_owned()),
            chains: 0,
        }
    }

    fn sync(&mut self, talk: &dyn Conversation) -> bool {
        self.mirror.sync(talk, || {
            self.chains += 1;
            format!("g{}", self.chains)
        })
    }

    fn open(&self, app: &mut Replica) -> Cursor {
        let since = Since {
            chain: app.chain.clone(),
            rev: app.rev,
        };
        let (batch, cursor) = self.mirror.open(Some(&since));
        assert!(app.merge(&json(&batch.opened())));
        cursor
    }

    /// 送一次变化，返回事件的长度。
    fn deliver(&self, cursor: &mut Cursor, app: &mut Replica) -> usize {
        let Some(batch) = self.mirror.since(cursor) else {
            return 0;
        };
        let event = batch.event("s");
        assert!(app.merge(&json(&event)), "同一个连接上不会对不上");
        event.len()
    }
}

fn tool(detail: &str, state: ToolState) -> Entry<'static> {
    Entry {
        tool: Some(Tool {
            title: "$ cargo test".into(),
            result: Cow::default(),
            state,
            detail: Cow::Owned(detail.to_owned()),
            format: Format::Output,
            file: None,
        }),
        ..entry(EntryKind::Tool, "")
    }
}

/// 可以重复的随机数，测试失败时能重来。
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

#[test]
fn only_versions_within_the_generation_can_resume() {
    let (mut talk, mut side) = (Talk::default(), Side::new());
    talk.say("one");
    talk.say("two");
    side.sync(&talk);
    let mut app = Replica::default();
    side.open(&mut app);
    let reset = |side: &Side, app: &Replica, rev| {
        let since = Since {
            chain: app.chain.clone(),
            rev,
        };
        let (batch, _) = side.mirror.open(Some(&since));
        json(&batch.opened()).get("reset") == Some(&Json::Bool(true))
    };
    assert!(reset(&side, &app, app.rev - 1));
    assert!(reset(&side, &app, app.rev + 1));
    assert!(!reset(&side, &app, app.rev));

    let old = app.rev;
    talk.truncate(0);
    side.sync(&talk);
    side.open(&mut app);
    assert!(reset(&side, &app, old));
    talk.say("new");
    side.sync(&talk);
    assert!(!reset(&side, &app, app.rev));
}

#[test]
fn any_mix_of_changes_ends_up_the_same_on_the_app() {
    for seed in 1..=25 {
        let mut dice = Dice(seed * 0x9E37_79B9);
        let (mut talk, mut side) = (Talk::default(), Side::new());
        let mut apps = [Replica::default(), Replica::default()];
        side.sync(&talk);
        let mut cursors = [0, 1].map(|n: usize| side.open(&mut apps[n]));
        for step in 0..200 {
            let len = talk.len();
            match dice.roll(12) {
                0..=2 => talk.say(format!("回答 {step}\"\n")),
                3 => talk.push(tool("开始", ToolState::Running)),
                4..=7 if len > 0 => talk.stream(&"接着说。".repeat(1 + dice.roll(900))),
                8 if len > 0 => {
                    let at = dice.roll(len);
                    talk.edit(at, |e| match &mut e.tool {
                        Some(tool) => tool.detail.to_mut().push_str(&"一行输出\n".repeat(300)),
                        None => e.text = "整段换掉".into(),
                    });
                }
                9 if len > 0 => {
                    let at = dice.roll(len);
                    talk.edit(at, |e| match &mut e.tool {
                        Some(tool) => tool.state = ToolState::Ok,
                        None => e.took = Some(5),
                    });
                }
                10 if len > 0 && dice.roll(4) == 0 => talk.truncate(dice.roll(len)),
                11 => (0..dice.roll(80)).for_each(|n| talk.say(n.to_string())),
                _ => {}
            }
            side.sync(&talk);
            for (n, app) in apps.iter_mut().enumerate() {
                match dice.roll(4) {
                    // 断线，过一会儿带着手里的重新打开。
                    0 => cursors[n] = side.open(app),
                    1 => {}
                    _ => drop(side.deliver(&mut cursors[n], app)),
                }
            }
        }
        for (cursor, app) in cursors.iter_mut().zip(&mut apps) {
            side.deliver(cursor, app);
            assert!(app.matches(&talk), "seed {seed}");
        }
    }
}

#[test]
fn reopening_resumes_growth_until_rewritten_or_evicted() {
    let (mut talk, mut side, mut app) = (Talk::default(), Side::new(), Replica::default());
    talk.say("开头".repeat(5000));
    side.sync(&talk);
    side.open(&mut app);
    let open = |side: &Side, app: &Replica| {
        let since = Since {
            chain: app.chain.clone(),
            rev: app.rev,
        };
        side.mirror.open(Some(&since)).0.opened()
    };
    for part in ["增加", "一行"] {
        talk.stream(part);
        side.sync(&talk);
    }
    let reply = open(&side, &app);
    assert!(reply.len() < 300);
    assert_eq!(items(&json(&reply), "append").len(), 1);
    assert!(app.merge(&json(&reply)));
    assert!(app.matches(&talk));

    talk.stream("先追加");
    side.sync(&talk);
    talk.edit(0, |e| e.text = "重写".into());
    side.sync(&talk);
    let reply = json(&open(&side, &app));
    assert_eq!(items(&reply, "entries").len(), 1);
    assert!(app.merge(&reply));
    assert!(app.matches(&talk));

    for _ in 0..257 {
        talk.stream("增");
        side.sync(&talk);
    }
    let reply = json(&open(&side, &app));
    assert_eq!(items(&reply, "entries").len(), 1);
    assert!(app.merge(&reply));
    assert!(app.matches(&talk));
}

#[test]
fn streaming_only_sends_and_reads_what_was_added() {
    /// 数一数读了几个条目的内容。
    struct Counting<'a>(&'a Talk, Cell<usize>);
    impl Conversation for Counting<'_> {
        fn len(&self) -> usize {
            self.0.len()
        }
        fn stamp(&self, at: usize) -> u64 {
            self.0.stamp(at)
        }
        fn entry(&self, at: usize) -> Entry<'_> {
            self.1.set(self.1.get() + 1);
            self.0.entry(at)
        }
    }

    let (mut talk, mut side, mut app) = (Talk::default(), Side::new(), Replica::default());
    (0..5000).for_each(|n| talk.say(format!("第 {n} 条")));
    talk.say("开头".repeat(5000));
    side.sync(&talk);
    let mut cursor = side.open(&mut app);
    for _ in 0..200 {
        talk.stream("再补一句。");
        let counting = Counting(&talk, Cell::new(0));
        assert!(side.sync(&counting));
        assert_eq!(counting.1.get(), 1, "只读变了的那一条");
        assert!(side.deliver(&mut cursor, &mut app) < 300);
    }
    assert!(app.matches(&talk));
    // 没有变化时什么也不送。
    assert!(!side.sync(&talk));
    assert_eq!(side.deliver(&mut cursor, &mut app), 0);
}

#[test]
fn past_the_limit_only_the_size_is_sent() {
    let (mut talk, mut side, mut app) = (Talk::default(), Side::new(), Replica::default());
    talk.say("答".repeat(ENTRY_TEXT / 3 - 10));
    talk.push(tool(
        &"出".repeat(ENTRY_DETAIL / 3 - 10),
        ToolState::Running,
    ));
    side.sync(&talk);
    let mut cursor = side.open(&mut app);
    for _ in 0..30 {
        talk.edit(0, |e| e.text.to_mut().push_str("答案"));
        talk.edit(1, |e| {
            let tool = e.tool.as_mut().unwrap();
            tool.detail.to_mut().push_str("输出");
        });
        side.sync(&talk);
        assert!(side.deliver(&mut cursor, &mut app) < 400);
        assert!(app.matches(&talk));
    }
}

#[test]
fn a_new_chain_starts_when_entries_go_away_or_move() {
    let (mut talk, mut side) = (Talk::default(), Side::new());
    (0..5).for_each(|n| talk.say(n.to_string()));
    side.sync(&talk);
    let mut app = Replica::default();
    let mut cursor = side.open(&mut app);
    let chain = app.chain.clone();

    talk.truncate(3);
    side.sync(&talk);
    side.deliver(&mut cursor, &mut app);
    assert_ne!(app.chain, chain);
    assert!(app.matches(&talk));

    // 中间少了一条，末尾又多了一条：条数没变，但后面的都挪了位置。
    struct Moved(Talk);
    impl Conversation for Moved {
        fn len(&self) -> usize {
            3
        }
        fn stamp(&self, at: usize) -> u64 {
            [1, 3, 100][at]
        }
        fn entry(&self, at: usize) -> Entry<'_> {
            self.0.entry(at)
        }
    }
    let chain = app.chain.clone();
    side.sync(&Moved(talk));
    side.deliver(&mut cursor, &mut app);
    assert_ne!(app.chain, chain);
}

#[test]
fn far_behind_starts_over_and_older_pages_can_be_fetched() {
    let (mut talk, mut side, mut app) = (Talk::default(), Side::new(), Replica::default());
    (0..10).for_each(|n| talk.say(n.to_string()));
    side.sync(&talk);
    let mut cursor = side.open(&mut app);
    (0..130).for_each(|n| talk.say(n.to_string()));
    side.sync(&talk);
    side.deliver(&mut cursor, &mut app);
    assert_eq!(app.first().as_deref(), Some("e90"));
    // 正好差 50 条时还是只补。
    (0..50).for_each(|n| talk.say(n.to_string()));
    side.sync(&talk);
    side.deliver(&mut cursor, &mut app);
    assert_eq!(app.first().as_deref(), Some("e90"));
    // 手里没有的旧条目变了，不会接到末尾去。
    talk.edit(3, |e| e.text = "改了".into());
    side.sync(&talk);
    side.deliver(&mut cursor, &mut app);
    assert_eq!(app.first().as_deref(), Some("e90"));
    assert!(app.matches(&talk));

    while let Some(first) = app.first().filter(|first| first != "e0") {
        let page = side.mirror.before(&app.chain, &first).unwrap();
        assert!(page.entries.len() <= ENTRIES_PER_MESSAGE);
        app.merge_before(&json(&page.json()));
        cursor.forget(&page);
    }
    assert!(app.matches(&talk));
    assert!(side.mirror.before("别的", "e5").is_none());
    assert!(side.mirror.before(&app.chain, "e999").is_none());
    for bad in ["", "e", "5", "e05", "e+5", "e-1"] {
        assert!(side.mirror.before(&app.chain, bad).is_none(), "{bad}");
    }
}

#[test]
fn replies_stay_under_the_limit_even_when_escaping_blows_up() {
    // 控制字符写成 JSON 是原来的 6 倍。
    let nasty = "\u{1}".repeat(ENTRY_TEXT * 2);
    let (mut talk, mut side) = (Talk::default(), Side::new());
    for _ in 0..60 {
        talk.push(Entry {
            text: nasty.clone().into(),
            ..tool(&nasty, ToolState::Ok)
        });
    }
    side.sync(&talk);
    let mut app = Replica::default();
    let (batch, _) = side.mirror.open(None);
    let opened = batch.opened();
    assert!(opened.len() < COMPUTER_MESSAGE);
    assert!(app.merge(&json(&opened)));
    assert!(app.matches(&talk));
    let page = side.mirror.before(&app.chain, "e5").unwrap();
    assert!(!page.entries.is_empty() && page.json().len() < COMPUTER_MESSAGE);

    let huge = Entry {
        text: "\u{1}".repeat(FULL_TEXT).into(),
        ..tool(&nasty, ToolState::Ok)
    };
    let full = side.mirror.full(0, &huge);
    assert!(full.len() < COMPUTER_MESSAGE);
    let full = json(&full);
    assert_eq!(number(&full, "cut"), Some(FULL_TEXT as u64));
    assert_eq!(items(&full, "none").len(), 0);
}

#[test]
fn only_identical_recorded_history_survives_restart() {
    fn load(talk: &Talk, epoch: &str, record: &str) -> Mirror {
        let mut mirror = Mirror::new(epoch.to_owned());
        mirror.sync(talk, || unreachable!());
        mirror.remember(record, talk);
        mirror
    }
    let mut talk = Talk::default();
    talk.say("历史");
    let mut first = load(&talk, "boot1", "record");
    let mut second = load(&talk, "boot2", "record");
    let mut app = Replica::default();
    assert!(app.merge(&json(&first.open(None).0.opened())));
    let known = Since {
        chain: app.chain.clone(),
        rev: app.rev,
    };
    let open = |m: &Mirror, s: &Since| json(&m.open(Some(s)).0.opened());
    let reset = |m: &Mirror, s: &Since| open(m, s).get("reset") == Some(&Json::Bool(true));
    assert!(!reset(&second, &known));
    assert!(items(&open(&second, &known), "entries").is_empty());
    assert!(reset(&load(&talk, "boot3", "fork"), &known));
    talk.say("回答 A");
    first.sync(&talk, || unreachable!());
    assert!(!reset(&first, &known));
    assert!(app.merge(&open(&first, &known)));
    let live = Since {
        chain: app.chain.clone(),
        rev: app.rev,
    };
    assert!(!reset(&first, &live));
    talk.edit(1, |e| e.text = "回答 B".into());
    second.sync(&talk, || unreachable!());
    assert!(reset(&second, &live));
    assert!(reset(&load(&talk, "boot4", "record"), &known));
    talk.truncate(1);
    talk.edit(0, |e| e.text = "不同".into());
    assert!(reset(&load(&talk, "boot5", "record"), &known));
    talk.truncate(0);
    let empty = load(&talk, "boot6", "record");
    assert!(reset(&empty, &known));
    assert!(reset(
        &empty,
        &Since {
            chain: "boot5".into(),
            rev: 0
        }
    ));
}

#[test]
fn journal_restarts_restore_growth_and_reject_damaged_or_changed_history() {
    use crate::mirror::journal::Journal;
    let storage = std::sync::Arc::new(super::desk::Memory::default());
    let mut talk = Talk::default();
    talk.say("私密内容");
    let load = |epoch: &str, talk: &Talk| {
        let journal = Journal::new(storage.clone());
        let mut m = Mirror::new(epoch.into());
        m.sync(talk, || unreachable!());
        m.remember("private-record", talk);
        journal.restore("private-record", &mut m, talk);
        (m, journal)
    };
    let (mut m, journal) = load("boot1", &talk);
    let mut app = Replica::default();
    assert!(app.merge(&json(&m.open(None).0.opened())));
    let checkpoint = |m: &mut Mirror, j: &Journal, t: &Talk| {
        let before = m.version();
        assert!(m.sync(t, || unreachable!()));
        j.record("private-record", m, t, before);
    };
    talk.stream("一");
    checkpoint(&mut m, &journal, &talk);
    let since = Since {
        chain: app.chain.clone(),
        rev: app.rev,
    };
    assert!(app.merge(&json(&m.open(Some(&since)).0.opened())));
    let since = Since {
        chain: app.chain.clone(),
        rev: app.rev,
    };
    talk.stream("二");
    checkpoint(&mut m, &journal, &talk);
    drop(journal);
    let stored = storage.load_journal().unwrap();
    assert!(!stored.contains("私密内容") && !stored.contains("private-record"));
    let (mut recovered, journal) = load("boot2", &talk);
    let reply = json(&recovered.open(Some(&since)).0.opened());
    assert_eq!(items(&reply, "append").len(), 1);
    assert!(app.merge(&reply));
    assert!(app.matches(&talk));
    talk.edit(0, |e| e.text = "重写".into());
    checkpoint(&mut recovered, &journal, &talk);
    drop(journal);
    let (again, _) = load("boot3", &talk);
    let reply = json(&again.open(Some(&since)).0.opened());
    assert_eq!(reply.get("reset"), Some(&Json::Bool(false)));
    assert_eq!(items(&reply, "entries").len(), 1);
    let resets = |talk: &Talk| {
        let (snapshot, _) = load("boot4", talk);
        let reply = json(&snapshot.open(Some(&since)).0.opened());
        assert_eq!(reply.get("reset"), Some(&Json::Bool(true)));
        assert_eq!(items(&reply, "entries").len(), 1);
    };
    let good = storage.load_journal().unwrap();
    storage.save_journal(&good[..good.len() - 3]);
    resets(&talk);
    storage.save_journal(&good);
    talk.edit(0, |e| e.text = "不同".into());
    resets(&talk);
}

#[test]
fn journal_tracks_records_assigned_after_the_first_message() {
    use crate::mirror::journal::Journal;
    let storage = std::sync::Arc::new(super::desk::Memory::default());
    let mut talk = Talk::default();
    talk.say("开始");
    let mut first = Mirror::new("first".into());
    first.sync(&talk, || unreachable!());
    let journal = Journal::new(storage.clone());
    let before = first.version();
    talk.stream("一");
    first.sync(&talk, || unreachable!());
    journal.record("record", &mut first, &talk, before);
    let since = Since {
        chain: "first".into(),
        rev: first.version(),
    };
    talk.stream("二");
    first.sync(&talk, || unreachable!());
    journal.record("record", &mut first, &talk, since.rev);
    drop(journal);
    let mut second = Mirror::new("second".into());
    second.sync(&talk, || unreachable!());
    second.remember("record", &talk);
    Journal::new(storage).restore("record", &mut second, &talk);
    let reply = json(&second.open(Some(&since)).0.opened());
    assert_eq!(items(&reply, "append").len(), 1);
}

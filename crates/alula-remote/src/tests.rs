//! 约定和示例要对得上：文档里写的每一种都有示例，示例里也没有文档没写的。

use std::collections::BTreeSet;

use winc_config::Json;

use crate::test_support as client;

mod benchmark;
mod desk;
mod examples;
mod flow;
mod guard;
mod images;
mod media;
mod mirror;
mod priority;
mod replica;

const SPEC: &str = include_str!("../protocol/README.md");
const EXAMPLES: [&str; 9] = [
    include_str!("../protocol/examples/desktop-update.json"),
    include_str!("../protocol/examples/connect.json"),
    include_str!("../protocol/examples/conversation.json"),
    include_str!("../protocol/examples/actions.json"),
    include_str!("../protocol/examples/cards.json"),
    include_str!("../protocol/examples/finish.json"),
    include_str!("../protocol/examples/issues.json"),
    include_str!("../protocol/examples/transfer.json"),
    include_str!("../protocol/examples/media.json"),
];

/// 对象 `json` 里的字符串 `key`。
fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    let Json::Object(map) = json else {
        panic!("应该是对象：{json:?}");
    };
    map.get(key).and_then(Json::as_str).unwrap_or_default()
}

/// 对象 `json` 里的 `key`。
fn field<'a>(json: &'a Json, key: &str) -> &'a Json {
    let Json::Object(map) = json else {
        panic!("应该是对象：{json:?}");
    };
    map.get(key).unwrap_or(&Json::Null)
}

/// 同 [`field`]，`json` 可以不是对象。
fn field_or_null<'a>(json: &'a Json, key: &str) -> &'a Json {
    json.get(key).unwrap_or(&Json::Null)
}

/// 数组的各项；不是数组时为空。
fn items(json: &Json) -> &[Json] {
    match json {
        Json::Array(items) => items,
        _ => &[],
    }
}

/// 全部示例。
fn examples() -> Vec<Json> {
    (EXAMPLES.iter())
        .flat_map(|file| items(&Json::parse(file).expect("示例是合法的 JSON")).to_vec())
        .collect()
}

/// 文档里表头第一格是 `head` 的那张表，各行第一格反引号里的名字。
fn table(head: &str) -> BTreeSet<&'static str> {
    let rows = SPEC
        .split_once(&format!("| `{head}` |"))
        .expect("文档里有这张表")
        .1;
    (rows.lines().skip(2))
        .take_while(|line| line.starts_with('|'))
        .filter_map(|line| line.split('`').nth(1))
        .collect()
}

#[test]
fn every_example_is_a_message_from_the_right_side() {
    for example in examples() {
        let message = field(&example, "message");
        let from = match text(message, "t") {
            "req" => "app",
            "res" | "event" => "computer",
            other => panic!("不认识的消息：{other}"),
        };
        assert_eq!(text(&example, "from"), from, "{example:?}");
        assert!(!text(&example, "name").is_empty());
        if text(message, "t") != "event" {
            assert!(!text(message, "id").is_empty(), "{example:?}");
        }
    }
}

#[test]
fn spec_tables_and_examples_name_the_same_things() {
    let (mut ops, mut events, mut codes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let (mut cards, mut reasons) = (BTreeSet::new(), BTreeSet::new());
    let examples = examples();
    for example in &examples {
        let message = field(example, "message");
        match text(message, "t") {
            "req" => ops.insert(text(message, "op")),
            "event" => events.insert(text(message, "event")),
            _ if field(message, "error") != &Json::Null => {
                codes.insert(text(field(message, "error"), "code"))
            }
            _ => false,
        };
        if let stop @ Json::Object(_) = field_or_null(field(message, "data"), "stop") {
            reasons.insert(text(stop, "why"));
        }
        if text(message, "event") == "sessions" {
            for session in items(field(field(message, "data"), "changed")) {
                cards.extend(
                    items(field(session, "cards"))
                        .iter()
                        .map(|c| text(c, "kind")),
                );
            }
        }
    }
    // 特意放进去的、以后的版本才有的。
    assert!(ops.remove("future.op"));
    assert!(cards.remove("hologram"));
    // 放不下的卡片，写在表的下面。
    assert!(cards.remove("computer"));

    assert_eq!(ops, table("op"));
    assert_eq!(events, table("event"));
    assert_eq!(codes, table("code"));
    assert_eq!(cards, table("kind"));
    assert!(reasons.remove("future_reason"));
    assert_eq!(reasons, table("why"));
    let known: BTreeSet<_> = crate::Why::ALL.into_iter().map(crate::Why::name).collect();
    assert_eq!(reasons, known);
}

#[test]
fn spec_states_the_supported_version() {
    let title = format!("# Alula 远程协议 v{}", crate::PROTOCOL);
    assert_eq!(SPEC.lines().next(), Some(title.as_str()));
}

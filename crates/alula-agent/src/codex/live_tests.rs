//! 真实的 codex 走一遍改名、归档、分叉和回退。只在临时的 `CODEX_HOME` 里跑，模型服务要是本机的
//! 假服务，不花额度。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::chat::{Backend, Chat, Cut, Event, Input, Past, Settings};
use crate::sessions::{Change, change};

/// 等到 `pick` 拿到要的事件。
fn wait<T>(chat: &Chat, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        assert!(Instant::now() < deadline, "timed out");
        match chat.try_recv() {
            Some(Event::OpenFailed(e) | Event::Error(e)) => panic!("{e}"),
            Some(Event::Exited(e)) => panic!("exited {e:?}"),
            Some(event) => {
                if let Some(found) = pick(event) {
                    return found;
                }
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn ask(chat: &Chat, text: &str) -> String {
    chat.ask(vec![Input::Text(text.into())]);
    let mut turn = None;
    wait(chat, |event| match event {
        Event::TurnId(id) => {
            turn = Some(id);
            None
        }
        Event::TurnDone { error, .. } => {
            assert_eq!(error, None);
            Some(())
        }
        _ => None,
    });
    turn.unwrap()
}

/// 会话的编号和标题。
fn opened(chat: &Chat) -> (String, Option<String>) {
    let id = wait(chat, |event| match event {
        Event::Session(id) => Some(id),
        _ => None,
    });
    // 标题和编号在同一条答复里，紧跟着来。
    std::thread::sleep(Duration::from_millis(300));
    let title = std::iter::from_fn(|| chat.try_recv()).find_map(|event| match event {
        Event::SessionTitle(title) => Some(title),
        _ => None,
    });
    (id, title)
}

/// 历史里的提问，连同编号。
fn questions(chat: &Chat) -> Vec<(Option<String>, String)> {
    let past = wait(chat, |event| match event {
        Event::History(past) => Some(past),
        _ => None,
    });
    let mut turn = None;
    let mut out = Vec::new();
    for item in past {
        match item {
            Past::Turn(id) => turn = Some(id),
            Past::User(text) => out.push((turn.take(), text)),
            _ => {}
        }
    }
    out
}

#[test]
#[ignore = "需要本机的 codex；CODEX_HOME 设成临时目录，里面的 config.toml 指向本机的假模型服务"]
fn the_real_codex_renames_archives_forks_and_reverts() {
    let home = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
    let config = std::fs::read_to_string(home.join("config.toml")).unwrap();
    assert!(config.contains("http://127.0.0.1:"), "只能连本机的假服务");
    let dir: &Path = &home;
    let backend = Backend::Codex;
    let set = Settings::default();
    let resume = |id: &str| Chat::start(backend, dir, &set, Some(id), None, || {}).unwrap();

    let chat = Chat::start(backend, dir, &set, None, None, || {}).unwrap();
    let (id, _) = opened(&chat);
    let turns = ["一", "二", "三"].map(|text| ask(&chat, text));
    assert!(chat.rename("活着时改的"));
    // 回退到第三个问题之前。
    assert!(chat.revert(&turns[2]) && chat.busy());
    let reverted = wait(&chat, |event| match event {
        Event::Reverted(turn) => Some(turn),
        Event::RevertFailed(e) => panic!("{e}"),
        Event::SessionTitle(t) => panic!("自己改的名字又报回来了：{t}"),
        _ => None,
    });
    assert_eq!(reverted, turns[2]);
    // 刚关掉就归档：旧进程可能还占着。
    drop(chat);
    change(backend, &id, &Change::Archive(true), None).unwrap();
    assert!(change(backend, &id, &Change::Rename("x".into()), None).is_err());

    // 归档了的也能分叉，只带第二个问题之前的，原会话还是归档的。
    let fork = Chat::fork(
        backend,
        dir,
        &set,
        &id,
        Some(&Cut::Before(turns[1].clone())),
        None,
        || {},
    )
    .unwrap();
    assert_eq!(
        questions(&fork),
        [(Some(turns[0].clone()), "一".to_owned())]
    );
    std::thread::sleep(Duration::from_secs(1));
    drop(fork);
    // 从第一个问题处分叉：空的，照样打得开，读历史不报错。
    let empty = Chat::fork(
        backend,
        dir,
        &set,
        &id,
        Some(&Cut::Before(turns[0].clone())),
        None,
        || {},
    )
    .unwrap();
    opened(&empty);
    std::thread::sleep(Duration::from_secs(1));
    while let Some(event) = empty.try_recv() {
        assert!(
            !matches!(event, Event::History(_) | Event::Hint(_)),
            "{event:?}"
        );
    }
    drop(empty);
    assert!(change(backend, &id, &Change::Archive(true), None).is_err());

    // 打开归档了的：自动取消归档。
    let chat = resume(&id);
    let mut title = None;
    let past = wait(&chat, |event| match event {
        Event::SessionTitle(t) => {
            title = Some(t);
            None
        }
        Event::History(past) => Some(past),
        _ => None,
    });
    let asked = (past.iter()).filter(|p| matches!(p, Past::User(_))).count();
    assert_eq!((title.as_deref(), asked), (Some("活着时改的"), 2));
    drop(chat);

    // 没开着时改名；本来就没归档的取消归档算成了。
    change(backend, &id, &Change::Rename("关着时改的".into()), None).unwrap();
    change(backend, &id, &Change::Archive(false), None).unwrap();
    assert_eq!(opened(&resume(&id)).1.as_deref(), Some("关着时改的"));
}

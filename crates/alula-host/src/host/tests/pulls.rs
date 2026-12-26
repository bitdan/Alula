//! 把检查和评审意见交给会话：没有窗口也能做，正在回答时排队。

use alula_agent::chat::Input;
use winc_i18n::t;

use super::*;
use crate::chat::EntryKind;
use crate::pulls::handoff::{Addressee, Handoff};

fn handoff(name: &str) -> Box<Handoff> {
    Box::new(Handoff {
        text: format!("full {name}"),
        shown: format!("short {name}"),
    })
}

fn asked(session: &Session) -> Vec<&str> {
    (session.entries.iter())
        .filter(|e| e.kind == EntryKind::User)
        .map(|e| e.text.as_str())
        .collect()
}

#[test]
fn a_saved_session_is_opened_and_a_busy_one_gets_it_next() {
    let mut service = Service::new(&[Step::Wait("go"), delta("one"), done()]);
    let file = service.dir.path().join("agent-chat.json");
    let dir = Json::String(service.dir.path().to_string_lossy().into()).compact();
    let record = format!(
        r#"{{"version":2,"sessions":[{{"dir":{dir},"backend":"claude","session":"one","title":"t","updated":5}}]}}"#
    );
    std::fs::write(&file, record).unwrap();
    saved::use_file_for_test(Some(file));

    let to = |id: &str| Addressee {
        id: None,
        record: Some((Backend::Claude, id.into())),
    };
    let give = |service: &mut Service, to: Addressee, name: &str| {
        let handoff = handoff(name);
        let action = TaskAction::HandOver { to, handoff };
        service.shell.hub.push_action(action);
        service.host().settle();
        service.shell.told.pop().expect("总要说一声")
    };
    // 没有这段会话：说明原因，不会另起一段。
    let (kind, _) = give(&mut service, to("gone"), "x");
    assert_eq!(kind, NoticeKind::Error);
    assert_eq!(service.shell.hub.parked().count(), 0);

    let (kind, text) = give(&mut service, to("one"), "a");
    assert!(
        matches!(kind, NoticeKind::Done | NoticeKind::Info),
        "{text}"
    );
    service.until(|s| {
        let session = s.shell.hub.parked().next().unwrap();
        session.busy() && asked(session) == ["short a"]
    });
    assert_eq!(service.shell.hub.parked().count(), 1);

    // 还在回答：排队，不打断，也不另开一段；编号过时了按记录找。
    let stale = Addressee {
        id: Some(u64::MAX),
        ..to("one")
    };
    let (kind, text) = give(&mut service, stale, "b");
    assert_eq!(
        (kind, text.as_str()),
        (NoticeKind::Info, t!("agent-pull-hand-queued"))
    );
    let session = service.shell.hub.parked().next().unwrap();
    assert_eq!(asked(session), ["short a"]);
    assert_eq!(session.flow.waiting_for_test(), ["full b"]);
    let input = session.flow.waiting_input_for_test();
    assert!(
        matches!(&input[..], [Input::Text(text)] if text == "full b"),
        "{input:?}"
    );

    service.let_go("go");
    service.until(|s| {
        let session = s.shell.hub.parked().next().unwrap();
        asked(session) == ["short a", "short b"]
    });
}

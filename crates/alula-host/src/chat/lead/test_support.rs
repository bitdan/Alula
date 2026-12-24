//! 两个 crate 的测试共用的：不启动进程就让指挥会话派活、执行者交活。

use super::*;
use alula_agent::chat::Event;

pub fn lead(id: &str) -> Session {
    Session {
        session: Some(id.into()),
        dir: PathBuf::from("F:/work"),
        links: Links {
            leads: true,
            answers: Some(Vec::new()),
            ..Links::default()
        },
        ..Session::default()
    }
}

pub fn call(s: &mut Session, name: &str) {
    let args = Json::parse(
        r#"{"place":"here","title":"修复","task":"task text","id":1,"message":"again",
            "mode":"full","folder":"elsewhere"}"#,
    )
    .unwrap();
    s.apply(Event::HostToolCall {
        id: Json::String("call".into()),
        name: name.into(),
        arguments: args,
    });
}

pub fn run(h: &mut AgentHub, s: &mut Session) {
    let mut added = Vec::new();
    let mut live = std::iter::once(s).chain(h.parked.iter_mut()).collect();
    settle(&mut live, &mut added, true, |_| true);
    h.parked.extend(added);
}

pub fn result(s: &mut Session) -> Result<String, String> {
    s.links.answers.as_mut().unwrap().pop().unwrap()
}

pub fn start(h: &mut AgentHub, s: &mut Session) {
    call(s, "delegate");
    run(h, s);
    s.approve(Decision::AllowAndRemember);
    run(h, s);
    assert!(result(s).unwrap().contains("Do not poll"));
}

pub fn finish(w: &mut Session) {
    w.flow.drop_waiting();
    w.apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
}

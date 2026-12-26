//! 两个 crate 的测试共用的：不启动进程就让指挥会话派活、执行者交活。

use super::*;
use alula_agent::chat::Event;

/// 编号是 `id` 的指挥会话，对工具调用的答复留着给测试看。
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

/// 让 Claude 调用一次工具 `name`。
///
/// # Panics
///
/// 参数写死在这里，不会解析不了。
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

/// 处理一遍指挥会话和停放着的执行者。
pub fn run(h: &mut AgentHub, s: &mut Session) {
    let mut added = Vec::new();
    let mut live = std::iter::once(s).chain(h.parked.iter_mut()).collect();
    settle(&mut live, &mut added, true, |_| true);
    h.parked.extend(added);
}

/// 指挥会话 `s` 在窗口里看着时，核心收一次尾。
///
/// # Panics
///
/// 不会：刚放上的座位一定在。
pub fn settle_leads(h: &mut AgentHub, s: &mut Session, enabled: bool) {
    let seat = h.seat(std::mem::take(s));
    h.settle_leads(enabled, &Default::default(), None);
    *s = h.unseat(&seat).unwrap();
}

/// 最近一次答复。
///
/// # Errors
///
/// 工具调用被拒绝时返回答复里的原因。
///
/// # Panics
///
/// 还没有答复时。
pub fn result(s: &mut Session) -> Result<String, String> {
    s.links.answers.as_mut().unwrap().pop().unwrap()
}

/// 派一个活并同意，之后的不再问。
///
/// # Panics
///
/// 没有派成时。
pub fn start(h: &mut AgentHub, s: &mut Session) {
    call(s, "delegate");
    run(h, s);
    s.approve(Decision::AllowAndRemember);
    run(h, s);
    assert!(result(s).unwrap().contains("Do not poll"));
}

/// 执行者做完了这一轮。
pub fn finish(w: &mut Session) {
    w.flow.drop_waiting();
    w.apply(Event::TurnDone {
        status: "completed".into(),
        error: None,
    });
}

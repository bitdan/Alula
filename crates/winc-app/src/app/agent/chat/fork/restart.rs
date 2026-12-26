//! 续上历史会话、还没问新问题进程就停了：再启动时仍要续上它。用一个假的 `claude` 记下启动参数。

use crate::app::agent::hub::tests::opened;
use alula_agent::chat::{Backend, Event, Past};

fn history() -> Event {
    Event::History(vec![
        Past::User("改登录".into()),
        Past::Assistant("改好了".into()),
    ])
}

#[test]
fn starting_over_never_returns_to_the_resumed_session() {
    let dir = tempfile::tempdir().unwrap();
    let resumed = || {
        let mut app = opened(dir.path());
        app.sync_agent_folder();
        let mut chat = app.agent.chat.get_mut();
        chat.saved_loaded = true;
        chat.backend = Backend::Claude;
        chat.flow.resume = Some("X".into());
        chat.apply(history());
        assert_eq!(chat.restart_id(), Some("X"));
        drop(chat);
        app
    };
    let mut app = resumed();
    app.new_agent_session();
    assert_eq!(app.agent.chat.get().restart_id(), None, "新会话");
    let mut app = resumed();
    app.new_agent_chat();
    assert_eq!(app.agent.chat.get().restart_id(), None, "从头开始");
    let mut app = resumed();
    app.agent.chat.get_mut().flow.failed = true;
    app.retry_agent_open(true);
    assert_eq!(app.agent.chat.get().restart_id(), None, "续不上，选了新建");
    let mut app = resumed();
    app.switch_agent(Backend::Codex);
    assert_eq!(app.agent.chat.get().restart_id(), None, "换了 Agent");
}

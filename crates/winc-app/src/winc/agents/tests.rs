//! 应用一层持有的 Agent 设置跟着窗口走，不用事件循环。

use alula_agent::chat::Backend;

use super::*;
use crate::app::agent::chat::remote::Refused;
/// 没有界面的窗口。
fn blank() -> App {
    App::for_test(Default::default(), Default::default())
}

fn codex(winc: &Winc) -> Option<std::path::PathBuf> {
    winc.agent_settings.program(Backend::Codex)
}

#[test]
fn the_shared_settings_follow_a_change_made_in_any_window() {
    let mut winc = Winc::new(None, None);
    assert_eq!(winc.agent_settings, AgentSettings::default());

    let mut app = blank();
    app.config.agent_enabled = Some(true);
    app.config.agent.codex_path = Some("one".into());
    let config = app.config.clone();
    let first = winc.add_detached(app);
    assert!(winc.agent_settings.enabled);
    assert_eq!(codex(&winc), Some("one".into()));
    let mut app = blank();
    app.config = config;
    let second = winc.add_detached(app);

    // 在第二个窗口里改：处理完这个事件就用新的，和第一个窗口的配置一样。
    let app = winc.app(second);
    app.config.agent.codex_path = Some("two".into());
    app.store.config_rev += 1;
    winc.settle_for_test();
    assert_eq!(codex(&winc), Some("two".into()));
    let expected = winc.app(first).agent_settings();
    assert_eq!(winc.agent_settings, expected);

    // 第一个窗口关掉了，设置不变；一个窗口都没有时当作都没设置。
    winc.windows.remove(0);
    winc.settle_for_test();
    assert_eq!(codex(&winc), Some("two".into()));
    winc.windows.clear();
    winc.settle_for_test();
    assert_eq!(winc.agent_settings, AgentSettings::default());
    assert_eq!(winc.agent_start_denied(0), Some(Refused::Off));
}

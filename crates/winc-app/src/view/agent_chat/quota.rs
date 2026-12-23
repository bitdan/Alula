//! 状态栏上聊天用的 Agent 的额度（内容见 `crate::app::agent::quota`）。

use cpui_render::{Frame, Rect};

use crate::app::agent::{chat::saved_now, quota};
use crate::app::{App, StatusItem, StatusKey, StatusMotion};
use crate::view::status::draw_group;

/// Agent 报过额度时，在状态栏右侧画各种额度用了多少，快用完时带警告记号和多久后重置；手机远程开着时
/// 画连着几台设备。
/// 参数与 [`draw_group`] 的相同。
pub(in crate::view) fn draw_quota(
    frame: &mut Frame<'_>,
    app: &App,
    motion: &mut StatusMotion,
    animate: bool,
    bar: Rect,
    right: &mut f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let mut items = Vec::new();
    if app.config.agent_enabled == Some(true) {
        let backend = app.agent.chat.backend;
        let limits = quota::latest(backend);
        if let Some(text) = quota::status_text(backend, &limits, saved_now()) {
            items.push((StatusKey::AgentQuota, text, None));
        }
    }
    if let Some((text, item)) = app.phone_status() {
        items.push((StatusKey::AgentPhone, text, Some(item)));
    }
    let keys = [StatusKey::AgentQuota, StatusKey::AgentPhone];
    draw_group(
        frame, app, motion, animate, &keys, items, 1.0, bar, right, hits,
    );
}

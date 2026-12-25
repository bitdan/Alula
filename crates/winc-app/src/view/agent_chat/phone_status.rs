//! 状态栏上的手机图标：手机远程开着、连着设备还是没能启动。点击打开「手机远程」卡片，详细的写在
//! 悬停提示里（`App::phone_status_tip`）。

use cpui_render::{Frame, Rect};

use crate::app::agent::phone::panel::PhoneLight;
use crate::app::{App, Hover, StatusItem};
use crate::icons;
use crate::view::draw_button;
use crate::view::status::{CRUMB_PAD, icon_slot};

/// 角上的记号离图标中心多远：在手机轮廓外面，不压住线条。
const MARK: (f32, f32) = (8.0, -4.0);
/// 在线圆点的直径。
const DOT: f32 = 5.0;

/// 手机远程开着时画手机图标：有设备在线时角上有绿点，没能启动时是错误色并带感叹号。
///
/// `right` 按文字项的位置算，和 [`super::draw_quota`] 的相同。
pub(super) fn draw(
    frame: &mut Frame<'_>,
    app: &App,
    bar: Rect,
    right: &mut f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let Some(light) = app.phone_status() else {
        return;
    };
    // 文字项的底色比文字宽出 `CRUMB_PAD`，图标按钮没有这一截。
    *right += CRUMB_PAD;
    let slot = icon_slot(bar, right, 1.0);
    *right -= CRUMB_PAD;
    let Some((pill, center)) = slot else {
        return;
    };
    let p = &*app.palette;
    let hovered = app.pointer.hover == Hover::Status(StatusItem::Agent);
    let open = app.phone_panel_open();
    draw_button(frame, p, pill, bar, hovered, open);
    let ink = match light {
        PhoneLight::Failed => p.error,
        _ if hovered || open => p.text,
        _ => p.text_muted,
    };
    icons::phone(frame, center, ink, bar);
    let (x, y) = (center.0 + MARK.0, center.1 + MARK.1);
    match light {
        PhoneLight::Idle => {}
        PhoneLight::Online => {
            let dot = Rect::new(x - DOT / 2.0, y - DOT / 2.0, DOT, DOT);
            frame.rect_clipped(dot, DOT / 2.0, p.git_added, bar);
        }
        PhoneLight::Failed => {
            for (top, h) in [(-3.0, 4.0), (2.0, 1.5)] {
                frame.rect_clipped(Rect::new(x - 0.75, y + top, 1.5, h), 0.75, ink, bar);
            }
        }
    }
    hits.push((pill.intersect(bar), StatusItem::Agent));
}

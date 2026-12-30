use super::*;

/// 用记录位置的变化修正滚动量，保留本帧滚轮输入。向前翻页不会改变记录到末尾的距离。
pub(super) fn restore(
    bubbles: &[Bubble<'_>],
    previous: Option<(String, f32)>,
    up: &mut f32,
    most: f32,
    viewport: f32,
) -> Option<(String, f32)> {
    if *up <= 0.0 || most == 0.0 {
        *up = 0.0;
        return None;
    }
    let positions = || {
        let mut distance = 0.0;
        bubbles.iter().rev().map(move |bubble| {
            distance += bubble.gap_after + bubble.h;
            let top = distance;
            if bubble.date.is_some() {
                distance += DIVIDER;
            }
            (bubble, top)
        })
    };
    if let Some((id, old)) = previous
        && let Some((_, new)) = positions().find(|(b, _)| b.record.id == id)
    {
        *up += new - old;
    }
    *up = up.clamp(0.0, most);
    positions()
        .take_while(|(b, top)| top - b.h < *up + viewport)
        .last()
        .map(|(b, top)| (b.record.id.clone(), top))
}

pub(super) fn jump(pen: &mut Pen<'_, '_>, panel: &TransferPanel, row: Rect) {
    let label = t!("agent-chat-tip-bottom");
    let icon = if panel.newer { "● ↓" } else { "↓" };
    let text = format!("{icon} {label}");
    let label = if pen.small(&text) + 16.0 <= row.w {
        &text
    } else {
        icon
    };
    let x = row.x + ((row.w - pen.small(label) - 16.0) / 2.0).max(0.0);
    pen.chip(
        (x, row.y + (BUTTON - CHIP) / 2.0),
        label,
        TransferHit::Latest,
        row,
    );
}

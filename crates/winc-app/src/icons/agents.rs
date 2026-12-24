//! 三家 Agent 的图标：Claude 的放射星芒、Codex 的花瓣框加提示符、Antigravity 的拱形。
//!
//! 图标集里没有它们，按各家标志的样子自己画，小到 12 像素也能分清。

use alula_agent::chat::Backend;
use cpui_render::{ColorStop, FillRule, GradientShape, Path};

use super::*;

/// Claude 的陶土色，亮色和暗色主题下都看得清。
const CLAY: Color = Color::hex(0xd97757);

/// 绘制 `backend` 的图标：约 `size` 见方，中心在 `center`。Codex 是单色的，用 `ink`；另外两家用
/// 自己的颜色。
pub fn agent(
    frame: &mut Frame<'_>,
    backend: Backend,
    center: (f32, f32),
    size: f32,
    ink: Color,
    clip: Rect,
) {
    match backend {
        Backend::Claude => burst(frame, center, size / 2.0, clip),
        Backend::Codex => blossom(frame, center, size / 2.0, ink, clip),
        Backend::Antigravity => arch(frame, center, size / 2.0, clip),
    }
}

/// 从中心散开的十二道芒，长短交错。
fn burst(frame: &mut Frame<'_>, (cx, cy): (f32, f32), r: f32, clip: Rect) {
    const REACH: [f32; 12] = [
        1.0, 0.86, 0.95, 0.88, 1.0, 0.84, 0.96, 0.9, 1.0, 0.86, 0.94, 0.88,
    ];
    let width = r * 0.21;
    let rays: [Stroke; 12] = std::array::from_fn(|i| {
        let (sin, cos) = (i as f32 * PI / 6.0 - 0.12).sin_cos();
        let reach = REACH[i] * r - width / 2.0;
        Stroke::Line(cx, cy, cx + reach * cos, cy + reach * sin)
    });
    frame.stroke(&rays, width, CLAY, clip);
}

/// 六瓣的花形外框，里面是提示符 `>_`。
fn blossom(frame: &mut Frame<'_>, (cx, cy): (f32, f32), r: f32, ink: Color, clip: Rect) {
    let width = (r * 0.17).max(1.0);
    // 外框的边线算在 `r` 以内。
    let k = r - width / 2.0;
    // 花瓣的圆心离中心多远、半径，以及每瓣从圆心看出去露在外面的半角。
    let (away, petal, half) = (0.56 * k, 0.44 * k, 1.215);
    let mut out = Strokes::<9>::new();
    out.extend((0..6).map(|i| {
        let angle = turn_angle(i as f32 / 6.0 - 0.25);
        let (sin, cos) = angle.sin_cos();
        let start = turn_angle((angle - half) / (2.0 * PI));
        Stroke::Arc(
            cx + away * cos,
            cy + away * sin,
            petal,
            start,
            start + 2.0 * half,
        )
    }));
    let at = |x: f32, y: f32| (cx + x * k, cy + y * k);
    let line = |a: (f32, f32), b: (f32, f32)| Stroke::Line(a.0, a.1, b.0, b.1);
    out.push(line(at(-0.4, -0.3), at(-0.12, 0.0)));
    out.push(line(at(-0.12, 0.0), at(-0.4, 0.3)));
    out.push(line(at(0.08, 0.3), at(0.42, 0.3)));
    frame.stroke(out.as_slice(), width, ink, clip);
}

/// 两脚向外撇的拱形，从上到下由橙到蓝。
fn arch(frame: &mut Frame<'_>, (cx, cy): (f32, f32), r: f32, clip: Rect) {
    let x = |v: f32| cx + v * r;
    let y = |v: f32| cy + v * r;
    let mut path = Path::new();
    path.move_to(x(-0.98), y(0.78))
        .cubic_to(x(-0.5), y(0.45), x(-0.5), y(-0.88), x(0.0), y(-0.88))
        .cubic_to(x(0.5), y(-0.88), x(0.5), y(0.45), x(0.98), y(0.78))
        .cubic_to(x(1.05), y(0.95), x(0.8), y(0.97), x(0.68), y(0.86))
        .cubic_to(x(0.36), y(0.56), x(0.34), y(0.16), x(0.0), y(0.16))
        .cubic_to(x(-0.34), y(0.16), x(-0.36), y(0.56), x(-0.68), y(0.86))
        .cubic_to(x(-0.8), y(0.97), x(-1.05), y(0.95), x(-0.98), y(0.78))
        .close();
    let stops = [
        ColorStop::new(Color::hex(0xf4703a), 0.0),
        ColorStop::new(Color::hex(0xf2b01e), 0.3),
        ColorStop::new(Color::hex(0x35b36b), 0.55),
        ColorStop::new(Color::hex(0x3b82f6), 0.85),
    ];
    let area = Rect::new(cx - r, cy - r, 2.0 * r, 2.0 * r);
    let down = GradientShape::Linear(180.0);
    frame.fill_path_gradient(&path, FillRule::NonZero, down, &stops, area, clip);
}

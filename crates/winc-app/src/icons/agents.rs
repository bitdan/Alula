//! 三家 Agent 的图标：Claude 的放射星芒、Codex 的 `OpenAI` 花结、Antigravity 的拱形。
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
        Backend::Codex => knot(frame, center, size / 2.0, ink, clip),
        Backend::Antigravity => arch(frame, center, size / 2.0, clip),
    }
}

/// 绘制手机图标，约 8×14，和状态栏的锁一样大。
pub fn phone(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    draw(
        frame,
        Icon::Smartphone,
        center,
        11.0 * 1.25,
        GLYPH_STROKE,
        color,
        clip,
    );
}

/// 绘制「聊天」图标，约 13×13。
pub fn chats(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    draw(
        frame,
        Icon::MessageSquare,
        center,
        13.0,
        STROKE,
        color,
        clip,
    );
}

/// 绘制「总览」图标，约 13×13。
pub fn overview(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    draw(frame, Icon::Checklist, center, 13.0, STROKE, color, clip);
}

/// 绘制 PR 图标，约 11×11，和列表里的小字一样粗细。
pub fn pull_request(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    draw(
        frame,
        Icon::GitPullRequest,
        center,
        11.0,
        STROKE,
        color,
        clip,
    );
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

/// `OpenAI` 的花结：六段相扣的环绕中心各转 60°，中间留出六边形。
///
/// 轮廓取自官方标志，边长 24，原点移到中心。小尺寸也按原比例画：线再粗，环里的空就糊住了。
fn knot(frame: &mut Frame<'_>, (cx, cy): (f32, f32), r: f32, ink: Color, clip: Rect) {
    // 环的圆心、外沿和内沿的半径，以及内沿圆弧收尾的角度。
    const LOOP: (f32, f32) = (1.254, 5.938);
    const OUTER: f32 = 6.06;
    const INNER: f32 = 4.4945;
    const INNER_END: f32 = 2.265;

    let k = r / 12.0;
    let mut path = Path::new();
    // 外沿：六段圆弧首尾相接。
    for i in 0..6 {
        let turn = i as f32 * PI / 3.0;
        let center = turned(LOOP, turn);
        let from = turn + PI / 10.0;
        let center = (cx + center.0 * k, cy + center.1 * k);
        path.arc(center, OUTER * k, from, from + PI * 2.0 / 3.0);
    }
    path.close();
    // 每个环里的空。
    for i in 0..6 {
        let turn = i as f32 * PI / 3.0;
        let at = |x: f32, y: f32| {
            let (x, y) = turned((x, y), turn);
            (cx + x * k, cy + y * k)
        };
        let (start, bend, end) = (at(3.298, 6.552), at(3.69, 6.328), at(3.69, 5.871));
        let (inner, outer) = (at(3.69, -0.866), at(5.748, 0.325));
        path.arc(at(LOOP.0, LOOP.1), INNER * k, turn, turn + INNER_END)
            .line_to(start.0, start.1)
            .quad_to(bend.0, bend.1, end.0, end.1)
            .line_to(inner.0, inner.1)
            .line_to(outer.0, outer.1)
            .close();
    }
    // 中间的六边形。
    for i in 0..6 {
        let (x, y) = turned((0.0, 3.0), i as f32 * PI / 3.0);
        path.line_to(cx + x * k, cy + y * k);
    }
    path.close();
    frame.fill_path(&path, FillRule::EvenOdd, ink, clip);
}

/// `(x, y)` 绕原点转 `turn` 弧度。
fn turned((x, y): (f32, f32), turn: f32) -> (f32, f32) {
    let (sin, cos) = turn.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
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

//! Drawings of the devices. They are lit with whatever colour the caller
//! gives for a lighting region and position, so they show the real setting.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape as Paint, Stroke, StrokeKind, Vec2};

use super::theme::icon;
use crate::device::{Effect, Lighting};
use crate::models::{KeyCap, Kind, Model, Shape};
use crate::sync::effects::{SyncEffect, color as sync_color};

const BODY: Color32 = Color32::from_rgb(0x20, 0x24, 0x2a);
const BODY_HI: Color32 = Color32::from_rgb(0x2b, 0x30, 0x38);
const EDGE: Color32 = Color32::from_rgb(0x3e, 0x45, 0x50);

/// (lighting region, x, y) -> colour, positions in 0..1.
pub type Light<'a> = &'a dyn Fn(u8, f32, f32) -> Color32;

pub fn glyph(k: Kind) -> &'static str {
    match k {
        Kind::Mouse => icon::MOUSE,
        Kind::Keyboard => icon::KEYBOARD,
        Kind::Laptop => icon::LAPTOP,
        Kind::Keypad => icon::KEYPAD,
        Kind::Mousepad => icon::MOUSEPAD,
        Kind::Headset => icon::HEADSET,
        Kind::Speaker => icon::SPEAKER,
        Kind::Strip | Kind::Light => icon::LIGHT,
        Kind::Monitor => icon::MONITOR,
        Kind::Microphone => icon::MICROPHONE,
        Kind::Cooler | Kind::Accessory => icon::CHIP,
    }
}

/// What a stored lighting setting looks like at a point.
pub fn lighting_color(l: &Lighting, x: f32, y: f32, t: f32) -> Color32 {
    let two = [l.color, [0, 0, 0]];
    let c = match l.effect {
        Effect::Off => [0; 3],
        Effect::Static => l.color,
        Effect::Breathing => sync_color(SyncEffect::Breathing, &two, x, y, t),
        Effect::Spectrum => sync_color(SyncEffect::Spectrum, &two, x, y, t),
        Effect::Wave => sync_color(SyncEffect::Wave, &two, if l.direction == 1 { x } else { 1.0 - x }, y, t),
        Effect::Reactive | Effect::Starlight => sync_color(SyncEffect::Starlight, &two, x, y, t * (5 - l.speed.clamp(1, 4)) as f32 * 0.5),
        Effect::Other(_) => [70, 74, 82],
    };
    // Perceived brightness: a 40 % LED still looks lit.
    let k = (l.brightness as f32 / 255.0).powf(0.6);
    let [r, g, b] = c.map(|v| (v as f32 * k) as u8);
    Color32::from_rgb(r, g, b)
}

/// A bright line with a soft glow. One mesh, so there are no seams.
fn glow_line(p: &Painter, pts: &[Pos2], color: impl Fn(usize) -> Color32) {
    const ACROSS: [(f32, f32); 8] = [(-8.0, 0.0), (-3.5, 0.13), (-1.7, 0.45), (-0.9, 1.0), (0.9, 1.0), (1.7, 0.45), (3.5, 0.13), (8.0, 0.0)];
    if pts.len() < 2 {
        return;
    }
    let closed = pts[0].distance(pts[pts.len() - 1]) < 0.1;
    let last = pts.len() - 1;
    let mut m = Mesh::default();
    for i in 0..=last {
        let before = if i > 0 { pts[i - 1] } else if closed { pts[last - 1] } else { pts[0] };
        let after = if i < last { pts[i + 1] } else if closed { pts[1] } else { pts[last] };
        let n = (after - before).normalized().rot90();
        let c = color(i.min(last - 1));
        for (d, a) in ACROSS {
            m.colored_vertex(pts[i] + n * d, c.gamma_multiply(a));
        }
        if i > 0 {
            let (a, b) = ((i as u32 - 1) * 8, i as u32 * 8);
            for k in 0..7 {
                m.add_triangle(a + k, a + k + 1, b + k);
                m.add_triangle(a + k + 1, b + k + 1, b + k);
            }
        }
    }
    p.add(Paint::mesh(m));
}

fn glow_dot(p: &Painter, c: Pos2, r: f32, color: Color32) {
    for (k, a) in [(2.6, 0.07), (1.8, 0.16), (1.0, 1.0)] {
        p.circle_filled(c, r * k, color.gamma_multiply(a));
    }
}

/// Points along a rounded rectangle, clockwise from the top left.
fn rounded(r: Rect, rad: f32) -> Vec<Pos2> {
    let mut v = vec![];
    let quarter = std::f32::consts::FRAC_PI_2;
    for (c, a) in [
        (Pos2::new(r.right() - rad, r.top() + rad), -quarter),
        (Pos2::new(r.right() - rad, r.bottom() - rad), 0.0),
        (Pos2::new(r.left() + rad, r.bottom() - rad), quarter),
        (Pos2::new(r.left() + rad, r.top() + rad), 2.0 * quarter),
    ] {
        v.extend((0..=6).map(|i| c + rad * Vec2::angled(a + quarter * i as f32 / 6.0)));
    }
    v.push(v[0]);
    // Split long edges so colours can change along them.
    let mut out = vec![];
    for s in v.windows(2) {
        let n = (s[0].distance(s[1]) / 12.0).ceil().max(1.0) as usize;
        out.extend((0..n).map(|i| s[0].lerp(s[1], i as f32 / n as f32)));
    }
    out.push(v[0]);
    out
}

fn glow_outline(p: &Painter, r: Rect, rad: f32, zone: u8, light: Light) {
    let pts = rounded(r, rad);
    glow_line(p, &pts, |i| light(zone, (pts[i].x - r.left()) / r.width(), (pts[i].y - r.top()) / r.height()));
}

/// Largest rectangle of the given aspect ratio, centred.
fn fit(r: Rect, aspect: f32) -> Rect {
    let w = r.width().min(r.height() * aspect);
    Rect::from_center_size(r.center(), Vec2::new(w, w / aspect))
}

// ------------------------------------------------------------------- mouse

/// Half width of the mouse at height `v` (0 = front, 1 = back).
fn mouse_half(v: f32) -> f32 {
    // Slim waist, wide palm; both ends rounded off.
    const P: [(f32, f32); 6] = [(0.0, 0.80), (0.2, 0.85), (0.42, 0.80), (0.74, 0.95), (0.9, 0.92), (1.0, 0.90)];
    let i = P.iter().rposition(|p| p.0 <= v).unwrap_or(0).min(P.len() - 2);
    let (a, b) = (P[i], P[i + 1]);
    let t = ((v - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let w = a.1 + (b.1 - a.1) * t * t * (3.0 - 2.0 * t);
    let cap = |d: f32, len: f32, e: f32| (1.0 - (1.0 - (d / len).clamp(0.0, 1.0)).powf(e)).powf(1.0 / e);
    w * cap(v, 0.13, 2.6) * cap(1.0 - v, 0.30, 2.2)
}

/// Where a mouse control sits on the drawing: x in -1..1, y in 0..1.
pub fn mouse_spot(id: u8) -> Option<(f32, f32)> {
    Some(match id {
        1 => (-0.45, 0.20),
        2 => (0.45, 0.20),
        9 => (0.0, 0.085),
        3 => (0.0, 0.185),
        10 => (0.0, 0.285),
        0x34 => (-0.24, 0.185),
        0x35 => (0.24, 0.185),
        0x6A => (0.0, 0.385),
        0x60 => (0.0, 0.485),
        0x0F => (-0.92, 0.33),
        5 => (-0.75, 0.45),
        4 => (-0.75, 0.57),
        0x0E => (0.0, 0.92),
        _ => return None,
    })
}

pub fn mouse_rect(r: Rect) -> Rect {
    fit(r, 0.60)
}

pub fn mouse(p: &Painter, area: Rect, light: Light) {
    let r = mouse_rect(area);
    let at = |x: f32, y: f32| Pos2::new(r.center().x + x * r.width() / 2.0, r.top() + y * r.height());
    let n = 60;
    let edge = |i: usize, side: f32| {
        // Denser at the ends, where the outline turns quickly.
        let v = (1.0 - (std::f32::consts::PI * i as f32 / n as f32).cos()) / 2.0;
        at(side * mouse_half(v), v)
    };
    let mut line: Vec<Pos2> = (0..=n).map(|i| edge(i, 1.0)).collect();
    line.extend((0..=n).rev().map(|i| edge(i, -1.0)));
    line.push(line[0]);
    glow_line(p, &line, |i| light(0x0A, (line[i].x - r.left()) / r.width(), (line[i].y - r.top()) / r.height()));
    let mut m = Mesh::default();
    for i in 0..=n {
        let c = BODY_HI.lerp_to_gamma(BODY, i as f32 / n as f32);
        m.colored_vertex(edge(i, -1.0), c);
        m.colored_vertex(edge(i, 1.0), c);
        if i < n {
            let k = i as u32 * 2;
            m.add_triangle(k, k + 1, k + 2);
            m.add_triangle(k + 1, k + 3, k + 2);
        }
    }
    p.add(Paint::mesh(m));
    p.add(Paint::line(line, Stroke::new(1.2_f32, EDGE)));
    let s = r.width();
    let seam = Stroke::new(1.2_f32, Color32::from_rgb(0x12, 0x14, 0x18));
    // Split between the main buttons, then the wheel.
    p.line_segment([at(0.0, 0.0), at(0.0, 0.05)], seam);
    let arc: Vec<Pos2> = (0..=16)
        .map(|i| {
            let x = -0.82 + 1.64 * i as f32 / 16.0;
            at(x, 0.44 - 0.03 * (1.0 - (x / 0.82).powi(2)))
        })
        .collect();
    p.add(Paint::line(arc, seam));
    let wheel = Rect::from_center_size(at(0.0, 0.185), Vec2::new(s * 0.115, r.height() * 0.2));
    p.rect(wheel.expand(s * 0.025), s * 0.07, Color32::from_rgb(0x10, 0x12, 0x15), Stroke::NONE, StrokeKind::Inside);
    p.rect_filled(wheel, s * 0.05, Color32::from_rgb(0x32, 0x38, 0x41));
    let wc = light(0x01, 0.5, 0.2);
    for side in [wheel.left_top(), wheel.right_top()] {
        let top = side + Vec2::new(0.0, wheel.height() * 0.2);
        glow_line(p, &[top, top + Vec2::new(0.0, wheel.height() * 0.6)], |_| wc);
    }
    for y in [0.385, 0.485] {
        let b = Rect::from_center_size(at(0.0, y), Vec2::new(s * 0.11, r.height() * 0.055));
        p.rect(b, s * 0.03, BODY_HI, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
    }
    for y in [0.45, 0.57] {
        let b = Rect::from_center_size(at(-0.75, y), Vec2::new(s * 0.05, r.height() * 0.10));
        p.rect(b, s * 0.025, BODY_HI, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
    }
    // A plain ring stands in for the brand mark.
    let lc = light(0x04, 0.5, 0.75);
    let c = at(0.0, 0.75);
    for (w, a) in [(s * 0.075, 0.12), (s * 0.05, 0.22), (s * 0.022, 1.0)] {
        p.circle_stroke(c, s * 0.075, Stroke::new(w, lc.gamma_multiply(a)));
    }
}

// ---------------------------------------------------------------- keyboard

pub fn keyboard(p: &Painter, area: Rect, layout: &[KeyCap], zone: u8, light: Light) {
    if layout.is_empty() {
        return;
    }
    let (w, h) = layout.iter().fold((0.0f32, 0.0f32), |a, k| (a.0.max(k.x + k.w), a.1.max(k.y + k.h)));
    let (x0, y0) = layout.iter().fold((f32::MAX, f32::MAX), |a, k| (a.0.min(k.x), a.1.min(k.y)));
    let (w, h) = (w - x0, h - y0);
    let r = fit(area, (w + 0.8) / (h + 0.8));
    let u = r.width() / (w + 0.8);
    p.rect(r, u * 0.35, BODY, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
    let gap = (u * 0.06).max(0.6);
    for k in layout {
        let min = r.min + Vec2::new((k.x - x0 + 0.4) * u, (k.y - y0 + 0.4) * u);
        let kr = Rect::from_min_size(min, Vec2::new(k.w, k.h) * u);
        if k.shape != Shape::Key {
            if matches!(k.shape, Shape::Round) {
                p.circle_filled(kr.center(), kr.width() / 2.0 - gap, BODY_HI);
            } else if k.shape == Shape::DialPress {
                p.circle(kr.center(), kr.height() / 2.0 - gap, BODY_HI, Stroke::new(1.0_f32, EDGE));
            }
            continue;
        }
        let kr = kr.shrink(gap);
        let c = light(zone, (k.x - x0 + k.w / 2.0) / w, (k.y - y0 + k.h / 2.0) / h);
        // Light spills around the cap and shines through the legend.
        p.rect_filled(kr.expand(gap * 1.6), u * 0.16, c.gamma_multiply(0.55));
        p.rect_filled(kr, u * 0.13, Color32::from_rgb(0x17, 0x1a, 0x1f));
        let legend = Rect::from_center_size(kr.center(), Vec2::new((kr.width() * 0.42).min(u * 0.9), u * 0.16));
        p.rect_filled(legend, u * 0.08, c);
    }
}

// ------------------------------------------------------------------- others

/// Any device, fitted into `area`.
pub fn device(p: &Painter, area: Rect, model: &Model, layout: &[KeyCap], light: Light) {
    let zone = model.zones.first().map(|z| z.0).unwrap_or(0);
    let lit = |x: f32, y: f32| light(zone, x, y);
    match model.kind {
        Kind::Mouse => mouse(p, area, light),
        Kind::Keyboard => keyboard(p, area, layout, zone, light),
        Kind::Laptop => {
            let r = fit(area, 1.55);
            let screen = Rect::from_min_max(r.min + Vec2::new(r.width() * 0.1, 0.0), Pos2::new(r.right() - r.width() * 0.1, r.center().y - 2.0));
            p.rect(screen, 5.0, Color32::from_rgb(0x10, 0x12, 0x15), Stroke::new(2.0_f32, EDGE), StrokeKind::Inside);
            keyboard(p, Rect::from_min_max(Pos2::new(r.left(), r.center().y), r.max), layout, zone, light);
        }
        Kind::Keypad => {
            let r = fit(area, 0.85);
            p.rect(r, r.width() * 0.12, BODY, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
            let u = r.width() * 0.17;
            for i in 0..20 {
                let (cx, cy) = (i % 5, i / 5);
                let c = r.min + Vec2::new(r.width() * 0.14 + cx as f32 * u * 1.06, r.height() * 0.14 + cy as f32 * u * 1.06);
                let k = Rect::from_center_size(c, Vec2::splat(u * 0.86));
                let col = lit(cx as f32 / 4.0, cy as f32 / 3.0);
                p.rect_filled(k.expand(1.5), 4.0, col.gamma_multiply(0.55));
                p.rect_filled(k, 3.0, Color32::from_rgb(0x17, 0x1a, 0x1f));
                p.circle_filled(c, u * 0.1, col);
            }
        }
        Kind::Mousepad => {
            let r = fit(area.shrink(8.0), 1.5);
            glow_outline(p, r, 14.0, zone, light);
            p.rect_filled(r.shrink(2.0), 12.0, BODY);
        }
        Kind::Headset => {
            let r = fit(area.shrink(6.0), 1.0);
            let s = r.width();
            let c = Pos2::new(r.center().x, r.top() + s * 0.48);
            let band: Vec<Pos2> = (0..=30).map(|i| c + s * 0.38 * Vec2::angled(std::f32::consts::PI * (1.0 + i as f32 / 30.0))).collect();
            p.add(Paint::line(band.clone(), Stroke::new(s * 0.09, BODY_HI)));
            p.add(Paint::line(band, Stroke::new(s * 0.02, EDGE)));
            for side in [-1.0f32, 1.0] {
                let cup = Rect::from_center_size(c + Vec2::new(side * s * 0.38, s * 0.16), Vec2::new(s * 0.2, s * 0.38));
                p.rect(cup, s * 0.09, BODY, Stroke::new(1.2_f32, EDGE), StrokeKind::Inside);
                let col = lit(0.5 + side * 0.5, 0.6);
                for (w, a) in [(s * 0.06, 0.12), (s * 0.035, 0.25), (s * 0.014, 1.0)] {
                    p.circle_stroke(cup.center(), s * 0.055, Stroke::new(w, col.gamma_multiply(a)));
                }
            }
        }
        Kind::Speaker => {
            let r = fit(area.shrink(6.0), 5.0);
            let y = r.bottom() + 5.0;
            let under: Vec<Pos2> = (0..=24).map(|i| Pos2::new(r.left() + 10.0 + (r.width() - 20.0) * i as f32 / 24.0, y)).collect();
            glow_line(p, &under, |i| lit(i as f32 / 23.0, 1.0));
            p.rect(r, r.height() * 0.3, BODY, Stroke::new(1.2_f32, EDGE), StrokeKind::Inside);
            for i in 0..14 {
                let x = r.left() + r.width() * (0.1 + 0.8 * i as f32 / 13.0);
                p.line_segment([Pos2::new(x, r.top() + r.height() * 0.3), Pos2::new(x, r.bottom() - r.height() * 0.3)], Stroke::new(1.5_f32, EDGE));
            }
        }
        Kind::Strip | Kind::Light => {
            let r = fit(area.shrink(6.0), 3.2);
            let n = 13;
            for row in 0..3 {
                let y = r.top() + r.height() * (0.2 + 0.3 * row as f32);
                let bar = Rect::from_center_size(Pos2::new(r.center().x, y), Vec2::new(r.width(), r.height() * 0.15));
                p.rect_filled(bar, bar.height() / 2.0, BODY_HI);
                for i in 0..n {
                    let x = i as f32 / (n - 1) as f32;
                    let at = Pos2::new(bar.left() + bar.height() + x * (bar.width() - 2.0 * bar.height()), y);
                    glow_dot(p, at, bar.height() * 0.3, lit(x, row as f32 / 2.0));
                }
            }
        }
        Kind::Monitor => {
            let r = fit(area.shrink(6.0), 1.5);
            let screen = Rect::from_min_max(r.min, Pos2::new(r.right(), r.bottom() - r.height() * 0.2));
            p.rect(screen, 5.0, Color32::from_rgb(0x10, 0x12, 0x15), Stroke::new(3.0_f32, EDGE), StrokeKind::Inside);
            let foot = Pos2::new(r.center().x, r.bottom() - 6.0);
            p.line_segment([screen.center_bottom(), foot], Stroke::new(8.0_f32, BODY_HI));
            let line: Vec<Pos2> = (0..=10).map(|i| foot + Vec2::new((i as f32 - 5.0) * r.width() * 0.04, 0.0)).collect();
            glow_line(p, &line, |i| lit(i as f32 / 9.0, 1.0));
        }
        Kind::Microphone => {
            let r = fit(area.shrink(4.0), 0.55);
            let head = Rect::from_min_size(r.min + Vec2::new(r.width() * 0.2, 0.0), Vec2::new(r.width() * 0.6, r.height() * 0.6));
            p.rect(head, head.width() / 2.0, BODY_HI, Stroke::new(1.2_f32, EDGE), StrokeKind::Inside);
            for y in 0..5 {
                for x in 0..3 {
                    let at = head.min + Vec2::new(head.width() * (0.3 + 0.2 * x as f32), head.height() * (0.25 + 0.12 * y as f32));
                    p.circle_filled(at, r.width() * 0.035, lit(x as f32 / 2.0, y as f32 / 4.0));
                }
            }
            p.line_segment([head.center_bottom(), Pos2::new(r.center().x, r.bottom())], Stroke::new(4.0_f32, EDGE));
            p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(4.0_f32, EDGE));
        }
        Kind::Cooler => {
            let r = fit(area.shrink(10.0), 1.0);
            let ring: Vec<Pos2> = (0..=48).map(|i| r.center() + r.width() * 0.45 * Vec2::angled(std::f32::consts::TAU * i as f32 / 48.0)).collect();
            glow_line(p, &ring, |i| lit(i as f32 / 47.0, 0.5));
            p.circle(r.center(), r.width() * 0.13, BODY_HI, Stroke::new(1.2_f32, EDGE));
            for i in 0..7 {
                let a = std::f32::consts::TAU * i as f32 / 7.0;
                p.line_segment([r.center() + r.width() * 0.15 * Vec2::angled(a), r.center() + r.width() * 0.38 * Vec2::angled(a + 0.5)], Stroke::new(r.width() * 0.07, BODY_HI));
            }
        }
        Kind::Accessory => {
            let r = fit(area.shrink(10.0), 1.35);
            let base = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - r.height() * 0.32), r.max);
            glow_outline(p, base, base.height() * 0.45, zone, light);
            p.rect_filled(base.shrink(2.0), base.height() * 0.42, BODY);
            let post = Rect::from_center_size(Pos2::new(r.center().x, r.top() + r.height() * 0.38), Vec2::new(r.width() * 0.16, r.height() * 0.72));
            p.rect(post, 8.0, BODY_HI, Stroke::new(1.0_f32, EDGE), StrokeKind::Inside);
        }
    }
}

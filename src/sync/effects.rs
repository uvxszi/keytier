//! Colours for a point on the desk at a moment in time. Everything is a pure
//! function, so previews in the window and the real devices always agree.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncEffect {
    Solid,
    Gradient,
    Breathing,
    Spectrum,
    Wave,
    Aurora,
    Ember,
    Starlight,
    /// Every light dark.
    Off,
}

impl SyncEffect {
    pub const ALL: [SyncEffect; 9] = [
        SyncEffect::Solid,
        SyncEffect::Gradient,
        SyncEffect::Breathing,
        SyncEffect::Spectrum,
        SyncEffect::Wave,
        SyncEffect::Aurora,
        SyncEffect::Ember,
        SyncEffect::Starlight,
        SyncEffect::Off,
    ];
    pub fn label(self) -> &'static str {
        match self {
            SyncEffect::Solid => "Solid",
            SyncEffect::Gradient => "Gradient",
            SyncEffect::Breathing => "Breathing",
            SyncEffect::Spectrum => "Spectrum",
            SyncEffect::Wave => "Wave",
            SyncEffect::Aurora => "Aurora",
            SyncEffect::Ember => "Ember",
            SyncEffect::Starlight => "Starlight",
            SyncEffect::Off => "Off",
        }
    }
    pub fn from_label(s: &str) -> Option<SyncEffect> {
        Self::ALL.into_iter().find(|e| e.label().eq_ignore_ascii_case(s))
    }
    /// How many of the two colours it uses.
    pub fn colors(self) -> usize {
        match self {
            SyncEffect::Solid | SyncEffect::Breathing => 1,
            SyncEffect::Spectrum | SyncEffect::Wave | SyncEffect::Off => 0,
            _ => 2,
        }
    }
    pub fn moves(self) -> bool {
        !matches!(self, SyncEffect::Solid | SyncEffect::Off)
    }
}

pub fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let f = |n: f32| {
        let k = (n + h) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)]
}

pub fn to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if max == 0.0 { 0.0 } else { d / max }, max]
}

pub fn bytes(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t.clamp(0.0, 1.0))
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    a.map(|v| v * k)
}

/// Repeatable pseudo-random number in 0..1 for a cell.
fn noise(a: i32, b: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0xC2B2_AE3D);
    ((h ^ (h >> 13)) & 0xFFFF) as f32 / 65535.0
}

/// `x`, `y` in 0..1 across the device, `t` in seconds, already scaled by speed.
pub fn color(e: SyncEffect, colors: &[[u8; 3]; 2], x: f32, y: f32, t: f32) -> [u8; 3] {
    let c = colors.map(|c| c.map(|v| v as f32 / 255.0));
    let tau = std::f32::consts::TAU;
    bytes(match e {
        SyncEffect::Solid => c[0],
        SyncEffect::Off => [0.0; 3],
        SyncEffect::Gradient => mix(c[0], c[1], 0.5 - 0.5 * ((x + y * 0.25 - t * 0.12) * tau * 0.5).cos()),
        SyncEffect::Breathing => {
            let k = 0.5 - 0.5 * (t * tau * 0.25).cos();
            scale(c[0], 0.04 + 0.96 * k * k)
        }
        SyncEffect::Spectrum => hsv(t * 0.1, 1.0, 1.0),
        SyncEffect::Wave => hsv(x * 0.8 + y * 0.15 - t * 0.25, 1.0, 1.0),
        SyncEffect::Aurora => {
            let a = (x * 5.0 + t * 0.7).sin() + (x * 3.1 - t * 0.45 + y * 2.0).sin();
            let glow = 0.35 + 0.65 * (0.5 + 0.5 * (x * 7.0 - t * 0.9 + y * 3.0).sin());
            scale(mix(c[0], c[1], 0.5 + 0.25 * a), glow)
        }
        SyncEffect::Ember => {
            let (cx, step) = ((x * 24.0) as i32, t * 6.0);
            let (i, f) = (step.floor() as i32, step.fract());
            let n = noise(cx, i) * (1.0 - f) + noise(cx, i + 1) * f;
            let heat = ((0.35 + 0.65 * y) * (0.45 + 0.75 * n)).clamp(0.0, 1.0);
            scale(mix(c[1], c[0], heat), heat)
        }
        SyncEffect::Starlight => {
            let cell = (x * 40.0) as i32 * 31 + (y * 12.0) as i32;
            let phase = noise(cell, 7) * 9.0;
            let round = ((t + phase) / 3.0).floor();
            let f = ((t + phase) / 3.0).fract();
            let lit = noise(cell, round as i32) > 0.62;
            let k = if lit { (f * std::f32::consts::PI).sin().powi(2) } else { 0.0 };
            mix(scale(c[1], 0.08), c[0], k)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_roundtrip() {
        for c in [[255, 0, 0], [0, 255, 0], [0, 0, 255], [61, 220, 132], [255, 255, 255], [0, 0, 0], [12, 200, 199]] {
            let [h, s, v] = to_hsv(c);
            assert_eq!(bytes(hsv(h, s, v)), c);
        }
    }

    #[test]
    fn effects_are_repeatable_and_move_when_they_say_so() {
        let c = [[255, 80, 0], [0, 40, 255]];
        for e in SyncEffect::ALL {
            let at = |t: f32| (0..50).map(|i| color(e, &c, i as f32 / 49.0, 0.5, t)).collect::<Vec<_>>();
            assert_eq!(at(1.0), at(1.0), "{e:?}");
            assert_eq!(at(1.0) != at(2.3), e.moves(), "{e:?}");
            assert_eq!(SyncEffect::from_label(e.label()), Some(e));
        }
        assert_eq!(color(SyncEffect::Solid, &c, 0.3, 0.2, 9.0), c[0]);
    }
}

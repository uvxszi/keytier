//! Supported devices and their physical layout.

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::actions::{Action, DpiAction, ProfileAction, mods};
use crate::catalog::CATALOG;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Keyboard,
    Laptop,
    Keypad,
    Mousepad,
    Headset,
    Speaker,
    Strip,
    Light,
    Monitor,
    Microphone,
    Cooler,
    Accessory,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Mouse => "Mouse",
            Kind::Keyboard => "Keyboard",
            Kind::Laptop => "Laptop",
            Kind::Keypad => "Keypad",
            Kind::Mousepad => "Mouse mat",
            Kind::Headset => "Headset",
            Kind::Speaker => "Speaker",
            Kind::Strip => "LED controller",
            Kind::Light => "Light",
            Kind::Monitor => "Monitor",
            Kind::Microphone => "Microphone",
            Kind::Cooler => "Cooler",
            Kind::Accessory => "Accessory",
        }
    }
    /// Has keys that are drawn as a keyboard.
    pub fn has_keys(self) -> bool {
        matches!(self, Kind::Keyboard | Kind::Laptop)
    }
}

/// Which command family sets the lighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    /// Class 0x0F, per region (2017 and later). Can describe itself.
    Extended,
    /// Class 0x03 whole-device effects (Chroma, 2014 - 2018, Blade laptops).
    Standard,
    /// Class 0x03 per-LED state / colour / effect (older mice and keypads).
    Classic,
    /// Kraken headsets: their own 37-byte memory writes.
    Kraken,
    /// No lighting.
    Dark,
}

/// One row of the catalogue (see `catalog.rs`).
pub struct Entry(
    pub u16,
    pub &'static str,
    pub Kind,
    pub Light,
    pub u8,
    pub u8,
    pub u8,
    pub u8,
    pub u16,
    pub u16,
    pub &'static [(u8, &'static str)],
);

#[derive(Clone)]
pub struct Button {
    pub id: u8,
    pub name: &'static str,
    pub default: fn() -> Action,
}

#[derive(Clone)]
pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub kind: Kind,
    pub max_dpi: u16,
    pub buttons: &'static [Button],
    /// Lighting zones: (region id, name).
    pub zones: &'static [(u8, &'static str)],
    /// Polling rates the device accepts.
    pub polling: &'static [u16],
    /// Keyboard uses the "USB high speed polling" command (up to 8000 Hz).
    pub high_speed_polling: bool,
    pub analog: bool,
    pub has_scroll_modes: bool,
    /// Keys can be remapped separately while Fn is held (stored on the device).
    pub fn_layer: bool,
    /// Snap Tap (last-input priority between two keys).
    pub snap_tap: bool,
    /// Factory DPI stages, used by "reset to default".
    pub default_dpi: &'static [u16],
    pub light: Light,
    /// Transaction id the firmware expects.
    pub txid: u8,
    /// USB interface that takes commands (255 = find it by asking).
    pub iface: u8,
    /// Per-LED matrix.
    pub rows: u8,
    pub cols: u8,
    /// LEDs of each region, same order as `zones` (rows, cols), if known.
    pub region_leds: &'static [(u8, u8)],
    /// Effect codes the device reports (empty = go by protocol).
    pub effects: &'static [u8],
    /// Every feature was checked on this exact model.
    pub tested: bool,
}

pub static MODELS: &[Model] = &[
    Model {
        pid: 0x0099,
        name: "Razer Basilisk V3",
        kind: Kind::Mouse,
        max_dpi: 26000,
        buttons: &[
            Button { id: 1, name: "Left button", default: || Action::Mouse(1) },
            Button { id: 2, name: "Right button", default: || Action::Mouse(2) },
            Button { id: 3, name: "Wheel click", default: || Action::Mouse(3) },
            Button { id: 9, name: "Wheel up", default: || Action::Mouse(9) },
            Button { id: 10, name: "Wheel down", default: || Action::Mouse(10) },
            Button { id: 0x34, name: "Wheel tilt left", default: || Action::TurboButton { button: 104, period_ms: 20 } },
            Button { id: 0x35, name: "Wheel tilt right", default: || Action::TurboButton { button: 105, period_ms: 20 } },
            Button { id: 5, name: "Side button front", default: || Action::Mouse(5) },
            Button { id: 4, name: "Side button back", default: || Action::Mouse(4) },
            Button { id: 0x0F, name: "Sensitivity clutch", default: || Action::Clutch(400, 400) },
            Button { id: 0x60, name: "DPI button (top)", default: || Action::Dpi(DpiAction::CycleUp) },
            Button { id: 0x6A, name: "Scroll mode button", default: || Action::ScrollMode },
            Button { id: 0x0E, name: "Profile button (bottom)", default: || Action::Profile(ProfileAction::CycleUp) },
        ],
        zones: &[(4, "Logo"), (1, "Scroll wheel"), (10, "Underglow")],
        polling: &[125, 500, 1000],
        high_speed_polling: false,
        analog: false,
        has_scroll_modes: true,
        fn_layer: false,
        snap_tap: false,
        default_dpi: &[400, 800, 1600, 3200, 6400],
        light: Light::Extended,
        txid: 0x1f,
        iface: 3,
        rows: 1,
        cols: 11,
        region_leds: &[(1, 1), (1, 1), (1, 9)],
        // As its firmware lists them: it can't store Breathing.
        effects: &[0, 1, 3, 4],
        tested: true,
    },
    Model {
        pid: 0x02A6,
        name: "Razer Huntsman V3 Pro",
        kind: Kind::Keyboard,
        max_dpi: 0,
        buttons: &[],
        zones: &[(5, "Keyboard")],
        polling: &[125, 250, 500, 1000, 2000, 4000, 8000],
        high_speed_polling: true,
        analog: true,
        has_scroll_modes: false,
        fn_layer: true,
        snap_tap: true,
        default_dpi: &[],
        light: Light::Extended,
        txid: 0x1f,
        iface: 3,
        rows: 6,
        cols: 22,
        region_leds: &[(6, 22)],
        effects: &[0, 1, 2, 3, 4, 5, 7],
        tested: true,
    },
];

/// Buttons every Razer mouse numbers the same way. A model that isn't
/// verified only shows the ones its firmware answers for.
static COMMON_BUTTONS: &[Button] = &[
    Button { id: 1, name: "Left button", default: || Action::Mouse(1) },
    Button { id: 2, name: "Right button", default: || Action::Mouse(2) },
    Button { id: 3, name: "Wheel click", default: || Action::Mouse(3) },
    Button { id: 9, name: "Wheel up", default: || Action::Mouse(9) },
    Button { id: 10, name: "Wheel down", default: || Action::Mouse(10) },
    Button { id: 5, name: "Side button front", default: || Action::Mouse(5) },
    Button { id: 4, name: "Side button back", default: || Action::Mouse(4) },
    Button { id: 0x60, name: "DPI button (top)", default: || Action::Dpi(DpiAction::CycleUp) },
];

/// Analog keyboards built on the same firmware family as the Huntsman V3 Pro.
const HUNTSMAN_V3_FAMILY: &[u16] = &[0x02A7, 0x02B0, 0x02CF, 0x02EA];

const FAST_POLLING: &[u16] = &[125, 250, 500, 1000, 2000, 4000, 8000];

fn from_entry(e: &Entry) -> Model {
    let v3 = HUNTSMAN_V3_FAMILY.contains(&e.0);
    let fast = v3 || e.9 >= 8000;
    Model {
        pid: e.0,
        name: e.1,
        kind: e.2,
        max_dpi: if e.2 == Kind::Mouse && e.8 == 0 { 16000 } else { e.8 },
        buttons: if e.2 == Kind::Mouse { COMMON_BUTTONS } else { &[] },
        zones: e.10,
        polling: if fast { FAST_POLLING } else { &[125, 500, 1000] },
        high_speed_polling: fast,
        analog: v3,
        has_scroll_modes: e.2 == Kind::Mouse,
        fn_layer: v3,
        snap_tap: v3,
        default_dpi: &[],
        light: e.3,
        txid: e.4,
        iface: e.5,
        rows: e.6,
        cols: e.7,
        region_leds: &[],
        effects: &[],
        tested: false,
    }
}

/// Models are referenced as `&'static`; the few that are built at run time
/// are kept for the life of the process, one per distinct result.
fn intern(m: Model) -> &'static Model {
    static SEEN: Mutex<Vec<&'static Model>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let same = |a: &Model| {
        a.pid == m.pid && a.name == m.name && a.kind == m.kind && a.light == m.light && a.txid == m.txid
            && a.zones == m.zones && a.effects == m.effects && a.region_leds == m.region_leds && a.high_speed_polling == m.high_speed_polling
    };
    if let Some(a) = seen.iter().find(|a| same(a)) {
        return a;
    }
    let l: &'static Model = Box::leak(Box::new(m));
    seen.push(l);
    l
}

/// The model for a USB product id: verified models first, then the catalogue.
pub fn model_for(pid: u16) -> Option<&'static Model> {
    if let Some(m) = MODELS.iter().find(|m| m.pid == pid) {
        return Some(m);
    }
    let i = CATALOG.binary_search_by_key(&pid, |e| e.0).ok()?;
    Some(intern(from_entry(&CATALOG[i])))
}

/// A Razer device that isn't in the catalogue (newer than this version).
/// It gets whatever it answers for.
pub fn unknown_model(pid: u16, name: &str, kind: Kind) -> &'static Model {
    static NAMES: Mutex<BTreeMap<u16, &'static str>> = Mutex::new(BTreeMap::new());
    let name: &'static str = {
        let mut n = NAMES.lock().unwrap_or_else(|e| e.into_inner());
        n.entry(pid).or_insert_with(|| {
            let t = name.trim();
            let full = match t {
                "" => format!("Razer {} ({pid:04X})", kind.label().to_lowercase()),
                t if t.starts_with("Razer") => t.to_string(),
                t => format!("Razer {t}"),
            };
            Box::leak(full.into_boxed_str())
        })
    };
    let zones: &[(u8, &str)] = if kind.has_keys() { &[(5, "Keyboard")] } else { &[(0, "Lighting")] };
    intern(from_entry(&Entry(pid, name, kind, Light::Extended, 0x1f, 255, 0, 0, 0, 0, zones)))
}

/// Name of a lighting region reported by the firmware.
pub fn region_name(id: u8, kind: Kind) -> &'static str {
    match id {
        0x01 => "Scroll wheel",
        0x04 => "Logo",
        0x05 if kind.has_keys() => "Keyboard",
        0x05 if kind == Kind::Keypad => "Keypad",
        0x05 => "Backlight",
        0x0A => "Underglow",
        0x10 => "Right side",
        0x11 => "Left side",
        0x1A => "Channel 1",
        0x1B => "Channel 2",
        0x1C => "Channel 3",
        0x1D => "Channel 4",
        0x1E => "Channel 5",
        0x1F => "Channel 6",
        0x20 => "Charging",
        0x21 => "Fast charging",
        0x22 => "Fully charged",
        _ => "Lighting",
    }
}

/// What the firmware said about its lighting: (region, rows, cols) and the
/// effects every region supports.
pub fn with_discovery(base: &'static Model, txid: u8, regions: &[(u8, u8, u8)], effects: &[u8], fast: bool) -> &'static Model {
    if base.tested || (regions.is_empty() && txid == base.txid && fast == base.high_speed_polling) {
        return base;
    }
    let mut m = base.clone();
    m.txid = txid;
    if fast {
        m.high_speed_polling = true;
        m.polling = FAST_POLLING;
    }
    if !regions.is_empty() {
        // Answering this command means it speaks the newer protocol.
        m.light = Light::Extended;
        m.zones = Box::leak(regions.iter().map(|r| (r.0, region_name(r.0, m.kind))).collect::<Vec<_>>().into_boxed_slice());
        m.region_leds = Box::leak(regions.iter().map(|r| (r.1, r.2)).collect::<Vec<_>>().into_boxed_slice());
        m.effects = Box::leak(effects.to_vec().into_boxed_slice());
    }
    intern(m)
}

/// How much of a full-size board a keyboard has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Full,
    Tkl,
    Compact,
}

impl Model {
    pub fn form(&self) -> Form {
        let n = self.name;
        if n.contains("Mini") || (self.rows > 0 && self.rows <= 5) {
            Form::Compact
        } else if self.kind == Kind::Laptop || n.contains("TKL") || n.contains("Tournament") || n.contains("75%") || (1..=19).contains(&self.cols) {
            Form::Tkl
        } else {
            Form::Full
        }
    }

    /// Keys to draw. `present` = key ids the firmware reported (may be empty).
    pub fn layout(&self, present: &BTreeMap<u8, Action>) -> Vec<KeyCap> {
        if !self.kind.has_keys() {
            return vec![];
        }
        let mut v = huntsman_v3_pro_layout();
        if self.pid == 0x02A6 || self.pid == 0x02CF {
            return v;
        }
        let form = self.form();
        v.retain(|k| {
            k.shape == Shape::Key
                && match form {
                    Form::Full => true,
                    Form::Tkl => k.x < 18.4,
                    Form::Compact => k.x < 15.0 && k.y > 1.0,
                }
        });
        if form == Form::Compact {
            // Compact boards put Esc where the ` key is.
            if let Some(k) = v.iter_mut().find(|k| k.id == 1) {
                *k = self::k(110, "Esc", k.x, k.y, 1.0, 0x29);
            }
        }
        // The firmware's own key list is the last word, when it is plausible.
        let known = v.iter().filter(|k| present.contains_key(&k.id)).count();
        if known * 2 > v.len() {
            v.retain(|k| present.contains_key(&k.id) || !k.remappable);
        }
        v
    }

    /// Effects to offer, best known for this model.
    pub fn offers(&self, code: u8) -> bool {
        match self.light {
            Light::Dark => false,
            Light::Extended if !self.effects.is_empty() => self.effects.contains(&code),
            Light::Extended if self.kind.has_keys() => matches!(code, 0 | 1 | 2 | 3 | 4 | 5 | 7),
            Light::Extended => matches!(code, 0..=3),
            Light::Standard if self.kind.has_keys() => matches!(code, 0..=5),
            Light::Standard => matches!(code, 0..=4),
            Light::Classic | Light::Kraken => matches!(code, 0..=3),
        }
    }

    /// LEDs that can be coloured one by one.
    pub fn led_count(&self) -> usize {
        self.rows as usize * self.cols as usize
    }
}

/// How a control is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Key,
    /// Small round button.
    Round,
    /// The multi-function dial: three parts share one circle.
    DialLeft,
    DialPress,
    DialRight,
}

/// One key on the drawn keyboard.
pub struct KeyCap {
    pub id: u8,
    pub label: &'static str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Factory function of the key.
    pub default: Action,
    /// Has an analog switch (actuation / rapid trigger apply).
    pub analog: bool,
    /// Can be remapped from the UI.
    pub remappable: bool,
    pub shape: Shape,
    /// Longer name for the inspector (labels on the drawing are short).
    pub name: &'static str,
}

impl KeyCap {
    /// Factory function of the key while Fn is held.
    pub fn fn_default(&self) -> Action {
        let razer = |c| Action::Razer(c);
        match self.id {
            16 => razer(0x70),  // Tab: actuation adjustment
            30 => razer(0x71),  // Caps: rapid trigger adjustment
            44 => razer(0x75),  // Left Shift: Snap Tap toggle
            119 => razer(5),    // F8
            120 => razer(4),    // F9: macro recording
            121 => razer(3),    // F10: gaming mode
            122 => razer(9),    // F11: lighting down
            123 => razer(8),    // F12: lighting up
            126 => Action::Power(130), // Pause: sleep
            75 | 76 | 80 | 81 | 85 | 86 => Action::Raw { fn_id: crate::actions::fnid::PROFILE, data: vec![3] },
            _ => self.default.clone(),
        }
    }
}

fn k(id: u8, label: &'static str, x: f32, y: f32, w: f32, usage: u8) -> KeyCap {
    KeyCap { id, label, x, y, w, h: 1.0, default: Action::Key { mods: 0, usage }, analog: true, remappable: true, shape: Shape::Key, name: label }
}
fn m(id: u8, label: &'static str, x: f32, y: f32, w: f32, modifier: u8) -> KeyCap {
    KeyCap { id, label, x, y, w, h: 1.0, default: Action::Key { mods: modifier, usage: 0 }, analog: true, remappable: true, shape: Shape::Key, name: label }
}
#[allow(clippy::too_many_arguments)]
fn control(id: u8, label: &'static str, name: &'static str, x: f32, y: f32, w: f32, h: f32, shape: Shape, default: Action, remappable: bool) -> KeyCap {
    KeyCap { id, label, x, y, w, h, default, analog: false, remappable, shape, name }
}

/// Key ids of the dial and media button (Huntsman V3 Pro).
pub mod dial {
    pub const PRESS: u8 = 200;
    pub const LEFT: u8 = 206;
    pub const RIGHT: u8 = 204;
    pub const MEDIA: u8 = 205;
    pub const MEDIA_DOUBLE: u8 = 202;
    pub const MEDIA_TRIPLE: u8 = 201;
    pub const SIDE_LEFT: u8 = 215;
    pub const SIDE_RIGHT: u8 = 216;
}

/// Full-size ANSI layout of the Huntsman V3 Pro, using Razer key ids.
pub fn huntsman_v3_pro_layout() -> Vec<KeyCap> {
    let mut v = Vec::with_capacity(120);
    // Function row
    v.push(k(110, "Esc", 0.0, 0.0, 1.0, 0x29));
    let f = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
    for (i, name) in f.iter().enumerate() {
        let group = (i / 4) as f32;
        let x = 2.0 + i as f32 + group * 0.5;
        v.push(k(112 + i as u8, name, x, 0.0, 1.0, 0x3A + i as u8));
    }
    v.push(k(124, "PrtSc", 15.25, 0.0, 1.0, 0x46));
    v.push(k(125, "ScrLk", 16.25, 0.0, 1.0, 0x47));
    v.push(k(126, "Pause", 17.25, 0.0, 1.0, 0x48));
    // Top right, like the real keyboard: two round buttons, the media
    // button and the multi-function dial.
    let (bx, by, bd, step) = (18.55, 0.2, 0.62, 0.74);
    v.push(control(dial::SIDE_LEFT, "", "Round button 1 (left)", bx, by, bd, bd, Shape::Round, Action::Razer(0xF6), true));
    v.push(control(dial::SIDE_RIGHT, "", "Round button 2", bx + step, by, bd, bd, Shape::Round, Action::Razer(0xF7), true));
    v.push(control(dial::MEDIA, "⏯", "Media button", bx + 2.0 * step, by, bd, bd, Shape::Round, Action::Media(0xCD), true));
    // Dial: one circle (diameter 1.5) split into turn-left / press / turn-right.
    let (cx, cy, r) = (21.62, 0.1, 0.88);
    let third = 2.0 * r / 3.0;
    v.push(control(dial::LEFT, "⟲", "Dial: turn left", cx - r, cy - r, third, 2.0 * r, Shape::DialLeft, Action::Media(0xEA), true));
    v.push(control(dial::PRESS, "", "Dial: press", cx - r + third, cy - r, third, 2.0 * r, Shape::DialPress, Action::Media(0xE2), true));
    v.push(control(dial::RIGHT, "⟳", "Dial: turn right", cx - r + 2.0 * third, cy - r, third, 2.0 * r, Shape::DialRight, Action::Media(0xE9), true));

    // Number row
    let y = 1.25;
    v.push(k(1, "`", 0.0, y, 1.0, 0x35));
    let nums = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
    for (i, n) in nums.iter().enumerate() {
        v.push(k(2 + i as u8, n, 1.0 + i as f32, y, 1.0, 0x1E + i as u8));
    }
    v.push(k(12, "-", 11.0, y, 1.0, 0x2D));
    v.push(k(13, "=", 12.0, y, 1.0, 0x2E));
    v.push(k(15, "Backspace", 13.0, y, 2.0, 0x2A));
    v.push(k(75, "Ins", 15.25, y, 1.0, 0x49));
    v.push(k(80, "Home", 16.25, y, 1.0, 0x4A));
    v.push(k(85, "PgUp", 17.25, y, 1.0, 0x4B));
    v.push(k(90, "Num", 18.5, y, 1.0, 0x53));
    v.push(k(95, "/", 19.5, y, 1.0, 0x54));
    v.push(k(100, "*", 20.5, y, 1.0, 0x55));
    v.push(k(105, "-", 21.5, y, 1.0, 0x56));

    // QWERTY row
    let y = 2.25;
    v.push(k(16, "Tab", 0.0, y, 1.5, 0x2B));
    let q = [("Q", 0x14), ("W", 0x1A), ("E", 0x08), ("R", 0x15), ("T", 0x17), ("Y", 0x1C), ("U", 0x18), ("I", 0x0C), ("O", 0x12), ("P", 0x13)];
    for (i, (n, u)) in q.iter().enumerate() {
        v.push(k(17 + i as u8, n, 1.5 + i as f32, y, 1.0, *u));
    }
    v.push(k(27, "[", 11.5, y, 1.0, 0x2F));
    v.push(k(28, "]", 12.5, y, 1.0, 0x30));
    v.push(k(29, "\\", 13.5, y, 1.5, 0x31));
    v.push(k(76, "Del", 15.25, y, 1.0, 0x4C));
    v.push(k(81, "End", 16.25, y, 1.0, 0x4D));
    v.push(k(86, "PgDn", 17.25, y, 1.0, 0x4E));
    v.push(k(91, "7", 18.5, y, 1.0, 0x5F));
    v.push(k(96, "8", 19.5, y, 1.0, 0x60));
    v.push(k(101, "9", 20.5, y, 1.0, 0x61));
    let mut plus = k(106, "+", 21.5, y, 1.0, 0x57);
    plus.h = 2.0;
    v.push(plus);

    // Home row
    let y = 3.25;
    v.push(k(30, "Caps", 0.0, y, 1.75, 0x39));
    let a = [("A", 0x04), ("S", 0x16), ("D", 0x07), ("F", 0x09), ("G", 0x0A), ("H", 0x0B), ("J", 0x0D), ("K", 0x0E), ("L", 0x0F)];
    for (i, (n, u)) in a.iter().enumerate() {
        v.push(k(31 + i as u8, n, 1.75 + i as f32, y, 1.0, *u));
    }
    v.push(k(40, ";", 10.75, y, 1.0, 0x33));
    v.push(k(41, "'", 11.75, y, 1.0, 0x34));
    v.push(k(43, "Enter", 12.75, y, 2.25, 0x28));
    v.push(k(92, "4", 18.5, y, 1.0, 0x5C));
    v.push(k(97, "5", 19.5, y, 1.0, 0x5D));
    v.push(k(102, "6", 20.5, y, 1.0, 0x5E));

    // Shift row
    let y = 4.25;
    v.push(m(44, "Shift", 0.0, y, 2.25, mods::LSHIFT));
    let z = [("Z", 0x1D), ("X", 0x1B), ("C", 0x06), ("V", 0x19), ("B", 0x05), ("N", 0x11), ("M", 0x10)];
    for (i, (n, u)) in z.iter().enumerate() {
        v.push(k(46 + i as u8, n, 2.25 + i as f32, y, 1.0, *u));
    }
    v.push(k(53, ",", 9.25, y, 1.0, 0x36));
    v.push(k(54, ".", 10.25, y, 1.0, 0x37));
    v.push(k(55, "/", 11.25, y, 1.0, 0x38));
    v.push(m(57, "Shift", 12.25, y, 2.75, mods::RSHIFT));
    v.push(k(83, "↑", 16.25, y, 1.0, 0x52));
    v.push(k(93, "1", 18.5, y, 1.0, 0x59));
    v.push(k(98, "2", 19.5, y, 1.0, 0x5A));
    v.push(k(103, "3", 20.5, y, 1.0, 0x5B));
    let mut ent = k(108, "Ent", 21.5, y, 1.0, 0x58);
    ent.h = 2.0;
    v.push(ent);

    // Bottom row
    let y = 5.25;
    v.push(m(58, "Ctrl", 0.0, y, 1.25, mods::LCTRL));
    v.push(m(127, "Win", 1.25, y, 1.25, mods::LWIN));
    v.push(m(60, "Alt", 2.5, y, 1.25, mods::LALT));
    v.push(k(61, "Space", 3.75, y, 6.25, 0x2C));
    v.push(m(62, "Alt", 10.0, y, 1.25, mods::RALT));
    let mut fnk = KeyCap {
        id: 59,
        label: "Fn",
        x: 11.25,
        y,
        w: 1.25,
        h: 1.0,
        default: Action::Razer(1),
        analog: true,
        remappable: false,
        shape: Shape::Key,
        name: "Fn",
    };
    fnk.analog = true;
    v.push(fnk);
    v.push(k(129, "Menu", 12.5, y, 1.25, 0x65));
    v.push(m(64, "Ctrl", 13.75, y, 1.25, mods::RCTRL));
    v.push(k(79, "←", 15.25, y, 1.0, 0x50));
    v.push(k(84, "↓", 16.25, y, 1.0, 0x51));
    v.push(k(89, "→", 17.25, y, 1.0, 0x4F));
    v.push(k(99, "0", 18.5, y, 2.0, 0x62));
    v.push(k(104, ".", 20.5, y, 1.0, 0x63));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_sorted_and_unique() {
        assert!(CATALOG.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(CATALOG.len() > 300);
        for e in CATALOG {
            let m = model_for(e.0).unwrap();
            assert!(m.name.starts_with("Razer "), "{}", m.name);
            assert_eq!(m.light == Light::Dark, m.zones.is_empty(), "{}", m.name);
        }
    }

    #[test]
    fn verified_models_win_over_the_catalogue() {
        assert!(model_for(0x0099).unwrap().tested && model_for(0x02A6).unwrap().tested);
        assert_eq!(model_for(0x0099).unwrap().zones.len(), 3);
        assert!(model_for(0xFFFE).is_none());
    }

    #[test]
    fn models_are_interned() {
        assert!(std::ptr::eq(model_for(0x00C1).unwrap(), model_for(0x00C1).unwrap()));
        let a = unknown_model(0xEEEE, "New Mouse", Kind::Mouse);
        assert!(std::ptr::eq(a, unknown_model(0xEEEE, "New Mouse", Kind::Mouse)));
        let r = [(4u8, 1u8, 1u8)];
        assert!(std::ptr::eq(with_discovery(a, 0x1f, &r, &[0, 1], false), with_discovery(a, 0x1f, &r, &[0, 1], false)));
    }

    #[test]
    fn layouts_follow_the_form_factor() {
        let none = BTreeMap::new();
        let n = |pid| model_for(pid).unwrap().layout(&none).len();
        assert_eq!(n(0x02A6), huntsman_v3_pro_layout().len());
        assert!(n(0x02A7) < n(0x02A6) && n(0x02B0) < n(0x02A7));
    }
}

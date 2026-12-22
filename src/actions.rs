//! What a button / key does, and how that is encoded for the firmware
//! (function id + data bytes, as used by the "Set Single Button/Key Assignment"
//! commands). Encodings match Razer Synapse 4 (BUTTONKEY_FUNCTION_ID).

pub mod fnid {
    pub const OFF: u8 = 0;
    pub const BUTTON: u8 = 1;
    pub const KEY: u8 = 2;
    pub const DPI: u8 = 6;
    pub const PROFILE: u8 = 7;
    pub const POWER: u8 = 9;
    pub const MEDIA: u8 = 10;
    pub const DOUBLE_CLICK: u8 = 11;
    pub const HYPERSHIFT: u8 = 12;
    pub const TURBO_KEY: u8 = 13;
    pub const TURBO_BUTTON: u8 = 14;
    pub const RAZER_KEY: u8 = 17;
    pub const SCROLL_MODE: u8 = 18;
    pub const WIN_SHORTCUT: u8 = 21;
}

pub mod mods {
    pub const LCTRL: u8 = 0x01;
    pub const LSHIFT: u8 = 0x02;
    pub const LALT: u8 = 0x04;
    pub const LWIN: u8 = 0x08;
    pub const RCTRL: u8 = 0x10;
    pub const RSHIFT: u8 = 0x20;
    pub const RALT: u8 = 0x40;
    pub const RWIN: u8 = 0x80;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiAction {
    StageUp,
    StageDown,
    CycleUp,
    CycleDown,
}

impl DpiAction {
    pub const ALL: [DpiAction; 4] = [DpiAction::CycleUp, DpiAction::CycleDown, DpiAction::StageUp, DpiAction::StageDown];
    fn code(self) -> u8 {
        match self {
            DpiAction::StageUp => 1,
            DpiAction::StageDown => 2,
            DpiAction::CycleUp => 6,
            DpiAction::CycleDown => 7,
        }
    }
    fn from_code(c: u8) -> Option<Self> {
        Some(match c {
            1 => DpiAction::StageUp,
            2 => DpiAction::StageDown,
            6 => DpiAction::CycleUp,
            7 => DpiAction::CycleDown,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            DpiAction::StageUp => "DPI stage up",
            DpiAction::StageDown => "DPI stage down",
            DpiAction::CycleUp => "DPI cycle up",
            DpiAction::CycleDown => "DPI cycle down",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileAction {
    Next,
    Previous,
    CycleUp,
    CycleDown,
    Specific(u8),
}

impl ProfileAction {
    pub const LIST: [ProfileAction; 4] =
        [ProfileAction::CycleUp, ProfileAction::CycleDown, ProfileAction::Next, ProfileAction::Previous];
    pub fn label(self) -> String {
        match self {
            ProfileAction::Next => "Next profile".into(),
            ProfileAction::Previous => "Previous profile".into(),
            ProfileAction::CycleUp => "Cycle profiles up".into(),
            ProfileAction::CycleDown => "Cycle profiles down".into(),
            ProfileAction::Specific(n) => format!("Switch to profile {n}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Disabled,
    Mouse(u8),
    /// Repeating mouse button.
    TurboButton { button: u8, period_ms: u16 },
    DoubleClick,
    Key { mods: u8, usage: u8 },
    /// Repeating key while held.
    TurboKey { mods: u8, usage: u8, period_ms: u16 },
    Media(u16),
    Dpi(DpiAction),
    /// Jump straight to DPI stage n (1-based).
    DpiStage(u8),
    /// Sensitivity clutch: (x, y) DPI while held.
    Clutch(u16, u16),
    Profile(ProfileAction),
    ScrollMode,
    /// Hold to use the Hypershift / Fn layer.
    Hypershift,
    /// Built-in Razer function (game mode, brightness, snap tap toggle, ...).
    Razer(u8),
    /// Windows shortcut (screenshot, Xbox Game Bar, cycle apps).
    Shortcut(u8),
    /// Power / sleep / wake.
    Power(u8),
    /// Anything else (macros etc.). Kept exactly as it is on the device.
    Raw { fn_id: u8, data: Vec<u8> },
}

pub const MOUSE_BUTTONS: &[(u8, &str)] = &[
    (1, "Left click"),
    (2, "Right click"),
    (3, "Middle click"),
    (4, "Back (Mouse 4)"),
    (5, "Forward (Mouse 5)"),
    (9, "Scroll up"),
    (10, "Scroll down"),
    (104, "Scroll left"),
    (105, "Scroll right"),
];

pub fn mouse_button_name(b: u8) -> String {
    MOUSE_BUTTONS
        .iter()
        .find(|(id, _)| *id == b)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("Button {b}"))
}

pub const MEDIA_KEYS: &[(u16, &str)] = &[
    (0xCD, "Play / Pause"),
    (0xB5, "Next track"),
    (0xB6, "Previous track"),
    (0xB7, "Stop"),
    (0xE9, "Volume up"),
    (0xEA, "Volume down"),
    (0xE2, "Mute"),
    (0xB8, "Eject"),
    (0x6F, "Screen brightness up"),
    (0x70, "Screen brightness down"),
    (0x192, "Calculator"),
    (0x194, "File Explorer"),
    (0x18A, "Mail"),
    (0x223, "Browser home"),
    (0x224, "Browser back"),
    (0x225, "Browser forward"),
    (0x227, "Browser refresh"),
    (0x221, "Search"),
    (0x29F, "Cycle apps"),
];

pub fn media_name(u: u16) -> String {
    MEDIA_KEYS
        .iter()
        .find(|(id, _)| *id == u)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("Media 0x{u:03X}"))
}

/// Built-in Razer functions that can be assigned to a key.
pub const RAZER_FUNCTIONS: &[(u8, &str)] = &[
    (3, "Gaming mode toggle"),
    (8, "Keyboard lighting brighter"),
    (9, "Keyboard lighting dimmer"),
    (0x70, "Actuation adjustment mode"),
    (0x71, "Rapid trigger adjustment mode"),
    (0x75, "Snap Tap on/off"),
    (11, "Low power mode on/off"),
];

pub fn razer_name(c: u8) -> String {
    match c {
        1 => "Fn / Hypershift".into(),
        2 => "Razer key".into(),
        4 => "Macro recording".into(),
        5 => "Razer function (F8)".into(),
        11 => "Low power mode".into(),
        0xD8 => "Mic mute".into(),
        0xF5 => "Screenshot (handled by Synapse)".into(),
        0xF6 => "Xbox Game Bar (handled by Synapse)".into(),
        0xF7 => "Cycle apps (handled by Synapse)".into(),
        70 => "Print Screen".into(),
        89 => "Hypershift (Fn)".into(),
        _ => RAZER_FUNCTIONS
            .iter()
            .find(|(id, _)| *id == c)
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| format!("Razer function {c}")),
    }
}

pub const WIN_SHORTCUTS: &[(u8, &str)] = &[(99, "Screenshot"), (100, "Xbox Game Bar"), (101, "Cycle apps")];
pub const POWER_KEYS: &[(u8, &str)] = &[(130, "Sleep"), (129, "Power"), (131, "Wake")];

fn table_name(t: &[(u8, &str)], c: u8, fallback: &str) -> String {
    t.iter().find(|(id, _)| *id == c).map(|(_, n)| n.to_string()).unwrap_or_else(|| format!("{fallback} {c}"))
}

/// Common key combinations offered as one-click presets.
pub const KEY_PRESETS: &[(&str, u8, u8)] = &[
    ("Copy  (Ctrl+C)", mods::LCTRL, 0x06),
    ("Paste  (Ctrl+V)", mods::LCTRL, 0x19),
    ("Cut  (Ctrl+X)", mods::LCTRL, 0x1B),
    ("Undo  (Ctrl+Z)", mods::LCTRL, 0x1D),
    ("Redo  (Ctrl+Y)", mods::LCTRL, 0x1C),
    ("Select all  (Ctrl+A)", mods::LCTRL, 0x04),
    ("Save  (Ctrl+S)", mods::LCTRL, 0x16),
    ("Show desktop  (Win+D)", mods::LWIN, 0x07),
    ("Task view  (Win+Tab)", mods::LWIN, 0x2B),
    ("Lock PC  (Win+L)", mods::LWIN, 0x0F),
    ("Snipping tool  (Win+Shift+S)", mods::LWIN | mods::LSHIFT, 0x16),
    ("Task manager  (Ctrl+Shift+Esc)", mods::LCTRL | mods::LSHIFT, 0x29),
    ("Switch window  (Alt+Tab)", mods::LALT, 0x2B),
    ("Close window  (Alt+F4)", mods::LALT, 0x3D),
    ("Push-to-talk key  (F13)", 0, 0x68),
];

/// HID keyboard usage ids that make sense to assign, with display names.
pub const HID_KEYS: &[(u8, &str)] = &[
    (0x04, "A"), (0x05, "B"), (0x06, "C"), (0x07, "D"), (0x08, "E"), (0x09, "F"),
    (0x0A, "G"), (0x0B, "H"), (0x0C, "I"), (0x0D, "J"), (0x0E, "K"), (0x0F, "L"),
    (0x10, "M"), (0x11, "N"), (0x12, "O"), (0x13, "P"), (0x14, "Q"), (0x15, "R"),
    (0x16, "S"), (0x17, "T"), (0x18, "U"), (0x19, "V"), (0x1A, "W"), (0x1B, "X"),
    (0x1C, "Y"), (0x1D, "Z"),
    (0x1E, "1"), (0x1F, "2"), (0x20, "3"), (0x21, "4"), (0x22, "5"), (0x23, "6"),
    (0x24, "7"), (0x25, "8"), (0x26, "9"), (0x27, "0"),
    (0x28, "Enter"), (0x29, "Esc"), (0x2A, "Backspace"), (0x2B, "Tab"), (0x2C, "Space"),
    (0x2D, "-"), (0x2E, "="), (0x2F, "["), (0x30, "]"), (0x31, "\\"), (0x33, ";"),
    (0x34, "'"), (0x35, "`"), (0x36, ","), (0x37, "."), (0x38, "/"), (0x39, "Caps Lock"),
    (0x3A, "F1"), (0x3B, "F2"), (0x3C, "F3"), (0x3D, "F4"), (0x3E, "F5"), (0x3F, "F6"),
    (0x40, "F7"), (0x41, "F8"), (0x42, "F9"), (0x43, "F10"), (0x44, "F11"), (0x45, "F12"),
    (0x68, "F13"), (0x69, "F14"), (0x6A, "F15"), (0x6B, "F16"), (0x6C, "F17"), (0x6D, "F18"),
    (0x6E, "F19"), (0x6F, "F20"), (0x70, "F21"), (0x71, "F22"), (0x72, "F23"), (0x73, "F24"),
    (0x46, "Print Screen"), (0x47, "Scroll Lock"), (0x48, "Pause"), (0x49, "Insert"),
    (0x4A, "Home"), (0x4B, "Page Up"), (0x4C, "Delete"), (0x4D, "End"), (0x4E, "Page Down"),
    (0x4F, "Right"), (0x50, "Left"), (0x51, "Down"), (0x52, "Up"),
    (0x53, "Num Lock"), (0x54, "Num /"), (0x55, "Num *"), (0x56, "Num -"), (0x57, "Num +"),
    (0x58, "Num Enter"), (0x59, "Num 1"), (0x5A, "Num 2"), (0x5B, "Num 3"), (0x5C, "Num 4"),
    (0x5D, "Num 5"), (0x5E, "Num 6"), (0x5F, "Num 7"), (0x60, "Num 8"), (0x61, "Num 9"),
    (0x62, "Num 0"), (0x63, "Num ."), (0x65, "Menu"), (0x64, "ISO \\"),
];

pub fn hid_name(u: u8) -> String {
    HID_KEYS
        .iter()
        .find(|(id, _)| *id == u)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("Key 0x{u:02X}"))
}

pub const MODIFIERS: &[(u8, &str)] = &[
    (mods::LCTRL, "Ctrl"),
    (mods::LSHIFT, "Shift"),
    (mods::LALT, "Alt"),
    (mods::LWIN, "Win"),
    (mods::RCTRL, "Right Ctrl"),
    (mods::RSHIFT, "Right Shift"),
    (mods::RALT, "Right Alt"),
    (mods::RWIN, "Right Win"),
];

pub fn mods_label(m: u8) -> String {
    let mut parts = Vec::new();
    for (bit, name) in MODIFIERS {
        if m & bit != 0 {
            parts.push(*name);
        }
    }
    parts.join(" + ")
}

fn key_label(mods: u8, usage: u8) -> String {
    let m = mods_label(mods);
    if usage == 0 {
        if m.is_empty() { "Nothing".into() } else { m }
    } else if m.is_empty() {
        hid_name(usage)
    } else {
        format!("{m} + {}", hid_name(usage))
    }
}

/// Repeat rate <-> period. Synapse stores 1000 / presses-per-second.
pub fn period_from_rate(per_sec: u16) -> u16 {
    (1000 / per_sec.clamp(1, 50)).max(1)
}
pub fn rate_from_period(ms: u16) -> u16 {
    if ms == 0 { 0 } else { ((1000.0 / ms as f32).round() as u16).max(1) }
}

impl Action {
    pub fn encode(&self) -> (u8, Vec<u8>) {
        let be = |v: u16| [(v >> 8) as u8, v as u8];
        match self {
            Action::Disabled => (fnid::OFF, vec![]),
            Action::Mouse(b) => (fnid::BUTTON, vec![*b]),
            Action::TurboButton { button, period_ms } => {
                let p = be(*period_ms);
                (fnid::TURBO_BUTTON, vec![*button, p[0], p[1]])
            }
            Action::DoubleClick => (fnid::DOUBLE_CLICK, vec![1]),
            Action::Key { mods, usage } => (fnid::KEY, vec![*mods, *usage]),
            Action::TurboKey { mods, usage, period_ms } => {
                let p = be(*period_ms);
                (fnid::TURBO_KEY, vec![*mods, *usage, p[0], p[1]])
            }
            Action::Media(u) => (fnid::MEDIA, be(*u).to_vec()),
            Action::Dpi(d) => (fnid::DPI, vec![d.code()]),
            Action::DpiStage(n) => (fnid::DPI, vec![3, *n]),
            Action::Clutch(x, y) => {
                let (x, y) = (be(*x), be(*y));
                (fnid::DPI, vec![5, x[0], x[1], y[0], y[1]])
            }
            Action::Profile(p) => match p {
                ProfileAction::Next => (fnid::PROFILE, vec![1]),
                ProfileAction::Previous => (fnid::PROFILE, vec![2]),
                ProfileAction::Specific(n) => (fnid::PROFILE, vec![3, *n]),
                ProfileAction::CycleUp => (fnid::PROFILE, vec![4]),
                ProfileAction::CycleDown => (fnid::PROFILE, vec![5]),
            },
            Action::ScrollMode => (fnid::SCROLL_MODE, vec![1]),
            Action::Hypershift => (fnid::HYPERSHIFT, vec![1]),
            Action::Razer(c) => (fnid::RAZER_KEY, vec![*c]),
            Action::Shortcut(c) => (fnid::WIN_SHORTCUT, vec![*c]),
            Action::Power(c) => (fnid::POWER, vec![*c]),
            Action::Raw { fn_id, data } => (*fn_id, data.clone()),
        }
    }

    /// `data` is the 5-byte data area, `size` how many of them are used.
    pub fn decode(fn_id: u8, size: u8, data: &[u8]) -> Action {
        let d = |i: usize| data.get(i).copied().unwrap_or(0);
        let w = |i: usize| ((d(i) as u16) << 8) | d(i + 1) as u16;
        let raw = || Action::Raw { fn_id, data: data[..(size as usize).min(data.len())].to_vec() };
        match fn_id {
            fnid::OFF => Action::Disabled,
            fnid::BUTTON => Action::Mouse(d(0)),
            fnid::TURBO_BUTTON => Action::TurboButton { button: d(0), period_ms: w(1) },
            fnid::DOUBLE_CLICK => Action::DoubleClick,
            fnid::KEY => Action::Key { mods: d(0), usage: d(1) },
            fnid::TURBO_KEY => Action::TurboKey { mods: d(0), usage: d(1), period_ms: w(2) },
            fnid::MEDIA => Action::Media(w(0)),
            fnid::DPI => match d(0) {
                5 => {
                    let x = w(1);
                    let y = w(3);
                    Action::Clutch(x, if y == 0 { x } else { y })
                }
                3 if size >= 2 => Action::DpiStage(d(1)),
                c => DpiAction::from_code(c).map(Action::Dpi).unwrap_or_else(raw),
            },
            fnid::PROFILE => match d(0) {
                1 => Action::Profile(ProfileAction::Next),
                2 => Action::Profile(ProfileAction::Previous),
                3 if size >= 2 && d(1) != 0 => Action::Profile(ProfileAction::Specific(d(1))),
                4 => Action::Profile(ProfileAction::CycleUp),
                5 => Action::Profile(ProfileAction::CycleDown),
                _ => raw(),
            },
            fnid::SCROLL_MODE if d(0) == 1 => Action::ScrollMode,
            fnid::HYPERSHIFT => Action::Hypershift,
            fnid::RAZER_KEY => Action::Razer(d(0)),
            fnid::WIN_SHORTCUT => Action::Shortcut(d(0)),
            fnid::POWER => Action::Power(d(0)),
            _ => raw(),
        }
    }

    /// Functions that only work while Razer Synapse is running (macros etc).
    pub fn needs_synapse(&self) -> bool {
        matches!(self, Action::Raw { fn_id: 3 | 4 | 5 | 15 | 16, .. })
    }

    pub fn label(&self) -> String {
        match self {
            Action::Disabled => "Disabled".into(),
            Action::Mouse(b) => mouse_button_name(*b),
            Action::TurboButton { button, period_ms } => {
                format!("{} (turbo {}/s)", mouse_button_name(*button), rate_from_period(*period_ms))
            }
            Action::DoubleClick => "Double click".into(),
            Action::Key { mods, usage } => key_label(*mods, *usage),
            Action::TurboKey { mods, usage, period_ms } => {
                format!("{} (turbo {}/s)", key_label(*mods, *usage), rate_from_period(*period_ms))
            }
            Action::Media(u) => media_name(*u),
            Action::Dpi(d) => d.label().into(),
            Action::DpiStage(n) => format!("DPI stage {n}"),
            Action::Clutch(x, y) if x == y => format!("Sensitivity clutch ({x} DPI)"),
            Action::Clutch(x, y) => format!("Sensitivity clutch ({x}/{y} DPI)"),
            Action::Profile(p) => p.label(),
            Action::ScrollMode => "Toggle scroll mode".into(),
            Action::Hypershift => "Hypershift (hold)".into(),
            Action::Razer(c) => razer_name(*c),
            Action::Shortcut(c) => table_name(WIN_SHORTCUTS, *c, "Windows shortcut"),
            Action::Power(c) => table_name(POWER_KEYS, *c, "Power key"),
            Action::Raw { fn_id, data } => match *fn_id {
                3 | 4 | 5 | 15 => "Macro (Synapse)".into(),
                16 => "Controller (Synapse)".into(),
                fnid::PROFILE if data.first() == Some(&3) => "Onboard profile select".into(),
                fnid::PROFILE => "Profile switch".into(),
                f => format!("Function {f}"),
            },
        }
    }

    /// Short text for drawing on a key cap.
    pub fn short(&self) -> String {
        match self {
            Action::Disabled => "off".into(),
            Action::Key { mods, usage } if *usage == 0 => mods_label(*mods),
            Action::Key { mods, usage } if *mods != 0 => format!("+{}", hid_name(*usage)),
            Action::Key { usage, .. } => hid_name(*usage),
            Action::TurboKey { usage, .. } => format!("{}⟳", hid_name(*usage)),
            Action::Mouse(b) => match b {
                1 => "LMB".into(),
                2 => "RMB".into(),
                3 => "MMB".into(),
                4 => "M4".into(),
                5 => "M5".into(),
                9 => "Wh↑".into(),
                10 => "Wh↓".into(),
                _ => "Mouse".into(),
            },
            Action::Media(u) => match u {
                0xCD => "⏯".into(),
                0xB5 => "⏭".into(),
                0xB6 => "⏮".into(),
                0xE9 => "Vol+".into(),
                0xEA => "Vol-".into(),
                0xE2 => "Mute".into(),
                _ => "Media".into(),
            },
            Action::Razer(1) | Action::Hypershift => "Fn".into(),
            Action::Razer(3) => "Game".into(),
            Action::Razer(8) => "Light+".into(),
            Action::Razer(9) => "Light-".into(),
            Action::Razer(0x70) => "Act.".into(),
            Action::Razer(0x71) => "RT".into(),
            Action::Razer(0x75) => "SnapT".into(),
            Action::Razer(_) => "Razer".into(),
            Action::Profile(_) => "Prof".into(),
            Action::Raw { fn_id: 7, .. } => "Prof".into(),
            Action::Power(_) => "Sleep".into(),
            Action::Shortcut(_) => "Win".into(),
            Action::Raw { fn_id: 3 | 4 | 5 | 15, .. } => "Macro".into(),
            other => other.label(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let all = [
            Action::Disabled,
            Action::Mouse(4),
            Action::TurboButton { button: 104, period_ms: 20 },
            Action::DoubleClick,
            Action::Key { mods: 1, usage: 6 },
            Action::TurboKey { mods: 0, usage: 4, period_ms: 100 },
            Action::Media(0xCD),
            Action::Dpi(DpiAction::CycleUp),
            Action::DpiStage(3),
            Action::Clutch(400, 400),
            Action::Clutch(400, 800),
            Action::Profile(ProfileAction::CycleUp),
            Action::Profile(ProfileAction::Specific(2)),
            Action::ScrollMode,
            Action::Hypershift,
            Action::Razer(0x75),
            Action::Shortcut(99),
            Action::Power(130),
        ];
        for a in all {
            let (f, d) = a.encode();
            let mut buf = d.clone();
            buf.resize(5, 0);
            assert_eq!(Action::decode(f, d.len() as u8, &buf), a, "{a:?}");
        }
    }

    #[test]
    fn device_samples() {
        // Values read from a real Basilisk V3.
        assert_eq!(Action::decode(6, 5, &[5, 1, 0x90, 1, 0x90]), Action::Clutch(400, 400));
        assert_eq!(Action::decode(14, 1, &[0x68, 0, 0x14, 0, 0]), Action::TurboButton { button: 104, period_ms: 20 });
        assert_eq!(Action::decode(7, 1, &[4, 0, 0, 0, 0]), Action::Profile(ProfileAction::CycleUp));
    }
}

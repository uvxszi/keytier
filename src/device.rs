//! Reading and writing device settings. Runs on the worker thread.

use std::collections::BTreeMap;

use crate::actions::Action;
use crate::models::{KeyCap, Kind, Light, Model, with_discovery};
use crate::proto::{Conn, ProtoError, Result, be16};

/// One analog step of the Huntsman V3 actuation scale: 0.1 mm.
pub const ANALOG_STEP: f32 = 1638.0;
/// Factory actuation point / rapid-trigger sensitivity (Synapse defaults).
pub const DEFAULT_ACTUATION: f32 = 1.5;
pub const DEFAULT_RT: f32 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Off,
    Static,
    Breathing,
    Spectrum,
    Wave,
    Reactive,
    Starlight,
    /// Software-driven (Synapse/Chroma) or unknown.
    Other(u8),
}

impl Effect {
    pub fn code(self) -> u8 {
        match self {
            Effect::Off => 0,
            Effect::Static => 1,
            Effect::Breathing => 2,
            Effect::Spectrum => 3,
            Effect::Wave => 4,
            Effect::Reactive => 5,
            Effect::Starlight => 7,
            Effect::Other(c) => c,
        }
    }
    pub fn from_code(c: u8) -> Effect {
        match c {
            0 => Effect::Off,
            1 => Effect::Static,
            2 => Effect::Breathing,
            3 => Effect::Spectrum,
            4 => Effect::Wave,
            5 => Effect::Reactive,
            7 => Effect::Starlight,
            o => Effect::Other(o),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Effect::Off => "Off",
            Effect::Static => "Static",
            Effect::Breathing => "Breathing",
            Effect::Spectrum => "Spectrum",
            Effect::Wave => "Wave",
            Effect::Reactive => "Reactive",
            Effect::Starlight => "Starlight",
            Effect::Other(8) => "Software (Synapse)",
            Effect::Other(_) => "Other",
        }
    }
    pub fn uses_color(self) -> bool {
        matches!(self, Effect::Static | Effect::Breathing | Effect::Reactive | Effect::Starlight)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    pub effect: Effect,
    pub color: [u8; 3],
    /// Wave: 1 or 2 (direction). Reactive/Starlight: speed 1..=4. Wave speed in `speed`.
    pub direction: u8,
    pub speed: u8,
    /// 0..=255
    pub brightness: u8,
}

impl Default for Lighting {
    fn default() -> Self {
        Lighting { effect: Effect::Static, color: [0, 255, 120], direction: 1, speed: 2, brightness: 255 }
    }
}

impl Lighting {
    /// Factory look: spectrum cycling at full brightness.
    pub fn factory() -> Self {
        Lighting { effect: Effect::Spectrum, color: [0, 255, 0], direction: 1, speed: 2, brightness: 255 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileKind {
    /// Slot 1: always there. Synapse keeps its working copy of the current
    /// profile here; it can be edited but not renamed or deleted.
    #[default]
    Base,
    /// Factory Default (keyboard): read-only failsafe profile.
    Factory,
    /// Any other profile: editable, renamable, deletable.
    Normal,
}

#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub id: u8,
    pub name: String,
    /// 16-byte id Synapse uses to recognise the profile.
    pub guid: [u8; 16],
    /// Synapse account that created it (empty = anybody / presets / Keytier).
    pub owner: String,
    pub kind: ProfileKind,
}

impl Profile {
    pub fn locked(&self) -> bool {
        self.kind == ProfileKind::Factory
    }
    pub fn can_delete(&self) -> bool {
        self.kind == ProfileKind::Normal
    }
    pub fn can_rename(&self) -> bool {
        self.kind == ProfileKind::Normal
    }
    /// Created by a Synapse account (Synapse may manage / restore it).
    pub fn synapse_owned(&self) -> bool {
        !self.owner.is_empty()
    }
}

/// Synapse's id for the keyboard's Factory Default profile, in the byte
/// order the firmware stores it.
const FACTORY_GUID: [u8; 16] = [
    0x71, 0xd3, 0x06, 0xaf, 0x1f, 0x86, 0x98, 0x4b, 0x8d, 0x78, 0xbf, 0xae, 0xf5, 0xcf, 0xde, 0xbf,
];
const NAME_STRUCT_LEN: usize = 250;

/// Onboard memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Storage {
    /// Profile slots the device has (including slot 1).
    pub max_profiles: u8,
    /// Macro / data memory in bytes.
    pub memory_total: u32,
    pub memory_free: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Analog {
    /// Actuation (press) point in mm.
    pub actuation: f32,
    pub rt_enabled: bool,
    /// Rapid-trigger press / release sensitivity in mm.
    pub rt_down: f32,
    pub rt_up: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapTap {
    pub enabled: bool,
    pub key1: u8,
    pub key2: u8,
}

#[derive(Clone)]
pub struct DeviceState {
    pub key: String,
    pub model: &'static Model,
    pub firmware: String,
    pub serial: String,
    pub profiles: Vec<Profile>,
    pub active_profile: u8,
    pub polling: Option<u16>,
    /// 0 = normal (hardware) mode, 3 = driver mode (Synapse in charge).
    pub device_mode: Option<u8>,
    /// Lighting is being driven by software (Synapse Chroma).
    pub software_lighting: Option<bool>,
    // mouse
    pub dpi_stages: Vec<(u16, u16)>,
    pub dpi_active: usize,
    pub buttons: BTreeMap<u8, Action>,
    pub scroll_free_spin: Option<bool>,
    pub smart_reel: Option<bool>,
    pub scroll_accel: Option<bool>,
    // lighting per zone (active profile)
    pub lighting: BTreeMap<u8, Lighting>,
    /// Lighting stored in every onboard profile: profile -> zone -> lighting.
    /// The firmware loads these by itself whenever the profile changes or the
    /// device powers up, with or without any software.
    pub profile_lighting: BTreeMap<u8, BTreeMap<u8, Lighting>>,
    // keyboard
    pub keys: BTreeMap<u8, Action>,
    pub fn_keys: BTreeMap<u8, Action>,
    pub analog: BTreeMap<u8, Analog>,
    pub continuous_rt: Option<bool>,
    pub snap_tap: Option<SnapTap>,
    pub storage: Option<Storage>,
    /// Mouse lift-off distance (Smart Tracking): 0 = off, 1..=3 = low..high.
    pub smart_tracking: Option<u8>,
    /// Wireless: (charge in percent, charging).
    pub battery: Option<(u8, bool)>,
    /// Wireless: seconds without use before the device sleeps.
    pub sleep_secs: Option<u16>,
    /// The current effect could be read back (older protocols are write-only).
    pub lighting_known: bool,
}

impl DeviceState {
    pub fn new(key: String, model: &'static Model) -> Self {
        DeviceState {
            key,
            model,
            firmware: String::new(),
            serial: String::new(),
            profiles: vec![],
            active_profile: 1,
            polling: None,
            device_mode: None,
            software_lighting: None,
            dpi_stages: vec![],
            dpi_active: 0,
            buttons: BTreeMap::new(),
            scroll_free_spin: None,
            smart_reel: None,
            scroll_accel: None,
            lighting: BTreeMap::new(),
            profile_lighting: BTreeMap::new(),
            keys: BTreeMap::new(),
            fn_keys: BTreeMap::new(),
            analog: BTreeMap::new(),
            continuous_rt: None,
            snap_tap: None,
            storage: None,
            smart_tracking: None,
            battery: None,
            sleep_secs: None,
            lighting_known: true,
        }
    }

    /// Keys to draw for this keyboard.
    pub fn layout(&self) -> Vec<KeyCap> {
        self.model.layout(&self.keys)
    }

    pub fn has_profiles(&self) -> bool {
        self.storage.is_some() || self.profiles.len() > 1
    }

    pub fn profile(&self, id: u8) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// The active profile cannot be changed (Factory Default).
    pub fn active_locked(&self) -> bool {
        self.profile(self.active_profile).is_some_and(|p| p.locked())
    }

    /// Lowest free profile slot, if any.
    pub fn free_slot(&self) -> Option<u8> {
        let max = self.storage.map(|s| s.max_profiles).unwrap_or(0);
        (2..=max).find(|id| self.profile(*id).is_none())
    }

    pub fn profile_name(&self, id: u8) -> String {
        let Some(p) = self.profile(id) else { return format!("Profile {id}") };
        if !p.name.is_empty() {
            return p.name.clone();
        }
        if id == 1 {
            // Synapse keeps a copy of its current profile in slot 1.
            if let Some(src) = self.profiles.iter().find(|o| o.id != 1 && o.guid == p.guid && p.guid != [0; 16]) {
                return format!("{} (working copy)", src.name);
            }
            return "Default".into();
        }
        format!("Profile {id}")
    }

    /// Synapse has the device in driver mode / software lighting.
    pub fn held_by_software(&self) -> bool {
        self.device_mode == Some(3) || self.software_lighting == Some(true)
    }

    pub fn layer(&self, layer: u8) -> &BTreeMap<u8, Action> {
        if layer == 1 { &self.fn_keys } else { &self.keys }
    }

    /// HID path of the control interface (from the device key).
    pub fn path(&self) -> &str {
        self.key.split_once(':').map(|(_, p)| p).unwrap_or("")
    }

    /// Why a profile's stored lighting won't look right without software.
    pub fn offline_issue(l: &Lighting) -> Option<&'static str> {
        match l.effect {
            Effect::Other(_) => Some("software effect: nothing shows without Synapse"),
            Effect::Off => None,
            _ if l.brightness == 0 => Some("brightness 0: dark without Synapse"),
            _ => None,
        }
    }

    /// Profiles whose stored lighting has a problem.
    pub fn offline_problems(&self) -> Vec<(u8, u8, &'static str)> {
        let mut v = Vec::new();
        for (p, zones) in &self.profile_lighting {
            for (z, l) in zones {
                if let Some(why) = Self::offline_issue(l) {
                    v.push((*p, *z, why));
                }
            }
        }
        v
    }

    /// A stable name for backups: serial if known, else product id.
    pub fn ident(&self) -> String {
        let s: String = self.serial.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if s.is_empty() { format!("{:04x}", self.model.pid) } else { s }
    }
}

/// Changes the UI can request.
#[derive(Clone, Debug)]
pub enum Op {
    SetProfile(u8),
    SetPolling(u16),
    SetDpi { stages: Vec<(u16, u16)>, active: usize },
    SetButton { id: u8, action: Action },
    SetKey { id: u8, layer: u8, action: Action },
    SetActuation { keys: Vec<u8>, mm: f32 },
    SetRapidTrigger { keys: Vec<u8>, enabled: bool, down: f32, up: f32 },
    SetContinuousRt(bool),
    SetSnapTap(SnapTap),
    SetLighting { zones: Vec<u8>, lighting: Lighting },
    SetBrightness { zones: Vec<u8>, brightness: u8 },
    SetScroll { free_spin: Option<bool>, smart_reel: Option<bool>, accel: Option<bool> },
    /// Temporary brightness that is not stored (idle / display-off dimming).
    /// `None` restores the stored brightness.
    LiveBrightness(Option<u8>),
    /// Hand the device back to its own firmware: normal mode, onboard lighting.
    TakeControl,
    /// Lighting stored in one onboard profile (used when that profile is
    /// active, also offline). What is visible right now only changes if it is
    /// the active profile and Synapse isn't drawing the lighting.
    SetProfileLighting { profile: u8, zone: u8, lighting: Lighting },
    /// Add an onboard profile in the next free slot and switch to it. Starts
    /// from factory settings, or from `from` (duplicate / import).
    CreateProfile { name: String, from: Option<Snapshot>, copy_of: Option<u8> },
    RenameProfile { id: u8, name: String },
    /// Remove an onboard profile (switches away first if it is active).
    DeleteProfile { id: u8 },
    /// Mouse lift-off distance: 0 = off, 1..=3.
    SetSmartTracking(u8),
    /// Wireless sleep timer in seconds.
    SetSleep(u16),
}

/// A device state carried inside an `Op` (duplicate / import).
#[derive(Clone)]
pub struct Snapshot(pub Box<DeviceState>);

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Snapshot({})", self.0.profile_name(self.0.active_profile))
    }
}

impl Op {
    /// Writes into the active profile (refused while it is Factory Default).
    fn edits_active_profile(&self) -> bool {
        matches!(
            self,
            Op::SetPolling(_)
                | Op::SetDpi { .. }
                | Op::SetButton { .. }
                | Op::SetKey { .. }
                | Op::SetActuation { .. }
                | Op::SetRapidTrigger { .. }
                | Op::SetContinuousRt(_)
                | Op::SetSnapTap(_)
                | Op::SetLighting { .. }
                | Op::SetBrightness { .. }
                | Op::SetScroll { .. }
        )
    }

    pub fn describe(&self) -> String {
        match self {
            Op::SetProfile(_) => "Profile switched".into(),
            Op::SetPolling(r) => format!("Polling rate set to {r} Hz"),
            Op::SetDpi { .. } => "DPI saved".into(),
            Op::SetButton { action, .. } => format!("Button set to {}", action.label()),
            Op::SetKey { action, layer, .. } => {
                format!("{}ey set to {}", if *layer == 1 { "Fn + k" } else { "K" }, action.label())
            }
            Op::SetActuation { keys, mm } => format!("Actuation {mm:.1} mm on {} key(s)", keys.len()),
            Op::SetRapidTrigger { keys, enabled, .. } => {
                format!("Rapid trigger {} on {} key(s)", if *enabled { "on" } else { "off" }, keys.len())
            }
            Op::SetContinuousRt(on) => format!("Continuous rapid trigger {}", if *on { "on" } else { "off" }),
            Op::SetSnapTap(s) => format!("Snap Tap {}", if s.enabled { "on" } else { "off" }),
            Op::SetLighting { lighting, .. } => format!("Lighting: {}", lighting.effect.label()),
            Op::SetBrightness { brightness, .. } => format!("Brightness {}%", (*brightness as u32 * 100 + 127) / 255),
            Op::SetScroll { .. } => "Scroll settings saved".into(),
            Op::LiveBrightness(Some(_)) => "Lighting dimmed".into(),
            Op::LiveBrightness(None) => "Lighting restored".into(),
            Op::TakeControl => "Device switched to onboard mode".into(),
            Op::SetProfileLighting { profile, lighting, .. } => {
                format!("Profile {profile} lighting: {} at {}%", lighting.effect.label(), (lighting.brightness as u32 * 100 + 127) / 255)
            }
            Op::CreateProfile { name, from: None, copy_of: None } => format!("Profile \"{name}\" added"),
            Op::CreateProfile { name, .. } => format!("Profile \"{name}\" added (copy)"),
            Op::RenameProfile { name, .. } => format!("Profile renamed to \"{name}\""),
            Op::DeleteProfile { id } => format!("Profile {id} deleted"),
            Op::SetSmartTracking(0) => "Smart Tracking off".into(),
            Op::SetSmartTracking(l) => format!("Smart Tracking lift-off level {l}"),
            Op::SetSleep(s) => format!("Sleeps after {} min", s / 60),
        }
    }

    /// Ops that are bookkeeping, not user edits (no status line, no undo).
    pub fn is_internal(&self) -> bool {
        matches!(self, Op::LiveBrightness(_) | Op::TakeControl)
    }
}

// ---- polling-rate encodings ----
fn poll_code(hz: u16) -> u8 {
    match hz {
        1000 => 1,
        500 => 2,
        250 => 4,
        125 => 8,
        _ => 1,
    }
}
fn poll_from_code(c: u8) -> Option<u16> {
    Some(match c {
        1 => 1000,
        2 => 500,
        3 => 333,
        4 => 250,
        5 => 200,
        8 => 125,
        10 => 100,
        _ => return None,
    })
}
fn hs_poll_code(hz: u16) -> u8 {
    match hz {
        8000 => 1,
        4000 => 2,
        2000 => 4,
        1000 => 8,
        500 => 16,
        250 => 32,
        125 => 64,
        _ => 8,
    }
}
fn hs_poll_from_code(c: u8) -> Option<u16> {
    Some(match c {
        1 => 8000,
        2 => 4000,
        4 => 2000,
        8 => 1000,
        16 => 500,
        32 => 250,
        64 => 125,
        _ => return None,
    })
}

fn mm_to_fw(mm: f32) -> u16 {
    ((mm * 10.0).round() * ANALOG_STEP).clamp(0.0, 65520.0) as u16
}
fn fw_to_mm(v: u16) -> f32 {
    (v as f32 / ANALOG_STEP).round() / 10.0
}

pub struct Device {
    pub conn: Conn,
    pub state: DeviceState,
}

impl Device {
    pub fn new(conn: Conn, key: String, model: &'static Model) -> Self {
        Device { conn, state: DeviceState::new(key, model) }
    }

    fn model(&self) -> &'static Model {
        self.state.model
    }

    fn profile(&self) -> u8 {
        self.state.active_profile
    }

    /// Cheap check of who drives the device right now.
    pub fn read_control(&mut self) -> Result<()> {
        if self.model().light == Light::Kraken {
            return Ok(());
        }
        let d = self.conn.get(0x00, 0x04, 2, &[])?;
        self.state.device_mode = d.first().copied();
        self.state.software_lighting = match self.conn.get(0x0F, 0x10, 1, &[0]) {
            Ok(d) => d.first().map(|v| *v != 0),
            Err(_) => None,
        };
        Ok(())
    }

    /// Re-read only what the hardware buttons can change (profile, DPI stage).
    pub fn read_live(&mut self) -> Result<bool> {
        if self.model().light == Light::Kraken {
            return Ok(false);
        }
        let before = (self.state.active_profile, self.state.dpi_active);
        let d = match self.conn.get(0x05, 0x04, 1, &[]) {
            Ok(d) => d,
            Err(e) if e.is_disconnect() => return Err(e),
            Err(_) => vec![], // no onboard profiles, or asleep
        };
        if let Some(&p) = d.first()
            && p != 0 && p != self.state.active_profile {
                self.state.active_profile = p;
                self.read_all()?;
                return Ok(true);
            }
        if self.model().kind == Kind::Mouse {
            self.read_dpi();
        }
        Ok(before != (self.state.active_profile, self.state.dpi_active))
    }

    pub fn read_all(&mut self) -> Result<()> {
        if self.model().light == Light::Kraken {
            // Write-only: nothing to read back.
            self.state.profiles = vec![Profile { id: 1, ..Default::default() }];
            self.state.lighting_known = false;
            self.read_lighting();
            return Ok(());
        }
        let c = &self.conn;
        let fw = c.get(0x00, 0x01, 2, &[])?;
        self.state.firmware = format!("v{}.{}", fw.first().unwrap_or(&0), fw.get(1).unwrap_or(&0));
        if let Ok(s) = c.get(0x00, 0x02, 0x16, &[]) {
            self.state.serial = s.iter().take_while(|b| **b != 0).map(|b| *b as char).collect();
        }
        self.discover();
        let _ = self.read_control();
        self.read_profiles();
        self.read_polling();
        self.read_power();
        match self.model().kind {
            Kind::Mouse => {
                self.read_dpi();
                self.read_buttons();
                self.read_scroll();
                self.read_smart_tracking();
            }
            Kind::Keyboard => {
                self.state.keys = self.read_keys(0);
                if self.model().fn_layer {
                    self.state.fn_keys = self.read_keys(1);
                }
                self.read_analog();
                self.read_snap_tap();
            }
            _ => {}
        }
        self.read_lighting();
        self.read_profile_lighting();
        Ok(())
    }

    /// Let the firmware describe its lighting (regions, LEDs, effects). Newer
    /// devices do, which corrects the catalogue and covers unknown models.
    fn discover(&mut self) {
        let m = self.model();
        if m.tested || !m.region_leds.is_empty() {
            return;
        }
        let mut regions: Vec<(u8, u8, u8)> = vec![];
        if let Ok(d) = self.conn.get(0x0F, 0x00, 0x50, &[]) {
            for e in d.as_chunks::<5>().0.iter().take_while(|e| e[0] != 0) {
                if !regions.iter().any(|r| r.0 == e[0]) {
                    regions.push((e[0], e[3], e[4]));
                }
            }
        }
        let mut effects: Option<Vec<u8>> = None;
        for r in &regions {
            if let Ok(d) = self.conn.get(0x0F, 0x01, 0x50, &[r.0]) {
                let mine: Vec<u8> = d.iter().skip(1).copied().collect();
                effects = Some(match effects {
                    Some(e) => e.into_iter().filter(|c| mine.contains(c)).collect(),
                    None => mine,
                });
            }
        }
        // 2000 Hz and up uses a newer polling command; use it if it is the only one.
        let fast = m.high_speed_polling
            || (self.conn.get(0x00, 0x05, 1, &[]).is_err() && self.conn.get(0x00, 0x40, 2, &[0]).is_ok_and(|d| d.get(1).is_some_and(|c| hs_poll_from_code(*c).is_some())));
        self.state.model = with_discovery(m, self.conn.txid(), &regions, &effects.unwrap_or_default(), fast);
    }

    /// Just enough to light the device and put its own lighting back later.
    pub fn read_for_sync(&mut self) -> Result<()> {
        if self.model().light != Light::Kraken {
            self.conn.get(0x00, 0x01, 2, &[])?;
            self.discover();
            self.read_control()?;
            if let Some(p) = self.conn.get(0x05, 0x04, 1, &[]).ok().and_then(|d| d.first().copied()).filter(|p| *p != 0) {
                self.state.active_profile = p;
            }
        }
        self.read_lighting();
        Ok(())
    }

    /// Show an effect without storing it.
    pub fn show_live(&self, l: &Lighting, first: bool) -> Result<()> {
        let m = self.model();
        match m.light {
            Light::Classic => {
                for (z, _) in m.zones {
                    if first {
                        let _ = self.conn.set(0x03, 0x00, &[0, *z, 1]);
                        let _ = self.conn.set(0x03, 0x02, &[0, *z, 0]);
                    }
                    self.conn.set(0x03, 0x01, &[0, *z, l.color[0], l.color[1], l.color[2]])?;
                }
                Ok(())
            }
            Light::Standard => self.write_effect_standard(l),
            Light::Kraken => self.write_effect_kraken(l),
            Light::Extended if l.effect == Effect::Off => m.zones.iter().try_for_each(|(z, _)| self.write_off(0, *z).map(|_| ())),
            Light::Extended => m.zones.iter().try_for_each(|(z, _)| self.write_effect(0, *z, l)),
            Light::Dark => Ok(()),
        }
    }

    /// Show the stored lighting again after software drew over it.
    pub fn show_stored(&mut self) -> Result<()> {
        self.read_lighting();
        for (z, l) in self.state.lighting.clone() {
            let p = if self.legacy_light() { self.profile() } else { 0 };
            let _ = self.write_light(p, z, &l)?;
        }
        Ok(())
    }

    fn read_power(&mut self) {
        let level = self.conn.get(0x07, 0x00, 2, &[]).ok().and_then(|d| d.get(1).copied());
        let charging = level.is_some() && self.conn.get(0x07, 0x04, 2, &[]).ok().is_some_and(|d| d.get(1) == Some(&1));
        // Wired devices that accept the command report 0.
        self.state.battery = level.filter(|l| *l > 0 || charging).map(|l| (((l as u32 * 100 + 127) / 255) as u8, charging));
        self.state.sleep_secs = match self.state.battery {
            Some(_) => self.conn.get(0x07, 0x03, 2, &[]).ok().filter(|d| d.len() >= 2).map(|d| be16(d[0], d[1])),
            None => None,
        };
    }

    /// Black at brightness 0 is how "off" is stored on devices without it.
    fn read_zone(&self, p: u8, zone: u8) -> Lighting {
        let mut l = self.read_zone_raw(p, zone);
        if l.brightness == 0 && (l.effect == Effect::Off || (l.effect == Effect::Static && l.color == [0; 3])) {
            l = Lighting { effect: Effect::Off, ..Default::default() };
        }
        l
    }

    fn read_zone_raw(&self, p: u8, zone: u8) -> Lighting {
        let mut l = Lighting::default();
        match self.model().light {
            Light::Extended => {}
            Light::Classic => return self.read_zone_classic(p, zone),
            // The effect can't be read back: keep what was set last.
            _ => {
                if let Some(last) = self.state.lighting.get(&zone) {
                    l = last.clone();
                }
                if let Some(b) = self.read_brightness(p, zone) {
                    l.brightness = b;
                }
                return l;
            }
        }
        if let Ok(d) = self.conn.get(0x0F, 0x02, 0x50, &[p, zone]) {
            // [profile, region, effect, flags, rate, ncolors, rgb...]
            if d.len() >= 6 {
                l.effect = Effect::from_code(d[2]);
                if l.effect == Effect::Wave {
                    l.direction = d[3].max(1);
                    l.speed = d[4];
                } else {
                    l.speed = d[4].clamp(1, 4);
                }
                if d[5] >= 1 && d.len() >= 9 {
                    l.color = [d[6], d[7], d[8]];
                }
            }
        }
        if let Some(b) = self.read_brightness(p, zone) {
            l.brightness = b;
        }
        if l.effect == Effect::Wave && l.speed == 0 {
            l.speed = 0x28;
        }
        l
    }

    fn read_zone_classic(&self, p: u8, zone: u8) -> Lighting {
        let mut l = Lighting::default();
        let get = |id: u8, n: u8| self.conn.get(0x03, id, n, &[p, zone]).ok();
        if let Some(d) = get(0x01, 5).filter(|d| d.len() >= 5) {
            l.color = [d[2], d[3], d[4]];
        }
        l.effect = match get(0x02, 3).and_then(|d| d.get(2).copied()) {
            Some(2) => Effect::Breathing,
            Some(4) => Effect::Spectrum,
            _ => Effect::Static,
        };
        if get(0x00, 3).and_then(|d| d.get(2).copied()) == Some(0) {
            l.effect = Effect::Off;
        }
        if let Some(b) = self.read_brightness(p, zone) {
            l.brightness = b;
        }
        l
    }

    fn read_brightness(&self, p: u8, zone: u8) -> Option<u8> {
        let m = self.model();
        let d = match m.light {
            Light::Extended => self.conn.get(0x0F, 0x04, 3, &[p, zone]),
            // Blade laptops keep the keyboard brightness elsewhere.
            Light::Standard if m.kind == Kind::Laptop => return self.conn.get(0x0E, 0x04, 2, &[1]).ok().and_then(|d| d.get(1).copied()),
            Light::Standard | Light::Classic => self.conn.get(0x03, 0x03, 3, &[p, zone]),
            Light::Kraken | Light::Dark => return None,
        };
        d.ok().and_then(|d| d.get(2).copied())
    }

    fn write_brightness(&self, p: u8, zone: u8, b: u8) -> Result<()> {
        let m = self.model();
        match m.light {
            Light::Extended => self.conn.set(0x0F, 0x04, &[p, zone, b])?,
            Light::Standard if m.kind == Kind::Laptop => self.conn.set(0x0E, 0x04, &[1, b])?,
            Light::Standard | Light::Classic => self.conn.set(0x03, 0x03, &[p, zone, b])?,
            Light::Kraken | Light::Dark => return Ok(()),
        };
        Ok(())
    }

    /// Older protocols: one stored state, no separate live copy.
    fn legacy_light(&self) -> bool {
        self.model().light != Light::Extended
    }

    pub fn read_profile_lighting(&mut self) {
        if self.legacy_light() || !self.state.has_profiles() {
            // One set of lighting: there is nothing to show per profile.
            self.state.profile_lighting.clear();
            return;
        }
        let ids: Vec<u8> = self.state.profiles.iter().map(|p| p.id).collect();
        let mut all = BTreeMap::new();
        for p in ids {
            let zones: BTreeMap<u8, Lighting> = self.model().zones.iter().map(|(z, _)| (*z, self.read_zone(p, *z))).collect();
            all.insert(p, zones);
        }
        self.state.profile_lighting = all;
    }

    /// Write one profile's stored lighting without disturbing what Synapse
    /// shows right now (writing the active profile also changes the live
    /// brightness, so put that back when software draws the lighting).
    fn write_profile_lighting(&mut self, profile: u8, zone: u8, l: &Lighting) -> Result<()> {
        let live = self.read_brightness(0, zone);
        let keep_live = profile == self.state.active_profile && self.state.software_lighting == Some(true);
        self.write_light(profile, zone, l)??;
        if profile == self.state.active_profile {
            if keep_live {
                if let Some(b) = live {
                    let _ = self.write_brightness(0, zone, b);
                }
            } else {
                let _ = self.write_light(0, zone, l);
            }
        }
        let fresh = self.read_zone(profile, zone);
        self.state.profile_lighting.entry(profile).or_default().insert(zone, fresh);
        if profile == self.state.active_profile {
            self.read_lighting();
        }
        Ok(())
    }

    /// If a pinned profile/zone was left at brightness 0 (Synapse does that),
    /// put the pinned brightness back. Returns true when something changed.
    pub fn enforce_pin(&mut self, profile: u8, zone: u8, brightness: u8) -> Result<bool> {
        if !self.state.profile(profile).is_some_and(|p| !p.locked()) || !self.model().zones.iter().any(|(z, _)| *z == zone) {
            return Ok(false);
        }
        let Some(stored) = self.read_brightness(profile, zone) else { return Ok(false) };
        if stored != 0 || brightness == 0 {
            return Ok(false);
        }
        let mut l = self.read_zone(profile, zone);
        if l.effect == Effect::Off {
            return Ok(false); // dark on purpose
        }
        l.brightness = brightness;
        self.write_profile_lighting(profile, zone, &l)?;
        Ok(true)
    }

    /// Retry a read while the device is busy committing to flash (it answers
    /// "busy" or "unsupported" for up to about a second after profile writes).
    fn get_patient(&self, class: u8, id: u8, size: u8, args: &[u8], ms: u64) -> Result<Vec<u8>> {
        let start = std::time::Instant::now();
        loop {
            match self.conn.get(class, id, size, args) {
                Ok(d) => return Ok(d),
                Err(e) if e.is_disconnect() => return Err(e),
                Err(e) => {
                    if start.elapsed() > std::time::Duration::from_millis(ms) {
                        return Err(e);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
            }
        }
    }

    /// The 250-byte profile header: guid(16) name(100, UTF-8) owner(128) hash(6).
    fn read_name_struct(&self, id: u8, patience_ms: u64) -> Option<Vec<u8>> {
        let mut data = Vec::with_capacity(NAME_STRUCT_LEN);
        let mut off = 0usize;
        while off < NAME_STRUCT_LEN {
            let n = (NAME_STRUCT_LEN - off).min(64);
            let args = [id, (off >> 8) as u8, off as u8, 0, n as u8];
            let d = self.get_patient(0x05, 0x08, n as u8 + 5, &args, patience_ms).ok()?;
            // [id, offset(2), size(2), bytes...]
            if d.len() < 5 + n || d[0] != id || ((d[1] as usize) << 8 | d[2] as usize) != off {
                return None;
            }
            data.extend_from_slice(&d[5..5 + n]);
            off += n;
        }
        Some(data)
    }

    fn write_name_struct(&self, id: u8, data: &[u8]) -> Result<()> {
        let mut off = 0usize;
        while off < NAME_STRUCT_LEN {
            let n = (NAME_STRUCT_LEN - off).min(64);
            let mut a = vec![id, (off >> 8) as u8, off as u8, 0, NAME_STRUCT_LEN as u8];
            a.extend_from_slice(&data[off..off + n]);
            self.conn.set(0x05, 0x08, &a)?;
            off += n;
        }
        Ok(())
    }

    fn name_struct(guid: [u8; 16], name: &str, owner: &str, hash: &[u8]) -> Vec<u8> {
        let mut d = vec![0u8; NAME_STRUCT_LEN];
        d[..16].copy_from_slice(&guid);
        // Name: up to 100 bytes of UTF-8, cut on a character boundary.
        let mut end = name.len().min(99);
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        d[16..16 + end].copy_from_slice(&name.as_bytes()[..end]);
        let ob = owner.as_bytes();
        let on = ob.len().min(127);
        d[116..116 + on].copy_from_slice(&ob[..on]);
        let hn = hash.len().min(6);
        d[244..244 + hn].copy_from_slice(&hash[..hn]);
        d
    }

    fn parse_profile(id: u8, data: Option<&[u8]>, kind_hint: bool) -> Profile {
        let mut p = Profile { id, ..Default::default() };
        if let Some(d) = data {
            p.guid.copy_from_slice(&d[..16]);
            let name = &d[16..116];
            let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
            p.name = String::from_utf8_lossy(&name[..end]).trim().to_string();
            let owner = &d[116..244];
            let end = owner.iter().position(|b| *b == 0).unwrap_or(owner.len());
            p.owner = String::from_utf8_lossy(&owner[..end]).to_string();
        }
        p.kind = if id == 1 {
            ProfileKind::Base
        } else if kind_hint && (p.guid == FACTORY_GUID || (id == 2 && p.name == "Factory Default")) {
            ProfileKind::Factory
        } else {
            ProfileKind::Normal
        };
        p
    }

    fn read_profiles(&mut self) {
        self.state.profiles.clear();
        let keyboard = self.model().kind == Kind::Keyboard;
        // Only wait out a flash commit on devices known to have profiles.
        let patience = if self.model().tested || self.state.storage.is_some() { 1500 } else { 0 };
        let list = self.get_patient(0x05, 0x01, 0x50, &[], patience);
        if let Ok(d) = list {
            let n = *d.first().unwrap_or(&0) as usize;
            let ids: Vec<u8> = d.iter().skip(1).take(n).copied().collect();
            for id in ids {
                // Slot 1 has no header on some devices; don't wait for it.
                let data = self.read_name_struct(id, if id == 1 { 0 } else { 800 });
                self.state.profiles.push(Self::parse_profile(id, data.as_deref(), keyboard));
            }
        }
        if let Ok(d) = self.conn.get(0x05, 0x04, 1, &[])
            && let Some(&p) = d.first()
                && p != 0 {
                    self.state.active_profile = p;
                }
        if self.state.profiles.is_empty() {
            self.state.profiles.push(Profile { id: 1, ..Default::default() });
        }
        self.read_storage();
    }

    fn read_storage(&mut self) {
        let max = self.conn.get(0x05, 0x0A, 1, &[]).ok().and_then(|d| d.first().copied());
        let mem = self.conn.get(0x06, 0x0E, 14, &[]).ok().filter(|d| d.len() >= 10);
        let u32_at = |d: &[u8], i: usize| ((d[i] as u32) << 24) | ((d[i + 1] as u32) << 16) | ((d[i + 2] as u32) << 8) | d[i + 3] as u32;
        self.state.storage = max.map(|m| Storage {
            max_profiles: m.max(self.state.profiles.len() as u8),
            memory_total: mem.as_ref().map(|d| u32_at(d, 2)).unwrap_or(0),
            memory_free: mem.as_ref().map(|d| u32_at(d, 6)).unwrap_or(0),
        });
    }

    fn read_smart_tracking(&mut self) {
        // [class 0, sensor 4 (proximity/lift sensor)] -> [class, sensor, mode, height]
        self.state.smart_tracking = self.conn.get(0x0B, 0x0B, 4, &[0, 4]).ok().filter(|d| d.len() >= 4).map(|d| {
            if d[2] == 0 { 0 } else { (d[3] + 1).min(3) }
        });
    }

    /// Add a profile in the next free slot (factory settings) and make it active.
    fn create_profile(&mut self, name: &str) -> Result<u8> {
        self.read_profiles();
        let id = self.state.free_slot().ok_or(ProtoError::Full)?;
        self.conn.set(0x05, 0x02, &[id])?;
        let guid = new_guid();
        self.write_name_struct(id, &Self::name_struct(guid, name, "", &[0; 6]))?;
        // Wait until the header is committed and reads back.
        let _ = self.read_name_struct(id, 2500);
        self.conn.set(0x05, 0x04, &[id])?;
        self.state.active_profile = id;
        self.read_all()?;
        Ok(id)
    }

    fn read_polling(&mut self) {
        let c = &self.conn;
        self.state.polling = if self.model().high_speed_polling {
            c.get(0x00, 0x40, 2, &[0]).ok().and_then(|d| hs_poll_from_code(*d.get(1)?))
        } else {
            c.get(0x00, 0x05, 1, &[]).ok().and_then(|d| poll_from_code(*d.first()?))
        };
    }

    fn read_dpi(&mut self) {
        let p = self.profile();
        if let Ok(d) = self.conn.get(0x04, 0x06, 0x50, &[p]) {
            let active = *d.get(1).unwrap_or(&1) as usize;
            let n = (*d.get(2).unwrap_or(&0) as usize).min(5);
            let mut stages = Vec::new();
            for i in 0..n {
                let o = 3 + i * 7;
                if d.len() >= o + 5 {
                    stages.push((be16(d[o + 1], d[o + 2]), be16(d[o + 3], d[o + 4])));
                }
            }
            if !stages.is_empty() {
                self.state.dpi_active = active.saturating_sub(1).min(stages.len() - 1);
                self.state.dpi_stages = stages;
            }
        }
        if self.state.dpi_stages.is_empty()
            && let Ok(d) = self.conn.get(0x04, 0x05, 7, &[p])
                && d.len() >= 5 {
                    self.state.dpi_stages = vec![(be16(d[1], d[2]), be16(d[3], d[4]))];
                    self.state.dpi_active = 0;
                }
    }

    fn read_button(&self, id: u8) -> Option<Action> {
        let d = self.conn.get(0x02, 0x0C, 0x50, &[self.profile(), id, 0]).ok()?;
        // [profile, button, mode, fn, size, data(5)]
        (d.len() >= 5).then(|| Action::decode(d[3], d[4], &d[5..d.len().min(10)]))
    }

    fn read_buttons(&mut self) {
        self.state.buttons.clear();
        for (i, b) in self.model().buttons.iter().enumerate() {
            if let Some(a) = self.read_button(b.id) {
                self.state.buttons.insert(b.id, a);
            } else if i == 0 && !self.model().tested {
                return; // no onboard button assignments
            }
        }
    }

    fn read_scroll(&mut self) {
        if !self.model().has_scroll_modes {
            return;
        }
        let p = self.profile();
        let c = &self.conn;
        let flag = |id: u8| c.get(0x02, id, 2, &[p]).ok().and_then(|d| d.get(1).map(|v| *v != 0));
        self.state.scroll_free_spin = flag(0x14);
        self.state.smart_reel = flag(0x17);
        self.state.scroll_accel = flag(0x16);
    }

    fn read_keys(&self, layer: u8) -> BTreeMap<u8, Action> {
        let p = self.profile();
        let mut out = BTreeMap::new();
        let mut start = 0u8;
        for _ in 0..40 {
            let Ok(d) = self.conn.get(0x02, 0x0F, 0x50, &[p, layer, start]) else { break };
            // [profile, layer, entries of 8: key, fn, size, data(5)]
            let mut last = None;
            for e in d.get(2..).unwrap_or(&[]).as_chunks::<8>().0 {
                if e[0] == 0 {
                    continue;
                }
                out.insert(e[0], Action::decode(e[1], e[2], &e[3..8]));
                last = Some(e[0]);
            }
            match last {
                Some(l) if l < 255 && l >= start => start = l + 1,
                _ => break,
            }
        }
        out
    }

    fn read_key(&self, layer: u8, id: u8) -> Option<Action> {
        let d = self.conn.get(0x02, 0x0D, 0x50, &[self.profile(), id, layer]).ok()?;
        (d.len() >= 5).then(|| Action::decode(d[3], d[4], &d[5..d.len().min(10)]))
    }

    fn read_analog(&mut self) {
        if !self.model().analog {
            return;
        }
        let p = self.profile();
        let keys: Vec<u8> = self.state.layout().iter().filter(|k| k.analog).map(|k| k.id).collect();
        self.state.analog.clear();
        for chunk in keys.chunks(15) {
            let mut a = vec![0u8; 2 + 5 * chunk.len()];
            a[1] = p;
            for (i, k) in chunk.iter().enumerate() {
                a[2 + 5 * i] = *k;
            }
            if let Ok(d) = self.conn.get(0x02, 0x19, a.len() as u8, &a) {
                for e in d.get(2..).unwrap_or(&[]).as_chunks::<5>().0 {
                    if e[0] == 0 {
                        continue;
                    }
                    let act = fw_to_mm(be16(e[3], e[4]));
                    self.state.analog.entry(e[0]).or_default().actuation = act;
                }
            }
        }
        for chunk in keys.chunks(13) {
            let mut a = vec![0u8; 2 + 6 * chunk.len()];
            a[1] = p;
            for (i, k) in chunk.iter().enumerate() {
                a[2 + 6 * i] = *k;
            }
            if let Ok(d) = self.conn.get(0x02, 0x1A, a.len() as u8, &a) {
                for e in d.get(2..).unwrap_or(&[]).as_chunks::<6>().0 {
                    if e[0] == 0 {
                        continue;
                    }
                    let an = self.state.analog.entry(e[0]).or_default();
                    an.rt_enabled = e[1] != 0;
                    an.rt_up = fw_to_mm(be16(e[2], e[3]));
                    an.rt_down = fw_to_mm(be16(e[4], e[5]));
                }
            }
        }
        self.state.continuous_rt =
            self.conn.get(0x02, 0x20, 2, &[p]).ok().and_then(|d| d.get(1).map(|v| *v != 0));
    }

    fn read_snap_tap(&mut self) {
        if !self.model().snap_tap {
            return;
        }
        self.state.snap_tap = self.conn.get(0x02, 0x21, 4, &[self.profile()]).ok().and_then(|d| {
            (d.len() >= 4).then(|| SnapTap { enabled: d[1] != 0, key1: d[2], key2: d[3] })
        });
    }

    fn read_lighting(&mut self) {
        let p = self.profile();
        let zones: BTreeMap<u8, Lighting> = self.model().zones.iter().map(|(z, _)| (*z, self.read_zone(p, *z))).collect();
        if !self.legacy_light() && self.state.has_profiles() {
            self.state.profile_lighting.insert(p, zones.clone());
        }
        self.state.lighting_known = matches!(self.model().light, Light::Extended | Light::Classic);
        self.state.lighting = zones;
    }

    // ---------------------------------------------------------------- writes

    /// Whole-device effects of the 2014 - 2018 protocol.
    fn write_effect_standard(&self, l: &Lighting) -> Result<()> {
        let [r, g, b] = l.color;
        let a = match l.effect {
            Effect::Off => vec![0],
            Effect::Spectrum => vec![4],
            Effect::Wave => vec![1, l.direction.clamp(1, 2)],
            Effect::Reactive => vec![2, l.speed.clamp(1, 4), r, g, b],
            Effect::Breathing => vec![3, 1, r, g, b, 0, 0, 0],
            _ => vec![6, r, g, b],
        };
        self.conn.set(0x03, 0x0A, &a).map(|_| ())
    }

    /// Older mice and keypads: each LED has a state, a colour and an effect.
    /// Single-colour models refuse the colour, which is fine.
    fn write_effect_classic(&self, p: u8, zone: u8, l: &Lighting) -> Result<()> {
        let on = l.effect != Effect::Off;
        let state = self.conn.set(0x03, 0x00, &[p, zone, on as u8]);
        if !on {
            return state.map(|_| ());
        }
        let code = match l.effect {
            Effect::Breathing => 2,
            Effect::Spectrum => 4,
            _ => 0,
        };
        let color = self.conn.set(0x03, 0x01, &[p, zone, l.color[0], l.color[1], l.color[2]]);
        let effect = self.conn.set(0x03, 0x02, &[p, zone, code]);
        state.or(color).or(effect).map(|_| ())
    }

    fn write_effect_kraken(&self, l: &Lighting) -> Result<()> {
        let old = matches!(self.model().pid, 0x0501 | 0x0504 | 0x0506);
        let (mode, color) = if old { (0x1008, 0x15DE) } else { (0x172D, 0x1741) };
        // Bits: on, breathing, spectrum, sync.
        let bits = match l.effect {
            Effect::Off => 0,
            Effect::Spectrum => 0b0101,
            Effect::Breathing => 0b1011,
            _ => 0b0001,
        };
        if l.effect.uses_color() {
            // No brightness control: scale the colour instead.
            self.conn.write_kraken(color, &l.color.map(|c| (c as u16 * l.brightness as u16 / 255) as u8))?;
        }
        self.conn.write_kraken(mode, &[bits])
    }

    /// Lights off: the device's own "off", or black where it has none (then
    /// returns false).
    fn write_off(&self, profile: u8, zone: u8) -> Result<bool> {
        let off = Lighting { effect: Effect::Off, ..Default::default() };
        if self.model().offers(Effect::Off.code()) {
            match self.write_effect(profile, zone, &off) {
                Ok(()) => return Ok(true),
                Err(ProtoError::Unsupported | ProtoError::Failed) => {}
                Err(e) => return Err(e),
            }
        }
        self.write_effect(profile, zone, &Lighting { effect: Effect::Static, color: [0; 3], ..off })?;
        Ok(false)
    }

    /// Effect and brightness. The inner result is the brightness, which not
    /// every device has.
    fn write_light(&self, profile: u8, zone: u8, l: &Lighting) -> Result<Result<()>> {
        let mut brightness = l.brightness;
        if l.effect != Effect::Off {
            self.write_effect(profile, zone, l)?;
        } else if !self.write_off(profile, zone)? {
            brightness = 0;
        }
        Ok(self.write_brightness(profile, zone, brightness))
    }

    fn write_effect(&self, profile: u8, zone: u8, l: &Lighting) -> Result<()> {
        match self.model().light {
            Light::Extended => {}
            // These have no live copy (profile 0) to write.
            _ if profile == 0 => return Ok(()),
            Light::Standard => return self.write_effect_standard(l),
            Light::Classic => return self.write_effect_classic(profile, zone, l),
            Light::Kraken => return self.write_effect_kraken(l),
            Light::Dark => return Err(ProtoError::Unsupported),
        }
        let (flags, rate, colors): (u8, u8, Vec<u8>) = match l.effect {
            Effect::Off | Effect::Spectrum => (0, 0, vec![]),
            Effect::Static => (0, 0, l.color.to_vec()),
            Effect::Breathing => (1, 0, l.color.to_vec()),
            Effect::Wave => (l.direction.clamp(1, 2), if l.speed == 0 { 0x28 } else { l.speed }, vec![]),
            Effect::Reactive | Effect::Starlight => (0, l.speed.clamp(1, 4), l.color.to_vec()),
            // Software effects cannot be stored; fall back to a static colour.
            Effect::Other(_) => (0, 0, l.color.to_vec()),
        };
        let code = if let Effect::Other(_) = l.effect { 1 } else { l.effect.code() };
        let mut a = vec![profile, zone, code, flags, rate, (colors.len() / 3) as u8];
        a.extend_from_slice(&colors);
        self.conn.set(0x0F, 0x02, &a).map(|_| ())
    }

    pub fn apply(&mut self, op: &Op) -> Result<()> {
        let p = self.profile();
        if self.state.active_locked() && op.edits_active_profile() {
            return Err(ProtoError::Locked);
        }
        match op {
            Op::CreateProfile { name, from, copy_of } => {
                if self.state.free_slot().is_none() {
                    return Err(ProtoError::Full);
                }
                let mut source = from.as_ref().map(|s| (*s.0).clone());
                if let Some(id) = copy_of {
                    if self.state.active_profile != *id {
                        self.conn.set(0x05, 0x04, &[*id])?;
                        self.state.active_profile = *id;
                        self.read_all()?;
                    }
                    source = Some(self.state.clone());
                }
                let new_id = self.create_profile(name)?;
                if let Some(src) = source {
                    for o in diff_ops(&self.state, &src, Scope::ALL) {
                        self.apply(&o)?;
                    }
                    // Copy the lighting that is stored for offline use as well.
                    let stored = src.profile_lighting.get(&src.active_profile);
                    for (zone, _) in self.state.model.zones {
                        let mut l = match stored.and_then(|s| s.get(zone)) {
                            Some(l) if DeviceState::offline_issue(l).is_none() => l.clone(),
                            _ => match src.lighting.get(zone) {
                                Some(l) => l.clone(),
                                None => continue,
                            },
                        };
                        if l.brightness == 0 && l.effect != Effect::Off {
                            l.brightness = 255;
                        }
                        let _ = self.apply(&Op::SetProfileLighting { profile: new_id, zone: *zone, lighting: l });
                    }
                    self.read_all()?;
                }
            }
            Op::RenameProfile { id, name } => {
                let prof = self.state.profile(*id).cloned().ok_or(ProtoError::Failed)?;
                if !prof.can_rename() {
                    return Err(ProtoError::Locked);
                }
                let old = self.read_name_struct(*id, 1500).ok_or(ProtoError::NoResponse)?;
                // Keep guid, owner and hash; only the name changes. No "create"
                // here: that would reset the profile's settings.
                let data = Self::name_struct(prof.guid, name, &prof.owner, &old[244..250]);
                self.write_name_struct(*id, &data)?;
                let fresh = self.read_name_struct(*id, 2500);
                if let Some(p) = self.state.profiles.iter_mut().find(|p| p.id == *id) {
                    *p = Self::parse_profile(*id, fresh.as_deref().or(Some(&data)), self.state.model.kind == Kind::Keyboard);
                }
            }
            Op::DeleteProfile { id } => {
                let prof = self.state.profile(*id).cloned().ok_or(ProtoError::Failed)?;
                if !prof.can_delete() {
                    return Err(ProtoError::Locked);
                }
                if self.state.active_profile == *id {
                    // Never leave the device on a profile that is gone.
                    let to = self.state.profiles.iter().find(|p| p.id != *id && !p.locked()).map(|p| p.id).unwrap_or(1);
                    self.conn.set(0x05, 0x04, &[to])?;
                    self.state.active_profile = to;
                }
                self.conn.set(0x05, 0x03, &[*id])?;
                std::thread::sleep(std::time::Duration::from_millis(150));
                self.read_all()?;
            }
            Op::SetSmartTracking(level) => {
                // Smart Tracking: surface calibration off, lift-off at the chosen
                // height. Mode 0 (off) is applied even though the firmware
                // answers "unsupported" to it, so check by reading back.
                let level = (*level).min(3);
                let _ = self.conn.set(0x0B, 0x03, &[0, 4, 0]);
                let args = if level == 0 { [0, 4, 0, 0] } else { [0, 4, 1, level - 1] };
                let res = self.conn.set(0x0B, 0x0B, &args);
                self.read_smart_tracking();
                if self.state.smart_tracking != Some(level) {
                    res?;
                    return Err(ProtoError::Failed);
                }
            }
            Op::SetProfile(id) => {
                self.conn.set(0x05, 0x04, &[*id])?;
                self.state.active_profile = *id;
                self.read_all()?;
            }
            Op::SetSleep(secs) => {
                self.conn.set(0x07, 0x03, &secs.to_be_bytes())?;
                self.state.sleep_secs = Some(*secs);
            }
            Op::SetPolling(hz) => {
                if self.model().high_speed_polling {
                    let code = hs_poll_code(*hz);
                    self.conn.set(0x00, 0x40, &[0, code])?;
                    let _ = self.conn.set(0x00, 0x40, &[p, code]);
                } else {
                    self.conn.set(0x00, 0x05, &[poll_code(*hz)])?;
                    let _ = self.conn.set(0x00, 0x0E, &[p, poll_code(*hz)]);
                }
                self.read_polling();
            }
            Op::SetDpi { stages, active } => {
                let n = stages.len().clamp(1, 5);
                let max = self.model().max_dpi.max(100);
                let mut a = vec![0u8; 3 + 7 * n];
                a[0] = p;
                a[1] = (*active).min(n - 1) as u8 + 1;
                a[2] = n as u8;
                for (i, (x, y)) in stages.iter().take(n).enumerate() {
                    let (x, y) = ((*x).clamp(100, max), (*y).clamp(100, max));
                    let o = 3 + 7 * i;
                    a[o] = i as u8 + 1;
                    a[o + 1] = (x >> 8) as u8;
                    a[o + 2] = x as u8;
                    a[o + 3] = (y >> 8) as u8;
                    a[o + 4] = y as u8;
                }
                // Models without onboard stages only take the current DPI.
                let staged = self.conn.set(0x04, 0x06, &a);
                if n > 1 {
                    staged?;
                }
                // Make the active stage take effect right away.
                let (x, y) = stages[(*active).min(n - 1)];
                let (x, y) = (x.clamp(100, max), y.clamp(100, max));
                let v = [(x >> 8) as u8, x as u8, (y >> 8) as u8, y as u8, 0, 0];
                let _ = self.conn.set(0x04, 0x05, &[&[p][..], &v].concat());
                if p != 0 {
                    let _ = self.conn.set(0x04, 0x05, &[&[0][..], &v].concat());
                }
                self.read_dpi();
            }
            Op::SetButton { id, action } => {
                let (f, data) = action.encode();
                let mut a = vec![p, *id, 0, f, data.len() as u8];
                a.extend_from_slice(&data);
                a.resize(10, 0);
                self.conn.set(0x02, 0x0C, &a)?;
                if let Some(a) = self.read_button(*id) {
                    self.state.buttons.insert(*id, a);
                }
            }
            Op::SetKey { id, layer, action } => {
                let (f, data) = action.encode();
                let mut a = vec![p, *id, *layer, f, data.len() as u8];
                a.extend_from_slice(&data);
                a.resize(10, 0);
                self.conn.set(0x02, 0x0D, &a)?;
                if let Some(a) = self.read_key(*layer, *id) {
                    if *layer == 1 {
                        self.state.fn_keys.insert(*id, a);
                    } else {
                        self.state.keys.insert(*id, a);
                    }
                }
            }
            Op::SetActuation { keys, mm } => {
                let make = mm_to_fw(mm.clamp(0.1, 4.0));
                let release = make.saturating_sub(ANALOG_STEP as u16).max(256);
                for chunk in keys.chunks(15) {
                    let mut a = vec![0u8, p];
                    for k in chunk {
                        a.extend_from_slice(&[*k, (release >> 8) as u8, release as u8, (make >> 8) as u8, make as u8]);
                    }
                    self.conn.set(0x02, 0x19, &a)?;
                }
                self.read_analog();
            }
            Op::SetRapidTrigger { keys, enabled, down, up } => {
                let dn = mm_to_fw(down.clamp(0.1, 2.5));
                let upv = mm_to_fw(up.clamp(0.1, 2.5));
                for chunk in keys.chunks(13) {
                    let mut a = vec![0u8, p];
                    for k in chunk {
                        a.extend_from_slice(&[*k, *enabled as u8, (upv >> 8) as u8, upv as u8, (dn >> 8) as u8, dn as u8]);
                    }
                    self.conn.set(0x02, 0x1A, &a)?;
                }
                self.read_analog();
            }
            Op::SetContinuousRt(on) => {
                self.conn.set(0x02, 0x20, &[p, *on as u8])?;
                self.state.continuous_rt = Some(*on);
            }
            Op::SetSnapTap(s) => {
                self.conn.set(0x02, 0x21, &[p, s.enabled as u8, s.key1, s.key2])?;
                self.read_snap_tap();
            }
            Op::SetLighting { zones, lighting } => {
                for z in zones {
                    // Stored in the active profile, and applied live (profile 0).
                    let _ = self.write_light(p, *z, lighting)?;
                    let _ = self.write_light(0, *z, lighting);
                    self.state.lighting.insert(*z, lighting.clone());
                }
                self.read_lighting();
            }
            Op::SetBrightness { zones, brightness } => {
                for z in zones {
                    self.write_brightness(p, *z, *brightness)?;
                    let _ = self.write_brightness(0, *z, *brightness);
                    if let Some(l) = self.state.lighting.get_mut(z) {
                        l.brightness = *brightness;
                    }
                    if self.model().light == Light::Kraken
                        && let Some(l) = self.state.lighting.get(z) {
                            self.write_effect_kraken(l)?;
                        }
                }
            }
            Op::SetScroll { free_spin, smart_reel, accel } => {
                if let Some(v) = free_spin {
                    self.conn.set(0x02, 0x14, &[p, *v as u8])?;
                }
                if let Some(v) = smart_reel {
                    self.conn.set(0x02, 0x17, &[p, *v as u8])?;
                }
                if let Some(v) = accel {
                    self.conn.set(0x02, 0x16, &[p, *v as u8])?;
                }
                self.read_scroll();
            }
            Op::LiveBrightness(level) => {
                // Older protocols have no live copy, and dimming the stored one
                // would lose the user's level if we got killed meanwhile.
                if !self.legacy_light() {
                    for (z, _) in self.model().zones {
                        let stored = self.state.lighting.get(z).map(|l| l.brightness).unwrap_or(255);
                        self.write_brightness(0, *z, level.unwrap_or(stored))?;
                    }
                }
            }
            Op::SetProfileLighting { profile, zone, lighting } => {
                if self.state.profile(*profile).is_some_and(|p| p.locked()) {
                    return Err(ProtoError::Locked);
                }
                self.write_profile_lighting(*profile, *zone, lighting)?;
            }
            Op::TakeControl => {
                self.read_control()?;
                // Keep the profile Synapse had active: the firmware falls back
                // to its own last profile when leaving driver mode.
                let before = self.conn.get(0x05, 0x04, 1, &[]).ok().and_then(|d| d.first().copied()).filter(|p| *p != 0);
                if self.state.device_mode.is_some_and(|m| m != 0) {
                    self.conn.set(0x00, 0x04, &[0, 0])?;
                }
                if self.state.software_lighting == Some(true) {
                    self.conn.set(0x0F, 0x10, &[0])?;
                }
                if let Some(p) = before {
                    let now = self.conn.get(0x05, 0x04, 1, &[]).ok().and_then(|d| d.first().copied());
                    if now != Some(p) {
                        let _ = self.conn.set(0x05, 0x04, &[p]);
                    }
                    if self.state.active_profile != p {
                        self.state.active_profile = p;
                        let _ = self.read_all();
                    }
                }
                // Re-show the profile's own lighting in case software left a
                // frozen frame behind. Synapse often keeps the stored
                // brightness at 0 and sets it live; keep the live level then,
                // so the device does not go dark.
                self.read_lighting();
                let zones = if self.legacy_light() { BTreeMap::new() } else { self.state.lighting.clone() };
                for (z, l) in zones {
                    let live = self.conn.get(0x0F, 0x04, 3, &[0, z]).ok().and_then(|d| d.get(2).copied()).unwrap_or(0);
                    let level = if l.brightness == 0 && live > 0 { live } else if l.brightness == 0 { 255 } else { l.brightness };
                    let _ = self.write_effect(0, z, &l);
                    let _ = self.conn.set(0x0F, 0x04, &[0, z, level]);
                }
                self.read_control()?;
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------ undo / diffs

/// Which groups of settings a reset or restore touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub bindings: bool,
    pub analog: bool,
    pub dpi: bool,
    pub lighting: bool,
    pub other: bool,
}

impl Scope {
    pub const ALL: Scope = Scope { bindings: true, analog: true, dpi: true, lighting: true, other: true };
    pub const BINDINGS: Scope = Scope { bindings: true, analog: false, dpi: false, lighting: false, other: false };
    pub const ANALOG: Scope = Scope { bindings: false, analog: true, dpi: false, lighting: false, other: false };
    pub const DPI: Scope = Scope { bindings: false, analog: false, dpi: true, lighting: false, other: false };
    pub const LIGHTING: Scope = Scope { bindings: false, analog: false, dpi: false, lighting: true, other: false };
}

/// The settings a device leaves the factory with.
pub fn factory_state(cur: &DeviceState) -> DeviceState {
    let mut t = cur.clone();
    let m = cur.model;
    // Only what the device reported: other models have fewer controls.
    for b in m.buttons.iter().filter(|b| cur.buttons.contains_key(&b.id)) {
        t.buttons.insert(b.id, (b.default)());
    }
    // Every Razer device ships at 1000 Hz.
    t.polling = t.polling.map(|_| 1000);
    if m.kind.has_keys() {
        for k in cur.layout().iter().filter(|k| k.remappable && !cur.keys.is_empty()) {
            t.keys.insert(k.id, k.default.clone());
            if !cur.fn_keys.is_empty() {
                t.fn_keys.insert(k.id, k.fn_default());
            }
        }
        for a in t.analog.values_mut() {
            *a = Analog { actuation: DEFAULT_ACTUATION, rt_enabled: false, rt_down: DEFAULT_RT, rt_up: DEFAULT_RT };
        }
        if t.continuous_rt.is_some() {
            t.continuous_rt = Some(false);
        }
        if let Some(s) = t.snap_tap.as_mut() {
            *s = SnapTap { enabled: false, key1: 31, key2: 33 };
        }
    }
    if !m.default_dpi.is_empty() {
        t.dpi_stages = m.default_dpi.iter().map(|d| (*d, *d)).collect();
        t.dpi_active = 1.min(t.dpi_stages.len() - 1);
    }
    for l in t.lighting.values_mut() {
        *l = Lighting::factory();
        if !m.offers(Effect::Spectrum.code()) {
            l.effect = Effect::Static;
        }
    }
    if t.scroll_free_spin.is_some() {
        t.scroll_free_spin = Some(false);
        t.smart_reel = t.smart_reel.map(|_| false);
        t.scroll_accel = t.scroll_accel.map(|_| false);
    }
    t
}

/// Ops that turn `cur` into `target`, limited to `scope`.
pub fn diff_ops(cur: &DeviceState, target: &DeviceState, scope: Scope) -> Vec<Op> {
    let mut ops = Vec::new();
    if scope.bindings {
        for (id, a) in &target.buttons {
            if cur.buttons.get(id) != Some(a) {
                ops.push(Op::SetButton { id: *id, action: a.clone() });
            }
        }
        for (layer, map) in [(0u8, &target.keys), (1u8, &target.fn_keys)] {
            for (id, a) in map {
                if cur.layer(layer).get(id) != Some(a) {
                    ops.push(Op::SetKey { id: *id, layer, action: a.clone() });
                }
            }
        }
    }
    if scope.analog {
        let changed: Vec<u8> =
            target.analog.iter().filter(|(id, a)| cur.analog.get(*id) != Some(*a)).map(|(id, _)| *id).collect();
        ops.extend(analog_ops(&target.analog, &changed));
        if let (Some(t), Some(c)) = (target.continuous_rt, cur.continuous_rt)
            && t != c {
                ops.push(Op::SetContinuousRt(t));
            }
        if let (Some(t), Some(c)) = (target.snap_tap, cur.snap_tap)
            && t != c {
                ops.push(Op::SetSnapTap(t));
            }
    }
    if scope.dpi && !target.dpi_stages.is_empty()
        && (target.dpi_stages != cur.dpi_stages || target.dpi_active != cur.dpi_active) {
            ops.push(Op::SetDpi { stages: target.dpi_stages.clone(), active: target.dpi_active });
        }
    if scope.lighting {
        for (z, l) in &target.lighting {
            if cur.lighting.get(z) != Some(l) {
                ops.push(Op::SetLighting { zones: vec![*z], lighting: l.clone() });
            }
        }
    }
    if scope.other {
        if target.scroll_free_spin != cur.scroll_free_spin
            || target.smart_reel != cur.smart_reel
            || target.scroll_accel != cur.scroll_accel
        {
            ops.push(Op::SetScroll {
                free_spin: target.scroll_free_spin,
                smart_reel: target.smart_reel,
                accel: target.scroll_accel,
            });
        }
        if let (Some(t), Some(c)) = (target.polling, cur.polling)
            && t != c {
                ops.push(Op::SetPolling(t));
            }
    }
    ops
}

/// Group per-key analog values into as few writes as possible.
fn analog_ops(values: &BTreeMap<u8, Analog>, keys: &[u8]) -> Vec<Op> {
    let mut act: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut rt: BTreeMap<(bool, u32, u32), Vec<u8>> = BTreeMap::new();
    let q = |v: f32| (v * 10.0).round() as u32;
    for k in keys {
        if let Some(a) = values.get(k) {
            act.entry(q(a.actuation)).or_default().push(*k);
            rt.entry((a.rt_enabled, q(a.rt_down), q(a.rt_up))).or_default().push(*k);
        }
    }
    let mut ops = Vec::new();
    for (mm, keys) in act {
        ops.push(Op::SetActuation { keys, mm: mm as f32 / 10.0 });
    }
    for ((enabled, down, up), keys) in rt {
        let d = if down == 0 { DEFAULT_RT } else { down as f32 / 10.0 };
        let u = if up == 0 { DEFAULT_RT } else { up as f32 / 10.0 };
        ops.push(Op::SetRapidTrigger { keys, enabled, down: d, up: u });
    }
    ops
}

/// Ops that undo `op`, computed from the state before it is applied.
pub fn inverse(op: &Op, cur: &DeviceState) -> Vec<Op> {
    match op {
        Op::SetProfile(_) => vec![Op::SetProfile(cur.active_profile)],
        Op::SetPolling(_) => cur.polling.map(Op::SetPolling).into_iter().collect(),
        Op::SetDpi { .. } => vec![Op::SetDpi { stages: cur.dpi_stages.clone(), active: cur.dpi_active }],
        Op::SetButton { id, .. } => {
            cur.buttons.get(id).map(|a| Op::SetButton { id: *id, action: a.clone() }).into_iter().collect()
        }
        Op::SetKey { id, layer, .. } => cur
            .layer(*layer)
            .get(id)
            .map(|a| Op::SetKey { id: *id, layer: *layer, action: a.clone() })
            .into_iter()
            .collect(),
        Op::SetActuation { keys, .. } | Op::SetRapidTrigger { keys, .. } => analog_ops(&cur.analog, keys),
        Op::SetContinuousRt(_) => cur.continuous_rt.map(Op::SetContinuousRt).into_iter().collect(),
        Op::SetSnapTap(_) => cur.snap_tap.map(Op::SetSnapTap).into_iter().collect(),
        Op::SetLighting { zones, .. } | Op::SetBrightness { zones, .. } => zones
            .iter()
            .filter_map(|z| cur.lighting.get(z).map(|l| Op::SetLighting { zones: vec![*z], lighting: l.clone() }))
            .collect(),
        Op::SetScroll { .. } => vec![Op::SetScroll {
            free_spin: cur.scroll_free_spin,
            smart_reel: cur.smart_reel,
            accel: cur.scroll_accel,
        }],
        Op::SetProfileLighting { profile, zone, .. } => cur
            .profile_lighting
            .get(profile)
            .and_then(|z| z.get(zone))
            .map(|l| Op::SetProfileLighting { profile: *profile, zone: *zone, lighting: l.clone() })
            .into_iter()
            .collect(),
        Op::CreateProfile { .. } => cur.free_slot().map(|id| Op::DeleteProfile { id }).into_iter().collect(),
        Op::RenameProfile { id, .. } => cur
            .profile(*id)
            .map(|p| Op::RenameProfile { id: *id, name: p.name.clone() })
            .into_iter()
            .collect(),
        Op::SetSleep(_) => cur.sleep_secs.map(Op::SetSleep).into_iter().collect(),
        Op::SetSmartTracking(_) => cur.smart_tracking.map(Op::SetSmartTracking).into_iter().collect(),
        // Deleting is undone from the automatic backup (Profiles tab → Import).
        Op::DeleteProfile { .. } | Op::LiveBrightness(_) | Op::TakeControl => vec![],
    }
}

/// Random 16-byte id for a new profile (no extra crates: time + counter + ASLR).
fn new_guid() -> [u8; 16] {
    use std::hash::{BuildHasher, Hasher};
    let mut g = [0u8; 16];
    for (i, chunk) in g.chunks_mut(8).enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_usize(i);
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    g[7] = (g[7] & 0x0f) | 0x40; // version 4 (stored byte-swapped like Synapse)
    g[8] = (g[8] & 0x3f) | 0x80;
    g
}

// ----------------------------------------------------------------- backups

fn hex(b: &[u8]) -> String {
    if b.is_empty() { "-".into() } else { b.iter().map(|x| format!("{x:02x}")).collect() }
}
fn unhex(s: &str) -> Vec<u8> {
    if s == "-" {
        return vec![];
    }
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}
fn action_text(a: &Action) -> String {
    let (f, d) = a.encode();
    format!("{f} {}", hex(&d))
}
fn action_parse(f: &str, d: &str) -> Option<Action> {
    let f: u8 = f.parse().ok()?;
    let mut d = unhex(d);
    let n = d.len() as u8;
    d.resize(5, 0);
    Some(Action::decode(f, n, &d))
}

/// Plain-text snapshot of everything Keytier can restore.
pub fn backup_text(s: &DeviceState) -> String {
    let mut o = String::new();
    o += "keytier-backup 1\n";
    o += &format!("device {:04x} {}\n", s.model.pid, s.model.name);
    o += &format!("profile {} {}\n", s.active_profile, s.profile_name(s.active_profile));
    if let Some(p) = s.polling {
        o += &format!("polling {p}\n");
    }
    if !s.dpi_stages.is_empty() {
        let st: Vec<String> = s.dpi_stages.iter().map(|(x, y)| format!("{x}:{y}")).collect();
        o += &format!("dpi {} {}\n", s.dpi_active, st.join(" "));
    }
    for (id, a) in &s.buttons {
        o += &format!("button {id} {}\n", action_text(a));
    }
    for (layer, map) in [(0, &s.keys), (1, &s.fn_keys)] {
        for (id, a) in map {
            o += &format!("key {layer} {id} {}\n", action_text(a));
        }
    }
    for (id, a) in &s.analog {
        o += &format!("analog {id} {:.1} {} {:.1} {:.1}\n", a.actuation, a.rt_enabled as u8, a.rt_down, a.rt_up);
    }
    if let Some(c) = s.continuous_rt {
        o += &format!("crt {}\n", c as u8);
    }
    if let Some(t) = s.snap_tap {
        o += &format!("snaptap {} {} {}\n", t.enabled as u8, t.key1, t.key2);
    }
    for (z, l) in &s.lighting {
        o += &format!(
            "light {z} {} {} {} {} {} {} {}\n",
            l.effect.code(),
            l.direction,
            l.speed,
            l.color[0],
            l.color[1],
            l.color[2],
            l.brightness
        );
    }
    let b = |v: Option<bool>| v.map(|x| (x as u8).to_string()).unwrap_or("-".into());
    o += &format!("scroll {} {} {}\n", b(s.scroll_free_spin), b(s.smart_reel), b(s.scroll_accel));
    o
}

/// Apply a backup on top of `cur`. Returns None if it is for another device.
pub fn parse_backup(text: &str, cur: &DeviceState) -> Option<DeviceState> {
    let mut t = cur.clone();
    let mut ok = false;
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        let num = |i: usize| w.get(i).and_then(|v| v.parse::<f32>().ok());
        let byte = |i: usize| w.get(i).and_then(|v| v.parse::<u8>().ok());
        match w.first().copied() {
            Some("device") => {
                ok = w.get(1).and_then(|v| u16::from_str_radix(v, 16).ok()) == Some(cur.model.pid);
            }
            Some("polling") => t.polling = num(1).map(|v| v as u16).or(t.polling),
            Some("dpi") => {
                let st: Vec<(u16, u16)> = w[2..]
                    .iter()
                    .filter_map(|p| {
                        let (x, y) = p.split_once(':')?;
                        Some((x.parse().ok()?, y.parse().ok()?))
                    })
                    .collect();
                if !st.is_empty() {
                    t.dpi_active = (num(1).unwrap_or(0.0) as usize).min(st.len() - 1);
                    t.dpi_stages = st;
                }
            }
            Some("button") if w.len() >= 4 => {
                if let (Some(id), Some(a)) = (byte(1), action_parse(w[2], w[3])) {
                    t.buttons.insert(id, a);
                }
            }
            Some("key") if w.len() >= 5 => {
                if let (Some(layer), Some(id), Some(a)) = (byte(1), byte(2), action_parse(w[3], w[4])) {
                    if layer == 1 {
                        t.fn_keys.insert(id, a);
                    } else {
                        t.keys.insert(id, a);
                    }
                }
            }
            Some("analog") if w.len() >= 6 => {
                if let Some(id) = byte(1) {
                    t.analog.insert(
                        id,
                        Analog {
                            actuation: num(2).unwrap_or(DEFAULT_ACTUATION),
                            rt_enabled: byte(3) == Some(1),
                            rt_down: num(4).unwrap_or(DEFAULT_RT),
                            rt_up: num(5).unwrap_or(DEFAULT_RT),
                        },
                    );
                }
            }
            Some("crt") => t.continuous_rt = byte(1).map(|v| v != 0).or(t.continuous_rt),
            Some("snaptap") if w.len() >= 4 => {
                if let (Some(e), Some(a), Some(b)) = (byte(1), byte(2), byte(3)) {
                    t.snap_tap = Some(SnapTap { enabled: e != 0, key1: a, key2: b });
                }
            }
            Some("light") if w.len() >= 9 => {
                if let Some(z) = byte(1) {
                    t.lighting.insert(
                        z,
                        Lighting {
                            effect: Effect::from_code(byte(2).unwrap_or(1)),
                            direction: byte(3).unwrap_or(1),
                            speed: byte(4).unwrap_or(2),
                            color: [byte(5).unwrap_or(0), byte(6).unwrap_or(255), byte(7).unwrap_or(0)],
                            brightness: byte(8).unwrap_or(255),
                        },
                    );
                }
            }
            Some("scroll") if w.len() >= 4 => {
                let f = |i: usize| byte(i).map(|v| v != 0);
                t.scroll_free_spin = f(1).or(t.scroll_free_spin);
                t.smart_reel = f(2).or(t.smart_reel);
                t.scroll_accel = f(3).or(t.scroll_accel);
            }
            _ => {}
        }
    }
    ok.then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::model_for;

    fn sample() -> DeviceState {
        let mut s = DeviceState::new("k".into(), model_for(0x02A6).unwrap());
        for k in s.model.layout(&BTreeMap::new()).iter().filter(|k| k.remappable) {
            s.keys.insert(k.id, k.default.clone());
        }
        s.fn_keys.insert(16, Action::Razer(0x70));
        s.analog.insert(18, Analog { actuation: 1.2, rt_enabled: true, rt_down: 0.3, rt_up: 0.5 });
        s.analog.insert(31, Analog { actuation: 1.5, rt_enabled: false, rt_down: 0.4, rt_up: 0.4 });
        s.snap_tap = Some(SnapTap { enabled: false, key1: 31, key2: 33 });
        s.continuous_rt = Some(false);
        s.lighting.insert(5, Lighting::default());
        s.polling = Some(1000);
        s
    }

    #[test]
    fn backup_roundtrip_has_no_diff() {
        let s = sample();
        let t = parse_backup(&backup_text(&s), &s).unwrap();
        assert!(diff_ops(&s, &t, Scope::ALL).is_empty());
    }

    #[test]
    fn backup_for_other_device_is_rejected() {
        let s = sample();
        let mouse = DeviceState::new("m".into(), model_for(0x0099).unwrap());
        assert!(parse_backup(&backup_text(&s), &mouse).is_none());
    }

    #[test]
    fn factory_reset_resets_remaps() {
        let mut s = sample();
        s.keys.insert(18, Action::Disabled);
        let ops = diff_ops(&s, &factory_state(&s), Scope::BINDINGS);
        assert!(ops.iter().any(|o| matches!(o, Op::SetKey { id: 18, layer: 0, action: Action::Key { usage: 0x1A, .. } })));
    }
}

/// Every catalogue model against simulated firmware.
#[cfg(test)]
mod catalogue_tests {
    use super::*;
    use crate::catalog::CATALOG;
    use crate::models::{Light, model_for, unknown_model};
    use crate::sim::SimDevice;

    fn open(model: &'static Model) -> Device {
        let mut d = Device::new(Conn::sim(SimDevice::new(model)), "sim".into(), model);
        d.read_all().unwrap_or_else(|e| panic!("{}: {e}", model.name));
        d
    }

    #[test]
    fn every_model_reads() {
        for e in CATALOG {
            let d = open(model_for(e.0).unwrap());
            let s = &d.state;
            assert_eq!(s.lighting.len(), s.model.zones.len(), "{}", s.model.name);
            assert!(s.model.kind != Kind::Mouse || !s.dpi_stages.is_empty(), "{}", s.model.name);
        }
    }

    #[test]
    fn every_offered_effect_is_accepted_and_undoes() {
        for e in CATALOG {
            let mut d = open(model_for(e.0).unwrap());
            let name = d.state.model.name;
            let zones: Vec<u8> = d.state.model.zones.iter().map(|z| z.0).collect();
            if d.state.model.light == Light::Dark {
                continue;
            }
            for code in 0..=7u8 {
                if !d.state.model.offers(code) {
                    continue;
                }
                let before = d.state.clone();
                let l = Lighting { effect: Effect::from_code(code), color: [1, 2, 3], direction: 1, speed: if code == 4 { 0x28 } else { 2 }, brightness: 99 };
                let op = Op::SetLighting { zones: zones.clone(), lighting: l };
                d.apply(&op).unwrap_or_else(|e| panic!("{name} effect {code}: {e}"));
                assert!(d.state.lighting.values().all(|x| x.effect.code() == code && x.brightness == 99), "{name} effect {code}: {:?}", d.state.lighting);
                for o in inverse(&op, &before) {
                    d.apply(&o).unwrap();
                }
                assert!(d.state.lighting.iter().all(|(z, x)| x.effect == before.lighting[z].effect && x.brightness == before.lighting[z].brightness), "{name} undo {code}");
            }
        }
    }

    #[test]
    fn dpi_polling_and_reset_work_on_every_mouse() {
        for e in CATALOG.iter().filter(|e| e.2 == Kind::Mouse) {
            let mut d = open(model_for(e.0).unwrap());
            let max = d.state.model.max_dpi;
            d.apply(&Op::SetDpi { stages: vec![(400, 400), (max, max)], active: 1 }).unwrap();
            assert_eq!(d.state.dpi_stages, vec![(400, 400), (max, max)], "{}", d.state.model.name);
            for hz in d.state.model.polling {
                d.apply(&Op::SetPolling(*hz)).unwrap();
                assert_eq!(d.state.polling, Some(*hz), "{}", d.state.model.name);
            }
            d.apply(&Op::SetButton { id: 4, action: Action::Disabled }).unwrap();
            for op in diff_ops(&d.state, &factory_state(&d.state), Scope::ALL) {
                d.apply(&op).unwrap_or_else(|e| panic!("{} {op:?}: {e}", d.state.model.name));
            }
            assert!(diff_ops(&d.state, &factory_state(&d.state), Scope::BINDINGS).is_empty());
        }
    }

    #[test]
    fn keyboards_remap_and_reset() {
        for e in CATALOG.iter().filter(|e| e.2 == Kind::Keyboard) {
            let mut d = open(model_for(e.0).unwrap());
            if d.state.keys.is_empty() {
                continue; // Kraken-style or no onboard keys
            }
            d.apply(&Op::SetKey { id: 18, layer: 0, action: Action::Disabled }).unwrap();
            for op in diff_ops(&d.state, &factory_state(&d.state), Scope::ALL) {
                d.apply(&op).unwrap_or_else(|e| panic!("{} {op:?}: {e}", d.state.model.name));
            }
            assert_eq!(d.state.keys[&18], Action::Key { mods: 0, usage: 0x1A });
        }
    }

    #[test]
    fn unknown_product_ids_describe_themselves() {
        // Firmware of a Basilisk V3 behind a product id nobody has listed.
        let real = model_for(0x0099).unwrap();
        let unknown = unknown_model(0x0FED, "Basilisk V9", Kind::Mouse);
        let mut d = Device::new(Conn::sim(SimDevice::new(real)), "sim".into(), unknown);
        d.read_all().unwrap();
        let zones: Vec<_> = d.state.model.zones.iter().map(|z| z.1).collect();
        assert_eq!(zones, ["Logo", "Scroll wheel", "Underglow"]);
        assert_eq!(d.state.model.region_leds, &[(1, 1), (1, 1), (1, 9)]);
        assert!(!d.state.model.tested && d.state.has_profiles());
        assert!(!d.state.buttons.is_empty() && !d.state.dpi_stages.is_empty());
    }

    #[test]
    fn wireless_mice_show_battery_and_sleep() {
        let mut d = open(model_for(0x00C1).unwrap());
        assert_eq!(d.state.battery, Some((78, false)));
        d.apply(&Op::SetSleep(600)).unwrap();
        d.read_all().unwrap();
        assert_eq!(d.state.sleep_secs, Some(600));
        assert_eq!(open(model_for(0x0099).unwrap()).state.battery, None);
    }

    #[test]
    fn off_works_on_every_device_with_lights() {
        let lights = |m: &'static Model, real: &'static Model| {
            let mut d = Device::new(Conn::sim(SimDevice::new(real)), "sim".into(), m);
            d.read_all().unwrap();
            let zones: Vec<u8> = m.zones.iter().map(|z| z.0).collect();
            let before = d.state.clone();
            let op = Op::SetLighting { zones, lighting: Lighting { effect: Effect::Off, ..Default::default() } };
            d.apply(&op).unwrap_or_else(|e| panic!("{}: {e}", m.name));
            assert!(d.state.lighting.values().all(|l| l.effect == Effect::Off), "{}: {:?}", m.name, d.state.lighting);
            // Written the way it was asked to: nothing shines at 0 brightness.
            let black = d.conn.sim_log().iter().any(|(c, i, a)| (*c, *i) == (0x0F, 2) && a[2] == 1 && a[6..9] == [0; 3]);
            for o in inverse(&op, &before) {
                d.apply(&o).unwrap();
            }
            assert!(d.state.lighting.iter().all(|(z, l)| l.effect == before.lighting[z].effect && l.brightness == before.lighting[z].brightness), "{} undo", m.name);
            black
        };
        for e in CATALOG.iter().filter(|e| e.3 != Light::Dark) {
            let m = model_for(e.0).unwrap();
            assert!(!lights(m, m), "{} has its own off", m.name);
        }
        // No "off": known from the device's own list, or only found out when it refuses.
        let base = model_for(0x0C04).unwrap();
        let without = crate::models::with_discovery(base, 0x1F, &[(5, 1, 1)], &[1, 2, 3], false);
        let unaware = crate::models::with_discovery(base, 0x1F, &[(5, 1, 1)], &[], false);
        assert!(lights(without, without));
        assert!(lights(unaware, without));
        // A profile dark on purpose is not "repaired" by the brightness guard.
        let mut d = open(model_for(0x0099).unwrap());
        d.apply(&Op::SetProfileLighting { profile: 1, zone: 1, lighting: Lighting { color: [0; 3], brightness: 0, ..Default::default() } }).unwrap();
        assert!(!d.enforce_pin(1, 1, 200).unwrap());
        d.apply(&Op::SetProfileLighting { profile: 1, zone: 1, lighting: Lighting { brightness: 0, ..Default::default() } }).unwrap();
        assert!(d.enforce_pin(1, 1, 200).unwrap());
    }
}

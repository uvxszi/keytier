//! Light sync: one effect across every RGB device, whatever the brand.
//!
//! Runs in the Keytier window while it is open, otherwise in the background
//! guardian, so the lights keep going with the window closed. Razer devices
//! are driven directly; other brands through OpenRGB, HID LampArray (Windows
//! Dynamic Lighting) or, for Gigabyte boards, their own protocol.

pub mod effects;
pub mod fusion;
pub mod lamparray;
pub mod openrgb;
pub mod razer;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::config::{self, Settings};
use crate::device::Device;
use crate::finder::Finder;
use crate::models::{Kind, Light, model_for};
use crate::proto::Conn;
use crate::sim::{DEMO_PIDS, SimDevice};
use crate::system;
use effects::{SyncEffect, color};

const FRAME: Duration = Duration::from_millis(50);
const RESCAN: Duration = Duration::from_secs(5);

/// What light sync does with a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Shows the effect.
    Sync,
    /// Kept dark.
    Off,
    /// Left alone: it shows its own lighting.
    Own,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SyncConfig {
    pub enabled: bool,
    pub effect: SyncEffect,
    pub colors: [[u8; 3]; 2],
    /// 1..=100, 50 = normal.
    pub speed: u8,
    /// Percent.
    pub brightness: u8,
    /// Address of an OpenRGB SDK server; empty = don't look for one.
    pub openrgb: String,
    /// What the user picked per device (else: Razer synced, others left alone).
    pub chosen: BTreeMap<String, Choice>,
}

impl Default for SyncConfig {
    fn default() -> Self {
        SyncConfig {
            enabled: false,
            effect: SyncEffect::Aurora,
            colors: [[61, 220, 132], [38, 96, 255]],
            speed: 50,
            brightness: 100,
            openrgb: "127.0.0.1:6742".into(),
            chosen: BTreeMap::new(),
        }
    }
}

impl SyncConfig {
    fn path() -> PathBuf {
        config::dir().join("sync.ini")
    }

    pub fn load() -> SyncConfig {
        Self::parse(&std::fs::read_to_string(Self::path()).unwrap_or_default())
    }

    fn parse(text: &str) -> SyncConfig {
        let mut s = SyncConfig::default();
        let rgb = |v: &str| {
            let n = u32::from_str_radix(v.trim_start_matches('#'), 16).ok()?;
            Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
        };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "enabled" => s.enabled = v == "1",
                "effect" => s.effect = SyncEffect::from_label(v).unwrap_or(s.effect),
                "color1" => s.colors[0] = rgb(v).unwrap_or(s.colors[0]),
                "color2" => s.colors[1] = rgb(v).unwrap_or(s.colors[1]),
                "speed" => s.speed = v.parse().unwrap_or(50).clamp(1, 100),
                "brightness" => s.brightness = v.parse().unwrap_or(100).min(100),
                "openrgb" => s.openrgb = v.to_string(),
                "on" => drop(s.chosen.insert(v.to_string(), Choice::Sync)),
                "dark" => drop(s.chosen.insert(v.to_string(), Choice::Off)),
                // Named so by 1.0, before devices could be kept dark.
                "off" => drop(s.chosen.insert(v.to_string(), Choice::Own)),
                _ => {}
            }
        }
        s
    }

    fn text(&self) -> String {
        let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
        let mut t = format!(
            "# Keytier light sync\nenabled={}\neffect={}\ncolor1={}\ncolor2={}\nspeed={}\nbrightness={}\nopenrgb={}\n",
            self.enabled as u8,
            self.effect.label(),
            hex(self.colors[0]),
            hex(self.colors[1]),
            self.speed,
            self.brightness,
            self.openrgb
        );
        for (id, choice) in &self.chosen {
            let key = match choice {
                Choice::Sync => "on",
                Choice::Off => "dark",
                Choice::Own => "off",
            };
            t += &format!("{key}={}\n", id.replace(['\r', '\n'], " "));
        }
        t
    }

    pub fn save(&self) -> std::io::Result<()> {
        let tmp = Self::path().with_extension("tmp");
        std::fs::write(&tmp, self.text())?;
        std::fs::rename(tmp, Self::path())
    }

    fn modified() -> Option<SystemTime> {
        std::fs::metadata(Self::path()).ok()?.modified().ok()
    }

    pub fn choice(&self, id: &str, source: Source) -> Choice {
        self.chosen.get(id).copied().unwrap_or(if source == Source::Razer { Choice::Sync } else { Choice::Own })
    }

    /// Colour of a point, brightness applied.
    pub fn color_at(&self, x: f32, y: f32, secs: f32) -> [u8; 3] {
        let speed = (self.speed as f32 / 50.0).powf(1.5);
        color(self.effect, &self.colors, x, y, secs * speed).map(|v| (v as u32 * self.brightness as u32 / 100) as u8)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Razer,
    OpenRgb,
    LampArray,
    Gigabyte,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Razer => "Razer",
            Source::OpenRgb => "via OpenRGB",
            Source::LampArray => "Dynamic Lighting",
            Source::Gigabyte => "RGB Fusion 2",
        }
    }
}

/// A device as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetInfo {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub source: Source,
    pub leds: usize,
    /// Light sync drives it (lit or dark).
    pub on: bool,
    /// Kept dark, by itself or because the effect is Off.
    pub off: bool,
    /// Why it isn't being lit although it is on.
    pub paused: Option<String>,
}

enum Driver {
    Razer(Box<razer::RazerTarget>),
    OpenRgb { index: u32, taken: bool },
    Lamp(lamparray::LampArray),
    Fusion(fusion::Fusion),
    Demo,
}

struct Target {
    info: TargetInfo,
    points: Vec<(f32, f32)>,
    driver: Driver,
}

#[derive(Default)]
struct Shared {
    config: SyncConfig,
    targets: Vec<TargetInfo>,
    openrgb: bool,
}

/// Handle held by the window (or the guardian). Dropping it stops the lights.
pub struct Sync {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Window,
    Guardian,
    Demo,
}

fn lock(s: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sync {
    pub fn start(role: Role) -> Sync {
        let config = if role == Role::Demo { SyncConfig { enabled: true, ..Default::default() } } else { SyncConfig::load() };
        let shared = Arc::new(Mutex::new(Shared { config, ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, q) = (shared.clone(), stop.clone());
        let thread = thread::Builder::new().name("light-sync".into()).spawn(move || Engine::new(role).run(&s, &q)).ok();
        Sync { shared, stop, thread }
    }

    pub fn config(&self) -> SyncConfig {
        lock(&self.shared).config.clone()
    }

    pub fn set(&self, c: SyncConfig) {
        lock(&self.shared).config = c;
    }

    pub fn targets(&self) -> Vec<TargetInfo> {
        lock(&self.shared).targets.clone()
    }

    pub fn openrgb_connected(&self) -> bool {
        lock(&self.shared).openrgb
    }
}

impl Drop for Sync {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Engine {
    role: Role,
    api: Option<hidapi::HidApi>,
    finder: Finder,
    targets: Vec<Target>,
    openrgb: Option<openrgb::Client>,
    openrgb_retry: Instant,
    /// HID paths that failed to open or parse as something we can light.
    refused: BTreeSet<String>,
}

impl Engine {
    fn new(role: Role) -> Engine {
        Engine {
            role,
            api: None,
            finder: Finder::default(),
            targets: vec![],
            openrgb: None,
            openrgb_retry: Instant::now(),
            refused: BTreeSet::new(),
        }
    }

    fn run(mut self, shared: &Mutex<Shared>, stop: &AtomicBool) {
        let start = Instant::now();
        let mut scanned: Option<Instant> = None;
        let mut settings = Settings::load();
        let (mut mtime, mut settings_mtime, mut checked) = (SyncConfig::modified(), Settings::modified(), Instant::now());
        while !stop.load(Ordering::Relaxed) {
            let frame_start = Instant::now();
            if checked.elapsed() > Duration::from_secs(1) {
                checked = Instant::now();
                if self.role == Role::Guardian && SyncConfig::modified() != mtime {
                    mtime = SyncConfig::modified();
                    lock(shared).config = SyncConfig::load();
                }
                if Settings::modified() != settings_mtime {
                    settings_mtime = Settings::modified();
                    settings = Settings::load();
                }
            }
            let cfg = lock(shared).config.clone();
            if self.role == Role::Guardian {
                let window = system::Instance::exists(system::GUI_INSTANCE);
                if window || !cfg.enabled {
                    // An open window takes over without the lights blinking.
                    self.drop_targets(!window);
                    scanned = None;
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
            }
            if scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
                scanned = Some(Instant::now());
                self.scan(&cfg);
            }
            let dark = self.role != Role::Demo
                && ((settings.idle_off_minutes > 0 && system::idle_ms() as u64 >= settings.idle_off_minutes as u64 * 60_000)
                    || (settings.display_off && !system::display_on()));
            self.draw(&cfg, start.elapsed().as_secs_f32(), dark);
            {
                let mut s = lock(shared);
                s.targets = self.targets.iter().map(|t| t.info.clone()).collect();
                s.openrgb = self.openrgb.is_some();
            }
            let pace = if cfg.enabled && self.role != Role::Demo { FRAME } else { Duration::from_millis(150) };
            thread::sleep(pace.saturating_sub(frame_start.elapsed()).max(Duration::from_millis(4)));
        }
        // The guardian carries on after the window closes, so don't flash the
        // stored lighting in between.
        let handover = self.role == Role::Window
            && lock(shared).config.enabled
            && system::Instance::exists(system::BACKGROUND_INSTANCE);
        self.drop_targets(!handover);
    }

    fn drop_targets(&mut self, release: bool) {
        for mut t in self.targets.drain(..) {
            if release {
                t.release();
            }
        }
        self.openrgb = None;
    }

    fn has(&self, id: &str) -> bool {
        self.targets.iter().any(|t| t.info.id == id)
    }

    fn add(&mut self, id: String, name: String, kind: Kind, source: Source, points: Vec<(f32, f32)>, driver: Driver) {
        let info = TargetInfo { id, name, kind, source, leds: points.len(), on: false, off: false, paused: None };
        self.targets.push(Target { info, points, driver });
    }

    fn scan(&mut self, cfg: &SyncConfig) {
        if self.role == Role::Demo {
            return self.scan_demo();
        }
        self.scan_razer();
        self.scan_openrgb(cfg);
        self.scan_hid();
    }

    fn scan_razer(&mut self) {
        let api = match self.api.take() {
            Some(mut a) => a.refresh_devices().is_ok().then_some(a),
            None => hidapi::HidApi::new().ok(),
        };
        let Some(api) = api else { return };
        let found = self.finder.scan(&api);
        self.targets.retain(|t| !matches!(t.driver, Driver::Razer(_)) || found.iter().any(|f| f.key == t.info.id));
        for f in found {
            if f.model.light == Light::Dark || self.has(&f.key) {
                continue;
            }
            let Ok(Ok(t)) = f.open(&api).map(razer::RazerTarget::new) else { continue };
            let m = t.dev.state.model;
            self.add(f.key.clone(), m.name.into(), m.kind, Source::Razer, t.points(), Driver::Razer(Box::new(t)));
        }
        self.api = Some(api);
    }

    fn scan_openrgb(&mut self, cfg: &SyncConfig) {
        if cfg.openrgb.is_empty() {
            self.openrgb = None;
        } else if self.openrgb.is_none() && Instant::now() >= self.openrgb_retry {
            self.openrgb_retry = Instant::now() + Duration::from_secs(10);
            if let Ok(mut c) = openrgb::Client::connect(&cfg.openrgb)
                && let Ok(list) = c.controllers() {
                    for c in list {
                        // Razer devices are driven directly, with more features.
                        let razer = c.vendor.contains("Razer") || c.name.starts_with("Razer");
                        if c.points.is_empty() || razer {
                            continue;
                        }
                        let kind = openrgb_kind(c.kind);
                        self.add(format!("openrgb:{}:{}", c.index, c.name), c.name, kind, Source::OpenRgb, c.points, Driver::OpenRgb { index: c.index, taken: false });
                    }
                    self.openrgb = Some(c);
                }
        }
        if self.openrgb.is_none() {
            self.targets.retain(|t| t.info.source != Source::OpenRgb);
        }
    }

    fn scan_hid(&mut self) {
        let Some(api) = self.api.take() else { return };
        // OpenRGB already covers the board when it lists one.
        let board = self.targets.iter().any(|t| t.info.source == Source::OpenRgb && t.info.kind == Kind::Accessory);
        let mut present = BTreeSet::new();
        for i in api.device_list() {
            let lamp = i.usage_page() == lamparray::USAGE_PAGE && i.usage() == 1 && i.vendor_id() != crate::proto::RAZER_VID;
            let gigabyte = !board && fusion::is_fusion(i.vendor_id(), i.product_id()) && (i.usage_page(), i.usage()) == fusion::USAGE;
            if !lamp && !gigabyte {
                continue;
            }
            let id = format!("hid:{}", i.path().to_string_lossy());
            present.insert(id.clone());
            if self.has(&id) || self.refused.contains(&id) {
                continue;
            }
            let name = i.product_string().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
            let Ok(dev) = api.open_path(i.path()) else {
                self.refused.insert(id);
                continue;
            };
            if lamp {
                match lamparray::LampArray::open(dev) {
                    Ok(l) => {
                        let kind = lamp_kind(l.kind);
                        let points = l.points.clone();
                        self.add(id, name.unwrap_or("RGB device".into()), kind, Source::LampArray, points, Driver::Lamp(l));
                    }
                    Err(_) => drop(self.refused.insert(id)),
                }
            } else {
                match fusion::Fusion::open(dev, i.product_id()) {
                    Ok(f) => {
                        let name = if f.name.is_empty() { "Gigabyte motherboard".to_string() } else { format!("Motherboard ({})", f.name) };
                        self.add(id, name, Kind::Accessory, Source::Gigabyte, vec![(0.5, 0.5)], Driver::Fusion(f));
                    }
                    Err(_) => drop(self.refused.insert(id)),
                }
            }
        }
        self.refused.retain(|r| present.contains(r));
        self.targets.retain(|t| !matches!(t.driver, Driver::Lamp(_) | Driver::Fusion(_)) || present.contains(&t.info.id));
        self.api = Some(api);
    }

    fn scan_demo(&mut self) {
        if !self.targets.is_empty() {
            return;
        }
        for pid in DEMO_PIDS {
            let Some(model) = model_for(*pid).filter(|m| m.light != Light::Dark) else { continue };
            let dev = Device::new(Conn::sim(SimDevice::new(model)), format!("{pid:04x}:demo"), model);
            if let Ok(t) = razer::RazerTarget::new(dev) {
                self.add(format!("{pid:04x}:demo"), model.name.into(), model.kind, Source::Razer, t.points(), Driver::Razer(Box::new(t)));
            }
        }
        let row = |n: usize| (0..n).map(|i| (i as f32 / (n - 1) as f32, 0.5)).collect::<Vec<_>>();
        self.add("demo:ram".into(), "Example memory kit".into(), Kind::Strip, Source::OpenRgb, row(10), Driver::Demo);
        self.add("demo:kb".into(), "Example keyboard".into(), Kind::Keyboard, Source::LampArray, row(87), Driver::Demo);
    }

    fn draw(&mut self, cfg: &SyncConfig, t: f32, dark: bool) {
        let mut lost_openrgb = false;
        let mut dead = vec![];
        for (n, target) in self.targets.iter_mut().enumerate() {
            let info = &mut target.info;
            let choice = cfg.choice(&info.id, info.source);
            info.on = choice != Choice::Own;
            info.off = choice == Choice::Off || (info.on && cfg.effect == SyncEffect::Off);
            let dark = dark || info.off;
            info.paused = None;
            if !cfg.enabled || !info.on {
                target.release();
                continue;
            }
            if let Driver::Razer(r) = &mut target.driver {
                match r.check_held() {
                    Ok(true) => {
                        info.paused = Some("Synapse is drawing this device".into());
                        continue;
                    }
                    Ok(false) => {}
                    Err(_) => {
                        dead.push(n);
                        continue;
                    }
                }
            }
            let colors: Vec<[u8; 3]> =
                target.points.iter().map(|(x, y)| if dark { [0; 3] } else { cfg.color_at(*x, *y, t) }).collect();
            let r = match &mut target.driver {
                Driver::Razer(r) if dark => r.dark(),
                Driver::Razer(r) => r.frame(&colors),
                Driver::Lamp(l) => l.frame(&colors),
                Driver::Fusion(f) => f.frame(colors[0]),
                Driver::Demo => Ok(()),
                Driver::OpenRgb { index, taken } => match self.openrgb.as_mut() {
                    Some(c) => {
                        let r = if *taken { Ok(()) } else { c.take(*index) }.and_then(|_| c.update(*index, &colors));
                        *taken = true;
                        lost_openrgb |= r.is_err();
                        r
                    }
                    None => Ok(()),
                },
            };
            if r.is_err() && target.info.source != Source::OpenRgb {
                dead.push(n);
            }
        }
        for n in dead.into_iter().rev() {
            self.targets.remove(n); // found again by the next scan
        }
        if lost_openrgb {
            self.openrgb = None;
            self.targets.retain(|t| t.info.source != Source::OpenRgb);
        }
    }
}

impl Target {
    fn release(&mut self) {
        match &mut self.driver {
            Driver::Razer(r) => r.release(),
            Driver::Lamp(l) => l.release(),
            Driver::OpenRgb { taken, .. } => *taken = false,
            Driver::Fusion(_) | Driver::Demo => {}
        }
    }
}

fn openrgb_kind(k: i32) -> Kind {
    match k {
        0 | 1 | 2 | 16 => Kind::Accessory, // motherboard, memory, graphics card, case
        3 => Kind::Cooler,
        4 | 11 => Kind::Strip,
        5 => Kind::Keyboard,
        6 => Kind::Mouse,
        7 => Kind::Mousepad,
        8 => Kind::Headset,
        12 => Kind::Light,
        14 => Kind::Speaker,
        18 => Kind::Microphone,
        20 => Kind::Keypad,
        _ => Kind::Accessory,
    }
}

fn lamp_kind(k: u32) -> Kind {
    match k {
        1 => Kind::Keyboard,
        2 => Kind::Mouse,
        5 => Kind::Strip,
        _ => Kind::Accessory,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let mut c = SyncConfig { enabled: true, effect: SyncEffect::Ember, speed: 80, brightness: 30, ..Default::default() };
        c.chosen.insert("openrgb:0:GPU = fast".into(), Choice::Sync);
        c.chosen.insert("openrgb:1:RAM".into(), Choice::Off);
        c.chosen.insert("0099:x".into(), Choice::Own);
        assert_eq!(SyncConfig::parse(&c.text()), c);
        assert_eq!(SyncConfig::parse("garbage\nspeed=900\n=\n").speed, 50);
    }

    #[test]
    fn brightness_scales_colours() {
        let c = SyncConfig { effect: SyncEffect::Solid, colors: [[200, 100, 50]; 2], brightness: 50, ..Default::default() };
        assert_eq!(c.color_at(0.1, 0.9, 3.0), [100, 50, 25]);
    }
}

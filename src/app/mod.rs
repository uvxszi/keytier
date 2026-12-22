//! The user interface.
//!
//! Everything is reachable from the keyboard: Tab / arrow keys move focus,
//! Enter or Space activates, Esc closes, Delete resets the focused key or
//! button, Ctrl+Z undoes. F1 lists all shortcuts.

mod editor;
mod home;
mod keys;
mod lighting;
mod lightsync;
mod mouse;
mod profiles;
mod settings;
mod shell;

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Key, Layout, Margin, Modifiers, PointerButton, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::actions::{
    Action, DpiAction, HID_KEYS, KEY_PRESETS, MEDIA_KEYS, MODIFIERS, MOUSE_BUTTONS, POWER_KEYS, ProfileAction,
    RAZER_FUNCTIONS, WIN_SHORTCUTS, hid_name, period_from_rate, rate_from_period,
};
use crate::config::{self, BackupFile, Settings};
use crate::device::{
    DEFAULT_ACTUATION, DEFAULT_RT, DeviceState, Effect, Lighting, Op, ProfileKind, Scope, Snapshot, SnapTap, diff_ops,
    factory_state, inverse, parse_backup,
};
use crate::models::{KeyCap, Light, Shape};
use crate::sync::effects::SyncEffect;
use crate::sync::{Choice, Role, Source, Sync, SyncConfig, TargetInfo};
use crate::system;
use crate::ui::theme::*;
use crate::ui::widgets::*;
use crate::ui::{art, theme};
use crate::worker::{ControlInfo, Event, Options, Request, Worker};

use editor::ActionEditor;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Home,
    Sync,
    Device,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Sensitivity,
    Buttons,
    Actuation,
    Keys,
    Lighting,
    Performance,
    Profiles,
}

impl Tab {
    fn label(self) -> &'static str {
        match self {
            Tab::Sensitivity => "Sensitivity",
            Tab::Buttons => "Buttons",
            Tab::Actuation => "Actuation",
            Tab::Keys => "Remap keys",
            Tab::Lighting => "Lighting",
            Tab::Performance => "Performance",
            Tab::Profiles => "Profiles",
        }
    }
}

/// Only what the device really answers for gets a tab.
fn tabs_for(d: &DeviceState) -> Vec<Tab> {
    let scroll = d.scroll_free_spin.is_some() || d.smart_reel.is_some() || d.scroll_accel.is_some();
    [
        (Tab::Sensitivity, !d.dpi_stages.is_empty() || d.smart_tracking.is_some()),
        (Tab::Buttons, !d.buttons.is_empty()),
        (Tab::Actuation, !d.analog.is_empty()),
        (Tab::Keys, !d.keys.is_empty()),
        (Tab::Lighting, d.model.light != Light::Dark && !d.model.zones.is_empty()),
        (Tab::Performance, d.polling.is_some() || d.battery.is_some() || d.sleep_secs.is_some() || scroll),
        (Tab::Profiles, d.has_profiles()),
    ]
    .into_iter()
    .filter(|t| t.1)
    .map(|t| t.0)
    .collect()
}

struct Pending {
    due: Instant,
    key: String,
    device: String,
    op: Op,
}

struct UndoEntry {
    device: String,
    ops: Vec<Op>,
    label: String,
    key: String,
    at: Instant,
}

/// A destructive action waiting for "are you sure".
struct Confirm {
    title: String,
    body: String,
    device: String,
    ops: Vec<Op>,
    label: String,
}

pub struct App {
    worker: Worker,
    devices: Vec<DeviceState>,
    selected: Option<String>,
    page: Page,
    tab: Tab,
    status: Option<(String, bool, Instant)>,
    busy: bool,
    control: ControlInfo,
    control_known: bool,
    settings: Settings,
    pending: Vec<Pending>,
    last_edit: Instant,
    layout: Vec<KeyCap>,
    undo: Vec<UndoEntry>,
    confirm: Option<Confirm>,
    show_help: bool,
    backups: Vec<(String, Vec<BackupFile>)>,
    backups_loaded: bool,

    // mouse edit buffers
    dpi_stages: Vec<(u16, u16)>,
    dpi_active: usize,
    dpi_xy: bool,
    // keyboard edit buffers
    sel_keys: BTreeSet<u8>,
    drag_paint: Option<bool>,
    act_mm: f32,
    rt_on: bool,
    rt_down: f32,
    rt_up: f32,
    layer: u8,
    snap_pick: Option<u8>,
    // lighting
    light: Lighting,
    light_zone: Option<u8>, // None = all zones
    /// Offline lighting the guardian protects from being zeroed.
    pins: Vec<config::Pin>,
    watchdog_on: Option<bool>,
    ask_uninstall: bool,
    /// Profile being renamed: (device key, profile id, new name).
    renaming: Option<(String, u8, String)>,
    new_profile_name: String,
    rename_focus: bool,
    editor: ActionEditor,
    synced_for: String,
    needs_sync: bool,
    first_focus: Option<egui::Id>,
    /// Focus last frame, to scroll newly focused controls into view.
    last_focus: Option<egui::Id>,
    /// Page to open once devices are there: "home", "sync", "settings" or
    /// "<part of a device name>:<tab number>" (KEYTIER_START, screenshots).
    start: Option<String>,

    demo: bool,
    sync: Sync,
    sync_cfg: SyncConfig,
    /// Light sync settings not written to disk yet.
    sync_dirty: Option<Instant>,
    /// Hue of the colour pickers (device lighting, light sync 1 and 2).
    hues: [f32; 3],
}

impl App {
    /// `demo` shows simulated devices and leaves hardware and Windows alone.
    pub fn new(ctx: &egui::Context, demo: bool) -> Self {
        let settings = Settings::load();
        theme::set_accent(&settings.accent);
        theme::setup(ctx);
        ctx.set_zoom_factor(settings.ui_scale as f32 / 100.0);
        let ctx = ctx.clone();
        let worker = crate::worker::spawn(Options { background: false, demo }, move || ctx.request_repaint());
        let sync = Sync::start(if demo { Role::Demo } else { Role::Window });
        let sync_cfg = sync.config();
        App {
            demo,
            hues: [0.4, to_hue(sync_cfg.colors[0]), to_hue(sync_cfg.colors[1])],
            sync,
            sync_cfg,
            sync_dirty: None,
            worker,
            devices: vec![],
            selected: None,
            page: Page::Home,
            tab: Tab::Sensitivity,
            status: None,
            busy: false,
            control: ControlInfo::default(),
            control_known: false,
            settings,
            pending: vec![],
            last_edit: Instant::now() - Duration::from_secs(10),
            layout: vec![],
            undo: vec![],
            confirm: None,
            show_help: false,
            backups: vec![],
            backups_loaded: false,
            dpi_stages: vec![],
            dpi_active: 0,
            dpi_xy: false,
            sel_keys: BTreeSet::new(),
            drag_paint: None,
            act_mm: 2.0,
            rt_on: false,
            rt_down: 0.4,
            rt_up: 0.4,
            layer: 0,
            snap_pick: None,
            light: Lighting::default(),
            light_zone: None,
            pins: config::load_pins(),
            watchdog_on: None,
            ask_uninstall: false,
            renaming: None,
            new_profile_name: String::new(),
            rename_focus: false,
            editor: ActionEditor::default(),
            synced_for: String::new(),
            needs_sync: false,
            first_focus: None,
            last_focus: None,
            start: std::env::var("KEYTIER_START").ok(),
        }
    }

    /// Go to a page by name (see `start`). False if there is no such device yet.
    pub fn open(&mut self, target: &str) -> bool {
        match target {
            "home" => self.page = Page::Home,
            "sync" => self.page = Page::Sync,
            "settings" => self.page = Page::Settings,
            _ => {
                let (name, tab) = target.split_once(':').unwrap_or((target, "0"));
                let Some(d) = self.devices.iter().find(|d| d.model.name.to_lowercase().contains(&name.to_lowercase())) else {
                    return false;
                };
                let (key, tabs) = (d.key.clone(), tabs_for(d));
                self.select_device(key);
                if let Some(t) = tab.parse().ok().and_then(|n: usize| tabs.get(n)) {
                    self.tab = *t;
                }
            }
        }
        true
    }

    /// The device whose name contains `name`.
    pub fn device(&self, name: &str) -> Option<&DeviceState> {
        self.devices.iter().find(|d| d.model.name.to_lowercase().contains(name))
    }

    pub fn sync_config(&self) -> &SyncConfig {
        &self.sync_cfg
    }

    /// Everything the workers found so far has been shown.
    pub fn device_count(&self) -> usize {
        self.devices.len()
    }

    fn current(&self) -> Option<&DeviceState> {
        let key = self.selected.as_ref()?;
        self.devices.iter().find(|d| &d.key == key)
    }

    // ------------------------------------------------------------- sending

    /// Remember how to undo `op` (merging rapid repeats such as slider drags).
    fn record_undo(&mut self, op: &Op) {
        if op.is_internal() {
            return;
        }
        let Some(dev) = self.current().cloned() else { return };
        let key = pending_key(op);
        if let Some(last) = self.undo.last_mut()
            && last.device == dev.key && last.key == key && last.at.elapsed() < Duration::from_secs(3) {
                last.at = Instant::now();
                return;
            }
        let ops = inverse(op, &dev);
        if ops.is_empty() {
            return;
        }
        let entry = UndoEntry { device: dev.key.clone(), ops, label: op.describe(), key, at: Instant::now() };
        self.undo.push(entry);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }

    fn send_now(&mut self, op: Op) {
        self.record_undo(&op);
        if let Some(dev) = self.selected.clone() {
            self.pending.retain(|p| !(p.device == dev && p.key == pending_key(&op)));
            let _ = self.worker.tx.send(Request::Apply { device: dev, op });
            self.last_edit = Instant::now();
        }
    }

    /// Send after the user stopped fiddling for a moment (sliders).
    fn send_soon(&mut self, op: Op, ms: u64) {
        self.record_undo(&op);
        if let Some(dev) = self.selected.clone() {
            let key = pending_key(&op);
            self.pending.retain(|p| !(p.device == dev && p.key == key));
            self.pending.push(Pending { due: Instant::now() + Duration::from_millis(ms), key, device: dev, op });
            self.last_edit = Instant::now();
        }
    }

    /// Several ops as one undoable step.
    fn send_batch(&mut self, device: &str, ops: Vec<Op>, label: &str) {
        if ops.is_empty() {
            self.status = Some(("Nothing to change — already like that".into(), false, Instant::now()));
            return;
        }
        if let Some(dev) = self.devices.iter().find(|d| d.key == device) {
            let mut inv: Vec<Op> = ops.iter().flat_map(|o| inverse(o, dev)).collect();
            inv.reverse();
            if !inv.is_empty() {
                self.undo.push(UndoEntry {
                    device: device.to_string(),
                    ops: inv,
                    label: label.to_string(),
                    key: format!("batch{}", self.undo.len()),
                    at: Instant::now() - Duration::from_secs(10),
                });
            }
        }
        for op in ops {
            let _ = self.worker.tx.send(Request::Apply { device: device.to_string(), op });
        }
        self.last_edit = Instant::now();
    }

    fn can_undo(&self) -> bool {
        self.selected.as_ref().is_some_and(|s| self.undo.iter().any(|u| &u.device == s))
    }

    fn do_undo(&mut self) {
        let Some(sel) = self.selected.clone() else { return };
        let Some(pos) = self.undo.iter().rposition(|u| u.device == sel) else {
            self.status = Some(("Nothing to undo".into(), false, Instant::now()));
            return;
        };
        let entry = self.undo.remove(pos);
        self.pending.retain(|p| p.device != sel);
        for op in entry.ops {
            let _ = self.worker.tx.send(Request::Apply { device: sel.clone(), op });
        }
        self.status = Some((format!("Undone: {}", entry.label), false, Instant::now()));
        self.last_edit = Instant::now() - Duration::from_secs(5);
        self.synced_for.clear();
    }

    fn ask(&mut self, title: &str, body: &str, device: &str, ops: Vec<Op>, label: &str) {
        self.confirm = Some(Confirm {
            title: title.into(),
            body: body.into(),
            device: device.into(),
            ops,
            label: label.into(),
        });
    }

    fn ask_reset(&mut self, dev: &DeviceState, scope: Scope, what: &str) {
        let ops = diff_ops(dev, &factory_state(dev), scope);
        if ops.is_empty() {
            self.status = Some((format!("{what} already at factory settings"), false, Instant::now()));
            return;
        }
        let body = format!(
            "{} setting(s) on \"{}\" ({}) will go back to factory values. You can undo this with Ctrl+Z.",
            ops.len(),
            dev.profile_name(dev.active_profile),
            dev.model.name
        );
        self.ask(&format!("Reset {what}?"), &body, &dev.key.clone(), ops, &format!("Reset {what}"));
    }

    fn save_settings(&mut self) {
        let old = Settings::load();
        if let Err(e) = self.settings.save() {
            self.status = Some((format!("Could not save settings: {e}"), true, Instant::now()));
            return;
        }
        if self.demo {
            return;
        }
        if old.background != self.settings.background {
            config::set_autostart(self.settings.background);
            if self.settings.background {
                system::spawn_background();
            } else {
                system::stop_background();
            }
        }
    }

    fn flush_pending(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let mut keep = Vec::new();
        for p in self.pending.drain(..) {
            if p.due <= now {
                let _ = self.worker.tx.send(Request::Apply { device: p.device, op: p.op });
            } else {
                ctx.request_repaint_after(p.due - now);
                keep.push(p);
            }
        }
        self.pending = keep;
    }

    fn poll_worker(&mut self) {
        while let Ok(ev) = self.worker.rx.try_recv() {
            match ev {
                Event::Devices(d) => {
                    let old_profile = self.current().map(|c| (c.key.clone(), c.active_profile));
                    self.devices = d;
                    let new_profile = self.current().map(|c| (c.key.clone(), c.active_profile));
                    if old_profile != new_profile {
                        self.synced_for.clear();
                        self.backups_loaded = false;
                    }
                    if self.selected.as_ref().is_none_or(|s| !self.devices.iter().any(|d| &d.key == s)) {
                        // Same model reconnected under a new path: keep looking at it.
                        let prev_pid = self.selected.as_ref().and_then(|s| s.split(':').next().map(str::to_string));
                        self.selected = prev_pid
                            .and_then(|pid| self.devices.iter().find(|d| d.key.starts_with(&pid)))
                            .or(self.devices.first())
                            .map(|d| d.key.clone());
                        self.synced_for.clear();
                    }
                    self.sync_buffers(false);
                    if let Some(t) = self.start.take()
                        && !self.open(&t) {
                            self.start = Some(t);
                        }
                }
                Event::Status(m, err) => self.status = Some((m, err, Instant::now())),
                Event::Busy(b) => self.busy = b,
                Event::Control(c) => {
                    self.control = c;
                    self.control_known = true;
                }
            }
        }
    }

    /// Copy device values into the edit buffers unless the user is editing.
    fn sync_buffers(&mut self, force: bool) {
        let Some(dev) = self.current().cloned() else { return };
        let switched = self.synced_for != dev.key;
        let idle = self.pending.is_empty() && self.last_edit.elapsed() > Duration::from_millis(1200);
        if !(force || switched || idle) {
            self.needs_sync = true;
            return;
        }
        self.needs_sync = false;
        if switched {
            self.synced_for = dev.key.clone();
            self.sel_keys.clear();
            self.editor = ActionEditor::default();
            self.light_zone = None;
            self.snap_pick = None;
            self.layout = dev.layout();
            self.layer = 0;
            let tabs = tabs_for(&dev);
            if !tabs.contains(&self.tab) {
                self.tab = tabs.first().copied().unwrap_or(Tab::Lighting);
            }
            self.dpi_xy = dev.dpi_stages.iter().any(|(x, y)| x != y);
        }
        self.dpi_stages = dev.dpi_stages.clone();
        self.dpi_active = dev.dpi_active;
        let zone = self.light_zone.or_else(|| dev.model.zones.first().map(|z| z.0));
        if let Some(l) = zone.and_then(|z| dev.lighting.get(&z)) {
            self.light = l.clone();
        }
        if switched {
            self.hues[0] = to_hue(self.light.color);
        }
        if switched || idle {
            let first = self.sel_keys.iter().next().copied().unwrap_or(18);
            if let Some(a) = dev.analog.get(&first).or_else(|| dev.analog.values().next()) {
                self.act_mm = a.actuation.max(0.1);
                self.rt_on = a.rt_enabled;
                self.rt_down = if a.rt_down > 0.0 { a.rt_down } else { DEFAULT_RT };
                self.rt_up = if a.rt_up > 0.0 { a.rt_up } else { DEFAULT_RT };
            }
        }
    }

    fn select_device(&mut self, key: String) {
        self.selected = Some(key);
        self.page = Page::Device;
        self.sync_buffers(true);
    }

    // ----------------------------------------------------------- shortcuts

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if let Some(c) = &self.confirm {
            let (yes, no) = ctx.input_mut(|i| {
                (i.consume_key(Modifiers::NONE, Key::Enter), i.consume_key(Modifiers::NONE, Key::Escape))
            });
            if yes {
                let (d, o, l) = (c.device.clone(), c.ops.clone(), c.label.clone());
                self.confirm = None;
                self.send_batch(&d, o, &l);
            } else if no {
                self.confirm = None;
            }
            return;
        }
        if self.editor.capturing {
            return; // the next key press is the new binding
        }
        let typing = ctx.wants_keyboard_input();
        let mut undo = false;
        let mut tab_jump = None;
        let mut tab_step = 0i32;
        let mut dev_step = 0i32;
        let mut rescan = false;
        let mut backup = false;
        let mut escape = false;
        let mut arrow = false;
        let mut page = None;
        ctx.input_mut(|i| {
            if !typing && i.consume_key(Modifiers::COMMAND, Key::Z) {
                undo = true;
            }
            if i.consume_key(Modifiers::NONE, Key::F1) {
                self.show_help = !self.show_help;
            }
            if i.consume_key(Modifiers::NONE, Key::F5) {
                rescan = true;
            }
            if i.consume_key(Modifiers::SHIFT, Key::F6) {
                dev_step = -1;
            } else if i.consume_key(Modifiers::NONE, Key::F6) {
                dev_step = 1;
            }
            if i.consume_key(Modifiers::COMMAND, Key::PageDown) {
                tab_step = 1;
            }
            if i.consume_key(Modifiers::COMMAND, Key::PageUp) {
                tab_step = -1;
            }
            if i.consume_key(Modifiers::COMMAND, Key::S) {
                backup = true;
            }
            if i.consume_key(Modifiers::COMMAND, Key::Num0) {
                page = Some(Page::Home);
            }
            if i.consume_key(Modifiers::COMMAND, Key::L) {
                page = Some(Page::Sync);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Comma) {
                page = Some(Page::Settings);
            }
            let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7];
            for (n, k) in nums.iter().enumerate() {
                if i.consume_key(Modifiers::COMMAND, *k) {
                    tab_jump = Some(n);
                }
            }
            if !typing && i.key_pressed(Key::Escape) {
                escape = true;
            }
            arrow = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].iter().any(|k| i.key_pressed(*k));
        });
        if let Some(p) = page {
            self.page = p;
        }
        if undo {
            self.do_undo();
        }
        if rescan {
            let _ = self.worker.tx.send(Request::Refresh);
            self.devices.clear();
        }
        if backup
            && let Some(d) = self.current().cloned() {
                self.save_backup_now(&d);
            }
        if escape {
            if self.show_help {
                self.show_help = false;
            } else if self.snap_pick.is_some() {
                self.snap_pick = None;
            } else if self.editor.target.is_some() {
                self.editor = ActionEditor::default();
            } else if !self.sel_keys.is_empty() {
                self.sel_keys.clear();
            }
        }
        if dev_step != 0 && !self.devices.is_empty() {
            let n = self.devices.len() as i32;
            let cur = self.selected.as_ref().and_then(|s| self.devices.iter().position(|d| &d.key == s)).unwrap_or(0);
            let next = if self.page == Page::Device { (cur as i32 + dev_step).rem_euclid(n) } else { cur as i32 };
            let k = self.devices[next as usize].key.clone();
            self.select_device(k);
        }
        if let Some(tabs) = self.current().map(tabs_for).filter(|t| !t.is_empty()) {
            if let Some(n) = tab_jump
                && n < tabs.len() {
                    self.page = Page::Device;
                    self.tab = tabs[n];
                    self.editor = ActionEditor::default();
                }
            if tab_step != 0 {
                self.page = Page::Device;
                let cur = tabs.iter().position(|t| *t == self.tab).unwrap_or(0) as i32;
                self.tab = tabs[(cur + tab_step).rem_euclid(tabs.len() as i32) as usize];
                self.editor = ActionEditor::default();
            }
        }
        // Arrow keys with nothing focused: start at the tab bar.
        if arrow && !typing && ctx.memory(|m| m.focused().is_none())
            && let Some(id) = self.first_focus {
                ctx.memory_mut(|m| m.request_focus(id));
            }
    }


    fn scroll(&mut self, ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut Self, &mut egui::Ui)) {
        egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(Margin { right: 10, ..Default::default() }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(self, ui);
                ui.add_space(16.0);
            });
            self.follow_focus(ui);
        });
    }

    /// Clock of the drawings. Asks for the next frame while something moves.
    fn clock(&self, ctx: &egui::Context, moving: bool) -> f32 {
        if !self.settings.animate {
            return 1.7;
        }
        if moving && ctx.input(|i| i.focused || self.demo) {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        ctx.input(|i| i.time) as f32
    }

    /// Light sync is lighting this device right now.
    fn synced(&self, key: &str) -> bool {
        self.sync_cfg.enabled && self.targets().iter().any(|t| t.id == key && t.on && t.paused.is_none())
    }

    /// Light sync keeps this device's lights off.
    fn kept_dark(&self, key: &str) -> bool {
        self.synced(key) && self.targets().iter().any(|t| t.id == key && t.off)
    }

    fn sync_dot(&self) -> Option<Color32> {
        (self.sync_cfg.effect != SyncEffect::Off).then(|| rgb(self.sync_cfg.colors[0]))
    }

    fn targets(&self) -> Vec<TargetInfo> {
        self.sync.targets()
    }

    /// Draw a device lit the way it is right now.
    fn draw_device(&self, ui: &egui::Ui, area: Rect, dev: &DeviceState, layout: &[KeyCap]) {
        let p = ui.painter();
        if self.kept_dark(&dev.key) {
            art::device(p, area, dev.model, layout, &|_, _, _| Color32::BLACK);
            return;
        }
        if self.synced(&dev.key) {
            let t = self.clock(ui.ctx(), self.sync_cfg.effect.moves());
            art::device(p, area, dev.model, layout, &|_, x, y| rgb(self.sync_cfg.color_at(x, y, t)));
            return;
        }
        let t = self.clock(ui.ctx(), dev.lighting.values().any(|l| moves(l.effect)));
        art::device(p, area, dev.model, layout, &|zone, x, y| {
            let l = match dev.lighting.get(&zone) {
                Some(l) => Some(l),
                None if dev.lighting.len() == 1 => dev.lighting.values().next(),
                None => None,
            };
            l.map_or(Color32::from_rgb(0x1c, 0x1f, 0x24), |l| art::lighting_color(l, x, y, t))
        });
    }

    fn set_sync(&mut self) {
        self.sync.set(self.sync_cfg.clone());
        self.sync_dirty.get_or_insert_with(Instant::now);
    }

    fn store_sync(&mut self) {
        if self.sync_dirty.take().is_some()
            && let Err(e) = self.sync_cfg.save() {
                self.status = Some((format!("Could not save light sync: {e}"), true, Instant::now()));
            }
    }

    /// Keyboard users: keep the focused control visible inside a scroll area.
    fn follow_focus(&self, ui: &egui::Ui) {
        let focused = ui.ctx().memory(|m| m.focused());
        if focused == self.last_focus {
            return;
        }
        if let Some(r) = focused.and_then(|id| ui.ctx().read_response(id))
            && !ui.clip_rect().contains_rect(r.rect) && ui.min_rect().intersects(r.rect) {
                ui.scroll_to_rect(r.rect.expand(24.0), None);
            }
    }

    fn save_backup_now(&mut self, d: &DeviceState) {
        match config::save_backup(d, "manual") {
            Ok(_) => self.status = Some((format!("Backup of {} saved", d.model.name), false, Instant::now())),
            Err(e) => self.status = Some((format!("Backup failed: {e}"), true, Instant::now())),
        }
        self.backups_loaded = false;
    }
}

fn pending_key(op: &Op) -> String {
    match op {
        Op::SetActuation { keys, .. } => format!("act{keys:?}"),
        Op::SetRapidTrigger { keys, .. } => format!("rt{keys:?}"),
        Op::SetLighting { zones, .. } => format!("light{zones:?}"),
        Op::SetBrightness { zones, .. } => format!("bright{zones:?}"),
        Op::SetButton { id, .. } => format!("btn{id}"),
        Op::SetKey { id, layer, .. } => format!("key{layer}:{id}"),
        other => format!("{:?}", std::mem::discriminant(other)),
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.draw(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.store_sync();
    }
}

impl App {
    /// One frame.
    pub fn draw(&mut self, ctx: &egui::Context) {
        self.poll_worker();
        self.flush_pending(ctx);
        if self.needs_sync {
            if self.pending.is_empty() && self.last_edit.elapsed() > Duration::from_millis(1200) {
                self.sync_buffers(false);
            } else {
                ctx.request_repaint_after(Duration::from_millis(300));
            }
        }
        self.handle_shortcuts(ctx);

        egui::SidePanel::left("nav")
            .exact_width(248.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(PANEL).inner_margin(Margin { left: 12, right: 12, top: 18, bottom: 12 }))
            .show(ctx, |ui| self.sidebar(ui));

        egui::TopBottomPanel::bottom("status")
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(BG).inner_margin(Margin::symmetric(28, 8)))
            .show(ctx, |ui| self.status_bar(ui));

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG).inner_margin(Margin { left: 28, right: 18, top: 20, bottom: 0 }))
            .show(ctx, |ui| match self.page {
                Page::Home => self.scroll(ui, "home", |s, ui| s.home_page(ui)),
                Page::Sync => self.scroll(ui, "sync", |s, ui| s.sync_page(ui)),
                Page::Settings => self.scroll(ui, "settings", |s, ui| s.settings_page(ui)),
                Page::Device => match self.current().cloned() {
                    Some(dev) => self.device_page(ui, &dev),
                    None => self.scroll(ui, "home", |s, ui| s.home_page(ui)),
                },
            });
        self.last_focus = ctx.memory(|m| m.focused());

        self.confirm_dialog(ctx);
        self.uninstall_dialog(ctx);
        self.help_window(ctx);

        if let Some(at) = self.sync_dirty {
            let left = Duration::from_millis(600).saturating_sub(at.elapsed());
            if left.is_zero() {
                self.store_sync();
            } else {
                ctx.request_repaint_after(left);
            }
        }
    }
}

fn moves(e: Effect) -> bool {
    !matches!(e, Effect::Off | Effect::Static | Effect::Other(_))
}

fn to_hue(c: [u8; 3]) -> f32 {
    crate::sync::effects::to_hsv(c)[0]
}

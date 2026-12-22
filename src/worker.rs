//! Background thread that owns the USB handles. The UI never blocks on the
//! device: it sends requests and receives snapshots.
//!
//! The same loop also acts as the *guardian*: it watches Razer Synapse and,
//! when Synapse is not running, gets killed or freezes, hands the devices back
//! to their onboard profiles so buttons, DPI and lighting keep working.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::config::{self, Settings};
use crate::device::{Device, DeviceState, Op};
use crate::finder::{Finder, Found};
use crate::proto::{Conn, ProtoError};
use crate::sim::{DEMO_PIDS, SimDevice};
use crate::system::{self, SynapseStatus};

pub enum Request {
    Refresh,
    Apply { device: String, op: Op },
}

/// Who is looking after the devices right now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControlInfo {
    pub synapse: SynapseStatus,
    /// At least one device is in Synapse's driver mode / software lighting.
    pub synapse_driving: bool,
    /// This process does the guardian work (else the background guardian does).
    pub guardian_here: bool,
    /// The background guardian process is running.
    pub background_running: bool,
    /// Last time Keytier had to step in, and why.
    pub last_takeover: Option<String>,
    /// Lighting is currently dimmed for idle / display off.
    pub dimmed: bool,
    /// Razer devices that are plugged in but don't answer.
    pub silent: Vec<String>,
}

pub enum Event {
    Devices(Vec<DeviceState>),
    /// (message, is_error)
    Status(String, bool),
    Busy(bool),
    Control(ControlInfo),
}

pub struct Worker {
    pub tx: Sender<Request>,
    pub rx: Receiver<Event>,
}

#[derive(Clone, Copy)]
pub struct Options {
    /// Running as the headless background guardian.
    pub background: bool,
    /// Simulated devices only; real hardware and Windows are left alone.
    pub demo: bool,
}

pub fn spawn(opts: Options, repaint: impl Fn() + Send + 'static) -> Worker {
    let (req_tx, req_rx) = channel::<Request>();
    let (ev_tx, ev_rx) = channel::<Event>();
    thread::Builder::new()
        .name("device-worker".into())
        .spawn(move || run(opts, req_rx, ev_tx, repaint))
        .expect("spawn worker");
    Worker { tx: req_tx, rx: ev_rx }
}

struct State {
    opts: Options,
    devices: BTreeMap<String, Device>,
    settings: Settings,
    settings_mtime: Option<SystemTime>,
    synapse: SynapseStatus,
    hung_since: Option<Instant>,
    control: ControlInfo,
    dimmed: bool,
    /// Ops that failed because the device dropped off; retried after reconnect.
    retry: Vec<(u16, Op)>,
    /// Consecutive failures to open/read a device (by pid) to avoid spam.
    failures: BTreeMap<u16, u32>,
    backed_up: BTreeSet<String>,
    ticks: u32,
    /// Holds a handle to Synapse's engine: a kill is seen within one loop.
    watch: system::SynapseWatch,
    /// Offline lighting the user pinned (brightness per profile / zone).
    pins: Vec<config::Pin>,
    pins_mtime: Option<SystemTime>,
    last_pins: Instant,
    finder: Finder,
    scans: u32,
}

fn run(opts: Options, rx: Receiver<Request>, tx: Sender<Event>, repaint: impl Fn()) {
    let send = |e: Event| {
        let _ = tx.send(e);
        repaint();
    };
    let mut api = loop {
        match hidapi::HidApi::new() {
            Ok(a) => break a,
            Err(e) => {
                send(Event::Status(format!("Cannot access USB HID: {e}. Retrying…"), true));
                thread::sleep(Duration::from_secs(3));
            }
        }
    };
    let mut st = State {
        opts,
        devices: BTreeMap::new(),
        settings: Settings::load(),
        settings_mtime: Settings::modified(),
        synapse: system::synapse_status(),
        hung_since: None,
        control: ControlInfo::default(),
        dimmed: false,
        retry: vec![],
        failures: BTreeMap::new(),
        backed_up: BTreeSet::new(),
        ticks: 0,
        watch: system::SynapseWatch::default(),
        pins: config::load_pins(),
        pins_mtime: config::pins_modified(),
        last_pins: Instant::now() - Duration::from_secs(60),
        finder: Finder::default(),
        scans: 0,
    };
    let mut last_scan = Instant::now() - Duration::from_secs(10);
    let mut last_guard = Instant::now() - Duration::from_secs(10);
    let mut last_live = Instant::now();
    let mut force_scan = true;

    loop {
        // Hot-plug scan. Enumerating USB is the most expensive thing we do,
        // so the headless guardian does it less often.
        let scan_every = if opts.background { 4000 } else { 1500 };
        if force_scan || last_scan.elapsed() >= Duration::from_millis(scan_every) {
            last_scan = Instant::now();
            let initial = force_scan && st.devices.is_empty();
            let changed = scan(&mut api, &mut st, &send, initial);
            if changed || force_scan {
                send(Event::Devices(st.devices.values().map(|d| d.state.clone()).collect()));
            }
            force_scan = false;
        }

        // Guardian: Synapse watch, takeover, idle lighting, gaming mode.
        let guard_every = if st.dimmed { 400 } else { 1000 };
        // Synapse dying is noticed right away (we hold a process handle).
        let synapse_now = st.watch.poll(synapse_scan_every(&st));
        if last_guard.elapsed() >= Duration::from_millis(guard_every) || synapse_now.running != st.synapse.running {
            last_guard = Instant::now();
            if guardian_tick(&mut st, &send) {
                send(Event::Devices(st.devices.values().map(|d| d.state.clone()).collect()));
            }
        }

        // Pick up profile / DPI changes made with the hardware buttons.
        if !opts.background && last_live.elapsed() >= Duration::from_secs(3) {
            last_live = Instant::now();
            let mut changed = false;
            let mut dead = vec![];
            for (k, d) in st.devices.iter_mut() {
                match d.read_live() {
                    Ok(c) => changed |= c,
                    Err(e) if e.is_disconnect() => dead.push(k.clone()),
                    Err(_) => {}
                }
            }
            for k in dead {
                st.devices.remove(&k);
                force_scan = true;
                changed = true;
            }
            if changed {
                send(Event::Devices(st.devices.values().map(|d| d.state.clone()).collect()));
            }
        }

        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(Request::Refresh) => {
                st.devices.clear();
                force_scan = true;
            }
            Ok(Request::Apply { device, op }) => {
                // Coalesce: if more of the same kind of request is already
                // queued (e.g. a slider being dragged), only the last counts.
                let mut pending = vec![(device, op)];
                while let Ok(r) = rx.try_recv() {
                    match r {
                        Request::Apply { device, op } => pending.push((device, op)),
                        Request::Refresh => force_scan = true,
                    }
                }
                let mut seen = BTreeSet::new();
                let mut ordered = Vec::new();
                for (dev, op) in pending.into_iter().rev() {
                    let k = format!("{dev}|{}", op_kind(&op));
                    if seen.insert(k) {
                        ordered.push((dev, op));
                    }
                }
                ordered.reverse();
                send(Event::Busy(true));
                let total = ordered.len();
                let mut ok = 0usize;
                let mut last_msg = None;
                for (dev, op) in ordered {
                    let Some(d) = st.devices.get_mut(&dev) else {
                        send(Event::Status("Device is not connected — the change will be retried when it is".into(), true));
                        if let Some(pid) = dev.split(':').next().and_then(|p| u16::from_str_radix(p, 16).ok()) {
                            st.retry.push((pid, op));
                        }
                        continue;
                    };
                    match d.apply(&op) {
                        Ok(()) => {
                            ok += 1;
                            last_msg = Some(op.describe());
                        }
                        Err(e) if e.is_disconnect() => {
                            let pid = d.state.model.pid;
                            st.devices.remove(&dev);
                            st.retry.push((pid, op));
                            force_scan = true;
                            send(Event::Status("Device reset during the change — reconnecting and retrying…".into(), true));
                        }
                        Err(e) => send(Event::Status(format!("{}: {e}", op.describe()), true)),
                    }
                }
                if ok > 0 {
                    let msg = if total > 1 && ok > 1 {
                        format!("{ok} changes saved to device")
                    } else {
                        format!("{} — saved to device", last_msg.unwrap_or_default())
                    };
                    send(Event::Status(msg, false));
                }
                send(Event::Busy(false));
                send(Event::Devices(st.devices.values().map(|d| d.state.clone()).collect()));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                // UI closed: put lighting back if we dimmed it.
                if st.dimmed {
                    for d in st.devices.values_mut() {
                        let _ = d.apply(&Op::LiveBrightness(None));
                    }
                }
                return;
            }
        }
    }
}

/// Returns true when device states changed.
fn guardian_tick(st: &mut State, send: &impl Fn(Event)) -> bool {
    if st.opts.demo {
        return false;
    }
    // Settings may have been changed by the other Keytier process.
    let mtime = Settings::modified();
    if mtime != st.settings_mtime {
        st.settings_mtime = mtime;
        st.settings = Settings::load();
    }

    let background_running = st.opts.background || system::Instance::exists(system::BACKGROUND_INSTANCE);
    let guardian_here = st.opts.background || !background_running;

    let prev = st.synapse;
    st.ticks = st.ticks.wrapping_add(1);
    st.synapse = st.watch.poll(synapse_scan_every(st));
    if st.synapse.hung {
        st.hung_since.get_or_insert_with(Instant::now);
    } else {
        st.hung_since = None;
    }
    let frozen = st.hung_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(8));
    let synapse_ok = st.synapse.running && !frozen;

    // Who drives the devices right now (two tiny reads per device). While
    // Synapse is healthy this only needs checking now and then.
    let check_devices = !synapse_ok || st.ticks.is_multiple_of(4) || !st.opts.background;
    let mut changed = false;
    let mut dead = vec![];
    for (k, d) in st.devices.iter_mut().filter(|_| check_devices) {
        let before = (d.state.device_mode, d.state.software_lighting);
        match d.read_control() {
            Ok(()) => changed |= before != (d.state.device_mode, d.state.software_lighting),
            Err(e) if e.is_disconnect() => dead.push(k.clone()),
            Err(_) => {}
        }
    }
    for k in dead {
        st.devices.remove(&k);
        changed = true;
    }
    let driving = st.devices.values().any(|d| d.state.held_by_software());

    if guardian_here && !synapse_ok {
        let why = if !st.synapse.running {
            if prev.running { "Synapse was closed or killed" } else { "Synapse is not running" }
        } else {
            "Synapse stopped responding"
        };
        for d in st.devices.values_mut() {
            if d.state.held_by_software() {
                match d.apply(&Op::TakeControl) {
                    Ok(()) => {
                        let msg = format!("{why} — {} switched back to its onboard settings", d.state.model.name);
                        config::log(&msg);
                        st.control.last_takeover = Some(msg.clone());
                        send(Event::Status(msg, false));
                        changed = true;
                    }
                    Err(e) => send(Event::Status(format!("Could not take over {}: {e}", d.state.model.name), true)),
                }
            }
        }
    }

    // Offline lighting: put pinned brightness back where Synapse zeroed it.
    if guardian_here && !st.pins.is_empty() {
        let mtime = config::pins_modified();
        let due = mtime != st.pins_mtime || st.last_pins.elapsed() >= Duration::from_secs(10);
        if mtime != st.pins_mtime {
            st.pins_mtime = mtime;
            st.pins = config::load_pins();
        }
        if due {
            st.last_pins = Instant::now();
            changed |= enforce_pins(st);
        }
    }

    // Lighting off while idle / display off (Synapse does its own when it runs).
    if guardian_here {
        let s = &st.settings;
        let idle = s.idle_off_minutes > 0 && system::idle_ms() as u64 >= s.idle_off_minutes as u64 * 60_000;
        let screen_off = s.display_off && !system::display_on();
        let want_dim = (idle || screen_off) && !synapse_ok;
        if want_dim != st.dimmed {
            st.dimmed = want_dim;
            for d in st.devices.values_mut() {
                let _ = d.apply(&Op::LiveBrightness(if want_dim { Some(0) } else { None }));
            }
        }
        let s = &st.settings;
        let bits = if s.gaming_mode {
            use system::block::*;
            (if s.gm_block_win { WIN } else { 0 })
                | (if s.gm_block_menu { MENU } else { 0 })
                | (if s.gm_block_alt_tab { ALT_TAB } else { 0 })
                | (if s.gm_block_alt_f4 { ALT_F4 } else { 0 })
        } else {
            0
        };
        system::set_gaming_block(bits);
    } else {
        // The background guardian does this; make sure we don't double up.
        system::set_gaming_block(0);
        if st.dimmed {
            st.dimmed = false;
        }
    }

    let info = ControlInfo {
        synapse: SynapseStatus { running: st.synapse.running, hung: frozen },
        synapse_driving: driving,
        guardian_here,
        background_running,
        last_takeover: st.control.last_takeover.clone(),
        dimmed: st.dimmed,
        silent: st.finder.silent(),
    };
    if info != st.control {
        st.control = info.clone();
        send(Event::Control(info));
    }
    changed
}

/// How often to re-read the process list / hung state. A kill is noticed
/// between scans anyway, through the process handle.
fn synapse_scan_every(st: &State) -> Duration {
    if st.opts.background && st.synapse.running && !st.synapse.hung { Duration::from_secs(3) } else { Duration::from_secs(1) }
}

fn enforce_pins(st: &mut State) -> bool {
    let mut changed = false;
    for d in st.devices.values_mut() {
        let ident = d.state.ident();
        for pin in st.pins.iter().filter(|p| p.device == ident) {
            if let Ok(true) = d.enforce_pin(pin.profile, pin.zone, pin.brightness) {
                config::log(&format!("{}: profile {} brightness was reset to 0 (by Synapse?) — restored offline lighting", d.state.model.name, pin.profile));
                changed = true;
            }
        }
    }
    changed
}

/// Distinguishes requests so that repeated ones can be coalesced.
fn op_kind(op: &Op) -> String {
    match op {
        Op::SetButton { id, .. } => format!("button{id}"),
        Op::SetKey { id, layer, .. } => format!("key{layer}:{id}"),
        Op::SetActuation { keys, .. } => format!("act{keys:?}"),
        Op::SetRapidTrigger { keys, .. } => format!("rt{keys:?}"),
        Op::SetLighting { zones, .. } => format!("light{zones:?}"),
        Op::SetBrightness { zones, .. } => format!("bright{zones:?}"),
        Op::SetProfileLighting { profile, zone, .. } => format!("plight{profile}:{zone}"),
        Op::CreateProfile { name, .. } => format!("create{name}{:?}", std::time::Instant::now()),
        Op::RenameProfile { id, .. } => format!("rename{id}"),
        Op::DeleteProfile { id } => format!("delete{id}"),
        Op::SetScroll { .. } => format!("{op:?}"),
        Op::SetSleep(_) => "sleep".into(),
        other => format!("{:?}", std::mem::discriminant(other)),
    }
}

fn demo_devices(st: &mut State) -> bool {
    if !st.devices.is_empty() {
        return false;
    }
    for pid in DEMO_PIDS {
        let Some(sim) = SimDevice::for_pid(*pid) else { continue };
        let Some(model) = crate::models::model_for(*pid) else { continue };
        let key = format!("{pid:04x}:demo");
        let mut d = Device::new(Conn::sim(sim), key.clone(), model);
        if d.read_all().is_ok() {
            st.devices.insert(key, d);
        }
    }
    true
}

fn scan(api: &mut hidapi::HidApi, st: &mut State, send: &impl Fn(Event), initial: bool) -> bool {
    if st.opts.demo {
        return demo_devices(st);
    }
    st.scans = st.scans.wrapping_add(1);
    if api.refresh_devices().is_err() {
        return false;
    }
    let present: BTreeMap<String, Found> = st.finder.scan(api).into_iter().map(|f| (f.key.clone(), f)).collect();
    let mut changed = false;
    // Removed devices.
    let gone: Vec<String> = st.devices.keys().filter(|k| !present.contains_key(*k)).cloned().collect();
    for k in gone {
        if let Some(d) = st.devices.remove(&k) {
            send(Event::Status(format!("{} disconnected — waiting for it to come back", d.state.model.name), true));
        }
        changed = true;
    }
    // New devices.
    for (key, found) in present {
        if st.devices.contains_key(&key) {
            continue;
        }
        let model = found.model;
        // A device that doesn't answer (wireless mouse asleep) is asked less often.
        let tries = st.failures.get(&model.pid).copied().unwrap_or(0);
        if tries > 5 && !st.scans.is_multiple_of(4) {
            continue;
        }
        let mut d = match found.open(api) {
            Ok(d) => d,
            Err(e) => {
                let n = st.failures.entry(model.pid).or_insert(0);
                *n += 1;
                if *n == 3 {
                    send(Event::Status(format!("Could not open {}: {e}", model.name), true));
                }
                continue;
            }
        };
        send(Event::Busy(true));
        let res = d.read_all();
        send(Event::Busy(false));
        match res {
            Ok(()) => {
                st.failures.remove(&model.pid);
                // Keep the device working if Synapse is gone.
                let synapse_ok = st.synapse.running && st.hung_since.is_none();
                let guardian_here =
                    st.opts.background || !system::Instance::exists(system::BACKGROUND_INSTANCE);
                if guardian_here && !synapse_ok && d.state.held_by_software()
                    && d.apply(&Op::TakeControl).is_ok() {
                        config::log(&format!("{} connected in driver mode without Synapse — switched to onboard", model.name));
                    }
                if st.dimmed {
                    let _ = d.apply(&Op::LiveBrightness(Some(0)));
                }
                // Safety net: a copy of the settings before anything changes.
                config::ensure_first_backup(&d.state);
                // Let Razer's own crash recovery restore this device too.
                let mut restore = vec![];
                if d.state.device_mode.is_some() {
                    restore.push((0x00u8, 0x04u8, vec![0u8, 0]));
                }
                if d.state.software_lighting.is_some() {
                    restore.push((0x0F, 0x10, vec![0]));
                }
                if model.tested {
                    system::ensure_razer_restore_file(model.pid, model.name, d.state.path(), &restore);
                }
                st.last_pins = Instant::now() - Duration::from_secs(60);
                if !st.opts.background && st.backed_up.insert(format!("{}-{}", d.state.ident(), d.state.active_profile)) {
                    let _ = config::save_backup(&d.state, "auto");
                }
                // Changes that failed while the device was resetting.
                let mut retry = vec![];
                st.retry.retain(|(pid, op)| {
                    if *pid == model.pid {
                        retry.push(op.clone());
                        false
                    } else {
                        true
                    }
                });
                for op in retry {
                    match d.apply(&op) {
                        Ok(()) => send(Event::Status(format!("{} — saved after reconnect", op.describe()), false)),
                        Err(e) => send(Event::Status(format!("{}: {e}", op.describe()), true)),
                    }
                }
                if !initial {
                    send(Event::Status(format!("{} connected", model.name), false));
                }
                st.devices.insert(key, d);
                changed = true;
            }
            Err(e) => {
                let n = st.failures.entry(model.pid).or_insert(0);
                *n += 1;
                if *n == 3 {
                    send(Event::Status(match &e {
                        ProtoError::Timeout => format!("{} is asleep or switched off", model.name),
                        e => format!("{}: {e} (still trying)", model.name),
                    }, !matches!(e, ProtoError::Timeout)));
                }
            }
        }
    }
    changed
}

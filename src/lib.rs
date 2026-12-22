pub mod actions;
pub mod app;
pub mod catalog;
pub mod config;
pub mod device;
pub mod finder;
pub mod models;
pub mod proto;
pub mod sim;
pub mod sync;
pub mod system;
pub mod ui;
pub mod worker;

use device::{Op, Scope, diff_ops, factory_state};

/// Headless background guardian: keeps the devices working when Synapse is
/// missing, dims lighting when idle and runs gaming mode. Exits when asked
/// to (`system::stop_background`) or when another guardian already runs.
///
/// A tiny sentinel process watches the guardian and restarts it if it gets
/// killed; the guardian restarts the sentinel the same way. If both are
/// killed, the Task Scheduler watchdog brings them back within a minute.
pub fn run_background() {
    let Some(_instance) = system::Instance::acquire(system::BACKGROUND_INSTANCE) else { return };
    let stop = system::stop_event(true);
    system::note_guardian();
    config::log("guardian started");
    std::thread::spawn(|| {
        if config::Settings::load().watchdog {
            system::install_watchdog();
        }
    });
    let w = worker::spawn(worker::Options { background: true, demo: false }, || {});
    let _lights = sync::Sync::start(sync::Role::Guardian);
    let me = std::process::id().to_string();
    loop {
        if !system::Instance::exists(system::SENTINEL_INSTANCE) {
            system::spawn_self(&["--sentinel", &me]);
        }
        if system::wait_event(stop, 1000) {
            break;
        }
        // Turned off in settings while running?
        if !config::Settings::load().background {
            break;
        }
        while let Ok(ev) = w.rx.try_recv() {
            if let worker::Event::Status(m, true) = ev {
                config::log(&m);
            }
        }
    }
    config::log("guardian stopped");
}

/// Restarts the guardian the moment it disappears (killed, crashed).
pub fn run_sentinel(guardian_pid: u32) {
    let Some(_instance) = system::Instance::acquire(system::SENTINEL_INSTANCE) else { return };
    let stop = system::stop_event(false);
    let mut pid = guardian_pid;
    loop {
        if !system::wait_process_or_stop(pid, stop) || system::stop_requested(stop) {
            return; // asked to stop
        }
        // Give a normal shutdown (setting switched off) a moment to be seen.
        std::thread::sleep(std::time::Duration::from_millis(150));
        if system::stop_requested(stop) || !config::Settings::load().background {
            return;
        }
        for m in rescue() {
            config::log(&format!("sentinel: {m}"));
        }
        config::log("sentinel: guardian was killed, restarting it");
        match system::spawn_self(&["--background"]) {
            Some(child) => pid = child.id(),
            None => return,
        }
    }
}

/// Run by Task Scheduler every minute: make sure the guardian runs, and if
/// it doesn't (disabled or just killed), rescue the devices directly.
pub fn run_watchdog() {
    let s = config::Settings::load();
    if !s.watchdog {
        system::remove_watchdog();
        return;
    }
    if system::Instance::exists(system::BACKGROUND_INSTANCE) {
        return; // the guardian is on it
    }
    for m in rescue() {
        config::log(&format!("watchdog: {m}"));
    }
    if s.background {
        config::log("watchdog: guardian was not running, starting it");
        system::spawn_background();
    }
}

/// One-shot: if Synapse isn't alive (or is frozen) but left a device in its
/// driver mode / software lighting, give the device back to its firmware.
pub fn rescue() -> Vec<String> {
    let status = system::synapse_status();
    if status.running && !status.hung {
        return vec![];
    }
    let Ok(api) = hidapi::HidApi::new() else { return vec![] };
    let mut out = Vec::new();
    for found in finder::Finder::default().scan(&api) {
        let model = found.model;
        let Ok(mut d) = found.open(&api) else { continue };
        if d.read_control().is_err() || !d.state.held_by_software() {
            continue;
        }
        let _ = d.read_all();
        out.push(match d.apply(&Op::TakeControl) {
            Ok(()) => format!("{} was left in Synapse's mode — switched back to its onboard settings", model.name),
            Err(e) => format!("{}: could not switch back: {e}", model.name),
        });
    }
    out
}

/// Emergency resets that work without the window (e.g. from Win+R when a
/// key binding broke the mouse or keyboard). Returns a summary.
pub fn cli_reset(scope: Scope, what: &str) -> String {
    let Ok(api) = hidapi::HidApi::new() else { return "Cannot access USB devices.".into() };
    let mut out = Vec::new();
    for found in finder::Finder::default().scan(&api) {
        let model = found.model;
        let Ok(mut d) = found.open(&api) else {
            out.push(format!("{}: could not open", model.name));
            continue;
        };
        if let Err(e) = d.read_all() {
            out.push(format!("{}: {e}", model.name));
            continue;
        }
        let _ = config::save_backup(&d.state, "before-reset");
        let mut ops = vec![Op::TakeControl];
        ops.extend(diff_ops(&d.state, &factory_state(&d.state), scope));
        let n = ops.len() - 1;
        let failed = ops.iter().filter(|op| d.apply(op).is_err()).count();
        out.push(if failed == 0 {
            format!("{}: {what} reset ({n} change(s))", model.name)
        } else {
            format!("{}: {failed} of {} change(s) failed", model.name, n + 1)
        });
    }
    if out.is_empty() { "No supported Razer device found.".into() } else { out.join("\n") }
}

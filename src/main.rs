#![windows_subsystem = "windows"]

use keytier::device::Scope;
use keytier::{app, config, system};

fn message(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    let t: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let c: Vec<u16> = "Keytier\0".encode_utf16().collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

const HELP: &str = "Keytier.exe                    open the app
Keytier.exe --demo             try it with simulated devices
Keytier.exe --background       run only the guardian (no window)
Keytier.exe --stop             stop the guardian until Keytier is opened again
Keytier.exe --reset-bindings   reset every remapped key and button
Keytier.exe --reset-all        reset bindings, actuation, DPI and lighting
Keytier.exe --onboard          hand the devices back to their onboard profiles
Keytier.exe --uninstall        remove autostart, watchdog and shortcuts
                               (device settings stay on the devices)";

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).map(|a| a.to_lowercase()).collect();
    match args.first().map(String::as_str) {
        Some("--background") => {
            keytier::run_background();
            return Ok(());
        }
        Some("--sentinel") => {
            if let Some(pid) = args.get(1).and_then(|p| p.parse().ok()) {
                keytier::run_sentinel(pid);
            }
            return Ok(());
        }
        Some("--watchdog") => {
            keytier::run_watchdog();
            return Ok(());
        }
        Some("--stop") => {
            system::stop_background_and_wait();
            return Ok(());
        }
        Some("--uninstall") => {
            let quiet = args.iter().any(|a| a == "--quiet");
            let mut s = config::Settings::load();
            s.background = false;
            s.watchdog = false;
            let _ = s.save();
            let rescued = keytier::rescue();
            let done = system::uninstall(false);
            system::stop_background_and_wait();
            let mut text = String::from("Keytier is removed from Windows startup.\n\n");
            for l in rescued.iter().chain(done.iter()) {
                text += &format!("• {l}\n");
            }
            text += "\nYour key bindings, DPI, actuation and lighting stay saved on the devices and keep working on any PC. Backups are in %APPDATA%\\Keytier. You can now delete Keytier.exe.";
            if !quiet {
                message(&text);
            }
            return Ok(());
        }
        Some("--reset-bindings") => {
            message(&keytier::cli_reset(Scope::BINDINGS, "key and button bindings"));
            return Ok(());
        }
        Some("--reset-all") => {
            message(&keytier::cli_reset(Scope::ALL, "everything"));
            return Ok(());
        }
        Some("--onboard") => {
            message(&keytier::cli_reset(
                Scope { bindings: false, analog: false, dpi: false, lighting: false, other: false },
                "control",
            ));
            return Ok(());
        }
        Some("--help") | Some("/?") | Some("-h") => {
            message(HELP);
            return Ok(());
        }
        _ => {}
    }

    let demo = args.first().is_some_and(|a| a == "--demo");
    if demo {
        // A scratch folder of its own, gone when the window closes.
        let dir = std::env::temp_dir().join(format!("Keytier-demo-{}", std::process::id()));
        config::use_dir(dir.clone());
        let r = window(true);
        let _ = std::fs::remove_dir_all(dir);
        return r;
    }

    // One window at a time: a second launch just brings the first forward.
    let Some(_instance) = system::Instance::acquire(system::GUI_INSTANCE) else {
        system::focus_existing_window();
        return Ok(());
    };

    // Make sure the guardian is running (and starts with Windows) if enabled.
    let settings = config::Settings::load();
    if !config::Settings::path().exists() {
        let _ = settings.save();
    }
    config::set_autostart(settings.background);
    std::thread::spawn(move || {
        if settings.background {
            system::ensure_background(settings.watchdog);
        } else if settings.watchdog && !system::watchdog_installed() {
            system::install_watchdog();
        }
    });
    window(false)
}

fn window(demo: bool) -> eframe::Result<()> {
    let icon = eframe::egui::IconData { rgba: include_bytes!("../assets/icon64.rgba").to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(if demo { "Keytier (demo)" } else { "Keytier" })
            .with_inner_size([1320.0, 860.0])
            .with_min_inner_size([1000.0, 640.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native("Keytier", options, Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx, demo)))))
}

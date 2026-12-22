//! App settings, backups and the "start with Windows" switch.
//! Everything lives in %APPDATA%\Keytier as plain text.

use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::SystemTime;

use crate::device::{DeviceState, backup_text};

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Keep settings and backups somewhere else (demo mode, tests).
pub fn use_dir(d: PathBuf) {
    let _ = DIR.set(d);
}

/// Next to a portable copy lies `portable.txt`: it keeps its files with it
/// and adds nothing to Windows unless asked to.
pub fn portable() -> Option<PathBuf> {
    let here = std::env::current_exe().ok()?.parent()?.to_path_buf();
    here.join("portable.txt").exists().then(|| here.join("Keytier-data"))
}

pub fn dir() -> PathBuf {
    let d = DIR.get_or_init(|| {
        portable().unwrap_or_else(|| std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Keytier"))
    });
    let _ = fs::create_dir_all(d.join("backups"));
    d.clone()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Keep a tiny guardian running in the background (starts with Windows).
    pub background: bool,
    /// Task Scheduler checks every minute, even if every Keytier process was
    /// killed, and rescues devices Synapse left behind.
    pub watchdog: bool,
    /// Turn lighting off after this many idle minutes (0 = never).
    pub idle_off_minutes: u32,
    /// Turn lighting off while the display is off.
    pub display_off: bool,
    /// Gaming mode (software, works while Keytier or its guardian runs).
    pub gaming_mode: bool,
    pub gm_block_win: bool,
    pub gm_block_menu: bool,
    pub gm_block_alt_tab: bool,
    pub gm_block_alt_f4: bool,
    /// Look of the window: accent colour name, size in percent, moving previews.
    pub accent: String,
    pub ui_scale: u32,
    pub animate: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            background: portable().is_none(),
            watchdog: portable().is_none(),
            idle_off_minutes: 0,
            display_off: false,
            gaming_mode: false,
            gm_block_win: true,
            gm_block_menu: true,
            gm_block_alt_tab: false,
            gm_block_alt_f4: false,
            accent: "Green".into(),
            ui_scale: 100,
            animate: true,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        dir().join("settings.ini")
    }

    pub fn load() -> Settings {
        let mut s = Settings::default();
        let Ok(text) = fs::read_to_string(Self::path()) else { return s };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let b = v == "1" || v.eq_ignore_ascii_case("true");
            match k {
                "background" => s.background = b,
                "watchdog" => s.watchdog = b,
                "idle_off_minutes" => s.idle_off_minutes = v.parse().unwrap_or(0).min(120),
                "display_off" => s.display_off = b,
                "gaming_mode" => s.gaming_mode = b,
                "gm_block_win" => s.gm_block_win = b,
                "gm_block_menu" => s.gm_block_menu = b,
                "gm_block_alt_tab" => s.gm_block_alt_tab = b,
                "gm_block_alt_f4" => s.gm_block_alt_f4 = b,
                "accent" => s.accent = v.to_string(),
                "ui_scale" => s.ui_scale = v.parse().unwrap_or(100).clamp(80, 160),
                "animate" => s.animate = b,
                _ => {}
            }
        }
        s
    }

    pub fn save(&self) -> std::io::Result<()> {
        let b = |v: bool| if v { "1" } else { "0" };
        let text = format!(
            "# Keytier settings\nbackground={}\nwatchdog={}\nidle_off_minutes={}\ndisplay_off={}\ngaming_mode={}\ngm_block_win={}\ngm_block_menu={}\ngm_block_alt_tab={}\ngm_block_alt_f4={}\naccent={}\nui_scale={}\nanimate={}\n",
            b(self.background),
            b(self.watchdog),
            self.idle_off_minutes,
            b(self.display_off),
            b(self.gaming_mode),
            b(self.gm_block_win),
            b(self.gm_block_menu),
            b(self.gm_block_alt_tab),
            b(self.gm_block_alt_f4),
            self.accent,
            self.ui_scale,
            b(self.animate),
        );
        let tmp = Self::path().with_extension("tmp");
        fs::write(&tmp, text)?;
        fs::rename(tmp, Self::path())
    }

    pub fn modified() -> Option<SystemTime> {
        fs::metadata(Self::path()).ok()?.modified().ok()
    }
}

// ------------------------------------------------------------------ backups

pub struct BackupFile {
    pub path: PathBuf,
    pub label: String,
}

fn backup_dir() -> PathBuf {
    dir().join("backups")
}

fn stamp() -> String {
    // Local time, yyyy-mm-dd_hhmmss.
    let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st) };
    format!(
        "{:04}-{:02}-{:02}_{:02}{:02}{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

fn prefix(s: &DeviceState) -> String {
    format!("{}-p{}", s.ident(), s.active_profile)
}

/// Saved automatically the first time a device/profile is seen: never overwritten.
pub fn ensure_first_backup(s: &DeviceState) {
    let p = backup_dir().join(format!("{}-original.txt", prefix(s)));
    if !p.exists() {
        let _ = fs::write(p, backup_text(s));
    }
}

/// Saved on demand and once per app start. Keeps the newest 15 per profile.
pub fn save_backup(s: &DeviceState, reason: &str) -> std::io::Result<PathBuf> {
    let p = backup_dir().join(format!("{}-{}-{reason}.txt", prefix(s), stamp()));
    fs::write(&p, backup_text(s))?;
    let mut list = list_backups(s);
    list.retain(|b| !b.path.to_string_lossy().ends_with("-original.txt"));
    for old in list.into_iter().skip(15) {
        let _ = fs::remove_file(old.path);
    }
    Ok(p)
}

/// Newest first.
pub fn list_backups(s: &DeviceState) -> Vec<BackupFile> {
    let pre = prefix(s);
    let mut v: Vec<(SystemTime, BackupFile)> = fs::read_dir(backup_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let rest = name.strip_prefix(&pre)?.strip_prefix('-')?.strip_suffix(".txt")?.to_string();
            let label = if rest == "original" {
                "Original (before Keytier changed anything)".to_string()
            } else {
                // "2026-11-04_201530-reason"
                let (date, rest2) = rest.split_once('_').unwrap_or((&rest, ""));
                let (time, why) = rest2.split_once('-').unwrap_or((rest2, ""));
                let t = if time.len() >= 4 { format!("{}:{}", &time[..2], &time[2..4]) } else { String::new() };
                format!("{date} {t} · {why}")
            };
            let time = e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            Some((time, BackupFile { path: e.path(), label }))
        })
        .collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter().map(|x| x.1).collect()
}

// --------------------------------------------------------------- autostart

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "Keytier";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Register / unregister `Keytier.exe --background` to start at sign-in.
pub fn set_autostart(on: bool) -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
    let key = wide(RUN_KEY);
    let name = wide(RUN_VALUE);
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return false };
            let cmd = wide(&format!("\"{}\" --background", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                cmd.as_ptr() as *const _,
                (cmd.len() * 2) as u32,
            ) == 0
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
            r == 0 || r == 2 // ERROR_FILE_NOT_FOUND: already gone
        }
    }
}

pub fn log(line: &str) {
    use std::io::Write;
    let p = dir().join("keytier.log");
    if fs::metadata(&p).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = fs::rename(&p, dir().join("keytier.old.log"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{} {line}", stamp());
    }
}

// ------------------------------------------------------- offline lighting

/// Brightness the user wants a profile to keep when no software runs.
/// Synapse writes brightness 0 into profiles it lights from software, which
/// leaves the device dark on its own; the guardian puts these values back.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    pub device: String,
    pub profile: u8,
    pub zone: u8,
    pub brightness: u8,
}

fn pins_path() -> PathBuf {
    dir().join("offline-lighting.txt")
}

pub fn load_pins() -> Vec<Pin> {
    fs::read_to_string(pins_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.len() == 4).then_some(())?;
            Some(Pin { device: w[0].to_string(), profile: w[1].parse().ok()?, zone: w[2].parse().ok()?, brightness: w[3].parse().ok()? })
        })
        .collect()
}

pub fn pins_modified() -> Option<SystemTime> {
    fs::metadata(pins_path()).ok()?.modified().ok()
}

/// Add or replace pins (same device/profile/zone).
pub fn save_pins(new: &[Pin]) {
    let mut all = load_pins();
    all.retain(|p| !new.iter().any(|n| n.device == p.device && n.profile == p.profile && n.zone == p.zone));
    all.extend(new.iter().filter(|p| p.brightness > 0).cloned());
    let text: String = all.iter().map(|p| format!("{} {} {} {}\n", p.device, p.profile, p.zone, p.brightness)).collect();
    let _ = fs::write(pins_path(), text);
}

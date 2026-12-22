//! Windows integration: detecting Synapse, idle / display state and the
//! gaming-mode keyboard filter.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Once;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, WPARAM};

// ------------------------------------------------------------------ Synapse

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SynapseStatus {
    /// Synapse's engine process (the one that drives the devices) exists.
    pub running: bool,
    /// Its windows stopped processing messages (frozen).
    pub hung: bool,
}

const SYNAPSE_EXES: [&str; 5] = [
    "razerappengine.exe",
    "razer synapse 3.exe",
    "razer synapse.exe",
    "razer synapse service.exe",
    "razer synapse service process.exe",
];

/// (pid, parent pid) of every Synapse process.
fn synapse_procs() -> Vec<(u32, u32)> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut e) != 0 {
            loop {
                let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                let name = String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase();
                if SYNAPSE_EXES.contains(&name.as_str()) {
                    out.push((e.th32ProcessID, e.th32ParentProcessID));
                }
                if Process32NextW(snap, &mut e) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

/// The engine is the root Synapse process (its parent isn't Synapse). Child
/// processes (renderers, GPU) can linger for a moment after the engine is
/// killed; they don't drive the devices, so they don't count.
fn engine_pid() -> Option<u32> {
    let procs = synapse_procs();
    procs.iter().find(|(_, parent)| !procs.iter().any(|(p, _)| p == parent)).map(|(p, _)| *p)
}

fn windows_hung(pid: u32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsHungAppWindow, IsWindowVisible};
    struct Ctx {
        pid: u32,
        visible: u32,
        hung: u32,
    }
    unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        unsafe {
            let ctx = &mut *(lp as *mut Ctx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == ctx.pid && IsWindowVisible(hwnd) != 0 {
                ctx.visible += 1;
                if IsHungAppWindow(hwnd) != 0 {
                    ctx.hung += 1;
                }
            }
        }
        1
    }
    let mut ctx = Ctx { pid, visible: 0, hung: 0 };
    unsafe { EnumWindows(Some(each), &mut ctx as *mut Ctx as LPARAM) };
    ctx.visible > 0 && ctx.hung == ctx.visible
}

fn fake_status() -> Option<SynapseStatus> {
    // Test hook: pretend Synapse is gone / frozen.
    match std::env::var("KEYTIER_FAKE_SYNAPSE").as_deref() {
        Ok("dead") => Some(SynapseStatus::default()),
        Ok("hung") => Some(SynapseStatus { running: true, hung: true }),
        _ => None,
    }
}

/// One-shot check.
pub fn synapse_status() -> SynapseStatus {
    if let Some(s) = fake_status() {
        return s;
    }
    match engine_pid() {
        Some(pid) => SynapseStatus { running: true, hung: windows_hung(pid) },
        None => SynapseStatus::default(),
    }
}

/// Watches Synapse's engine process. Holds a handle to it, so a kill or crash
/// is noticed on the next `poll` (milliseconds) instead of the next scan.
#[derive(Default)]
pub struct SynapseWatch {
    pid: u32,
    handle: isize,
    last_scan: Option<std::time::Instant>,
    status: SynapseStatus,
}


impl SynapseWatch {
    fn close(&mut self) {
        if self.handle != 0 {
            unsafe { CloseHandle(self.handle as _) };
        }
        self.handle = 0;
        self.pid = 0;
    }

    /// `scan_every`: how often to re-read the process list / hung state.
    pub fn poll(&mut self, scan_every: std::time::Duration) -> SynapseStatus {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
        if let Some(s) = fake_status() {
            return s;
        }
        let died = self.handle != 0 && unsafe { WaitForSingleObject(self.handle as _, 0) } == 0;
        if died {
            self.close();
            self.last_scan = None; // look again right away (maybe it restarted)
        }
        if self.last_scan.is_some_and(|t| t.elapsed() < scan_every) {
            return self.status;
        }
        self.last_scan = Some(std::time::Instant::now());
        match engine_pid() {
            Some(pid) => {
                if pid != self.pid {
                    self.close();
                    self.pid = pid;
                    self.handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) } as isize;
                }
                self.status = SynapseStatus { running: true, hung: windows_hung(pid) };
            }
            None => {
                self.close();
                self.status = SynapseStatus::default();
            }
        }
        self.status
    }
}

impl Drop for SynapseWatch {
    fn drop(&mut self) {
        self.close();
    }
}

// --------------------------------------------------------------------- idle

/// Milliseconds since the last keyboard / mouse input (any app).
pub fn idle_ms() -> u32 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if GetLastInputInfo(&mut li) == 0 {
            return 0;
        }
        GetTickCount().wrapping_sub(li.dwTime)
    }
}

// ------------------------------------------------------- hook / power thread

pub mod block {
    pub const WIN: u8 = 1;
    pub const MENU: u8 = 2;
    pub const ALT_TAB: u8 = 4;
    pub const ALT_F4: u8 = 8;
}

static BLOCK: AtomicU8 = AtomicU8::new(0);
static DISPLAY_ON: AtomicBool = AtomicBool::new(true);
static START: Once = Once::new();

/// Which key combinations gaming mode swallows (0 = gaming mode off).
pub fn set_gaming_block(bits: u8) {
    start_thread();
    BLOCK.store(bits, Ordering::Relaxed);
}

pub fn display_on() -> bool {
    start_thread();
    DISPLAY_ON.load(Ordering::Relaxed)
}

unsafe extern "system" fn kb_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CallNextHookEx, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN};
    unsafe {
        if code >= 0 {
            let bits = BLOCK.load(Ordering::Relaxed);
            let k = &*(lparam as *const KBDLLHOOKSTRUCT);
            let alt = k.flags & LLKHF_ALTDOWN != 0;
            let swallow = match k.vkCode {
                0x5B | 0x5C => bits & block::WIN != 0,
                0x5D => bits & block::MENU != 0,
                0x09 => alt && bits & block::ALT_TAB != 0,
                0x73 => alt && bits & block::ALT_F4 != 0,
                _ => false,
            };
            if swallow {
                return 1;
            }
        }
        let _ = wparam;
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows_sys::Win32::System::Power::POWERBROADCAST_SETTING;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, PBT_POWERSETTINGCHANGE, WM_POWERBROADCAST};
    unsafe {
        if msg == WM_POWERBROADCAST && wparam as u32 == PBT_POWERSETTINGCHANGE && lparam != 0 {
            let s = &*(lparam as *const POWERBROADCAST_SETTING);
            // 0 = off, 1 = on, 2 = dimmed
            DISPLAY_ON.store(s.Data[0] != 0, Ordering::Relaxed);
            return 1;
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// One small thread with a hidden window: receives display on/off events and
/// installs the low-level keyboard hook only while gaming mode needs it.
fn start_thread() {
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("keytier-system".into()).spawn(|| unsafe {
            use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
            use windows_sys::Win32::System::Power::RegisterPowerSettingNotification;
            use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
            use windows_sys::Win32::UI::WindowsAndMessaging::*;

            let inst = GetModuleHandleW(std::ptr::null());
            let class: Vec<u16> = "KeytierSystem\0".encode_utf16().collect();
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: inst,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            // A hidden top-level window (message-only windows miss power broadcasts).
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                inst,
                std::ptr::null(),
            );
            if !hwnd.is_null() {
                RegisterPowerSettingNotification(hwnd, &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
            }
            SetTimer(hwnd, 1, 250, None);
            let mut hook: HHOOK = std::ptr::null_mut();
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if msg.message == WM_TIMER {
                    let want = BLOCK.load(Ordering::Relaxed) != 0;
                    if want && hook.is_null() {
                        hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), inst, 0);
                    } else if !want && !hook.is_null() {
                        UnhookWindowsHookEx(hook);
                        hook = std::ptr::null_mut();
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    });
}

// ------------------------------------------------------------ single instance

/// Holds a named mutex for the life of the process.
pub struct Instance(isize);

impl Instance {
    /// None if another process already holds `name`.
    pub fn acquire(name: &str) -> Option<Instance> {
        use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let w: Vec<u16> = format!("Local\\{name}\0").encode_utf16().collect();
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 1, w.as_ptr());
            if h.is_null() {
                return Some(Instance(0));
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return None;
            }
            Some(Instance(h as isize))
        }
    }

    pub fn exists(name: &str) -> bool {
        use windows_sys::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
        let w: Vec<u16> = format!("Local\\{name}\0").encode_utf16().collect();
        unsafe {
            let h = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, w.as_ptr());
            if h.is_null() {
                false
            } else {
                CloseHandle(h);
                true
            }
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { CloseHandle(self.0 as _) };
        }
    }
}

pub const GUI_INSTANCE: &str = "KeytierWindow";
pub const BACKGROUND_INSTANCE: &str = "KeytierGuardian";
pub const SENTINEL_INSTANCE: &str = "KeytierSentinel";

/// Bring an already open Keytier window to the front.
pub fn focus_existing_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_RESTORE, SetForegroundWindow, ShowWindow};
    let title: Vec<u16> = "Keytier\0".encode_utf16().collect();
    unsafe {
        let h = FindWindowW(std::ptr::null(), title.as_ptr());
        if !h.is_null() {
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
    }
}

/// Start `Keytier.exe <args>` detached (no console, no window).
pub fn spawn_self(args: &[&str]) -> Option<std::process::Child> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let exe = std::env::current_exe().ok()?;
    std::process::Command::new(exe).args(args).creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW).spawn().ok()
}

/// Start `Keytier.exe --background` detached (no console, no window).
pub fn spawn_background() -> bool {
    spawn_self(&["--background"]).is_some()
}

/// Ask a running guardian to exit (used when the user turns it off).
pub fn stop_background() {
    use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};
    let w: Vec<u16> = "Local\\KeytierGuardianStop\0".encode_utf16().collect();
    unsafe {
        let h = CreateEventW(std::ptr::null(), 1, 0, w.as_ptr());
        if !h.is_null() {
            SetEvent(h);
            CloseHandle(h);
        }
    }
}

/// Same, and wait until the guardian and its partner are gone.
pub fn stop_background_and_wait() -> bool {
    stop_background();
    for _ in 0..80 {
        if !Instance::exists(BACKGROUND_INSTANCE) && !Instance::exists(SENTINEL_INSTANCE) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    false
}

/// Which copy of Keytier the running guardian belongs to.
fn this_copy() -> String {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    format!("{} {exe}", env!("CARGO_PKG_VERSION"))
}

pub fn note_guardian() {
    let _ = std::fs::write(crate::config::dir().join("guardian.txt"), this_copy());
}

/// Start the guardian. One left over from another version or folder is
/// replaced, so updating is just opening the new copy.
pub fn ensure_background(watchdog: bool) {
    let running = Instance::exists(BACKGROUND_INSTANCE);
    let ours = std::fs::read_to_string(crate::config::dir().join("guardian.txt")).is_ok_and(|t| t == this_copy());
    if watchdog && !(running && ours && watchdog_installed()) {
        install_watchdog();
    }
    if running && !ours {
        stop_background_and_wait();
    }
    if !(running && ours) {
        spawn_background();
    }
}

/// Event the guardian and sentinel wait on; signalled by `stop_background`.
/// `reset`: clear a stop request left over from earlier (guardian start).
pub fn stop_event(reset: bool) -> isize {
    use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent};
    let w: Vec<u16> = "Local\\KeytierGuardianStop\0".encode_utf16().collect();
    unsafe {
        let h = CreateEventW(std::ptr::null(), 1, 0, w.as_ptr());
        if !h.is_null() && reset {
            ResetEvent(h);
        }
        h as isize
    }
}

pub fn wait_event(h: isize, ms: u32) -> bool {
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    if h == 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
        return false;
    }
    unsafe { WaitForSingleObject(h as _, ms) == 0 }
}

/// Wait until process `pid` exits or the stop event fires.
/// Returns true if the process exited (false: stop requested / error).
pub fn wait_process_or_stop(pid: u32, stop: isize) -> bool {
    use windows_sys::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForMultipleObjects};
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return true; // already gone
        }
        let handles = [h, stop as _];
        let n = if stop == 0 { 1 } else { 2 };
        let r = WaitForMultipleObjects(n, handles.as_ptr(), 0, INFINITE);
        CloseHandle(h);
        r == 0
    }
}

pub fn stop_requested(stop: isize) -> bool {
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    stop != 0 && unsafe { WaitForSingleObject(stop as _, 0) } == 0
}

// ------------------------------------------------------- scheduled watchdog

const TASK_NAME: &str = "Keytier Watchdog";

fn hidden_cmd(exe: &str, args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(exe).args(args).creation_flags(CREATE_NO_WINDOW).output().ok()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn current_user() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(d) if !d.is_empty() => format!("{d}\\{user}"),
        _ => user,
    }
}

/// Windows Task Scheduler runs `Keytier.exe --watchdog` every minute, at
/// sign-in and when the PC is unlocked. It survives every Keytier process
/// being killed, and needs no admin rights.
pub fn install_watchdog() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let user = xml_escape(&current_user());
    let xml = format!(
        r#"<Task version="1.4" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Keytier: switches Razer devices back to their onboard settings if Razer Synapse dies and keeps the Keytier guardian running.</Description></RegistrationInfo>
  <Triggers>
    <TimeTrigger><Repetition><Interval>PT1M</Interval><StopAtDurationEnd>false</StopAtDurationEnd></Repetition><StartBoundary>2026-01-01T00:00:00</StartBoundary><Enabled>true</Enabled></TimeTrigger>
    <LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger>
    <SessionStateChangeTrigger><Enabled>true</Enabled><StateChange>SessionUnlock</StateChange><UserId>{user}</UserId></SessionStateChangeTrigger>
  </Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>true</StartWhenAvailable>
    <Hidden>true</Hidden>
    <ExecutionTimeLimit>PT1M</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{exe}</Command><Arguments>--watchdog</Arguments></Exec></Actions>
</Task>
"#,
        exe = xml_escape(&exe.display().to_string())
    );
    let path = crate::config::dir().join("watchdog-task.xml");
    if std::fs::write(&path, xml).is_err() {
        return false;
    }
    let p = path.display().to_string();
    let ok = hidden_cmd("schtasks.exe", &["/Create", "/TN", TASK_NAME, "/XML", &p, "/F"]).is_some_and(|o| o.status.success());
    let _ = std::fs::remove_file(path);
    ok
}

pub fn remove_watchdog() -> bool {
    hidden_cmd("schtasks.exe", &["/Delete", "/TN", TASK_NAME, "/F"]).is_some_and(|o| o.status.success())
}

pub fn watchdog_installed() -> bool {
    hidden_cmd("schtasks.exe", &["/Query", "/TN", TASK_NAME]).is_some_and(|o| o.status.success())
}

// ------------------------------------------------- Synapse's own crash fix

/// Container id of the USB device behind a HID interface path, formatted
/// like Synapse does: {XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}.
pub fn container_id(interface_path: &str) -> Option<String> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_PropertyW, CM_Get_Device_Interface_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
    };
    use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPKEY_Device_InstanceId};
    let path: Vec<u16> = interface_path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mut ty = 0u32;
        let mut buf = [0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        if CM_Get_Device_Interface_PropertyW(path.as_ptr(), &DEVPKEY_Device_InstanceId, &mut ty, buf.as_mut_ptr() as *mut u8, &mut size, 0) != 0 {
            return None;
        }
        let mut node = 0u32;
        if CM_Locate_DevNodeW(&mut node, buf.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != 0 {
            return None;
        }
        let mut g = [0u8; 16];
        let mut len = 16u32;
        if CM_Get_DevNode_PropertyW(node, &DEVPKEY_Device_ContainerId, &mut ty, g.as_mut_ptr(), &mut len, 0) != 0 || len != 16 {
            return None;
        }
        let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
        let d2 = u16::from_le_bytes([g[4], g[5]]);
        let d3 = u16::from_le_bytes([g[6], g[7]]);
        Some(format!(
            "{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
            g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
        ))
    }
}

/// Razer's crash monitor (RzEngineMon) replays "restore" files after Synapse
/// crashes, but Synapse only writes one for some devices. Add the missing one
/// (it just switches the device back to normal mode), so Razer's own recovery
/// also works when Keytier isn't installed any more.
pub fn ensure_razer_restore_file(pid: u16, name: &str, interface_path: &str, cmds: &[(u8, u8, Vec<u8>)]) -> bool {
    let Some(base) = std::env::var_os("LOCALAPPDATA") else { return false };
    let dir = std::path::PathBuf::from(base).join("Razer\\RazerAppEngine\\User Data\\Devices\\Restore");
    if !dir.exists() || cmds.is_empty() {
        return false; // Synapse 4 not installed / nothing to restore
    }
    let file = dir.join(format!("5426_{pid}.json"));
    if file.exists() {
        return true;
    }
    let Some(container) = container_id(interface_path) else { return false };
    let steps: Vec<String> = cmds
        .iter()
        .enumerate()
        .map(|(i, (class, id, args))| {
            // [report id, status, tid, remaining(2), protocol, size, class, id, args..., crc, 0]
            let mut data = [0u8; 91];
            data[2] = 1;
            data[6] = args.len() as u8;
            data[7] = *class;
            data[8] = *id;
            data[9..9 + args.len()].copy_from_slice(args);
            data[89] = data[3..89].iter().fold(0, |a, b| a ^ b);
            let bytes: Vec<String> = data.iter().map(|b| b.to_string()).collect();
            format!(
                "{{\"index\":{},\"reportId\":0,\"type\":\"hid.sendFeatureReport\",\"checkTransferIn\":true,\"data\":[{}]}}",
                i + 1,
                bytes.join(",")
            )
        })
        .collect();
    let json = format!(
        "{{\"vendorId\":5426,\"productId\":{pid},\"productName\":\"{name}\",\"deviceContainerId\":\"{container}\",\"protocol\":\"25\",\"interface\":3,\"transportLayer\":\"USB\",\"restore\":[{}]}}",
        steps.join(",")
    );
    std::fs::write(file, json).is_ok()
}

// ---------------------------------------------------------------- uninstall

/// Remove everything Keytier added to Windows. Device settings stay on the
/// devices; backups stay in %APPDATA%\Keytier unless `delete_data`.
pub fn uninstall(delete_data: bool) -> Vec<String> {
    let mut done = Vec::new();
    stop_background();
    if crate::config::set_autostart(false) {
        done.push("Removed start with Windows".to_string());
    }
    if remove_watchdog() {
        done.push("Removed the Task Scheduler watchdog".to_string());
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let start = std::path::PathBuf::from(appdata).join("Microsoft\\Windows\\Start Menu\\Programs\\Keytier");
        if start.exists() && std::fs::remove_dir_all(&start).is_ok() {
            done.push("Removed Start menu shortcuts".to_string());
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        for desk in ["Desktop", "OneDrive\\Desktop"] {
            let lnk = std::path::PathBuf::from(&profile).join(desk).join("Keytier.lnk");
            if lnk.exists() && std::fs::remove_file(&lnk).is_ok() {
                done.push("Removed the desktop shortcut".to_string());
            }
        }
    }
    if delete_data {
        let d = crate::config::dir();
        if std::fs::remove_dir_all(&d).is_ok() {
            done.push("Deleted settings and backups".to_string());
        }
    }
    done
}

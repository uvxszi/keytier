//! Razer HID feature-report protocol (the "90-byte report" used by Synapse,
//! OpenRazer and the device firmware).
//!
//! Layout of the 90-byte report (report id 0 is prepended on the wire):
//!   0     status            (0 = new command, 1 busy, 2 ok, 3 fail, 4 timeout, 5 unsupported)
//!   1     transaction id
//!   2..3  remaining packets (big endian)
//!   4     protocol type
//!   5     data size
//!   6     command class
//!   7     command id        (bit 7 set = "get")
//!   8..87 arguments (80 bytes)
//!   88    crc (xor of bytes 2..=87)
//!   89    reserved

use std::cell::RefCell;
use std::fmt;
use std::thread::sleep;
use std::time::Duration;

use crate::sim::SimDevice;

pub const RAZER_VID: u16 = 0x1532;
/// Interface that accepts the 90-byte feature reports on current Razer devices.
pub const CONTROL_INTERFACE: i32 = 3;
const REPORT_LEN: usize = 90;
const TRANSACTION_ID: u8 = 0x1f;

#[derive(Debug, Clone)]
pub enum ProtoError {
    Hid(String),
    Failed,
    Timeout,
    Unsupported,
    NoResponse,
    /// Refused by Keytier itself: the profile is read-only (Factory Default).
    Locked,
    /// The device has no room left (all profile slots used).
    Full,
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtoError::Hid(e) => write!(f, "USB error: {e}"),
            ProtoError::Failed => write!(f, "device rejected the command"),
            ProtoError::Timeout => write!(f, "device timed out"),
            ProtoError::Unsupported => write!(f, "not supported by this device"),
            ProtoError::NoResponse => write!(f, "device did not answer"),
            ProtoError::Locked => write!(f, "Factory Default is read-only — pick another profile or make a copy of it"),
            ProtoError::Full => write!(f, "all profile slots on the device are used — delete one first"),
        }
    }
}

pub type Result<T> = std::result::Result<T, ProtoError>;

impl ProtoError {
    /// The USB handle is dead (device unplugged or reset).
    pub fn is_disconnect(&self) -> bool {
        matches!(self, ProtoError::Hid(_))
    }
}

fn build(txid: u8, class: u8, id: u8, size: u8, args: &[u8]) -> [u8; REPORT_LEN + 1] {
    let mut buf = [0u8; REPORT_LEN + 1];
    let r = &mut buf[1..];
    r[1] = txid;
    r[5] = size;
    r[6] = class;
    r[7] = id;
    let n = args.len().min(80);
    r[8..8 + n].copy_from_slice(&args[..n]);
    let mut crc = 0u8;
    for b in &r[2..88] {
        crc ^= *b;
    }
    r[88] = crc;
    buf
}

/// Serialises device access between Keytier processes (the window and the
/// background guardian). Synapse does not know about it; collisions with
/// Synapse are detected through the transaction id and retried.
struct BusLock(isize);

impl BusLock {
    fn get() -> &'static BusLock {
        use std::sync::OnceLock;
        static LOCK: OnceLock<BusLock> = OnceLock::new();
        LOCK.get_or_init(|| {
            let name: Vec<u16> = "Local\\KeytierDeviceBus\0".encode_utf16().collect();
            let h = unsafe { windows_sys::Win32::System::Threading::CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            BusLock(h as isize)
        })
    }
    fn lock(&self) -> BusGuard {
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        if self.0 == 0 {
            return BusGuard(0);
        }
        // WAIT_OBJECT_0 = 0, WAIT_ABANDONED = 0x80 (previous owner died: still ours).
        let r = unsafe { WaitForSingleObject(self.0 as _, 1500) };
        BusGuard(if r == 0 || r == 0x80 { self.0 } else { 0 })
    }
}

struct BusGuard(isize);

impl Drop for BusGuard {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { windows_sys::Win32::System::Threading::ReleaseMutex(self.0 as _) };
        }
    }
}

/// The wire: a real USB device, or a simulated one (tests and demo mode).
enum Link {
    Hid(hidapi::HidDevice),
    Sim(RefCell<SimDevice>),
}

impl Link {
    fn send(&self, b: &[u8]) -> Result<()> {
        match self {
            Link::Hid(d) => d.send_feature_report(b).map_err(|e| ProtoError::Hid(e.to_string())),
            Link::Sim(s) => {
                s.borrow_mut().send(b);
                Ok(())
            }
        }
    }
    fn recv(&self, b: &mut [u8]) -> Result<usize> {
        match self {
            Link::Hid(d) => d.get_feature_report(b).map_err(|e| ProtoError::Hid(e.to_string())),
            Link::Sim(s) => Ok(s.borrow_mut().recv(b)),
        }
    }
}

pub struct Conn {
    link: Link,
    txid: u8,
}

impl Conn {
    pub fn new(dev: hidapi::HidDevice) -> Self {
        Self::with_txid(dev, TRANSACTION_ID)
    }

    pub fn with_txid(dev: hidapi::HidDevice, txid: u8) -> Self {
        Conn { link: Link::Hid(dev), txid }
    }

    pub fn sim(dev: SimDevice) -> Self {
        let txid = dev.txid();
        Conn { link: Link::Sim(RefCell::new(dev)), txid }
    }

    pub fn txid(&self) -> u8 {
        self.txid
    }

    pub fn is_sim(&self) -> bool {
        matches!(self.link, Link::Sim(_))
    }

    /// Every write a simulated device received.
    #[cfg(test)]
    pub fn sim_log(&self) -> Vec<(u8, u8, Vec<u8>)> {
        match &self.link {
            Link::Sim(s) => s.borrow().log.clone(),
            Link::Hid(_) => vec![],
        }
    }

    /// Ask for the firmware version with each transaction id until the device
    /// answers, and keep that id. This is the only command sent to a
    /// collection that isn't known to be the control interface; it changes
    /// nothing. `Ok(false)` = it answered that the wireless device is asleep.
    pub fn probe(&mut self, txids: &[u8]) -> Option<bool> {
        let _bus = BusLock::get().lock();
        for &t in txids {
            if self.link.send(&build(t, 0x00, 0x81, 2, &[])).is_err() {
                return None; // this collection doesn't take 90-byte reports
            }
            for _ in 0..8 {
                sleep(Duration::from_millis(6));
                let mut b = [0u8; REPORT_LEN + 1];
                if !matches!(self.link.recv(&mut b), Ok(n) if n >= REPORT_LEN) {
                    return None;
                }
                let r = &b[1..];
                if r[1] != t || r[6] != 0x00 || r[7] != 0x81 {
                    continue;
                }
                match r[0] {
                    2 => {
                        self.txid = t;
                        return Some(true);
                    }
                    4 => {
                        self.txid = t;
                        return Some(false);
                    }
                    3 | 5 => break,
                    _ => {}
                }
            }
        }
        None
    }

    /// Kraken headsets take 37-byte output reports instead.
    pub fn write_kraken(&self, addr: u16, data: &[u8]) -> Result<()> {
        let mut b = [0u8; 37];
        b[..5].copy_from_slice(&[0x04, 0x40, data.len() as u8, (addr >> 8) as u8, addr as u8]);
        b[5..5 + data.len()].copy_from_slice(data);
        match &self.link {
            Link::Hid(d) => {
                let _bus = BusLock::get().lock();
                d.write(&b).map_err(|e| ProtoError::Hid(e.to_string()))?;
                sleep(Duration::from_millis(15));
                Ok(())
            }
            Link::Sim(s) => {
                s.borrow_mut().kraken(addr, data);
                Ok(())
            }
        }
    }

    /// Send without waiting for the answer: animation frames, where the next
    /// one makes up for a lost one.
    pub fn post(&self, class: u8, id: u8, args: &[u8]) -> Result<()> {
        let _bus = BusLock::get().lock();
        self.link.send(&build(self.txid, class, id, args.len() as u8, args))?;
        sleep(Duration::from_millis(1));
        Ok(())
    }

    /// Send a command and return the argument bytes of the answer
    /// (`size` bytes, or whatever size the device reports back).
    pub fn cmd(&self, class: u8, id: u8, size: u8, args: &[u8]) -> Result<Vec<u8>> {
        let _bus = (!self.is_sim()).then(|| BusLock::get().lock());
        let mut last_err = ProtoError::NoResponse;
        // Resends are allowed in case another program (Synapse) raced us.
        for attempt in 0..4 {
            if attempt > 0 {
                sleep(Duration::from_millis(15 * attempt as u64));
            }
            self.link.send(&build(self.txid, class, id, size, args))?;
            let mut wait = 2u64;
            for _ in 0..30 {
                if !self.is_sim() {
                    sleep(Duration::from_millis(wait));
                }
                wait = (wait + 2).min(10);
                let mut inb = [0u8; REPORT_LEN + 1];
                let n = self.link.recv(&mut inb)?;
                if n < REPORT_LEN {
                    continue;
                }
                let r = &inb[1..];
                if r[1] != self.txid || r[6] != class || r[7] != id {
                    // Answer to somebody else's command; resend ours.
                    last_err = ProtoError::NoResponse;
                    break;
                }
                match r[0] {
                    0 | 1 => continue, // not processed yet / busy
                    2 => {
                        let len = (r[5] as usize).min(80);
                        return Ok(r[8..8 + len].to_vec());
                    }
                    3 => return Err(ProtoError::Failed),
                    4 => return Err(ProtoError::Timeout),
                    5 => return Err(ProtoError::Unsupported),
                    _ => continue,
                }
            }
        }
        Err(last_err)
    }

    pub fn get(&self, class: u8, id: u8, size: u8, args: &[u8]) -> Result<Vec<u8>> {
        self.cmd(class, id | 0x80, size, args)
    }

    pub fn set(&self, class: u8, id: u8, args: &[u8]) -> Result<Vec<u8>> {
        self.cmd(class, id, args.len() as u8, args)
    }
}

pub fn be16(hi: u8, lo: u8) -> u16 {
    ((hi as u16) << 8) | lo as u16
}

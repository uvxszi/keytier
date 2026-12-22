//! Gigabyte / AORUS motherboards with RGB Fusion 2 (ITE USB controller).
//! The board is driven as one colour. Its previous setting cannot be read, so
//! this is off until the user switches it on.

use hidapi::HidDevice;

pub const USAGE: (u16, u16) = (0xFF89, 0xCC);
const REPORT: u8 = 0xCC;

pub fn is_fusion(vid: u16, pid: u16) -> bool {
    matches!((vid, pid), (0x048D, 0x8297 | 0x8950 | 0x5702 | 0x5711) | (0x0414, 0xA100))
}

pub struct Fusion {
    dev: HidDevice,
    pid: u16,
    pub name: String,
    ready: bool,
    last: Option<[u8; 3]>,
}

impl Fusion {
    /// Asks for the board description; lighting is untouched.
    pub fn open(dev: HidDevice, pid: u16) -> Result<Fusion, String> {
        let mut f = Fusion { dev, pid, name: String::new(), ready: false, last: None };
        f.send(&command(0x60, 0, 0))?;
        let mut b = [0u8; 64];
        b[0] = REPORT;
        let n = f.dev.get_feature_report(&mut b).map_err(|e| e.to_string())?;
        if n < 40 {
            return Err("no answer".into());
        }
        let text: String = b[12..40].iter().take_while(|c| **c != 0).map(|c| *c as char).filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
        f.name = text.trim().to_string();
        Ok(f)
    }

    fn send(&self, p: &[u8; 64]) -> Result<(), String> {
        self.dev.send_feature_report(p).map_err(|e| e.to_string())
    }

    fn apply(&self) -> Result<(), String> {
        self.send(&command(0x28, 0xFF, if self.pid == 0x5711 { 0x07 } else { 0 }))
    }

    pub fn frame(&mut self, c: [u8; 3]) -> Result<(), String> {
        if self.last == Some(c) {
            return Ok(());
        }
        if !self.ready {
            // Clear the effect of every zone once.
            for reg in 0x20..=0x27 {
                self.send(&command(reg, 0, 0))?;
            }
            if self.pid == 0x5711 {
                for reg in 0x90..=0x92 {
                    self.send(&command(reg, 0, 0))?;
                }
            }
            self.apply()?;
            self.ready = true;
        }
        self.send(&static_all(self.pid, c))?;
        self.apply()?;
        self.last = Some(c);
        Ok(())
    }
}

fn command(a: u8, b: u8, c: u8) -> [u8; 64] {
    let mut p = [0u8; 64];
    p[..4].copy_from_slice(&[REPORT, a, b, c]);
    p
}

/// "Static" on all zones.
fn static_all(pid: u16, c: [u8; 3]) -> [u8; 64] {
    let mut p = command(0x20, 0, 0);
    let zones: u32 = if pid == 0x5711 { 0x07FF } else { 0xFF };
    p[2..6].copy_from_slice(&zones.to_le_bytes());
    p[11] = 1; // static
    p[12] = if c == [0; 3] { 0 } else { 0xFF }; // brightness
    p[14..17].copy_from_slice(&[c[2], c[1], c[0]]);
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_layout() {
        let p = static_all(0x5702, [1, 2, 3]);
        assert_eq!(&p[..18], &[0xCC, 0x20, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0, 3, 2, 1, 0]);
        assert_eq!(&static_all(0x5711, [0; 3])[2..4], &[0xFF, 0x07]);
        assert_eq!(static_all(0x5711, [0; 3])[12], 0);
        assert_eq!(&command(0x28, 0xFF, 0)[..4], &[0xCC, 0x28, 0xFF, 0]);
    }
}

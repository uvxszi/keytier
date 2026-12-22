//! Drives a Razer device's LEDs one frame at a time. Frames live in the
//! device's RAM: nothing here is written to its onboard memory.

use std::time::Instant;

use crate::device::{Device, Effect, Lighting};
use crate::models::Light;

pub struct RazerTarget {
    pub dev: Device,
    rows: usize,
    cols: usize,
    ready: bool,
    /// Lights switched off, not just drawn black.
    dark: bool,
    last: Vec<[u8; 3]>,
    checked: Instant,
    pub held: bool,
}

impl RazerTarget {
    pub fn new(mut dev: Device) -> Result<RazerTarget, String> {
        dev.read_for_sync().map_err(|e| e.to_string())?;
        let (rows, cols) = matrix(&dev);
        let held = dev.state.held_by_software();
        Ok(RazerTarget { dev, rows, cols, ready: false, dark: false, last: vec![], checked: Instant::now(), held })
    }

    /// Single colour only (no per-LED frames on this protocol).
    fn flat(&self) -> bool {
        self.rows * self.cols == 0
    }

    pub fn points(&self) -> Vec<(f32, f32)> {
        if self.flat() {
            return vec![(0.5, 0.5)];
        }
        let at = |i: usize, n: usize| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        (0..self.rows * self.cols).map(|i| (at(i % self.cols, self.cols), at(i / self.cols, self.rows))).collect()
    }

    /// Now and then: is Synapse drawing this device?
    pub fn check_held(&mut self) -> Result<bool, String> {
        if self.checked.elapsed().as_millis() > 2000 {
            self.checked = Instant::now();
            self.dev.read_control().map_err(|e| e.to_string())?;
            let held = self.dev.state.held_by_software();
            if held != self.held {
                self.held = held;
                self.ready = false;
                self.dark = false;
                self.last.clear();
            }
        }
        Ok(self.held)
    }

    pub fn frame(&mut self, colors: &[[u8; 3]]) -> Result<(), String> {
        if self.last == colors {
            return Ok(());
        }
        self.send(colors).map_err(|e| e.to_string())?;
        self.last = colors.to_vec();
        Ok(())
    }

    /// Everything off. Devices without single LEDs get their own "off":
    /// a black frame would leave one-colour models lit.
    pub fn dark(&mut self) -> Result<(), String> {
        if !self.flat() {
            return self.frame(&vec![[0; 3]; self.rows * self.cols]);
        }
        if !self.dark {
            self.dev.show_live(&Lighting { effect: Effect::Off, ..Default::default() }, false).map_err(|e| e.to_string())?;
            self.last.clear();
            (self.dark, self.ready) = (true, true);
        }
        Ok(())
    }

    fn send(&mut self, colors: &[[u8; 3]]) -> crate::proto::Result<()> {
        let c = &self.dev.conn;
        let light = self.dev.state.model.light;
        if self.flat() {
            let l = Lighting { effect: Effect::Static, color: colors[0], ..Default::default() };
            let first = !self.ready || self.dark;
            self.dev.show_live(&l, first)?;
            (self.dark, self.ready) = (false, true);
            return Ok(());
        }
        for (row, line) in colors.chunks(self.cols).enumerate() {
            for (part, leds) in line.chunks(24).enumerate() {
                let start = (part * 24) as u8;
                let stop = start + leds.len() as u8 - 1;
                let mut a = match light {
                    Light::Standard => vec![0xFF, row as u8, start, stop],
                    _ => vec![0, 0, row as u8, start, stop],
                };
                a.extend(leds.iter().flatten());
                match light {
                    Light::Standard => c.post(0x03, 0x0B, &a)?,
                    _ => c.post(0x0F, 0x03, &a)?,
                }
            }
        }
        match light {
            // This protocol shows a frame only when told to.
            Light::Standard => c.post(0x03, 0x0A, &[0x05, 0x00])?,
            _ if !self.ready => {
                c.set(0x0F, 0x02, &[0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0])?;
            }
            _ => {}
        }
        self.ready = true;
        Ok(())
    }

    /// Show the lighting stored on the device again.
    pub fn release(&mut self) {
        if self.ready {
            let _ = self.dev.show_stored();
            self.ready = false;
            self.dark = false;
            self.last.clear();
        }
    }
}

/// LED matrix: from the catalogue, else from what the firmware reported.
fn matrix(d: &Device) -> (usize, usize) {
    let m = d.state.model;
    if !matches!(m.light, Light::Extended | Light::Standard) {
        return (0, 0);
    }
    if m.rows > 0 && m.cols > 0 {
        return (m.rows as usize, m.cols as usize);
    }
    match m.region_leds {
        [] => (0, 0),
        [(r, c)] => (*r as usize, *c as usize),
        many if many.iter().all(|r| r.0 == 1) => (1, many.iter().map(|r| r.1 as usize).sum()),
        _ => (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CATALOG;
    use crate::models::model_for;
    use crate::proto::Conn;
    use crate::sim::SimDevice;

    #[test]
    fn frames_reach_every_lit_model_without_touching_its_memory() {
        for e in CATALOG.iter().filter(|e| e.3 != Light::Dark) {
            let model = model_for(e.0).unwrap();
            let d = Device::new(Conn::sim(SimDevice::new(model)), "sim".into(), model);
            let mut t = RazerTarget::new(d).unwrap();
            let before = t.dev.state.lighting.clone();
            let n = t.points().len();
            t.frame(&vec![[9, 8, 7]; n]).unwrap_or_else(|e| panic!("{}: {e}", model.name));
            t.dark().unwrap_or_else(|e| panic!("{} off: {e}", model.name));
            t.frame(&vec![[1, 2, 3]; n]).unwrap();
            t.dark().unwrap();
            for (class, id, a) in t.dev.conn.sim_log() {
                // Stored writes start with a profile number; live ones with 0.
                let live = match (class, id) {
                    (0x0F, 2..=4) | (3, 0..=3) => a[0] == 0,
                    (3, 0x0A) => a[..] == [5, 0] || model.rows == 0,
                    (3, 0x0B) => a[0] == 0xFF,
                    _ => false,
                };
                assert!(live, "{}: {class:02x} {id:02x} {a:02x?}", model.name);
            }
            t.release();
            if model.light == Light::Extended {
                t.dev.read_for_sync().unwrap();
                assert_eq!(t.dev.state.lighting, before, "{}", model.name);
            }
        }
    }
}

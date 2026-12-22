//! A simulated Razer device that answers the same 90-byte reports as real
//! firmware. It stands in for hardware nobody here owns: the tests run every
//! catalogue entry against it, and demo mode (`Keytier.exe --demo`) shows it
//! in the window. It checks Keytier against the documented protocol, not
//! against the quirks of a particular product.

use std::collections::BTreeMap;

use crate::actions::Action;
use crate::models::{Kind, Light, Model, model_for};

const OK: u8 = 2;
const FAILED: u8 = 3;
const UNSUPPORTED: u8 = 5;

pub struct SimDevice {
    model: &'static Model,
    /// (class, set id, selector bytes) -> stored arguments.
    mem: BTreeMap<(u8, u8, Vec<u8>), Vec<u8>>,
    profiles: Vec<u8>,
    max_profiles: u8,
    active: u8,
    battery: Option<(u8, bool)>,
    /// Lists its lighting regions (0F:80); older firmware does not.
    describes: bool,
    reply: [u8; 91],
    pub log: Vec<(u8, u8, Vec<u8>)>,
    pub kraken: Vec<(u16, Vec<u8>)>,
}

impl SimDevice {
    pub fn new(model: &'static Model) -> SimDevice {
        let onboard = model.tested || model.analog;
        let wireless = model.name.contains("Wireless") || model.name.contains("HyperSpeed") || model.name.contains("Receiver");
        let mut s = SimDevice {
            model,
            mem: BTreeMap::new(),
            profiles: if onboard { vec![1, 2, 3] } else { vec![] },
            max_profiles: if onboard { 5 } else { 0 },
            active: 1,
            battery: wireless.then_some((78, false)),
            describes: model.light == Light::Extended,
            reply: [0; 91],
            log: vec![],
            kraken: vec![],
        };
        let has = |s: &mut SimDevice, c, i, k: Vec<u8>, v: Vec<u8>| {
            s.mem.insert((c, i, k), v);
        };
        has(&mut s, 0, 4, vec![], vec![0, 0]);
        if model.high_speed_polling {
            has(&mut s, 0, 0x40, vec![], vec![0, 8]);
        } else {
            has(&mut s, 0, 5, vec![], vec![1]);
        }
        if model.light == Light::Extended {
            has(&mut s, 0x0F, 0x10, vec![], vec![0]);
        }
        let profs: Vec<u8> = if onboard { vec![0, 1, 2, 3, 4, 5] } else { vec![0, 1] };
        for &p in &profs {
            for (n, (z, _)) in model.zones.iter().enumerate() {
                let rgb = [[0x3d, 0xdc, 0x84], [0x35, 0xa7, 0xff], [0xff, 0x5a, 0x3c]][(p as usize + n) % 3];
                match model.light {
                    Light::Extended => {
                        let fx = if model.kind.has_keys() { 4 } else { 1 };
                        let mut v = vec![p, *z, fx, (fx == 4) as u8, if fx == 4 { 0x28 } else { 0 }, (fx == 1) as u8];
                        if fx == 1 {
                            v.extend(rgb);
                        }
                        has(&mut s, 0x0F, 2, vec![p, *z], v);
                        has(&mut s, 0x0F, 4, vec![p, *z], vec![p, *z, 0xD0]);
                    }
                    Light::Standard | Light::Classic => {
                        has(&mut s, 3, 3, vec![p, *z], vec![p, *z, 0xD0]);
                        if model.light == Light::Classic {
                            has(&mut s, 3, 0, vec![p, *z], vec![p, *z, 1]);
                            has(&mut s, 3, 1, vec![p, *z], [&[p, *z][..], &rgb].concat());
                            has(&mut s, 3, 2, vec![p, *z], vec![p, *z, 0]);
                        }
                    }
                    _ => {}
                }
            }
            if model.kind == Kind::Mouse {
                let max = model.max_dpi.min(3200);
                let mut v = vec![p, 2, 3];
                for (i, d) in [400u16, 800, max].iter().enumerate() {
                    let [h, l] = d.to_be_bytes();
                    v.extend([i as u8 + 1, h, l, h, l, 0, 0]);
                }
                has(&mut s, 4, 6, vec![p], v);
                has(&mut s, 4, 5, vec![p], vec![p, 3, 32, 3, 32, 0, 0]);
                for b in model.buttons {
                    let (f, d) = (b.default)().encode();
                    let mut v = vec![p, b.id, 0, f, d.len() as u8];
                    v.extend(d);
                    v.resize(10, 0);
                    has(&mut s, 2, 0x0C, vec![p, b.id], v);
                }
                if model.tested {
                    for i in [0x14, 0x16, 0x17] {
                        has(&mut s, 2, i, vec![p], vec![p, 0]);
                    }
                }
            }
            if model.kind == Kind::Keyboard {
                for layer in 0..=(model.fn_layer as u8) {
                    for k in model.layout(&BTreeMap::new()).iter().filter(|k| k.remappable) {
                        let a: Action = if layer == 1 { k.fn_default() } else { k.default.clone() };
                        let (f, d) = a.encode();
                        let mut v = vec![p, k.id, layer, f, d.len() as u8];
                        v.extend(d);
                        v.resize(10, 0);
                        has(&mut s, 2, 0x0D, vec![p, k.id, layer], v);
                    }
                }
            }
            if model.analog {
                for k in model.layout(&BTreeMap::new()).iter().filter(|k| k.analog) {
                    has(&mut s, 2, 0x19, vec![p, k.id], vec![k.id, 0x59, 0x92, 0x5f, 0xfa]);
                    has(&mut s, 2, 0x1A, vec![p, k.id], vec![k.id, 0, 0x19, 0x98, 0x19, 0x98]);
                }
                has(&mut s, 2, 0x20, vec![p], vec![p, 0]);
                has(&mut s, 2, 0x21, vec![p], vec![p, 0, 31, 33]);
            }
        }
        if model.pid == 0x0099 {
            has(&mut s, 0x0B, 0x0B, vec![0, 4], vec![0, 4, 1, 1]);
        }
        for (i, name) in [(2u8, "Gaming"), (3, "Work")] {
            if onboard {
                s.name(i, name);
            }
        }
        s
    }

    /// The device this product id stands for.
    pub fn for_pid(pid: u16) -> Option<SimDevice> {
        model_for(pid).map(SimDevice::new)
    }

    pub fn txid(&self) -> u8 {
        self.model.txid
    }

    fn name(&mut self, id: u8, name: &str) {
        let mut d = vec![0u8; 250];
        d[..16].fill(id);
        d[16..16 + name.len()].copy_from_slice(name.as_bytes());
        for (n, c) in d.chunks(64).enumerate() {
            self.mem.insert((5, 8, vec![id, n as u8]), c.to_vec());
        }
    }

    /// Which argument bytes select the stored item.
    fn selector(class: u8, id: u8, a: &[u8]) -> Vec<u8> {
        let n = match (class, id) {
            (0x0F, 2 | 4) | (3, 0..=3) | (2, 0x0C) | (0x0B, 0x0B) => 2,
            (2, 0x0D) => 3,
            (4, 5 | 6) | (2, 0x14 | 0x16 | 0x17 | 0x20 | 0x21) => 1,
            _ => 0,
        };
        a[..n].to_vec()
    }

    pub fn send(&mut self, b: &[u8]) {
        let r = &b[1..];
        let (class, id, size) = (r[6], r[7], (r[5] as usize).min(80));
        let args = r[8..88].to_vec();
        let crc = r[2..88].iter().fold(0u8, |a, x| a ^ x);
        let answer = if crc != r[88] {
            Err(FAILED)
        } else if id & 0x80 != 0 {
            self.get(class, id & 0x7f, &args)
        } else {
            self.log.push((class, id, args[..size].to_vec()));
            self.set(class, id, &args, size)
        };
        self.reply = [0; 91];
        self.reply[1..91].copy_from_slice(&b[1..91]);
        match answer {
            Ok(d) => {
                self.reply[1] = OK;
                self.reply[6] = d.len().min(80) as u8;
                self.reply[9..89].fill(0);
                self.reply[9..9 + d.len().min(80)].copy_from_slice(&d[..d.len().min(80)]);
            }
            Err(e) => self.reply[1] = e,
        }
    }

    pub fn recv(&mut self, b: &mut [u8]) -> usize {
        b[..91].copy_from_slice(&self.reply);
        91
    }

    pub fn kraken(&mut self, addr: u16, data: &[u8]) {
        self.kraken.push((addr, data.to_vec()));
    }

    fn get(&self, class: u8, id: u8, a: &[u8]) -> Result<Vec<u8>, u8> {
        if self.model.light == Light::Kraken {
            return Err(UNSUPPORTED);
        }
        match (class, id) {
            (0, 1) => Ok(vec![1, 4]),
            (0, 2) => {
                let mut v = format!("DEMO{:04X}", self.model.pid).into_bytes();
                v.resize(22, 0);
                Ok(v)
            }
            (5, 1) if !self.profiles.is_empty() => Ok([&[self.profiles.len() as u8][..], &self.profiles].concat()),
            (5, 4) if !self.profiles.is_empty() => Ok(vec![self.active]),
            (5, 0x0A) if self.max_profiles > 0 => Ok(vec![self.max_profiles]),
            (5, 8) => {
                let off = (a[1] as usize) << 8 | a[2] as usize;
                let c = self.mem.get(&(5, 8, vec![a[0], (off / 64) as u8])).ok_or(FAILED)?;
                Ok([&a[..5], c].concat())
            }
            (6, 0x0E) if self.max_profiles > 0 => Ok(vec![0, 0, 0, 1, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0]),
            (7, 0) => self.battery.map(|b| vec![0, (b.0 as u32 * 255 / 100) as u8]).ok_or(UNSUPPORTED),
            (7, 4) => self.battery.map(|b| vec![0, b.1 as u8]).ok_or(UNSUPPORTED),
            (7, 3) if self.battery.is_some() => Ok(self.mem.get(&(7, 3, vec![])).cloned().unwrap_or(vec![1, 44])),
            (0x0F, 0) if self.describes => {
                let m = self.model;
                Ok(m.zones.iter().enumerate().flat_map(|(i, z)| {
                    let (r, c) = m.region_leds.get(i).copied().unwrap_or(if m.zones.len() == 1 { (m.rows, m.cols) } else { (1, 1) });
                    [z.0, 0x19, 3, r, c]
                }).collect())
            }
            (0x0F, 1) if self.describes => {
                let mut v = vec![a[0]];
                v.extend((0..=8).filter(|c| *c == 8 || self.model.offers(*c)));
                Ok(v)
            }
            // Key list: [profile, layer, entries of 8].
            (2, 0x0F) => {
                let mut v = vec![a[0], a[1]];
                for ((c, i, k), d) in &self.mem {
                    if (*c, *i) == (2, 0x0D) && k[0] == a[0] && k[2] == a[1] && k[1] >= a[2] && v.len() + 8 <= 80 {
                        v.push(k[1]);
                        v.extend(&d[3..10]);
                    }
                }
                if self.model.kind == Kind::Keyboard { Ok(v) } else { Err(UNSUPPORTED) }
            }
            (2, 0x19 | 0x1A) if self.model.analog => {
                let step = if id == 0x19 { 5 } else { 6 };
                let mut v = a[..2].to_vec();
                for e in a[2..].chunks_exact(step).take_while(|e| e[0] != 0) {
                    v.extend(self.mem.get(&(2, id, vec![a[1], e[0]])).ok_or(FAILED)?);
                }
                Ok(v)
            }
            _ => {
                let known = self.mem.keys().any(|k| k.0 == class && k.1 == id);
                let v = self.mem.get(&(class, id, Self::selector(class, id, a)));
                v.cloned().ok_or(if known { FAILED } else { UNSUPPORTED })
            }
        }
    }

    fn set(&mut self, class: u8, id: u8, a: &[u8], size: usize) -> Result<Vec<u8>, u8> {
        let m = self.model;
        match (class, id) {
            _ if m.light == Light::Kraken => return Err(UNSUPPORTED),
            (5, 2) if self.max_profiles > 0 => self.profiles.push(a[0]),
            (5, 3) if self.max_profiles > 0 => self.profiles.retain(|p| *p != a[0]),
            (5, 4) if self.profiles.contains(&a[0]) => self.active = a[0],
            (5, 8) => {
                let off = (a[1] as usize) << 8 | a[2] as usize;
                self.mem.insert((5, 8, vec![a[0], (off / 64) as u8]), a[5..size].to_vec());
            }
            (7, 3) if self.battery.is_some() => {
                self.mem.insert((7, 3, vec![]), a[..2].to_vec());
            }
            // Whole-device effect, and per-LED frames: write only.
            (3, 0x0A..=0x0C) if m.light == Light::Standard => {}
            (0x0F, 3) if m.light == Light::Extended => {}
            (0x0F, 2) if m.light == Light::Extended && a[2] != 8 && !m.offers(a[2]) => return Err(UNSUPPORTED),
            (0x0F, 2) if m.light == Light::Extended && (a[2] == 8 || a[1] == 0) => {
                self.mem.insert((0x0F, 2, a[..2].to_vec()), a[..size].to_vec());
            }
            (2, 0x19 | 0x1A) if m.analog => {
                let step = if id == 0x19 { 5 } else { 6 };
                for e in a[2..size].chunks_exact(step) {
                    let v = self.mem.get_mut(&(2, id, vec![a[1], e[0]])).ok_or(FAILED)?;
                    *v = e.to_vec();
                }
            }
            (0x0B, 3) if m.pid == 0x0099 => {}
            _ => {
                let key = (class, id, Self::selector(class, id, a));
                if !self.mem.contains_key(&key) {
                    return Err(if self.mem.keys().any(|k| k.0 == class && k.1 == id) { FAILED } else { UNSUPPORTED });
                }
                self.mem.insert(key, a[..size].to_vec());
            }
        }
        Ok(a[..size].to_vec())
    }
}

/// What demo mode puts on the desk.
pub const DEMO_PIDS: &[u16] = &[0x0099, 0x02A6, 0x00C1, 0x02A7, 0x0C04, 0x0F1D, 0x0F1F, 0x0527];

//! Finds Razer devices on USB and the interface that takes their commands.
//!
//! Verified models are opened directly. For every other Razer product id each
//! HID collection is asked for its firmware version, a read-only command that
//! the wrong collections reject at once, and the one that answers is used.
//! That also covers products newer than the catalogue.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi};

use crate::device::Device;
use crate::models::{Kind, Light, Model, model_for, unknown_model};
use crate::proto::{Conn, RAZER_VID};

pub struct Found {
    pub key: String,
    pub model: &'static Model,
    path: CString,
    txid: u8,
}

/// Interface number, usage page, usage.
type Collection = (i32, u16, u16);

fn collection(i: &DeviceInfo) -> Collection {
    (i.interface_number(), i.usage_page(), i.usage())
}

#[derive(Default)]
pub struct Finder {
    resolved: BTreeMap<u16, (Collection, &'static Model, u8)>,
    /// Product ids that didn't answer: (next try, tries, name).
    silent: BTreeMap<u16, (Instant, u32, Option<&'static str>)>,
}

impl Finder {
    pub fn scan(&mut self, api: &HidApi) -> Vec<Found> {
        let mut by_pid: BTreeMap<u16, Vec<&DeviceInfo>> = BTreeMap::new();
        for i in api.device_list().filter(|i| i.vendor_id() == RAZER_VID) {
            by_pid.entry(i.product_id()).or_default().push(i);
        }
        self.silent.retain(|pid, _| by_pid.contains_key(pid));
        let mut out = vec![];
        for (pid, infos) in by_pid {
            if !self.resolved.contains_key(&pid) {
                if self.silent.get(&pid).is_some_and(|s| Instant::now() < s.0) {
                    continue;
                }
                match resolve(api, pid, &infos) {
                    Some(r) => {
                        self.silent.remove(&pid);
                        self.resolved.insert(pid, r);
                    }
                    None => {
                        let tries = self.silent.get(&pid).map_or(0, |s| s.1) + 1;
                        let wait = Duration::from_secs((3 << tries.min(5)) as u64);
                        self.silent.insert(pid, (Instant::now() + wait, tries, model_for(pid).map(|m| m.name)));
                        continue;
                    }
                }
            }
            let (col, model, txid) = self.resolved[&pid];
            for i in infos.iter().filter(|i| collection(i) == col) {
                let key = format!("{pid:04x}:{}", i.path().to_string_lossy());
                out.push(Found { key, model, path: i.path().to_owned(), txid });
            }
        }
        out
    }

    /// Known models that are plugged in but don't answer.
    pub fn silent(&self) -> Vec<String> {
        self.silent.values().filter(|s| s.1 >= 2).filter_map(|s| s.2.map(str::to_string)).collect()
    }
}

impl Found {
    pub fn open(&self, api: &HidApi) -> Result<Device, String> {
        let h = api.open_path(&self.path).map_err(|e| e.to_string())?;
        Ok(Device::new(Conn::with_txid(h, self.txid), self.key.clone(), self.model))
    }
}

fn resolve(api: &HidApi, pid: u16, infos: &[&DeviceInfo]) -> Option<(Collection, &'static Model, u8)> {
    let model = model_for(pid).unwrap_or_else(|| {
        let first = |usage| infos.iter().any(|i| i.interface_number() <= 0 && (i.usage_page(), i.usage()) == (1, usage));
        let kind = if first(2) { Kind::Mouse } else if first(6) { Kind::Keyboard } else { Kind::Accessory };
        let name = infos.iter().filter_map(|i| i.product_string()).find(|n| !n.trim().is_empty()).unwrap_or("");
        unknown_model(pid, name, kind)
    });
    let on = |iface: u8| infos.iter().find(|i| i.interface_number() == iface as i32);
    // Nothing to ask: verified models, and Kraken headsets (write-only).
    if model.tested || model.light == Light::Kraken {
        return on(model.iface).map(|i| (collection(i), model, model.txid));
    }
    let mut order: Vec<&&DeviceInfo> = infos.iter().collect();
    order.sort_by_key(|i| {
        let n = i.interface_number();
        (n != model.iface as i32, [3, 2, 0, 1].iter().position(|x| *x == n).unwrap_or(9))
    });
    let mut txids = vec![model.txid];
    txids.extend([0x1f, 0x3f, 0xff].into_iter().filter(|t| *t != model.txid));
    for i in order {
        let Ok(h) = api.open_path(i.path()) else { continue };
        let mut c = Conn::new(h);
        if c.probe(&txids).is_some() {
            return Some((collection(i), model, c.txid()));
        }
    }
    None
}

//! Client for a running OpenRGB SDK server. Through it Keytier reaches what
//! OpenRGB supports: graphics cards, memory, fans, motherboards, and
//! peripherals of most brands.
//!
//! Speaks protocol version 1, which every server since 2020 accepts.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

const CONTROLLER_COUNT: u32 = 0;
const CONTROLLER_DATA: u32 = 1;
const PROTOCOL_VERSION: u32 = 40;
const SET_CLIENT_NAME: u32 = 50;
const UPDATE_LEDS: u32 = 1050;
const SET_CUSTOM_MODE: u32 = 1100;
const VERSION: u32 = 1;
/// Largest reply worth reading; a controller description is a few KB.
const MAX_PACKET: u32 = 4 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Controller {
    pub index: u32,
    pub kind: i32,
    pub name: String,
    pub vendor: String,
    /// Position of every LED, 0..1.
    pub points: Vec<(f32, f32)>,
}

pub struct Client {
    s: TcpStream,
}

impl Client {
    pub fn connect(addr: &str) -> Result<Client, String> {
        let a = addr.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("bad address")?;
        let s = TcpStream::connect_timeout(&a, Duration::from_millis(400)).map_err(|e| e.to_string())?;
        s.set_read_timeout(Some(Duration::from_millis(1500))).map_err(|e| e.to_string())?;
        s.set_write_timeout(Some(Duration::from_millis(1500))).map_err(|e| e.to_string())?;
        let _ = s.set_nodelay(true);
        let mut c = Client { s };
        c.send(0, PROTOCOL_VERSION, &VERSION.to_le_bytes())?;
        c.reply(PROTOCOL_VERSION)?;
        c.send(0, SET_CLIENT_NAME, b"Keytier\0")?;
        Ok(c)
    }

    fn send(&mut self, dev: u32, id: u32, data: &[u8]) -> Result<(), String> {
        let mut p = Vec::with_capacity(16 + data.len());
        p.extend(b"ORGB");
        p.extend(dev.to_le_bytes());
        p.extend(id.to_le_bytes());
        p.extend((data.len() as u32).to_le_bytes());
        p.extend(data);
        self.s.write_all(&p).map_err(|e| e.to_string())
    }

    /// Wait for a reply, skipping notifications such as "device list changed".
    fn reply(&mut self, want: u32) -> Result<Vec<u8>, String> {
        for _ in 0..32 {
            let mut h = [0u8; 16];
            self.s.read_exact(&mut h).map_err(|e| e.to_string())?;
            let at = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
            if &h[..4] != b"ORGB" || at(12) > MAX_PACKET {
                return Err("not an OpenRGB server".into());
            }
            let mut d = vec![0u8; at(12) as usize];
            self.s.read_exact(&mut d).map_err(|e| e.to_string())?;
            if at(8) == want {
                return Ok(d);
            }
        }
        Err("no answer from OpenRGB".into())
    }

    pub fn controllers(&mut self) -> Result<Vec<Controller>, String> {
        self.send(0, CONTROLLER_COUNT, &[])?;
        let d = self.reply(CONTROLLER_COUNT)?;
        let n = Reader(&d).u32().ok_or("short reply")?.min(256);
        let mut out = vec![];
        for i in 0..n {
            self.send(i, CONTROLLER_DATA, &VERSION.to_le_bytes())?;
            let d = self.reply(CONTROLLER_DATA)?;
            out.extend(parse(i, &d));
        }
        Ok(out)
    }

    /// Switch a controller to per-LED colours sent by software.
    pub fn take(&mut self, index: u32) -> Result<(), String> {
        self.send(index, SET_CUSTOM_MODE, &[])
    }

    pub fn update(&mut self, index: u32, colors: &[[u8; 3]]) -> Result<(), String> {
        let mut d = Vec::with_capacity(6 + colors.len() * 4);
        d.extend((6 + colors.len() as u32 * 4).to_le_bytes());
        d.extend((colors.len() as u16).to_le_bytes());
        for c in colors {
            d.extend([c[0], c[1], c[2], 0]);
        }
        self.send(index, UPDATE_LEDS, &d)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn text(&mut self) -> Option<String> {
        let n = self.u16()? as usize;
        Some(String::from_utf8_lossy(self.take(n)?).trim_end_matches('\0').trim().to_string())
    }
}

fn parse(index: u32, d: &[u8]) -> Option<Controller> {
    let mut r = Reader(d);
    r.u32()?; // size
    let kind = r.u32()? as i32;
    let name = r.text()?;
    let vendor = r.text()?;
    for _ in 0..4 {
        r.text()?; // description, version, serial, location
    }
    let modes = r.u16()?;
    r.u32()?;
    for _ in 0..modes {
        r.text()?;
        r.take(9 * 4)?; // value, flags, speed and colour limits, current values
        let colors = r.u16()? as usize;
        r.take(colors * 4)?;
    }
    let zones = r.u16()?;
    let mut points = vec![];
    for z in 0..zones {
        r.text()?;
        r.take(3 * 4)?; // type, min, max
        let count = (r.u32()? as usize).min(8192);
        let matrix = r.u16()? as usize;
        let map = r.take(matrix)?;
        // A zone is a row of LEDs unless it has a matrix map.
        let row = (z as f32 + 0.5) / zones as f32;
        let mut zone: Vec<(f32, f32)> = (0..count).map(|i| (if count > 1 { i as f32 / (count - 1) as f32 } else { 0.5 }, row)).collect();
        if matrix >= 8 {
            let mut m = Reader(map);
            let (h, w) = (m.u32()? as usize, m.u32()? as usize);
            for i in 0..h.saturating_mul(w).min(map.len() / 4) {
                let Some(led) = m.u32() else { break };
                if let Some(p) = zone.get_mut(led as usize) {
                    *p = ((i % w) as f32 / (w.max(2) - 1) as f32, (i / w) as f32 / (h.max(2) - 1) as f32);
                }
            }
        }
        points.extend(zone);
    }
    let leds = r.u16()? as usize;
    points.resize(leds, (0.5, 0.5));
    Some(Controller { index, kind, name, vendor, points })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn text(v: &mut Vec<u8>, s: &str) {
        v.extend((s.len() as u16 + 1).to_le_bytes());
        v.extend(s.as_bytes());
        v.push(0);
    }

    /// A 2x2 matrix zone plus a 3-LED strip, as the server sends it.
    fn sample() -> Vec<u8> {
        let mut v = vec![0u8; 4];
        v.extend(1u32.to_le_bytes());
        for s in ["Test RAM", "ACME", "d", "1.0", "", "I2C"] {
            text(&mut v, s);
        }
        v.extend(1u16.to_le_bytes());
        v.extend(0u32.to_le_bytes());
        text(&mut v, "Direct");
        v.extend([0u8; 36]);
        v.extend(1u16.to_le_bytes());
        v.extend([1, 2, 3, 0]);
        v.extend(2u16.to_le_bytes());
        text(&mut v, "Grid");
        for n in [2u32, 4, 4, 4] {
            v.extend(n.to_le_bytes());
        }
        v.extend(24u16.to_le_bytes());
        for n in [2u32, 2, 0, 1, 2, u32::MAX] {
            v.extend(n.to_le_bytes());
        }
        text(&mut v, "Strip");
        for n in [1u32, 3, 3, 3] {
            v.extend(n.to_le_bytes());
        }
        v.extend(0u16.to_le_bytes());
        v.extend(7u16.to_le_bytes());
        v
    }

    #[test]
    fn parses_a_controller() {
        let c = parse(4, &sample()).unwrap();
        assert_eq!((c.index, c.kind, c.name.as_str(), c.vendor.as_str()), (4, 1, "Test RAM", "ACME"));
        assert_eq!(c.points.len(), 7);
        assert_eq!(&c.points[..3], &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]);
        assert_eq!(c.points[5], (0.5, 0.75));
    }

    #[test]
    fn truncated_data_is_refused() {
        let s = sample();
        for n in 0..s.len() {
            assert!(parse(0, &s[..n]).is_none(), "{n}");
        }
    }

    #[test]
    fn talks_to_a_server() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let server = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut log = vec![];
            loop {
                let mut h = [0u8; 16];
                if s.read_exact(&mut h).is_err() {
                    return log;
                }
                let at = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
                let (dev, id) = (at(4), at(8));
                let mut d = vec![0u8; at(12) as usize];
                s.read_exact(&mut d).unwrap();
                let mut answer = |id: u32, d: &[u8]| {
                    let mut p = b"ORGB\0\0\0\0".to_vec();
                    p.extend(id.to_le_bytes());
                    p.extend((d.len() as u32).to_le_bytes());
                    p.extend(d);
                    s.write_all(&p).unwrap();
                };
                match id {
                    PROTOCOL_VERSION => answer(id, &5u32.to_le_bytes()),
                    CONTROLLER_COUNT => {
                        answer(100, &[]); // unrelated notification first
                        answer(id, &1u32.to_le_bytes());
                    }
                    CONTROLLER_DATA => answer(id, &sample()),
                    _ => log.push((dev, id, d)),
                }
            }
        });
        let mut c = Client::connect(&addr).unwrap();
        let list = c.controllers().unwrap();
        assert_eq!(list.len(), 1);
        c.take(0).unwrap();
        c.update(0, &[[1, 2, 3], [4, 5, 6]]).unwrap();
        drop(c);
        let log = server.join().unwrap();
        assert_eq!(log[0], (0, SET_CLIENT_NAME, b"Keytier\0".to_vec()));
        assert_eq!(log[1].1, SET_CUSTOM_MODE);
        assert_eq!(log[2], (0, UPDATE_LEDS, vec![14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 4, 5, 6, 0]));
    }
}

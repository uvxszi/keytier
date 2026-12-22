//! HID LampArray (HID usage page 0x59), the open standard behind Windows
//! Dynamic Lighting. Any keyboard, mouse or strip that implements it works
//! here, whatever the brand.

use hidapi::HidDevice;

pub const USAGE_PAGE: u16 = 0x59;

/// Report ids are up to each device; they are read from its descriptor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reports {
    attributes: u8,
    lamp_request: u8,
    lamp_response: u8,
    multi_update: u8,
    control: u8,
}

/// Walk a HID report descriptor and note the report id used inside each
/// LampArray collection.
pub fn parse_descriptor(d: &[u8]) -> Option<Reports> {
    let mut r = Reports::default();
    let (mut page, mut id, mut usage) = (0u32, 0u8, None);
    let mut open: Vec<u32> = vec![];
    let mut i = 0;
    while i < d.len() {
        let head = d[i];
        if head == 0xFE {
            i += 3 + *d.get(i + 1)? as usize; // long item
            continue;
        }
        let n = [0, 1, 2, 4][(head & 3) as usize];
        let v = d.get(i + 1..i + 1 + n)?.iter().rev().fold(0u32, |a, b| a << 8 | *b as u32);
        i += 1 + n;
        match head & 0xFC {
            0x04 => page = v,
            0x84 => id = v as u8,
            0x08 => usage = usage.or(Some(if n == 4 { v } else { page << 16 | v })),
            0xA0 => open.push(usage.take().unwrap_or(0)),
            0xC0 => {
                open.pop();
                usage = None;
            }
            0x80 | 0x90 | 0xB0 => {
                usage = None;
                for u in &open {
                    match u {
                        0x59_0002 => r.attributes = id,
                        0x59_0020 => r.lamp_request = id,
                        0x59_0022 => r.lamp_response = id,
                        0x59_0050 => r.multi_update = id,
                        0x59_0070 => r.control = id,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    (r.attributes != 0 && r.lamp_request != 0 && r.lamp_response != 0 && r.multi_update != 0 && r.control != 0).then_some(r)
}

pub struct LampArray {
    dev: HidDevice,
    r: Reports,
    pub kind: u32,
    pub points: Vec<(f32, f32)>,
    taken: bool,
}

impl LampArray {
    /// Reads the layout only; the device keeps its own lighting until the
    /// first `frame`.
    pub fn open(dev: HidDevice) -> Result<LampArray, String> {
        let mut d = [0u8; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        let n = dev.get_report_descriptor(&mut d).map_err(|e| e.to_string())?;
        let r = parse_descriptor(&d[..n]).ok_or("not a complete LampArray")?;
        let get = |id: u8| -> Result<Vec<u8>, String> {
            let mut b = [0u8; 65];
            b[0] = id;
            let n = dev.get_feature_report(&mut b).map_err(|e| e.to_string())?;
            Ok(b[1..n.max(1)].to_vec())
        };
        let u32_at = |b: &[u8], i: usize| b.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        let a = get(r.attributes)?;
        let count = a.get(..2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or("short reply")?.min(2048);
        let (w, h, kind) = (u32_at(&a, 2).unwrap_or(1), u32_at(&a, 6).unwrap_or(1), u32_at(&a, 14).unwrap_or(0));
        let mut points = vec![(0.5, 0.5); count as usize];
        dev.send_feature_report(&[r.lamp_request, 0, 0]).map_err(|e| e.to_string())?;
        for _ in 0..count {
            // The device moves on to the next lamp by itself.
            let l = get(r.lamp_response)?;
            let (Some(id), Some(x), Some(y)) = (l.get(..2), u32_at(&l, 2), u32_at(&l, 6)) else { break };
            if let Some(p) = points.get_mut(u16::from_le_bytes([id[0], id[1]]) as usize) {
                *p = ((x as f32 / w.max(1) as f32).min(1.0), (y as f32 / h.max(1) as f32).min(1.0));
            }
        }
        Ok(LampArray { dev, r, kind, points, taken: false })
    }

    fn control(&mut self, autonomous: bool) -> Result<(), String> {
        self.dev.send_feature_report(&[self.r.control, autonomous as u8]).map_err(|e| e.to_string())
    }

    pub fn frame(&mut self, colors: &[[u8; 3]]) -> Result<(), String> {
        if !self.taken {
            self.control(false)?;
            self.taken = true;
        }
        for p in packets(self.r.multi_update, colors) {
            self.dev.send_feature_report(&p).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Back to the device's own lighting.
    pub fn release(&mut self) {
        if self.taken {
            let _ = self.control(true);
            self.taken = false;
        }
    }
}

/// Multi-update reports: 8 lamps each, the last one marked "show now".
fn packets(id: u8, colors: &[[u8; 3]]) -> Vec<[u8; 51]> {
    let n = colors.len().div_ceil(8);
    colors
        .chunks(8)
        .enumerate()
        .map(|(c, chunk)| {
            let mut p = [0u8; 51];
            p[0] = id;
            p[1] = chunk.len() as u8;
            p[2] = (c + 1 == n) as u8;
            for (i, rgb) in chunk.iter().enumerate() {
                p[3 + i * 2..5 + i * 2].copy_from_slice(&((c * 8 + i) as u16).to_le_bytes());
                p[19 + i * 4..22 + i * 4].copy_from_slice(rgb);
                // Lamps of a fixed colour only listen to the intensity.
                p[22 + i * 4] = if *rgb == [0; 3] { 0 } else { 0xFF };
            }
            p
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_report_ids() {
        // LampArray application with one logical collection per report.
        let mut d = vec![0x05, 0x59, 0x09, 0x01, 0xA1, 0x01];
        for (id, usage) in [(11u8, 0x02u8), (12, 0x20), (13, 0x22), (14, 0x50), (15, 0x60), (16, 0x70)] {
            d.extend([0x85, id, 0x09, usage, 0xA1, 0x02, 0x09, 0x03, 0x75, 0x10, 0x95, 0x01, 0xB1, 0x03, 0xC0]);
        }
        d.push(0xC0);
        let r = parse_descriptor(&d).unwrap();
        assert_eq!(r, Reports { attributes: 11, lamp_request: 12, lamp_response: 13, multi_update: 14, control: 16 });
        assert!(parse_descriptor(&d[..40]).is_none());
        assert!(parse_descriptor(&[0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0xC0]).is_none());
    }

    #[test]
    fn packs_eight_lamps_per_report() {
        let p = packets(14, &[[1, 2, 3]; 10]);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0][1], p[0][2], p[1][1], p[1][2]), (8, 0, 2, 1));
        assert_eq!(&p[1][3..7], &[8, 0, 9, 0]);
        assert_eq!(&p[1][19..23], &[1, 2, 3, 255]);
        assert_eq!(&packets(14, &[[0; 3]])[0][19..23], &[0; 4]);
    }
}

//! Read-only check of the attached Razer devices: `cargo run --example probe`.
//! Reads each one twice, once as the model it is and once as if its product
//! id were unknown, and compares. Never writes a setting.
use keytier::device::{Device, Scope, backup_text, diff_ops};
use keytier::finder::Finder;
use keytier::models::{Kind, unknown_model};
use keytier::proto::Conn;
use keytier::sync::fusion::{self, Fusion};
use keytier::sync::lamparray::{self, LampArray};

fn main() {
    let api = hidapi::HidApi::new().expect("HID");
    println!("other RGB hardware:");
    for i in api.device_list() {
        if i.usage_page() == lamparray::USAGE_PAGE {
            let l = api.open_path(i.path()).map_err(|e| e.to_string()).and_then(LampArray::open);
            match l {
                Ok(l) => println!("  LampArray {:?}: kind {}, {} lamps, first {:.2?} last {:.2?}", i.product_string(), l.kind, l.points.len(), l.points.first(), l.points.last()),
                Err(e) => println!("  LampArray {:?}: {e}", i.product_string()),
            }
        }
        if fusion::is_fusion(i.vendor_id(), i.product_id()) {
            println!("  Gigabyte {:04x}:{:04x} page {:x} usage {:x}", i.vendor_id(), i.product_id(), i.usage_page(), i.usage());
            if (i.usage_page(), i.usage()) == fusion::USAGE {
                let f = api.open_path(i.path()).map_err(|e| e.to_string()).and_then(|d| Fusion::open(d, i.product_id()));
                println!("  -> {:?}", f.map(|f| f.name));
            }
        }
    }
    let mut finder = Finder::default();
    let t = std::time::Instant::now();
    let found = finder.scan(&api);
    println!("scan took {:?}, not answering: {:?}", t.elapsed(), finder.silent());
    for f in found {
        let mut d = f.open(&api).expect("open");
        let t = std::time::Instant::now();
        if let Err(e) = d.read_all() {
            println!("{}: {e}", f.model.name);
            continue;
        }
        let s = &d.state;
        println!("\n{} (tested: {}), read in {:?}", s.model.name, s.model.tested, t.elapsed());
        println!("  zones {:?} leds {:?} effects {:?}", s.model.zones, s.model.region_leds, s.model.effects);
        println!("  polling {:?} dpi {:?} battery {:?} profiles {}", s.polling, s.dpi_stages, s.battery, s.profiles.len());
        println!("  buttons {} keys {} fn {} analog {}", s.buttons.len(), s.keys.len(), s.fn_keys.len(), s.analog.len());
        println!("  driven by software: {} (mode {:?}, lighting {:?})", s.held_by_software(), s.device_mode, s.software_lighting);

        // The same hardware behind the auto-detection path.
        let kind = if s.model.kind == Kind::Mouse { Kind::Mouse } else { Kind::Keyboard };
        let (pid, path) = (s.model.pid, s.path().to_string());
        for i in api.device_list().filter(|i| i.product_id() == pid) {
            let Ok(h) = api.open_path(i.path()) else { continue };
            let mut c = Conn::new(h);
            if c.probe(&[0x3f, 0x1f, 0xff]).is_none() {
                continue;
            }
            println!("  auto-detect: interface {} txid {:02x}, same as expected: {}", i.interface_number(), c.txid(), i.path().to_string_lossy() == path);
            let mut u = Device::new(c, "u".into(), unknown_model(pid, "test", kind));
            u.read_all().expect("read as unknown");
            let v = &u.state;
            println!("  auto-detect: zones {:?} leds {:?} effects {:?}", v.model.zones, v.model.region_leds, v.model.effects);
            println!("  auto-detect: buttons {} keys {} polling {:?} dpi {:?} profiles {}", v.buttons.len(), v.keys.len(), v.polling, v.dpi_stages, v.profiles.len());
            println!("  auto-detect: lighting equal {}, keys equal {}", v.lighting == s.lighting, v.keys == s.keys);
        }
        let mut again = f.open(&api).unwrap();
        again.read_all().unwrap();
        println!("  second read identical: {} ({} backup lines)", diff_ops(&d.state, &again.state, Scope::ALL).is_empty(), backup_text(&d.state).lines().count());
    }
}

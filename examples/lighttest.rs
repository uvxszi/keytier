//! Hardware test for light sync and Off on the connected (tested) devices.
//! Watch them: a rainbow, solid red, then dark. The stored lighting is back
//! afterwards. Other brands and the motherboard are left alone.
//! Run with `cargo run --release --example lighttest`, with Synapse closed.

use std::thread::sleep;
use std::time::{Duration, Instant};

use keytier::device::{Device, Effect, Lighting, Op, Scope, diff_ops, inverse};
use keytier::finder::Finder;
use keytier::sync::effects::SyncEffect;
use keytier::sync::{Role, Source, Sync, SyncConfig};

fn check(all: &mut bool, name: &str, ok: bool) {
    println!("  [{}] {name}", if ok { "PASS" } else { "FAIL" });
    *all &= ok;
}

/// Effect code each zone shows right now (8 = drawn live).
fn live(d: &Device) -> Vec<Option<u8>> {
    d.state.model.zones.iter().map(|(z, _)| d.conn.get(0x0F, 0x02, 0x50, &[0, *z]).ok().and_then(|a| a.get(2).copied())).collect()
}

fn main() {
    let scratch = std::env::temp_dir().join(format!("Keytier-lighttest-{}", std::process::id()));
    keytier::config::use_dir(scratch.clone());
    let api = hidapi::HidApi::new().expect("hidapi");
    let mut devices: Vec<Device> =
        Finder::default().scan(&api).iter().filter(|f| f.model.tested).map(|f| f.open(&api).expect("open")).collect();
    let mut ok = true;
    for d in &mut devices {
        d.read_all().expect("read");
        assert!(!d.state.held_by_software(), "close Synapse first");
    }
    let before: Vec<_> = devices.iter().map(|d| (d.state.clone(), live(d))).collect();

    println!("Light sync");
    let sync = Sync::start(Role::Window);
    let mut cfg = SyncConfig { enabled: true, effect: SyncEffect::Wave, openrgb: String::new(), ..Default::default() };
    let show = |cfg: &SyncConfig, secs: u64| {
        sync.set(cfg.clone());
        sleep(Duration::from_secs(secs));
    };
    show(&cfg, 6);
    let targets = sync.targets();
    for d in &devices {
        let t = targets.iter().find(|t| t.name == d.state.model.name);
        check(&mut ok, &format!("{}: driven, {:?} lights", d.state.model.name, t.map(|t| t.leds)), t.is_some_and(|t| t.on && t.paused.is_none()));
        check(&mut ok, "  shows live frames", live(d).contains(&Some(8)));
    }
    check(&mut ok, "other brands left alone", targets.iter().all(|t| t.source == Source::Razer || !t.on));
    (cfg.effect, cfg.colors[0]) = (SyncEffect::Solid, [255, 0, 0]);
    show(&cfg, 2);
    cfg.effect = SyncEffect::Off;
    show(&cfg, 3);
    check(&mut ok, "Off reaches every device", sync.targets().iter().filter(|t| t.source == Source::Razer).all(|t| t.on && t.off));
    cfg.enabled = false;
    show(&cfg, 2);
    drop(sync);
    for (d, (state, shown)) in devices.iter_mut().zip(&before) {
        check(&mut ok, &format!("{}: stored lighting shows again", state.model.name), live(d) == *shown);
        d.read_all().expect("read");
        check(&mut ok, "  nothing stored was changed", diff_ops(&d.state, state, Scope::ALL).is_empty());
    }

    for (d, (state, _)) in devices.iter_mut().zip(&before) {
        println!("Stored effects: {}", state.model.name);
        let zones: Vec<u8> = state.model.zones.iter().map(|z| z.0).collect();
        // Off as the device knows it, then the way devices without it store it.
        for (name, l) in [
            ("Off", Lighting { effect: Effect::Off, ..Default::default() }),
            ("Off as black at brightness 0", Lighting { color: [0; 3], brightness: 0, ..Default::default() }),
        ] {
            let op = Op::SetLighting { zones: zones.clone(), lighting: l };
            let undo = inverse(&op, &d.state);
            let r = d.apply(&op);
            check(&mut ok, name, r.is_ok() && d.state.lighting.values().all(|l| l.effect == Effect::Off));
            sleep(Duration::from_millis(1500));
            for o in &undo {
                let _ = d.apply(o);
            }
        }
        for code in 1..=7u8 {
            if !state.model.offers(code) {
                continue;
            }
            let effect = Effect::from_code(code);
            let speed = if effect == Effect::Wave { 0x28 } else { 2 };
            let op = Op::SetLighting { zones: zones.clone(), lighting: Lighting { effect, color: [0, 120, 255], direction: 1, speed, brightness: 200 } };
            let undo = inverse(&op, &d.state);
            let r = d.apply(&op);
            check(&mut ok, effect.label(), r.is_ok() && d.state.lighting.values().all(|l| l.effect == effect && l.brightness == 200));
            sleep(Duration::from_millis(700));
            for o in &undo {
                let _ = d.apply(o);
            }
        }
        let t = Instant::now();
        d.read_all().expect("read");
        check(&mut ok, &format!("everything as before (read in {:?})", t.elapsed()), diff_ops(&d.state, state, Scope::ALL).is_empty());
    }
    let _ = std::fs::remove_dir_all(scratch);
    println!("{}", if ok { "ALL PASS" } else { "SOME CHECKS FAILED" });
}

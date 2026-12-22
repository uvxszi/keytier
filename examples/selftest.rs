//! Hardware self-test: exercises every write path against the connected
//! devices and restores the original values afterwards.
//! Run with `cargo run --example selftest`.

use keytier::actions::Action;
use keytier::device::{Device, Effect, Op, Scope, SnapTap, backup_text, diff_ops, factory_state, inverse, parse_backup};
use keytier::models::{Kind, model_for};
use keytier::proto::{CONTROL_INTERFACE, Conn, RAZER_VID};

fn check(name: &str, ok: bool) -> bool {
    println!("  [{}] {name}", if ok { "PASS" } else { "FAIL" });
    ok
}

fn main() {
    let api = hidapi::HidApi::new().expect("hidapi");
    let mut failures = 0;
    for info in api.device_list() {
        if info.vendor_id() != RAZER_VID || info.interface_number() != CONTROL_INTERFACE {
            continue;
        }
        let Some(model) = model_for(info.product_id()).filter(|m| m.tested) else { continue };
        let dev = info.open_device(&api).expect("open");
        let mut d = Device::new(Conn::new(dev), "test".into(), model);
        let t = std::time::Instant::now();
        d.read_all().expect("read_all");
        let s = d.state.clone();
        println!(
            "{} fw {} serial {} — full read in {:?}\n  profiles {:?} active {} polling {:?}",
            model.name,
            s.firmware,
            s.serial,
            t.elapsed(),
            s.profiles.iter().map(|p| (p.id, s.profile_name(p.id))).collect::<Vec<_>>(),
            s.active_profile,
            s.polling
        );
        for (z, l) in &s.lighting {
            println!("  zone {z}: {:?} color {:?} brightness {}", l.effect, l.color, l.brightness);
        }
        let mut ok = true;
        match model.kind {
            Kind::Mouse => {
                println!("  dpi {:?} active {}", s.dpi_stages, s.dpi_active + 1);
                for (b, a) in &s.buttons {
                    println!("  button 0x{b:02x}: {}", a.label());
                }
                println!("  scroll free {:?} smart {:?} accel {:?}", s.scroll_free_spin, s.smart_reel, s.scroll_accel);

                // DPI
                let mut st = s.dpi_stages.clone();
                st[0].0 += 50;
                d.apply(&Op::SetDpi { stages: st.clone(), active: s.dpi_active }).unwrap();
                ok &= check("DPI stage 1 +50", d.state.dpi_stages == st);
                d.apply(&Op::SetDpi { stages: s.dpi_stages.clone(), active: s.dpi_active }).unwrap();
                ok &= check("DPI restored", d.state.dpi_stages == s.dpi_stages && d.state.dpi_active == s.dpi_active);
                let mut st = s.dpi_stages.clone();
                st[0] = (st[0].0 + 100, st[0].1 + 200);
                d.apply(&Op::SetDpi { stages: st.clone(), active: s.dpi_active }).unwrap();
                ok &= check("DPI separate X/Y", d.state.dpi_stages == st);
                d.apply(&Op::SetDpi { stages: s.dpi_stages.clone(), active: s.dpi_active }).unwrap();
                ok &= check("DPI X/Y restored", d.state.dpi_stages == s.dpi_stages);

                // Button
                let orig = s.buttons.get(&4).cloned().unwrap();
                let new = Action::Key { mods: 0x01, usage: 0x06 }; // Ctrl+C
                d.apply(&Op::SetButton { id: 4, action: new.clone() }).unwrap();
                ok &= check("button back -> Ctrl+C", d.state.buttons.get(&4) == Some(&new));
                d.apply(&Op::SetButton { id: 4, action: Action::Media(0xCD) }).unwrap();
                ok &= check("button back -> Play/Pause", d.state.buttons.get(&4) == Some(&Action::Media(0xCD)));
                for a in [
                    Action::TurboButton { button: 1, period_ms: 100 },
                    Action::DpiStage(2),
                    Action::Profile(keytier::actions::ProfileAction::CycleDown),
                    Action::Clutch(800, 800),
                    Action::Shortcut(99),
                    Action::DoubleClick,
                ] {
                    d.apply(&Op::SetButton { id: 4, action: a.clone() }).unwrap();
                    ok &= check(&format!("button back -> {}", a.label()), d.state.buttons.get(&4) == Some(&a));
                }
                d.apply(&Op::SetButton { id: 4, action: orig.clone() }).unwrap();
                ok &= check("button restored", d.state.buttons.get(&4) == Some(&orig));

                // Brightness
                let zone = 4u8;
                let b0 = s.lighting[&zone].brightness;
                d.apply(&Op::SetBrightness { zones: vec![zone], brightness: 60 }).unwrap();
                d.read_all().unwrap();
                ok &= check("logo brightness 60", d.state.lighting[&zone].brightness == 60);
                d.apply(&Op::SetBrightness { zones: vec![zone], brightness: b0 }).unwrap();
                d.read_all().unwrap();
                ok &= check("brightness restored", d.state.lighting[&zone].brightness == b0);

                // Scroll
                let sr = s.smart_reel.unwrap_or(false);
                d.apply(&Op::SetScroll { free_spin: None, smart_reel: Some(!sr), accel: None }).unwrap();
                ok &= check("smart reel toggled", d.state.smart_reel == Some(!sr));
                d.apply(&Op::SetScroll { free_spin: None, smart_reel: Some(sr), accel: None }).unwrap();
                ok &= check("smart reel restored", d.state.smart_reel == Some(sr));

                // Polling
                let p0 = s.polling.unwrap_or(1000);
                d.apply(&Op::SetPolling(500)).unwrap();
                ok &= check("polling 500", d.state.polling == Some(500));
                d.apply(&Op::SetPolling(p0)).unwrap();
                ok &= check("polling restored", d.state.polling == Some(p0));
            }
            _ => {
                let remapped: Vec<_> = s
                    .keys
                    .iter()
                    .filter(|(k, a)| {
                        keytier::models::huntsman_v3_pro_layout().iter().any(|c| c.id == **k && c.default != **a)
                    })
                    .map(|(k, a)| (*k, a.label()))
                    .collect();
                println!("  {} keys read, remapped: {remapped:?}", s.keys.len());
                println!("  {} analog keys, continuous RT {:?}", s.analog.len(), s.continuous_rt);
                let w = s.analog[&18];
                println!("  W: {w:?}");

                d.apply(&Op::SetActuation { keys: vec![18], mm: 2.5 }).unwrap();
                ok &= check("W actuation 2.5", (d.state.analog[&18].actuation - 2.5).abs() < 0.01);
                d.apply(&Op::SetActuation { keys: vec![18], mm: w.actuation }).unwrap();
                ok &= check("W actuation restored", (d.state.analog[&18].actuation - w.actuation).abs() < 0.01);

                d.apply(&Op::SetRapidTrigger { keys: vec![18], enabled: true, down: 0.3, up: 0.2 }).unwrap();
                let a = &d.state.analog[&18];
                ok &= check("W rapid trigger on 0.3/0.2", a.rt_enabled && (a.rt_down - 0.3).abs() < 0.01 && (a.rt_up - 0.2).abs() < 0.01);
                d.apply(&Op::SetRapidTrigger { keys: vec![18], enabled: w.rt_enabled, down: w.rt_down, up: w.rt_up }).unwrap();
                ok &= check("W rapid trigger restored", d.state.analog[&18] == w);

                let menu = s.keys.get(&129).cloned().unwrap();
                d.apply(&Op::SetKey { id: 129, layer: 0, action: Action::Media(0xE2) }).unwrap();
                ok &= check("Menu -> Mute", d.state.keys.get(&129) == Some(&Action::Media(0xE2)));
                for a in [
                    Action::TurboKey { mods: 0, usage: 0x04, period_ms: 50 },
                    Action::Razer(0x75),
                    Action::Key { mods: 0x08, usage: 0x07 },
                ] {
                    d.apply(&Op::SetKey { id: 129, layer: 0, action: a.clone() }).unwrap();
                    ok &= check(&format!("Menu -> {}", a.label()), d.state.keys.get(&129) == Some(&a));
                }
                d.apply(&Op::SetKey { id: 129, layer: 0, action: menu.clone() }).unwrap();
                ok &= check("Menu restored", d.state.keys.get(&129) == Some(&menu));

                // Fn layer
                let fn_menu = s.fn_keys.get(&129).cloned().unwrap();
                d.apply(&Op::SetKey { id: 129, layer: 1, action: Action::Media(0xCD) }).unwrap();
                ok &= check("Fn+Menu -> Play/Pause", d.state.fn_keys.get(&129) == Some(&Action::Media(0xCD)));
                ok &= check("standard Menu untouched", d.state.keys.get(&129) == Some(&menu));
                d.apply(&Op::SetKey { id: 129, layer: 1, action: fn_menu.clone() }).unwrap();
                ok &= check("Fn+Menu restored", d.state.fn_keys.get(&129) == Some(&fn_menu));
                let fn_diff: Vec<_> = keytier::models::huntsman_v3_pro_layout()
                    .iter()
                    .filter(|k| k.remappable && s.fn_keys.get(&k.id).is_some_and(|a| *a != k.fn_default()))
                    .map(|k| (k.label, s.fn_keys[&k.id].label()))
                    .collect();
                println!("  Fn layer differs from factory on: {fn_diff:?}");

                // Snap Tap
                let st0 = s.snap_tap.expect("snap tap readable");
                println!("  snap tap {st0:?}");
                let st1 = SnapTap { enabled: !st0.enabled, key1: 18, key2: 32 };
                d.apply(&Op::SetSnapTap(st1)).unwrap();
                ok &= check("Snap Tap W/S + toggled", d.state.snap_tap == Some(st1));
                d.apply(&Op::SetSnapTap(st0)).unwrap();
                ok &= check("Snap Tap restored", d.state.snap_tap == Some(st0));

                let crt = s.continuous_rt.unwrap_or(false);
                d.apply(&Op::SetContinuousRt(!crt)).unwrap();
                d.read_all().unwrap();
                ok &= check("continuous RT toggled", d.state.continuous_rt == Some(!crt));
                d.apply(&Op::SetContinuousRt(crt)).unwrap();
                d.read_all().unwrap();
                ok &= check("continuous RT restored", d.state.continuous_rt == Some(crt));

                let l0 = s.lighting[&5].clone();
                let mut l = l0.clone();
                l.effect = Effect::Static;
                l.color = [255, 0, 0];
                d.apply(&Op::SetLighting { zones: vec![5], lighting: l }).unwrap();
                ok &= check("lighting static red", d.state.lighting[&5].effect == Effect::Static && d.state.lighting[&5].color == [255, 0, 0]);
                d.apply(&Op::SetLighting { zones: vec![5], lighting: l0.clone() }).unwrap();
                ok &= check("lighting restored", d.state.lighting[&5].effect == l0.effect && d.state.lighting[&5].color == l0.color);
            }
        }
        // Undo: applying the inverse of a change restores the exact state.
        d.read_all().unwrap();
        let before = d.state.clone();
        let change = match model.kind {
            Kind::Mouse => Op::SetButton { id: 5, action: Action::Media(0xE9) },
            _ => Op::SetActuation { keys: vec![18, 31, 32, 33], mm: 0.8 },
        };
        let undo = inverse(&change, &before);
        d.apply(&change).unwrap();
        ok &= check("undo: change applied", !diff_ops(&d.state, &before, Scope::ALL).is_empty());
        for op in &undo {
            d.apply(op).unwrap();
        }
        d.read_all().unwrap();
        ok &= check("undo: state identical to before", diff_ops(&d.state, &before, Scope::ALL).is_empty());

        // Backups: a backup of the live device restores to "no changes".
        d.read_all().unwrap();
        let back = parse_backup(&backup_text(&d.state), &d.state).expect("parse backup");
        ok &= check("backup round-trip has no diff", diff_ops(&d.state, &back, Scope::ALL).is_empty());
        let fac = diff_ops(&d.state, &factory_state(&d.state), Scope::ALL);
        println!("  factory reset would change {} setting(s)", fac.len());

        // Lighting stored per profile (what the device shows with no software).
        let other = d.state.profiles.iter().filter(|p| !p.locked()).map(|p| p.id).find(|p| *p != d.state.active_profile);
        ok &= check(
            &format!("lighting read for all {} profiles", d.state.profiles.len()),
            d.state.profile_lighting.len() == d.state.profiles.len(),
        );
        if let Some(p) = other {
            let z = model.zones[0].0;
            let live_before: Vec<u8> = model.zones.iter().map(|(z, _)| d.conn.get(0x0F, 0x04, 3, &[0, *z]).unwrap()[2]).collect();
            let orig = d.state.profile_lighting[&p][&z].clone();
            let mut l = orig.clone();
            l.brightness = if orig.brightness == 77 { 78 } else { 77 };
            l.effect = keytier::device::Effect::Static;
            l.color = [10, 200, 30];
            let undo = inverse(&Op::SetProfileLighting { profile: p, zone: z, lighting: l.clone() }, &d.state);
            d.apply(&Op::SetProfileLighting { profile: p, zone: z, lighting: l.clone() }).unwrap();
            let got = d.state.profile_lighting[&p][&z].clone();
            ok &= check(&format!("profile {p} lighting stored ({:?} {:?} {})", got.effect, got.color, got.brightness), got.brightness == l.brightness && got.color == l.color && got.effect == l.effect);
            let live_after: Vec<u8> = model.zones.iter().map(|(z, _)| d.conn.get(0x0F, 0x04, 3, &[0, *z]).unwrap()[2]).collect();
            ok &= check("writing another profile leaves the visible lighting alone", live_before == live_after);
            // Pin: zeroed brightness comes back.
            d.conn.set(0x0F, 0x04, &[p, z, 0]).unwrap();
            let fixed = d.enforce_pin(p, z, 150).unwrap();
            let now = d.conn.get(0x0F, 0x04, 3, &[p, z]).unwrap()[2];
            ok &= check(&format!("pin restores zeroed brightness (now {now})"), fixed && now == 150);
            ok &= check("pin leaves non-zero brightness alone", !d.enforce_pin(p, z, 99).unwrap());
            for op in undo {
                d.apply(&op).unwrap();
            }
            let back = d.state.profile_lighting[&p][&z].clone();
            ok &= check("profile lighting undo", back == orig);
            let live_end: Vec<u8> = model.zones.iter().map(|(z, _)| d.conn.get(0x0F, 0x04, 3, &[0, *z]).unwrap()[2]).collect();
            ok &= check("visible lighting unchanged at the end", live_before == live_end);
        }

        // Takeover: hand the device to its firmware, then give it back to Synapse.
        d.read_control().unwrap();
        let (mode, sw) = (d.state.device_mode, d.state.software_lighting);
        println!("  control: device mode {mode:?}, software lighting {sw:?}");
        let prof = d.conn.get(0x05, 0x04, 1, &[]).unwrap()[0];
        d.apply(&Op::TakeControl).unwrap();
        ok &= check(
            "take control -> onboard mode",
            d.state.device_mode == Some(0) && d.state.software_lighting != Some(true),
        );
        ok &= check(
            &format!("take control keeps profile {prof}"),
            d.conn.get(0x05, 0x04, 1, &[]).unwrap()[0] == prof && d.state.active_profile == prof,
        );
        let lit: Vec<u8> = model.zones.iter().map(|(z, _)| d.conn.get(0x0F, 0x04, 3, &[0, *z]).unwrap()[2]).collect();
        ok &= check(&format!("lighting stays on after takeover (live brightness {lit:?})"), lit.iter().all(|b| *b > 0));
        if mode == Some(3) {
            d.conn.set(0x00, 0x04, &[3, 0]).unwrap();
            d.conn.set(0x05, 0x04, &[prof]).unwrap();
        }
        if sw == Some(true) {
            d.conn.set(0x0F, 0x10, &[1]).unwrap();
        }
        d.read_control().unwrap();
        ok &= check("control handed back", (d.state.device_mode, d.state.software_lighting) == (mode, sw));

        if !ok {
            failures += 1;
        }
    }
    println!("{}", if failures == 0 { "ALL PASSED" } else { "FAILURES" });
}

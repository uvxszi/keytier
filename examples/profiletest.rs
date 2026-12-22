//! Hardware test for onboard profile management: add / copy / rename /
//! delete on the mouse, Factory Default protection and "no free slot" on the
//! keyboard, and Smart Tracking. Restores everything afterwards.
//! Run with `cargo run --release --example profiletest`.

use keytier::actions::Action;
use keytier::device::{Device, Op, ProfileKind, inverse};
use keytier::models::{Kind, model_for};
use keytier::proto::{CONTROL_INTERFACE, Conn, ProtoError, RAZER_VID};

fn check(name: &str, ok: bool) -> bool {
    println!("  [{}] {name}", if ok { "PASS" } else { "FAIL" });
    ok
}

fn summary(d: &Device) -> String {
    let s = &d.state;
    let list: Vec<String> = s.profiles.iter().map(|p| format!("{}:{}({:?})", p.id, s.profile_name(p.id), p.kind)).collect();
    format!("active {} [{}] storage {:?}", s.active_profile, list.join(", "), s.storage)
}

fn main() {
    let api = hidapi::HidApi::new().expect("hidapi");
    let mut ok = true;
    for info in api.device_list() {
        if info.vendor_id() != RAZER_VID || info.interface_number() != CONTROL_INTERFACE {
            continue;
        }
        let Some(model) = model_for(info.product_id()).filter(|m| m.tested) else { continue };
        let mut d = Device::new(Conn::new(info.open_device(&api).expect("open")), "test".into(), model);
        d.read_all().expect("read_all");
        let s0 = d.state.clone();
        println!("{}\n  before: {}", model.name, summary(&d));
        ok &= check("storage read", s0.storage.is_some_and(|s| s.max_profiles >= s0.profiles.len() as u8));

        match model.kind {
            Kind::Mouse => {
                // Smart Tracking
                if let Some(l0) = s0.smart_tracking {
                    let to = if l0 == 2 { 1 } else { 2 };
                    let r = d.apply(&Op::SetSmartTracking(to));
                    ok &= check(&format!("smart tracking {l0} -> {to}"), r.is_ok() && d.state.smart_tracking == Some(to));
                    let r = d.apply(&Op::SetSmartTracking(l0));
                    ok &= check("smart tracking restored", r.is_ok() && d.state.smart_tracking == Some(l0));
                }
                let Some(slot) = s0.free_slot() else {
                    println!("  (no free slot, skipping add/delete)");
                    continue;
                };
                let src = s0.active_profile;
                let op = Op::CreateProfile { name: "Keytier test".into(), from: None, copy_of: Some(src) };
                let undo = inverse(&op, &d.state);
                let t = std::time::Instant::now();
                let r = d.apply(&op);
                println!("  after add ({:?}): {}", t.elapsed(), summary(&d));
                ok &= check("add profile (copy of current)", r.is_ok() && d.state.profile(slot).is_some());
                ok &= check("new profile is active", d.state.active_profile == slot);
                ok &= check("name stored", d.state.profile_name(slot) == "Keytier test");
                ok &= check("copy has same DPI stages", d.state.dpi_stages == s0.dpi_stages);
                ok &= check("copy has same buttons", d.state.buttons == s0.buttons);
                let stored = d.state.profile_lighting.get(&slot);
                ok &= check(
                    "copy has lighting stored for offline use",
                    stored.is_some_and(|z| z.values().all(|l| keytier::device::DeviceState::offline_issue(l).is_none())),
                );
                if let (Some(a), Some(b)) = (s0.storage, d.state.storage) {
                    println!("  memory used by one more profile: {} bytes", a.memory_free as i64 - b.memory_free as i64);
                }
                // Edit the new profile: button 4 -> Mute, must not touch the source profile.
                let r = d.apply(&Op::SetButton { id: 4, action: Action::Media(0xE2) });
                ok &= check("edit new profile", r.is_ok() && d.state.buttons.get(&4) == Some(&Action::Media(0xE2)));
                let r = d.apply(&Op::RenameProfile { id: slot, name: "Renamed ✓".into() });
                ok &= check("rename", r.is_ok() && d.state.profile_name(slot) == "Renamed ✓");
                ok &= check("rename kept settings", d.state.buttons.get(&4) == Some(&Action::Media(0xE2)));
                ok &= check("undo of add is a delete", matches!(undo.as_slice(), [Op::DeleteProfile { id }] if *id == slot));
                for o in &undo {
                    let r = d.apply(o);
                    ok &= check("delete", r.is_ok());
                }
                ok &= check("slot gone", d.state.profile(slot).is_none());
                ok &= check("profile list back to original", d.state.profiles.iter().map(|p| p.id).eq(s0.profiles.iter().map(|p| p.id)));
                let _ = d.apply(&Op::SetProfile(src));
                ok &= check("original profile active again", d.state.active_profile == src);
                ok &= check("source profile untouched", d.state.buttons == s0.buttons && d.state.dpi_stages == s0.dpi_stages);
                ok &= check("base slot can't be deleted", matches!(d.apply(&Op::DeleteProfile { id: 1 }), Err(ProtoError::Locked)));
                println!("  after: {}", summary(&d));
            }
            Kind::Keyboard => {
                let factory = s0.profiles.iter().find(|p| p.kind == ProfileKind::Factory).cloned();
                ok &= check("Factory Default detected", factory.as_ref().is_some_and(|p| p.name == "Factory Default"));
                let Some(f) = factory else { continue };
                let light = s0.lighting.values().next().cloned().expect("lighting");
                ok &= check("factory: rename refused", matches!(d.apply(&Op::RenameProfile { id: f.id, name: "x".into() }), Err(ProtoError::Locked)));
                ok &= check("factory: delete refused", matches!(d.apply(&Op::DeleteProfile { id: f.id }), Err(ProtoError::Locked)));
                ok &= check(
                    "factory: stored lighting refused",
                    matches!(d.apply(&Op::SetProfileLighting { profile: f.id, zone: 5, lighting: light }), Err(ProtoError::Locked)),
                );
                if s0.free_slot().is_none() {
                    ok &= check(
                        "full device: add refused",
                        matches!(d.apply(&Op::CreateProfile { name: "x".into(), from: None, copy_of: None }), Err(ProtoError::Full)),
                    );
                }
                // Switch to Factory Default: edits must be refused there.
                let back = s0.active_profile;
                d.apply(&Op::SetProfile(f.id)).expect("switch");
                ok &= check("factory active + locked", d.state.active_profile == f.id && d.state.active_locked());
                let before = d.state.keys.get(&129).cloned();
                ok &= check(
                    "factory: key remap refused",
                    matches!(d.apply(&Op::SetKey { id: 129, layer: 0, action: Action::Disabled }), Err(ProtoError::Locked)),
                );
                ok &= check(
                    "factory: actuation refused",
                    matches!(d.apply(&Op::SetActuation { keys: vec![18], mm: 3.0 }), Err(ProtoError::Locked)),
                );
                d.read_all().expect("read");
                ok &= check("factory unchanged on device", d.state.keys.get(&129) == before.as_ref());
                d.apply(&Op::SetProfile(back)).expect("switch back");
                ok &= check("original profile active again", d.state.active_profile == back);
                println!("  after: {}", summary(&d));
            }
            _ => {}
        }
    }
    println!("{}", if ok { "ALL PASS" } else { "SOME CHECKS FAILED" });
}

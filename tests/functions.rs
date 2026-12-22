//! Uses the window like a person would (finds a control by its text, clicks
//! it) and checks what ends up in the simulated device.

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use keytier::actions::Action;
use keytier::app::App;
use keytier::device::{DeviceState, Effect};
use keytier::sync::Choice;

struct Ui {
    ctx: egui::Context,
    app: App,
    time: f64,
    texts: Vec<(String, Rect)>,
}

const MOUSE: &str = "basilisk v3";
const BOARD: &str = "huntsman v3 pro";

impl Ui {
    fn open(page: &str) -> Ui {
        keytier::config::use_dir(concat!(env!("CARGO_TARGET_TMPDIR"), "/functions").into());
        let ctx = egui::Context::default();
        let app = App::new(&ctx, true);
        let mut ui = Ui { ctx, app, time: 0.0, texts: vec![] };
        ui.until("devices", |ui| ui.app.device_count() == 8);
        assert!(ui.app.open(page));
        ui.settle();
        ui
    }

    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        self.time += 0.02;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 2200.0))),
            time: Some(self.time),
            focused: true,
            modifiers,
            events,
            ..Default::default()
        };
        let out = self.ctx.run(input, |ctx| self.app.draw(ctx));
        self.texts.clear();
        for s in out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                let r = t.visual_bounding_rect();
                if s.clip_rect.contains(r.center()) {
                    self.texts.push((t.galley.text().to_string(), r));
                }
            }
        }
    }

    fn settle(&mut self) {
        for _ in 0..12 {
            self.frame(vec![], Modifiers::NONE);
        }
    }

    fn until(&mut self, what: &str, ok: impl Fn(&Ui) -> bool) {
        let start = Instant::now();
        while !ok(self) {
            assert!(start.elapsed() < Duration::from_secs(8), "never happened: {what}");
            self.frame(vec![], Modifiers::NONE);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The page's text (not the side bar's), last drawn first: popups win.
    fn find(&self, text: &str) -> Rect {
        let hit = self.texts.iter().rev().find(|(t, r)| t == text && r.left() > 250.0);
        hit.unwrap_or_else(|| panic!("no \"{text}\" among {:?}", self.texts.iter().map(|t| &t.0).collect::<Vec<_>>())).1
    }

    fn has(&self, text: &str) -> bool {
        self.texts.iter().any(|(t, _)| t.contains(text))
    }

    fn click_at(&mut self, pos: Pos2) {
        self.press(pos, pos, PointerButton::Primary);
    }

    fn press(&mut self, from: Pos2, to: Pos2, button: PointerButton) {
        let ev = |pos, pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(from)], Modifiers::NONE);
        self.frame(vec![ev(from, true)], Modifiers::NONE);
        if from != to {
            self.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))], Modifiers::NONE);
            self.frame(vec![Event::PointerMoved(to)], Modifiers::NONE);
        }
        self.frame(vec![ev(to, false)], Modifiers::NONE);
        self.settle();
    }

    fn click(&mut self, text: &str) {
        let r = self.find(text);
        self.click_at(r.center());
    }

    fn right_click(&mut self, text: &str) {
        let c = self.find(text).center();
        self.press(c, c, PointerButton::Secondary);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }], modifiers);
        }
        self.settle();
    }

    fn dev(&self, name: &str) -> &DeviceState {
        self.app.device(name).unwrap()
    }

    /// Wait until the device itself reports it.
    fn expect(&mut self, name: &'static str, what: &str, ok: impl Fn(&DeviceState) -> bool) {
        self.until(what, |ui| ok(ui.dev(name)));
    }
}

#[test]
fn performance() {
    let mut ui = Ui::open("basilisk v3:3");
    ui.click("500 Hz");
    ui.expect(MOUSE, "polling", |d| d.polling == Some(500));
    ui.click("Free spin");
    ui.expect(MOUSE, "free spin", |d| d.scroll_free_spin == Some(true));
    ui.click("Smart-reel");
    ui.expect(MOUSE, "smart reel", |d| d.smart_reel == Some(true));
    ui.click("Scroll acceleration");
    ui.expect(MOUSE, "acceleration", |d| d.scroll_accel == Some(true));
    for _ in 0..4 {
        ui.key(Key::Z, Modifiers::COMMAND);
    }
    ui.expect(MOUSE, "undone", |d| d.polling == Some(1000) && d.scroll_free_spin == Some(false) && d.smart_reel == Some(false));
}

#[test]
fn dpi() {
    let mut ui = Ui::open("basilisk v3:0");
    ui.click("Add stage");
    ui.expect(MOUSE, "stage added", |d| d.dpi_stages.len() == 4);
    ui.click("3");
    ui.expect(MOUSE, "stage 3 active", |d| d.dpi_active == 2);
    let (slider, value) = (ui.find("1").center(), ui.find("400 DPI").center());
    ui.click_at(Pos2::new((slider.x + value.x) / 2.0, slider.y));
    ui.expect(MOUSE, "slider moved", |d| d.dpi_stages[0].0 > 500);
    ui.click("High");
    ui.expect(MOUSE, "lift-off", |d| d.smart_tracking == Some(3));
}

#[test]
fn buttons_and_undo() {
    let mut ui = Ui::open("basilisk v3:1");
    ui.click("Side button front");
    ui.click("Disable");
    ui.click("Apply");
    ui.expect(MOUSE, "disabled", |d| d.buttons[&5] == Action::Disabled);
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.expect(MOUSE, "undone", |d| d.buttons[&5] == Action::Mouse(5));
    ui.key(Key::Escape, Modifiers::NONE);
    ui.right_click("Wheel click");
    ui.click("Disable");
    ui.expect(MOUSE, "disabled from the menu", |d| d.buttons[&3] == Action::Disabled);
    ui.click("Reset all");
    ui.click("Reset  (Enter)");
    ui.expect(MOUSE, "reset", |d| d.buttons[&3] == Action::Mouse(3));
}

#[test]
fn lighting() {
    let mut ui = Ui::open("basilisk v3:2");
    let all = |e: Effect| move |d: &DeviceState| d.lighting.values().all(|l| l.effect == e);
    assert!(!ui.has("Breathing"), "this mouse can't store it");
    ui.click("Static");
    ui.expect(MOUSE, "static", all(Effect::Static));
    let color = |ui: &Ui| ui.dev(MOUSE).lighting[&4].color;
    let before = color(&ui);
    let label = ui.find("Color");
    // Beside the color box: nothing. Inside: a new color.
    for x in [355.0, 420.0, 460.0] {
        ui.click_at(label.left_center() + Vec2::new(x, 80.0));
        std::thread::sleep(Duration::from_millis(250));
        ui.settle();
        assert_eq!(color(&ui), before, "clicked {x} beside the box");
    }
    ui.click_at(label.left_center() + Vec2::new(60.0, 80.0));
    ui.expect(MOUSE, "new color", |d| d.lighting.values().all(|l| l.color != before));
    // Only one zone.
    ui.click("Logo");
    ui.click("Wave");
    ui.expect(MOUSE, "logo only", |d| d.lighting[&4].effect == Effect::Wave && d.lighting[&1].effect == Effect::Static);
    ui.click("Off");
    ui.expect(MOUSE, "off", |d| d.lighting[&4].effect == Effect::Off);
    ui.click("Static");
    ui.expect(MOUSE, "lit again", |d| d.lighting[&4].effect == Effect::Static && d.lighting[&4].brightness > 0);
}

#[test]
fn hex_color() {
    let mut ui = Ui::open("firefly:0");
    let hex = ui.texts.iter().find(|t| t.0.starts_with('#')).expect("hex field").1.center();
    ui.click_at(hex);
    ui.key(Key::A, Modifiers::COMMAND);
    ui.frame(vec![Event::Text("#12ab34".into())], Modifiers::NONE);
    ui.expect("firefly", "typed color", |d| d.lighting.values().all(|l| l.color == [0x12, 0xab, 0x34]));
}

#[test]
fn keys_and_fn_layer() {
    let mut ui = Ui::open("huntsman v3 pro:1");
    ui.click("Caps");
    ui.click("Disable");
    ui.click("Apply");
    ui.expect(BOARD, "caps disabled", |d| d.keys.values().filter(|a| **a == Action::Disabled).count() == 1);
    ui.click("Fn layer (hold Fn)");
    ui.click("Caps");
    ui.click("Keyboard");
    ui.click("Detect key");
    ui.key(Key::K, Modifiers::NONE);
    ui.click("Apply");
    ui.expect(BOARD, "Fn + caps = K", |d| d.fn_keys.values().any(|a| *a == Action::Key { mods: 0, usage: 0x0E }) );
    ui.click("Standard");
    ui.click("Reset all keys");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.expect(BOARD, "reset", |d| d.keys.values().all(|a| *a != Action::Disabled));
}

#[test]
fn actuation_rapid_trigger_snap_tap() {
    let mut ui = Ui::open("huntsman v3 pro:0");
    ui.click("WASD");
    ui.click("Enable rapid trigger");
    ui.expect(BOARD, "rapid trigger on 4 keys", |d| d.analog.values().filter(|a| a.rt_enabled).count() == 4);
    let (left, right) = (ui.find("0.1 mm = hair trigger"), ui.find("4.0 mm = full press"));
    ui.click_at(Pos2::new((left.left() + right.right()) / 2.0, left.top() - 38.0));
    ui.expect(BOARD, "actuation of 4 keys", |d| d.analog.values().filter(|a| a.actuation > 1.6).count() == 4);
    // Drag across keys to add them to the selection.
    ui.click("Clear");
    let (a, b) = (ui.find("F1").center(), ui.find("F4").center());
    ui.press(a, b, PointerButton::Primary);
    assert!(ui.has("selected key"), "dragging selects");
    let was = ui.dev(BOARD).snap_tap.unwrap();
    ui.click("Enable Snap Tap");
    ui.expect(BOARD, "snap tap", |d| d.snap_tap.is_some_and(|s| s.enabled != was.enabled));
    let slot = ui.texts.iter().find(|t| t.0.starts_with("Key 1:")).unwrap().1.center();
    ui.click_at(slot);
    ui.click("G");
    ui.expect(BOARD, "snap tap key", |d| d.snap_tap.is_some_and(|s| s.key1 != was.key1));
}

#[test]
fn profiles() {
    let mut ui = Ui::open("basilisk v3:4");
    ui.click("Add as a copy of the current profile");
    ui.expect(MOUSE, "added and active", |d| d.profiles.len() == 4 && d.active_profile == 4);
    ui.settle();
    // Rename the new one (last row).
    ui.click("Rename");
    ui.key(Key::A, Modifiers::COMMAND);
    ui.frame(vec![Event::Text("Raid".into())], Modifiers::NONE);
    ui.key(Key::Enter, Modifiers::NONE);
    ui.expect(MOUSE, "renamed", |d| d.profiles.iter().any(|p| p.name == "Raid"));
    ui.click("Delete…");
    ui.click("Delete  (Enter)");
    ui.expect(MOUSE, "deleted", |d| d.profiles.len() == 3);
    // Switch with the box in the header.
    let name = ui.dev(MOUSE).profile_name(ui.dev(MOUSE).active_profile);
    let head = ui.texts.iter().find(|(t, r)| *t == name && r.top() < 70.0).unwrap().1.center();
    ui.click_at(head);
    let other = if name == "Work" { "Gaming" } else { "Work" };
    let item = ui.texts.iter().rfind(|(t, r)| t == other && r.left() > 850.0).unwrap().1.center();
    ui.click_at(item);
    ui.expect(MOUSE, "switched", |d| d.profile_name(d.active_profile) == other);
}

#[test]
fn sleep_and_battery() {
    let mut ui = Ui::open("viper:2");
    assert!(ui.has("78%"));
    let label = ui.find("Sleep when unused for");
    let was = ui.dev("viper").sleep_secs;
    ui.click_at(label.left_center() + Vec2::new(420.0, 34.0));
    ui.expect("viper", "sleep time", |d| d.sleep_secs != was && d.sleep_secs.is_some_and(|s| s > 300));
}

#[test]
fn light_sync() {
    let mut ui = Ui::open("sync");
    ui.click("Wave");
    assert_eq!(ui.app.sync_config().effect.label(), "Wave");
    // Lights are searched for in the background.
    ui.until("lights found", |ui| ui.has("Example memory kit"));
    ui.settle();
    let row = ui.find("Example memory kit");
    assert!(!ui.app.sync_config().chosen.contains_key("demo:ram"));
    let pick = |ui: &Ui, text: &str| ui.texts.iter().find(|(t, r)| t == text && (r.center().y - row.center().y).abs() < 6.0).unwrap().1.center();
    ui.click_at(pick(&ui, "Sync"));
    assert_eq!(ui.app.sync_config().chosen.get("demo:ram"), Some(&Choice::Sync));
    ui.click_at(pick(&ui, "Off"));
    assert_eq!(ui.app.sync_config().chosen.get("demo:ram"), Some(&Choice::Off));
    let b = ui.find("Brightness");
    ui.click_at(b.left_center() + Vec2::new(100.0, 34.0));
    assert!((10..60).contains(&ui.app.sync_config().brightness), "{}", ui.app.sync_config().brightness);
    ui.click("On");
    assert!(!ui.app.sync_config().enabled);
}

#[test]
fn reset_everything() {
    let mut ui = Ui::open("basilisk v3:3");
    ui.click("125 Hz");
    ui.expect(MOUSE, "polling", |d| d.polling == Some(125));
    ui.click("Reset and backup");
    ui.click("Reset everything on this profile");
    ui.click("Reset  (Enter)");
    ui.expect(MOUSE, "factory", |d| d.polling == Some(1000) && d.dpi_stages.len() == 5);
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.expect(MOUSE, "one undo brings all of it back", |d| d.polling == Some(125) && d.dpi_stages.len() == 3);
}

#[test]
fn light_sync_off() {
    let mut ui = Ui::open("sync");
    ui.until("lights found", |ui| ui.has("Example memory kit"));
    ui.click_at(ui.texts.iter().find(|(t, _)| t == "Off").expect("Off effect").1.center());
    assert_eq!(ui.app.sync_config().effect.label(), "Off");
    assert!(ui.has("Every synced light is off"));
    assert!(ui.app.open("firefly:0"));
    ui.until("the device page says so", |ui| ui.has("keeps this device dark"));
}

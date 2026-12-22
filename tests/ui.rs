//! Drives the whole window headlessly in demo mode: opens every page of every
//! simulated device, clicks and types all over it, and expects no panic and
//! no broken layout.

use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use keytier::app::App;

struct Ui {
    ctx: egui::Context,
    app: App,
    size: Vec2,
    time: f64,
}

impl Ui {
    fn new(size: Vec2) -> Ui {
        keytier::config::use_dir(concat!(env!("CARGO_TARGET_TMPDIR"), "/ui").into());
        let ctx = egui::Context::default();
        let app = App::new(&ctx, true);
        let mut ui = Ui { ctx, app, size, time: 0.0 };
        let start = Instant::now();
        while ui.app.device_count() < 8 {
            assert!(start.elapsed() < Duration::from_secs(20), "demo devices didn't show up");
            ui.frame(vec![]);
            std::thread::sleep(Duration::from_millis(20));
        }
        ui
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            focused: true,
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| self.app.draw(ctx))
    }

    fn click(&mut self, pos: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
    }
}

fn pages() -> Vec<String> {
    let mut v: Vec<String> = ["home", "sync", "settings"].map(String::from).to_vec();
    for name in ["basilisk v3", "viper v3", "huntsman v3 pro", "tkl", "kraken", "firefly", "bungee", "addressable"] {
        v.extend((0..5).map(|t| format!("{name}:{t}")));
    }
    v
}

/// Click a grid of points on every page, offset differently per run.
fn monkey(size: Vec2, seed: u32) {
    let mut ui = Ui::new(size);
    let mut r = seed;
    let mut next = |n: u32| {
        r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (r >> 8) % n
    };
    for page in pages() {
        ui.key(Key::Escape, Modifiers::NONE);
        ui.key(Key::Escape, Modifiers::NONE);
        assert!(ui.app.open(&page), "{page}");
        for _ in 0..40 {
            let pos = Pos2::new(250.0 + next(size.x as u32 - 260) as f32, next(size.y as u32) as f32);
            ui.click(pos, if next(6) == 0 { PointerButton::Secondary } else { PointerButton::Primary });
            match next(8) {
                0 => ui.key(Key::Tab, Modifiers::NONE),
                1 => ui.key(Key::ArrowRight, Modifiers::NONE),
                2 => ui.key(Key::Enter, Modifiers::NONE),
                3 => ui.key(Key::Z, Modifiers::COMMAND),
                4 => ui.key(Key::Delete, Modifiers::NONE),
                5 => drop(ui.frame(vec![Event::Text("a1".into())])),
                6 => drop(ui.frame(vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, -200.0),
                    modifiers: Modifiers::NONE,
                }])),
                _ => {}
            }
        }
    }
}

#[test]
fn clicking_everywhere_large() {
    monkey(Vec2::new(1320.0, 860.0), 1);
}

#[test]
fn clicking_everywhere_small() {
    monkey(Vec2::new(1000.0, 640.0), 77);
}

#[test]
fn clicking_everywhere_tall() {
    monkey(Vec2::new(1500.0, 2400.0), 4242);
}

/// Nothing may be drawn wider than the window, at the smallest size.
#[test]
fn fits_the_smallest_window() {
    let mut ui = Ui::new(Vec2::new(1000.0, 640.0));
    for page in pages() {
        assert!(ui.app.open(&page));
        ui.frame(vec![]);
        ui.frame(vec![]);
        let out = ui.frame(vec![]);
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                let r = t.visual_bounding_rect();
                let seen = r.intersect(s.clip_rect);
                if seen.height() > 0.0 && r.top() >= s.clip_rect.top() {
                    assert!(r.right() <= s.clip_rect.right() + 6.0, "{page}: \"{}\" is cut off", t.galley.text());
                }
            }
        }
    }
}

/// Ctrl+digit, F6 and friends land on real pages.
#[test]
fn shortcuts() {
    let mut ui = Ui::new(Vec2::new(1320.0, 860.0));
    for (k, m) in [
        (Key::L, Modifiers::COMMAND),
        (Key::Num0, Modifiers::COMMAND),
        (Key::F6, Modifiers::NONE),
        (Key::F6, Modifiers::NONE),
        (Key::Num2, Modifiers::COMMAND),
        (Key::Num7, Modifiers::COMMAND),
        (Key::PageDown, Modifiers::COMMAND),
        (Key::PageUp, Modifiers::COMMAND),
        (Key::Comma, Modifiers::COMMAND),
        (Key::F1, Modifiers::NONE),
        (Key::Escape, Modifiers::NONE),
        (Key::S, Modifiers::COMMAND),
        (Key::Z, Modifiers::COMMAND),
    ] {
        ui.key(k, m);
    }
}

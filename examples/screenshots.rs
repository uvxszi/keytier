//! Takes the README screenshots from demo mode (simulated devices).
//!
//!     cargo run --release --example screenshots [folder] [width height]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use keytier::app::App;

const PAGES: &[(&str, &str)] = &[
    ("home", "home"),
    ("sync", "sync"),
    ("mouse-dpi", "basilisk v3:0"),
    ("mouse-buttons", "basilisk v3:1"),
    ("mouse-lighting", "basilisk v3:2"),
    ("mouse-performance", "basilisk v3:3"),
    ("profiles", "basilisk v3:4"),
    ("actuation", "huntsman v3 pro:0"),
    ("keys", "huntsman v3 pro:1"),
    ("keyboard-lighting", "huntsman v3 pro:2"),
    ("wireless", "viper:3"),
    ("mousepad", "firefly:0"),
    ("headset", "kraken:0"),
    ("settings", "settings"),
];

struct Shots {
    app: App,
    dir: PathBuf,
    page: usize,
    since: Instant,
    ready: bool,
    asked: bool,
}

impl eframe::App for Shots {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.update(ctx, frame);
        ctx.request_repaint();
        let shot = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = shot {
            let path = self.dir.join(format!("{}.png", PAGES[self.page].0));
            image::save_buffer(&path, img.as_raw(), img.size[0] as u32, img.size[1] as u32, image::ColorType::Rgba8).unwrap();
            println!("{}", path.display());
            self.page += 1;
            self.ready = false;
            self.asked = false;
            self.since = Instant::now();
        }
        let Some((_, target)) = PAGES.get(self.page) else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if !self.ready && self.app.device_count() > 0 {
            self.ready = self.app.open(target);
            if !self.ready && self.since.elapsed() > Duration::from_secs(5) {
                println!("no page for {target}");
                self.page += 1;
                self.since = Instant::now();
            }
        } else if self.ready && !self.asked && self.since.elapsed() > Duration::from_millis(900) {
            self.asked = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
    }
}

fn main() -> eframe::Result<()> {
    let scratch = std::env::temp_dir().join(format!("Keytier-shots-{}", std::process::id()));
    keytier::config::use_dir(scratch.clone());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = PathBuf::from(args.first().map_or("assets/screenshots", |a| a));
    std::fs::create_dir_all(&dir).unwrap();
    let size = |n: usize, d: f32| args.get(n).and_then(|a| a.parse().ok()).unwrap_or(d);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Keytier screenshots")
            .with_inner_size([size(1, 1320.0), size(2, 860.0)])
            .with_active(false),
        ..Default::default()
    };
    let r = eframe::run_native(
        "Keytier screenshots",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Shots { app: App::new(&cc.egui_ctx, true), dir, page: 0, since: Instant::now(), ready: false, asked: false }))
        }),
    );
    let _ = std::fs::remove_dir_all(scratch);
    r
}

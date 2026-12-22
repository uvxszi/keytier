//! Light sync page: one effect for every device and brand.

use super::*;

impl App {
    pub(super) fn sync_page(&mut self, ui: &mut egui::Ui) {
        let mut cfg = self.sync_cfg.clone();
        ui.horizontal(|ui| {
            ui.label(title("Light sync", 24.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let text = if cfg.enabled { "On" } else { "Off" };
                switch(ui, &mut cfg.enabled, text);
            });
        });
        hint(
            ui,
            "One effect flowing across all your RGB gear. It is drawn live and never overwrites the lighting stored on your devices: \
             switch it off and they go back to that. With the guardian on, it keeps running when this window is closed.",
        );
        ui.add_space(12.0);
        let t = self.clock(ui.ctx(), true);

        card(ui, "Effect", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                for e in SyncEffect::ALL {
                    let demo = SyncConfig { effect: e, brightness: 100, ..cfg.clone() };
                    if effect_tile(ui, cfg.effect == e, e.label(), |x| rgb(demo.color_at(x, 0.5, t))).clicked() {
                        cfg.effect = e;
                    }
                }
            });
            ui.add_space(12.0);
            let n = cfg.effect.colors();
            if cfg.effect == SyncEffect::Off {
                hint(ui, "Every synced light is off. Pick an effect to light them again.");
                return;
            }
            ui.columns(3, |c| {
                for i in 0..n {
                    let ui = &mut c[i];
                    ui.push_id(i, |ui| {
                        ui.label(RichText::new(if n == 1 { "Color" } else { ["First color", "Second color"][i] }).color(MUTED));
                        color_picker(ui, &mut cfg.colors[i], &mut self.hues[i + 1]);
                    });
                }
                let ui = &mut c[n.min(2)];
                let mut b = cfg.brightness as f32;
                if wide_slider(ui, &mut b, 0.0..=100.0, "Brightness", "%") {
                    cfg.brightness = b as u8;
                }
                if cfg.effect.moves() {
                    ui.add_space(8.0);
                    let mut s = cfg.speed as f32;
                    if wide_slider(ui, &mut s, 1.0..=100.0, "Speed", "%") {
                        cfg.speed = s as u8;
                    }
                }
            });
        });
        if cfg != self.sync_cfg {
            self.sync_cfg = cfg;
            self.set_sync();
        }

        card(ui, "Devices", |ui| {
            let targets = self.targets();
            if targets.is_empty() {
                hint(ui, "No RGB devices found yet.");
            }
            for t in &targets {
                self.target_row(ui, t);
            }
            if !targets.is_empty() {
                hint(ui, "Off keeps a device dark while light sync is on. Own leaves it alone, showing its own lighting.");
            }
            if targets.iter().any(|t| t.source == Source::Gigabyte) {
                ui.add_space(4.0);
                hint(
                    ui,
                    "The motherboard can't tell Keytier what it showed before. After switching it off here, set its old colors again in the \
                     program you used, or restart the PC.",
                );
            }
        });

        card(ui, "More brands with OpenRGB", |ui| {
            hint(
                ui,
                "Corsair, Logitech, ASUS, MSI, SteelSeries, memory, graphics cards and hundreds more work through OpenRGB, a free program. \
                 In OpenRGB, open the SDK Server tab and press Start Server; its devices then show up above.",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let on = self.sync.openrgb_connected();
                ui.label("Address");
                let r = ui.add(egui::TextEdit::singleline(&mut self.sync_cfg.openrgb).desired_width(170.0).hint_text("off"));
                if r.changed() {
                    self.set_sync();
                }
                if on {
                    ui.label(icon_text(icon::CHECK, 13.0).color(accent()));
                    ui.label("Connected");
                } else {
                    ui.label(RichText::new(if self.sync_cfg.openrgb.is_empty() { "Not used" } else { "Not running" }).color(MUTED));
                }
                ui.add_space(8.0);
                ui.hyperlink_to("Get OpenRGB", "https://openrgb.org");
            });
        });
    }

    /// A device that light sync can drive, with what to do with it.
    pub(super) fn target_row(&mut self, ui: &mut egui::Ui, t: &TargetInfo) {
        ui.push_id(&t.id, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(38.0);
                let mut choice = self.sync_cfg.choice(&t.id, t.source);
                if segmented(ui, &mut choice, &[(Choice::Sync, "Sync".into()), (Choice::Off, "Off".into()), (Choice::Own, "Own".into())]) {
                    self.sync_cfg.chosen.insert(t.id.clone(), choice);
                    self.set_sync();
                }
                ui.add_space(4.0);
                ui.label(icon_text(art::glyph(t.kind), 16.0).color(MUTED));
                ui.label(&t.name);
                hint(ui, &format!("{}  ·  {} light{}", t.source.label(), t.leds, if t.leds == 1 { "" } else { "s" }));
                if let Some(why) = t.paused.as_ref().filter(|_| choice != Choice::Own && self.sync_cfg.enabled) {
                    ui.label(RichText::new(why).size(13.0).color(INFO));
                }
            });
        });
    }
}

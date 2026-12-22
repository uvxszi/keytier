//! Start page: every device at a glance.

use super::shell::{device_line, short_name};
use super::*;

impl App {
    pub(super) fn home_page(&mut self, ui: &mut egui::Ui) {
        ui.label(title("Your devices", 24.0));
        ui.add_space(12.0);
        if self.devices.is_empty() {
            self.empty_state(ui);
        } else {
            self.device_cards(ui);
        }
        let silent = self.control.silent.clone();
        if !silent.is_empty() {
            ui.add_space(6.0);
            notice(
                ui,
                WARN,
                icon::WARNING,
                &format!(
                    "Plugged in but not answering: {}. If it is wireless, switch it on or wake it up. Otherwise close other programs that use it.",
                    silent.join(", ")
                ),
            );
        }
        ui.add_space(6.0);
        self.sync_strip(ui);
        self.other_hardware(ui);
    }

    fn device_cards(&mut self, ui: &mut egui::Ui) {
        let gap = 14.0;
        let w = ui.available_width() - 2.0;
        let cols = ((w + gap) / (290.0 + gap)).floor().max(1.0);
        let size = Vec2::new(((w - gap * (cols - 1.0)) / cols).floor().min(420.0), 236.0);
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for d in &self.devices {
                let (rect, resp) = area(ui, size, Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, d.model.name));
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let p = ui.painter();
                let edge = if resp.hovered() { OUTLINE } else { BORDER };
                p.rect(rect, 12.0, if resp.hovered() { CARD_HI } else { CARD }, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
                let stage = Rect::from_min_max(rect.min + Vec2::splat(8.0), Pos2::new(rect.right() - 8.0, rect.bottom() - 62.0));
                p.rect_filled(stage, 8.0, STAGE);
                self.draw_device(ui, stage.shrink2(Vec2::new(20.0, 16.0)), d, &d.layout());
                let (x, wide) = (rect.left() + 16.0, rect.width() - 32.0);
                line(ui, Pos2::new(x, rect.bottom() - 51.0), wide, short_name(d), semi(15.0), TEXT);
                let (text, col) = device_line(d);
                line(ui, Pos2::new(x, rect.bottom() - 29.0), wide, &text, FontId::proportional(13.0), col);
                focus_ring(ui, &resp, rect);
                if resp.clicked() {
                    open = Some(d.key.clone());
                }
            }
        });
        if let Some(k) = open {
            self.select_device(k);
        }
    }

    fn sync_strip(&mut self, ui: &mut egui::Ui) {
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 330.0).max(200.0));
                    ui.label(title("Light sync", 16.0));
                    let n = self.targets().iter().filter(|t| t.on).count();
                    let text = if self.sync_cfg.enabled && self.sync_cfg.effect == SyncEffect::Off {
                        format!("Keeping {n} device{} dark", if n == 1 { "" } else { "s" })
                    } else if self.sync_cfg.enabled {
                        format!("{} across {n} device{}", self.sync_cfg.effect.label(), if n == 1 { "" } else { "s" })
                    } else {
                        "One effect flowing across all your RGB gear, whatever the brand.".into()
                    };
                    hint(ui, &text);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Set up").clicked() {
                        self.page = Page::Sync;
                    }
                    ui.add_space(8.0);
                    if switch(ui, &mut self.sync_cfg.enabled, "On").changed() {
                        self.set_sync();
                    }
                    ui.add_space(8.0);
                    self.strip_preview(ui, Vec2::new(ui.available_width().min(170.0), 14.0));
                });
            });
        });
    }

    /// A row of lights running the light sync effect.
    pub(super) fn strip_preview(&self, ui: &mut egui::Ui, size: Vec2) {
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        let t = self.clock(ui.ctx(), self.sync_cfg.enabled && self.sync_cfg.effect.moves());
        let n = (r.width() / 14.0) as usize;
        let k = if self.sync_cfg.enabled { 1.0 } else { 0.35 };
        for i in 0..n {
            let x = (i as f32 + 0.5) / n as f32;
            let c = rgb(self.sync_cfg.color_at(x, 0.5, t)).gamma_multiply(k);
            let at = Pos2::new(r.left() + x * r.width(), r.center().y);
            ui.painter().circle_filled(at, 6.5, c.gamma_multiply(0.2));
            ui.painter().circle_filled(at, 3.6, c);
        }
    }

    fn other_hardware(&mut self, ui: &mut egui::Ui) {
        let others: Vec<TargetInfo> = self.targets().into_iter().filter(|t| t.source != Source::Razer).collect();
        if others.is_empty() {
            return;
        }
        card(ui, "Other RGB hardware", |ui| {
            for t in &others {
                self.target_row(ui, t);
            }
        });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        card(ui, "Looking for Razer devices…", |ui| {
            hint(
                ui,
                "Plug one in, or switch on a wireless one. It shows up here within a few seconds. Bluetooth isn't supported: use the cable or the USB receiver.",
            );
        });
    }
}

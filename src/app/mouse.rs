//! Mouse pages: DPI, buttons, polling, scroll wheel.

use super::*;

impl App {
    pub(super) fn tab_sensitivity(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        let max = dev.model.max_dpi as f32;
        card(ui, "DPI stages", |ui| {
            hint(ui, "The DPI button cycles through these. The highlighted stage is active now. Up to 5 stages.");
            ui.add_space(6.0);
            let mut changed = false;
            if switch(ui, &mut self.dpi_xy, "Separate X and Y sensitivity").changed()
                && !self.dpi_xy {
                    for s in &mut self.dpi_stages {
                        s.1 = s.0;
                    }
                    changed = true;
                }
            ui.add_space(8.0);
            let mut remove = None;
            let n = self.dpi_stages.len();
            for i in 0..n {
                ui.horizontal(|ui| {
                    let active = self.dpi_active == i;
                    let dot = egui::Button::new(
                        RichText::new(format!("{}", i + 1)).color(if active { Color32::BLACK } else { TEXT }),
                    )
                    .fill(if active { accent() } else { CARD_HI })
                    .corner_radius(14.0)
                    .min_size(Vec2::new(28.0, 28.0));
                    if ui.add(dot).on_hover_text("Make this the active stage").clicked() && !active {
                        self.dpi_active = i;
                        changed = true;
                    }
                    ui.add_space(6.0);
                    let axes: &[(usize, &str)] = if self.dpi_xy { &[(0, "X"), (1, "Y")] } else { &[(0, "")] };
                    let width = if self.dpi_xy {
                        ((ui.available_width() - 290.0) / 2.0).max(110.0)
                    } else {
                        (ui.available_width() - 150.0).max(160.0)
                    };
                    for (axis, name) in axes {
                        if !name.is_empty() {
                            ui.label(RichText::new(*name).color(MUTED));
                        }
                        let mut v = if *axis == 0 { self.dpi_stages[i].0 } else { self.dpi_stages[i].1 } as f32;
                        bright_slider(ui);
                        ui.spacing_mut().slider_width = width;
                        let s = ui.add(egui::Slider::new(&mut v, 100.0..=max).logarithmic(true).step_by(50.0).show_value(false));
                        let dv = ui.add_sized(
                            [92.0, 30.0],
                            egui::DragValue::new(&mut v).range(100.0..=max).speed(10.0).suffix(" DPI").fixed_decimals(0),
                        );
                        if s.changed() || dv.changed() {
                            let val = ((v / 50.0).round() * 50.0).clamp(100.0, max) as u16;
                            if *axis == 0 {
                                self.dpi_stages[i].0 = val;
                                if !self.dpi_xy {
                                    self.dpi_stages[i].1 = val;
                                }
                            } else {
                                self.dpi_stages[i].1 = val;
                            }
                            changed = true;
                        }
                    }
                    if n > 1 && ui.add(egui::Button::new(icon_text(icon::CLOSE, 12.0).color(MUTED)).frame(false)).on_hover_text("Remove stage").clicked() {
                        remove = Some(i);
                    }
                });
                ui.add_space(4.0);
            }
            if let Some(i) = remove {
                self.dpi_stages.remove(i);
                if self.dpi_active >= self.dpi_stages.len() {
                    self.dpi_active = self.dpi_stages.len() - 1;
                } else if self.dpi_active > i {
                    self.dpi_active -= 1;
                }
                changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.dpi_stages.len() < 5 && ui.add(egui::Button::new("Add stage")).clicked() {
                    let last = self.dpi_stages.last().copied().unwrap_or((800, 800));
                    let next = ((last.0 as u32 * 2).min(max as u32) as u16, (last.1 as u32 * 2).min(max as u32) as u16);
                    self.dpi_stages.push(next);
                    changed = true;
                }
                if !dev.model.default_dpi.is_empty()
                    && ui
                        .add(egui::Button::new("Factory stages"))
                        .on_hover_text(format!("{:?}", dev.model.default_dpi))
                        .clicked()
                {
                    self.ask_reset(dev, Scope::DPI, "DPI stages");
                }
            });
            if changed && !self.dpi_stages.is_empty() {
                self.send_soon(Op::SetDpi { stages: self.dpi_stages.clone(), active: self.dpi_active }, 350);
            }
        });
    }

    pub(super) fn smart_tracking_card(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        let Some(level) = dev.smart_tracking else { return };
        card(ui, "Lift-off distance (Smart Tracking)", |ui| {
            hint(
                ui,
                "How high you can lift the mouse before the sensor stops tracking. The sensor adapts to your mouse pad by itself. Applies to all profiles.",
            );
            ui.add_space(6.0);
            let mut l = level;
            let opts = [(0u8, "Off".to_string()), (1, "Low".into()), (2, "Medium".into()), (3, "High".into())];
            if segmented(ui, &mut l, &opts) {
                self.send_now(Op::SetSmartTracking(l));
            }
        });
    }

    // ---------------------------------------------------------- performance
    pub(super) fn tab_performance(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        if let Some((pct, charging)) = dev.battery {
            card(ui, "Battery", |ui| {
                let text = format!("{pct}%{}", if charging { ", charging" } else { "" });
                meter(ui, pct as f32 / 100.0, &text, pct <= 15 && !charging);
                if let Some(secs) = dev.sleep_secs {
                    ui.add_space(10.0);
                    let mut min = (secs as f32 / 60.0).round().clamp(1.0, 15.0);
                    ui.set_max_width(520.0);
                    if wide_slider(ui, &mut min, 1.0..=15.0, "Sleep when unused for", " min") {
                        self.send_soon(Op::SetSleep(min as u16 * 60), 400);
                    }
                }
            });
        }
        if let Some(mut rate) = dev.polling {
            card(ui, "Polling rate", |ui| {
                hint(ui, "How often the device reports to the PC. Higher means lower latency and slightly more CPU use.");
                ui.add_space(8.0);
                let opts: Vec<(u16, String)> = dev.model.polling.iter().map(|r| (*r, format!("{r} Hz"))).collect();
                if segmented(ui, &mut rate, &opts) {
                    self.send_now(Op::SetPolling(rate));
                }
                if rate >= 4000 {
                    hint(ui, "4000 and 8000 Hz need a USB port directly on the PC, not a hub.");
                }
            });
        }
        if dev.scroll_free_spin.is_some() || dev.smart_reel.is_some() || dev.scroll_accel.is_some() {
            card(ui, "Scroll wheel", |ui| {
                if let Some(mut free) = dev.scroll_free_spin {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Mode").color(MUTED));
                        ui.add_space(8.0);
                        if segmented(ui, &mut free, &[(false, "Tactile".into()), (true, "Free spin".into())]) {
                            self.send_now(Op::SetScroll { free_spin: Some(free), smart_reel: None, accel: None });
                        }
                    });
                    ui.add_space(8.0);
                }
                if let Some(mut sr) = dev.smart_reel
                    && switch(ui, &mut sr, "Smart-reel")
                        .on_hover_text("Switches to free spin automatically when you scroll fast.")
                        .changed()
                    {
                        self.send_now(Op::SetScroll { free_spin: None, smart_reel: Some(sr), accel: None });
                    }
                if let Some(mut acc) = dev.scroll_accel
                    && switch(ui, &mut acc, "Scroll acceleration").changed() {
                        self.send_now(Op::SetScroll { free_spin: None, smart_reel: None, accel: Some(acc) });
                    }
            });
        }
    }

    // -------------------------------------------------------------- buttons
    pub(super) fn tab_buttons(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        // Models that weren't checked list only buttons that answered.
        let buttons: Vec<_> = dev.model.buttons.iter().filter(|b| dev.buttons.contains_key(&b.id)).collect();
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(title("Buttons", 16.0));
                ui.add_space(8.0);
                hint(ui, "Click a button on the mouse or in the list. Right-click or Delete resets it.");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let changed = buttons.iter().any(|b| dev.buttons[&b.id] != (b.default)());
                    if ui.add_enabled(changed, egui::Button::new("Reset all")).clicked() {
                        self.ask_reset(dev, Scope::BINDINGS, "all buttons");
                    }
                });
            });
            ui.add_space(8.0);
            let mut pick = None;
            ui.horizontal_top(|ui| {
                let (stage, _) = ui.allocate_exact_size(Vec2::new(300.0, 440.0), Sense::hover());
                ui.painter().rect_filled(stage, 10.0, STAGE);
                let area = stage.shrink2(Vec2::new(36.0, 26.0));
                self.draw_device(ui, area, dev, &[]);
                let m = art::mouse_rect(area);
                let mut hot = ui.data(|d| d.get_temp::<u8>(egui::Id::new("hot_button")));
                let from_list = hot;
                for b in &buttons {
                    let Some((x, y)) = art::mouse_spot(b.id) else { continue };
                    let at = Pos2::new(m.center().x + x * m.width() / 2.0, m.top() + y * m.height());
                    let r = Rect::from_center_size(at, Vec2::splat(24.0));
                    // The list next to it has the same controls for keyboard users.
                    let sense = Sense::CLICK - Sense::FOCUSABLE;
                    let resp = ui.interact(r, ui.id().with(("spot", b.id)), sense).on_hover_text(b.name);
                    if resp.hovered() {
                        hot = Some(b.id);
                    }
                    if resp.clicked() {
                        pick = Some(b.id);
                    }
                    let on = self.editor.target == Some(b.id) || from_list == Some(b.id) || resp.hovered();
                    let changed = dev.buttons[&b.id] != (b.default)();
                    let p = ui.painter();
                    let fill = if on { accent() } else { Color32::from_rgb(0x12, 0x14, 0x18) };
                    let edge = if on || changed { accent() } else { MUTED };
                    p.circle(at, if on { 8.0 } else { 6.0 }, fill, Stroke::new(2.0_f32, edge));
                }
                ui.add_space(8.0);
                let mut over = None;
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    for b in &buttons {
                        self.button_row(ui, dev, b, hot, &mut over, &mut pick);
                    }
                });
                ui.data_mut(|d| match over {
                    Some(id) => d.insert_temp(egui::Id::new("hot_button"), id),
                    None => d.remove::<u8>(egui::Id::new("hot_button")),
                });
            });
            if let Some(b) = buttons.iter().find(|b| pick == Some(b.id)) {
                if self.editor.target == Some(b.id) {
                    self.editor = ActionEditor::default();
                } else {
                    self.editor.load(b.id, &dev.buttons[&b.id], &(b.default)());
                }
            }
        });
    }

    fn button_row(
        &mut self,
        ui: &mut egui::Ui,
        dev: &DeviceState,
        b: &crate::models::Button,
        hot: Option<u8>,
        over: &mut Option<u8>,
        pick: &mut Option<u8>,
    ) {
        let current = dev.buttons[&b.id].clone();
        let default = (b.default)();
        let selected = self.editor.target == Some(b.id);
        let (rect, resp) = area(ui, Vec2::new(ui.available_width(), 34.0), Sense::click());
        let mut label = current.label();
        if current.needs_synapse() {
            label += " (needs Synapse)";
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, format!("{}: {label}", b.name)));
        if resp.hovered() || resp.has_focus() {
            *over = Some(b.id);
        }
        let lit = resp.hovered() || hot == Some(b.id);
        let p = ui.painter();
        p.rect_filled(rect, 7.0, if selected { CARD_HI } else if lit { CARD_HI.gamma_multiply(0.7) } else { Color32::TRANSPARENT });
        focus_ring(ui, &resp, rect);
        p.text(rect.left_center() + Vec2::new(12.0, 0.0), Align2::LEFT_CENTER, b.name, FontId::proportional(14.0), TEXT);
        let col = if current == default { MUTED } else { accent() };
        p.text(rect.right_center() - Vec2::new(12.0, 0.0), Align2::RIGHT_CENTER, label, FontId::proportional(14.0), col);
        if resp.clicked() {
            *pick = Some(b.id);
        }
        let mut reset = resp.has_focus() && ui.input(|i| i.key_pressed(Key::Delete));
        resp.context_menu(|ui| {
            if ui.button(format!("Reset to default ({})", default.label())).clicked() {
                reset = true;
                ui.close();
            }
            if ui.button("Disable").clicked() {
                self.send_now(Op::SetButton { id: b.id, action: Action::Disabled });
                ui.close();
            }
        });
        if reset && current != default {
            self.send_now(Op::SetButton { id: b.id, action: default.clone() });
            self.editor = ActionEditor::default();
        }
        if selected {
            let margin = Margin { left: 12, right: 12, top: 6, bottom: 12 };
            egui::Frame::NONE.fill(PANEL).corner_radius(8.0).inner_margin(margin).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if b.id == 1 {
                    let t = "This is your left click. If a change goes wrong, press Ctrl+Z, or use Tab and Enter to undo it.";
                    ui.label(RichText::new(t).size(13.0).color(WARN));
                }
                if let Some(action) = self.action_editor(ui, dev, &default, true) {
                    self.send_now(Op::SetButton { id: b.id, action });
                }
            });
        }
    }
}

//! Keyboard pages: actuation, rapid trigger, Snap Tap, remapping, gaming mode.

use super::editor::egui_key_to_hid;
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum BoardMode {
    Actuation,
    Remap,
}

impl App {
    /// Draws the keyboard. Returns the key that was activated (click / Enter).
    pub(super) fn keyboard(&mut self, ui: &mut egui::Ui, dev: &DeviceState, mode: BoardMode) -> Option<u8> {
        let (min_x, min_y, max_x, max_y) = self.layout.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, k| {
            (a.0.min(k.x), a.1.min(k.y), a.2.max(k.x + k.w), a.3.max(k.y + k.h))
        });
        let unit = ((ui.available_width() - 4.0) / (max_x - min_x)).clamp(26.0, 58.0);
        let size = Vec2::new((max_x - min_x) * unit, (max_y - min_y) * unit);
        let (board, _) = ui.allocate_exact_size(size, Sense::hover());
        let pointer = ui.input(|i| i.pointer.clone());
        let mut clicked = None;
        let mut reset = None;
        if !pointer.primary_down() {
            self.drag_paint = None;
        }
        let layer_map = dev.layer(self.layer);
        let key_rect = |k: &KeyCap| {
            Rect::from_min_size(board.min + Vec2::new((k.x - min_x) * unit, (k.y - min_y) * unit), Vec2::new(k.w * unit, k.h * unit))
        };
        let is_dial = |k: &KeyCap| matches!(k.shape, Shape::DialLeft | Shape::DialPress | Shape::DialRight);
        // The dial is one circle; its three parts are vertical slices of it.
        let dial = self.layout.iter().filter(|k| is_dial(k)).map(key_rect).reduce(|a, b| a.union(b)).map(|d| d.shrink(2.0));
        for k in &self.layout {
            let r = if is_dial(k) { key_rect(k) } else { key_rect(k).shrink(2.0) };
            let enabled = match mode {
                BoardMode::Actuation => k.analog,
                BoardMode::Remap => k.remappable,
            };
            let id = ui.id().with(("key", k.id));
            let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
            let resp = ui.interact(r, id, sense);
            let hovered = pointer.hover_pos().is_some_and(|p| r.contains(p));
            let default = if self.layer == 1 { k.fn_default() } else { k.default.clone() };

            if enabled {
                let keyboard_click = resp.clicked() && !resp.clicked_by(PointerButton::Primary);
                match mode {
                    BoardMode::Actuation if self.snap_pick.is_some() => {
                        if resp.clicked() {
                            clicked = Some(k.id);
                        }
                    }
                    BoardMode::Actuation => {
                        if keyboard_click {
                            if !self.sel_keys.remove(&k.id) {
                                self.sel_keys.insert(k.id);
                            }
                        } else {
                            if resp.is_pointer_button_down_on() && self.drag_paint.is_none() {
                                let add = !self.sel_keys.contains(&k.id);
                                self.drag_paint = Some(add);
                            }
                            if let Some(add) = self.drag_paint
                                && hovered && pointer.primary_down() {
                                    if add {
                                        self.sel_keys.insert(k.id);
                                    } else {
                                        self.sel_keys.remove(&k.id);
                                    }
                                }
                        }
                    }
                    BoardMode::Remap => {
                        if resp.clicked() {
                            clicked = Some(k.id);
                        }
                        if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Delete)) {
                            reset = Some((k.id, default.clone()));
                        }
                        let label = k.name;
                        resp.context_menu(|ui| {
                            ui.label(RichText::new(label));
                            if ui.button(format!("Reset to default ({})", default.label())).clicked() {
                                reset = Some((k.id, default.clone()));
                                ui.close();
                            }
                            if ui.button("Disable key").clicked() {
                                reset = Some((k.id, Action::Disabled));
                                ui.close();
                            }
                        });
                    }
                }
            }

            let selected = match mode {
                BoardMode::Actuation => {
                    self.sel_keys.contains(&k.id)
                        || dev.snap_tap.is_some_and(|s| self.snap_pick.is_some() && (s.key1 == k.id || s.key2 == k.id))
                }
                BoardMode::Remap => self.editor.target == Some(k.id),
            };
            let analog = dev.analog.get(&k.id);
            let current = layer_map.get(&k.id);
            let remapped = current.is_some_and(|a| *a != default);

            let mut fill = if !enabled {
                Color32::from_rgb(0x18, 0x1a, 0x1e)
            } else if hovered {
                Color32::from_rgb(0x2c, 0x31, 0x39)
            } else {
                CARD_HI
            };
            if mode == BoardMode::Actuation && enabled
                && let Some(a) = analog {
                    // shallow = bright accent, deep = dim
                    let t = ((a.actuation - 0.1) / 3.9).clamp(0.0, 1.0);
                    let tint = lerp_color(accent().lerp_to_gamma(CARD_HI, 0.45), CARD_HI, t);
                    fill = if hovered { tint.gamma_multiply(1.25) } else { tint };
                }
            let stroke = if resp.has_focus() {
                Stroke::new(2.5_f32, FOCUS)
            } else if selected {
                Stroke::new(2.0_f32, accent())
            } else if mode == BoardMode::Remap && remapped {
                Stroke::new(1.5_f32, WARN)
            } else {
                Stroke::new(1.0_f32, BORDER)
            };
            let p = ui.painter();
            let fs = (unit * 0.27).clamp(8.0, 12.5);
            let label_col = if enabled { MUTED } else { Color32::from_rgb(0x55, 0x5a, 0x62) };
            if k.shape != Shape::Key {
                // Round buttons and the dial: draw the real shape, explain on hover.
                let what = current.unwrap_or(&default).label();
                resp.clone().on_hover_text(format!("{}\n{}", k.name, what));
                let ring = if stroke.color == BORDER { Stroke::new(1.5_f32, Color32::from_rgb(0x4a, 0x52, 0x5e)) } else { stroke };
                match k.shape {
                    Shape::Round => {
                        let rad = r.width().min(r.height()) / 2.0;
                        p.circle(r.center(), rad, fill, ring);
                        let glyph = if k.label.is_empty() {
                            if k.id == crate::models::dial::SIDE_LEFT { "1" } else { "2" }
                        } else {
                            k.label
                        };
                        p.text(r.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(fs), label_col);
                    }
                    _ => {
                        let d = dial.unwrap_or(r);
                        let (c, rad) = (d.center(), d.width().min(d.height()) / 2.0);
                        let clip = p.with_clip_rect(r);
                        clip.circle_filled(c, rad, fill);
                        clip.circle_stroke(c, rad, ring);
                        // knurled edge
                        clip.circle_stroke(c, rad - 4.0, Stroke::new(1.0_f32, Color32::from_rgb(0x33, 0x38, 0x40)));
                        let edge = |x: f32| {
                            let dx = (x - c.x).abs().min(rad);
                            let dy = (rad * rad - dx * dx).sqrt();
                            [Pos2::new(x, c.y - dy + 2.0), Pos2::new(x, c.y + dy - 2.0)]
                        };
                        let thin = Stroke::new(1.0_f32, Color32::from_rgb(0x50, 0x58, 0x64));
                        match k.shape {
                            Shape::DialLeft => {
                                p.line_segment(edge(r.right()), thin);
                            }
                            Shape::DialRight => {
                                p.line_segment(edge(r.left()), thin);
                            }
                            _ => {}
                        }
                        let glyph = match k.shape {
                            Shape::DialLeft => "⟲",
                            Shape::DialRight => "⟳",
                            _ => "⏺",
                        };
                        p.text(Pos2::new(r.center().x, c.y), Align2::CENTER_CENTER, glyph, FontId::proportional(fs + 3.0), label_col);
                    }
                }
                continue;
            }
            p.rect(r, CornerRadius::same(5), fill, stroke, StrokeKind::Inside);
            p.text(r.left_top() + Vec2::new(4.0, 3.0), Align2::LEFT_TOP, k.label, FontId::proportional(fs), label_col);
            match mode {
                BoardMode::Actuation => {
                    if let Some(a) = analog.filter(|_| enabled) {
                        p.text(
                            Pos2::new(r.center().x, r.bottom() - unit * 0.05),
                            Align2::CENTER_BOTTOM,
                            format!("{:.1}", a.actuation),
                            FontId::proportional(fs + 1.0),
                            TEXT,
                        );
                        if a.rt_enabled {
                            p.text(r.right_bottom() - Vec2::new(4.0, 3.0), Align2::RIGHT_BOTTOM, "RT", FontId::proportional(fs - 1.0), accent());
                        }
                    }
                }
                BoardMode::Remap => {
                    if let Some(a) = current.filter(|_| remapped) {
                        let mut s = a.short();
                        if s.chars().count() > 7 {
                            s = s.chars().take(6).collect::<String>() + "…";
                        }
                        p.text(r.center() + Vec2::new(0.0, fs * 0.45), Align2::CENTER_CENTER, s, FontId::proportional(fs), WARN);
                    } else if self.layer == 1 && *current.unwrap_or(&default) != k.default {
                        // Show what Fn+key does when it differs from the key itself.
                        let mut s = current.unwrap_or(&default).short();
                        if s.chars().count() > 7 {
                            s = s.chars().take(6).collect::<String>() + "…";
                        }
                        p.text(r.center() + Vec2::new(0.0, fs * 0.45), Align2::CENTER_CENTER, s, FontId::proportional(fs), INFO);
                    }
                }
            }
        }
        if let Some((id, action)) = reset {
            self.send_now(Op::SetKey { id, layer: self.layer, action });
            self.editor = ActionEditor::default();
        }
        clicked
    }

    pub(super) fn tab_actuation(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        let picking = self.snap_pick;
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                if let Some(slot) = picking {
                    ui.label(RichText::new(format!("Pick Snap Tap key {slot}")).font(semi(16.0)).color(WARN));
                    hint(ui, "Click a key below, or press it on your keyboard. Esc cancels.");
                } else {
                    ui.label(RichText::new("Select keys").font(semi(16.0)).color(TEXT));
                    ui.add_space(8.0);
                    hint(ui, "Click, drag, or Enter on a focused key. Nothing selected = all keys.");
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Clear").clicked() {
                        self.sel_keys.clear();
                    }
                    if ui.button("All").clicked() {
                        self.sel_keys = self.layout.iter().filter(|k| k.analog).map(|k| k.id).collect();
                    }
                    if ui.button("WASD").clicked() {
                        self.sel_keys = [18, 31, 32, 33].into_iter().collect();
                    }
                });
            });
            ui.add_space(10.0);
            if let Some(id) = self.keyboard(ui, dev, BoardMode::Actuation) {
                self.pick_snap_key(dev, id);
            }
        });
        // Physical key press while picking a Snap Tap key.
        if self.snap_pick.is_some() {
            let pressed = ui.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, .. } => egui_key_to_hid(*key),
                    _ => None,
                })
            });
            if let Some(u) = pressed
                && let Some(k) = self.layout.iter().find(|k| k.analog && k.default == Action::Key { mods: 0, usage: u }) {
                    let id = k.id;
                    self.pick_snap_key(dev, id);
                }
        }

        let targets: Vec<u8> = if self.sel_keys.is_empty() {
            self.layout.iter().filter(|k| k.analog).map(|k| k.id).collect()
        } else {
            self.sel_keys.iter().copied().collect()
        };
        let scope = if self.sel_keys.is_empty() {
            "all keys".to_string()
        } else {
            format!("{} selected key{}", targets.len(), if targets.len() == 1 { "" } else { "s" })
        };

        // When the selection changes, show that key's current values.
        if let Some(first) = self.sel_keys.iter().next()
            && let Some(a) = dev.analog.get(first)
                && self.pending.is_empty() && self.last_edit.elapsed() > Duration::from_millis(1200) {
                    self.act_mm = a.actuation.max(0.1);
                    self.rt_on = a.rt_enabled;
                    if a.rt_down > 0.0 {
                        self.rt_down = a.rt_down;
                    }
                    if a.rt_up > 0.0 {
                        self.rt_up = a.rt_up;
                    }
                }

        ui.columns(2, |cols| {
            card(&mut cols[0], "Actuation point", |ui| {
                hint(ui, &format!("How far a key travels before it registers. Applies to {scope}."));
                ui.add_space(8.0);
                bright_slider(ui);
                ui.spacing_mut().slider_width = ui.available_width() - 90.0;
                let s = ui.add(egui::Slider::new(&mut self.act_mm, 0.1..=4.0).step_by(0.1).fixed_decimals(1).suffix(" mm"));
                ui.horizontal(|ui| {
                    hint(ui, "0.1 mm = hair trigger");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| hint(ui, "4.0 mm = full press"));
                });
                if s.changed() {
                    self.send_soon(Op::SetActuation { keys: targets.clone(), mm: self.act_mm }, 400);
                }
                ui.add_space(4.0);
                if ui.horizontal(|ui| ui.button(format!("Default ({DEFAULT_ACTUATION:.1} mm)"))).inner.clicked() {
                    self.act_mm = DEFAULT_ACTUATION;
                    self.send_now(Op::SetActuation { keys: targets.clone(), mm: DEFAULT_ACTUATION });
                }
            });
            card(&mut cols[1], "Rapid trigger", |ui| {
                hint(ui, &format!("Key resets as soon as it starts moving up. Applies to {scope}."));
                ui.add_space(8.0);
                let mut changed = switch(ui, &mut self.rt_on, "Enable rapid trigger").changed();
                ui.add_enabled_ui(self.rt_on, |ui| {
                    bright_slider(ui);
                    ui.spacing_mut().slider_width = ui.available_width() - 160.0;
                    egui::Grid::new("rt_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label(RichText::new("Press").color(MUTED)).on_hover_text("Movement down needed to re-activate");
                        changed |= ui
                            .add(egui::Slider::new(&mut self.rt_down, 0.1..=2.5).step_by(0.1).fixed_decimals(1).suffix(" mm"))
                            .changed();
                        ui.end_row();
                        ui.label(RichText::new("Release").color(MUTED)).on_hover_text("Movement up needed to reset");
                        changed |= ui
                            .add(egui::Slider::new(&mut self.rt_up, 0.1..=2.5).step_by(0.1).fixed_decimals(1).suffix(" mm"))
                            .changed();
                        ui.end_row();
                    });
                });
                if changed {
                    self.send_soon(
                        Op::SetRapidTrigger { keys: targets.clone(), enabled: self.rt_on, down: self.rt_down, up: self.rt_up },
                        400,
                    );
                }
                if let Some(mut c) = dev.continuous_rt {
                    ui.add_space(6.0);
                    if switch(ui, &mut c, "Continuous rapid trigger")
                        .on_hover_text("Rapid trigger keeps working until the key is fully released, not just below the actuation point.")
                        .changed()
                    {
                        self.send_now(Op::SetContinuousRt(c));
                    }
                }
            });
        });

        if let Some(st) = dev.snap_tap {
            card(ui, "Snap Tap", |ui| {
                hint(
                    ui,
                    "When both keys are held, only the one pressed last counts (great for A/D strafing). Fn + Left Shift toggles it on the keyboard.",
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let mut on = st.enabled;
                    if switch(ui, &mut on, "Enable Snap Tap").changed() {
                        self.send_now(Op::SetSnapTap(SnapTap { enabled: on, ..st }));
                    }
                    ui.add_space(16.0);
                    for slot in [1u8, 2] {
                        let id = if slot == 1 { st.key1 } else { st.key2 };
                        let name = self.layout.iter().find(|k| k.id == id).map(|k| k.label).unwrap_or("?");
                        let picking = self.snap_pick == Some(slot);
                        let b = egui::Button::new(
                            RichText::new(if picking { "Press a key…".to_string() } else { format!("Key {slot}: {name}") })
                                .color(if picking { Color32::BLACK } else { TEXT }),
                        )
                        .fill(if picking { WARN } else { CARD_HI })
                        .min_size(Vec2::new(110.0, 28.0));
                        if ui.add(b).on_hover_text("Click, then pick a key on the keyboard above").clicked() {
                            self.snap_pick = if picking { None } else { Some(slot) };
                        }
                    }
                });
            });
        }
    }

    pub(super) fn pick_snap_key(&mut self, dev: &DeviceState, id: u8) {
        let (Some(slot), Some(st)) = (self.snap_pick, dev.snap_tap) else { return };
        let mut new = st;
        if slot == 1 {
            new.key1 = id;
        } else {
            new.key2 = id;
        }
        self.snap_pick = None;
        if new.key1 == new.key2 {
            self.status = Some(("Snap Tap needs two different keys".into(), true, Instant::now()));
            return;
        }
        if new != st {
            self.send_now(Op::SetSnapTap(new));
        }
    }

    pub(super) fn tab_keys(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        card(ui, "", |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Remap keys").font(semi(16.0)).color(TEXT));
                ui.add_space(8.0);
                if dev.model.fn_layer {
                    let mut layer = self.layer;
                    if segmented(ui, &mut layer, &[(0, "Standard".into()), (1, "Fn layer (hold Fn)".into())]) {
                        self.layer = layer;
                        self.editor = ActionEditor::default();
                    }
                    ui.add_space(8.0);
                }
                if ui.available_width() > 420.0 {
                    hint(ui, "Orange = changed. Del / right-click = reset.");
                }
                let layer = self.layer;
                let any = self.layout.iter().any(|k| {
                    let def = if layer == 1 { k.fn_default() } else { k.default.clone() };
                    k.remappable && dev.layer(layer).get(&k.id).is_some_and(|a| *a != def)
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let what = if layer == 1 { "Reset Fn layer" } else { "Reset all keys" };
                    if ui.add_enabled(any, egui::Button::new(what)).clicked() {
                        let ops: Vec<Op> = self
                            .layout
                            .iter()
                            .filter_map(|k| {
                                let def = if layer == 1 { k.fn_default() } else { k.default.clone() };
                                (k.remappable && dev.layer(layer).get(&k.id).is_some_and(|a| *a != def))
                                    .then_some(Op::SetKey { id: k.id, layer, action: def })
                            })
                            .collect();
                        let n = ops.len();
                        self.ask(
                            &format!("{what}?"),
                            &format!("{n} key(s) go back to their factory function. You can undo with Ctrl+Z."),
                            &dev.key,
                            ops,
                            what,
                        );
                    }
                });
            });
            ui.add_space(10.0);
            if let Some(id) = self.keyboard(ui, dev, BoardMode::Remap) {
                if self.editor.target == Some(id) {
                    self.editor = ActionEditor::default();
                } else if let Some(k) = self.layout.iter().find(|k| k.id == id) {
                    let def = if self.layer == 1 { k.fn_default() } else { k.default.clone() };
                    let cur = dev.layer(self.layer).get(&id).cloned().unwrap_or(def.clone());
                    self.editor.load(id, &cur, &def);
                }
            }
        });
        if let Some(id) = self.editor.target
            && let Some(k) = self.layout.iter().find(|k| k.id == id) {
                let default = if self.layer == 1 { k.fn_default() } else { k.default.clone() };
                let name = if self.layer == 1 { format!("Fn + {}", k.name) } else { k.name.to_string() };
                let cur = dev.layer(self.layer).get(&id).cloned();
                let is_enter_esc = matches!(k.default, Action::Key { usage: 0x28 | 0x29, .. });
                card(ui, &format!("Key: {name}"), |ui| {
                    if let Some(c) = &cur {
                        let mut t = format!("Currently: {}", c.label());
                        if c.needs_synapse() {
                            t += "  — only works while Synapse runs";
                        }
                        hint(ui, &t);
                    }
                    if is_enter_esc && self.layer == 0 {
                        ui.label(RichText::new("Careful: this is Enter/Esc. Ctrl+Z or the mouse can undo a mistake.").size(13.0).color(WARN));
                    }
                    ui.add_space(6.0);
                    let layer = self.layer;
                    if let Some(action) = self.action_editor(ui, dev, &default, false) {
                        self.send_now(Op::SetKey { id, layer, action });
                    }
                });
            }
        self.gaming_mode_card(ui);
    }

    pub(super) fn gaming_mode_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Gaming mode", |ui| {
            hint(ui, "Blocks keys that knock you out of a game. Runs in Keytier's guardian, so it works with or without Synapse.");
            ui.add_space(6.0);
            let s = &mut self.settings;
            let mut changed = switch(ui, &mut s.gaming_mode, "Gaming mode on").changed();
            ui.add_enabled_ui(s.gaming_mode, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    changed |= switch(ui, &mut s.gm_block_win, "Disable Windows key").changed();
                    changed |= switch(ui, &mut s.gm_block_menu, "Disable Menu key").changed();
                    changed |= switch(ui, &mut s.gm_block_alt_tab, "Disable Alt+Tab").changed();
                    changed |= switch(ui, &mut s.gm_block_alt_f4, "Disable Alt+F4").changed();
                });
            });
            if changed {
                self.save_settings();
            }
        });
    }

}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

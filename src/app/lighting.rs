//! Lighting stored on the device.

use super::*;

/// Colour in an effect's little strip. The sparkling effects get a few more
/// sparks than a real row of LEDs, or the strip would be dark most of the time.
fn tile_color(l: &Lighting, x: f32, t: f32) -> Color32 {
    let rows: &[f32] = if matches!(l.effect, Effect::Reactive | Effect::Starlight) { &[0.0, 0.2, 0.4, 0.6, 0.8, 1.0] } else { &[0.5] };
    let sum = |c: Color32| c.r() as u32 + c.g() as u32 + c.b() as u32;
    rows.iter().map(|y| art::lighting_color(l, x, *y, t)).max_by_key(|c| sum(*c)).unwrap_or_default()
}

impl App {
    pub(super) fn tab_lighting(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        let model = dev.model;
        let zones: Vec<u8> = match self.light_zone {
            Some(z) => vec![z],
            None => model.zones.iter().map(|z| z.0).collect(),
        };
        if self.kept_dark(&dev.key) {
            notice(ui, accent(), icon::SYNC, "Light sync keeps this device dark right now. What you set here is stored on the device and shows when light sync is off.");
        } else if self.synced(&dev.key) {
            notice(ui, accent(), icon::SYNC, "Light sync is lighting this device right now. What you set here is stored on the device and shows when light sync is off.");
        } else if dev.held_by_software() {
            notice(ui, INFO, icon::INFO, "Synapse is drawing the lighting. What you set here is stored on the device and shows whenever Synapse isn't running.");
        } else if !dev.lighting_known {
            notice(ui, INFO, icon::INFO, "This device can't report its current lighting, so the picture starts from a default. Changes you make are sent to it.");
        }

        let mut send = false;
        let mut bright = false;
        card(ui, "", |ui| {
            let h = if model.kind.has_keys() { 210.0 } else { 230.0 };
            let (stage, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
            ui.painter().rect_filled(stage, 10.0, STAGE);
            // Show the edit right away, before the device has confirmed it.
            let mut now = dev.clone();
            for z in &zones {
                now.lighting.insert(*z, self.light.clone());
            }
            self.draw_device(ui, stage.shrink2(Vec2::new(24.0, 18.0)), &now, &self.layout);
            ui.add_space(14.0);

            if model.zones.len() > 1 {
                let mut opts: Vec<(Option<u8>, String)> = vec![(None, "All zones".into())];
                opts.extend(model.zones.iter().map(|(id, name)| (Some(*id), name.to_string())));
                if segmented(ui, &mut self.light_zone, &opts) {
                    let z = self.light_zone.unwrap_or(model.zones[0].0);
                    if let Some(l) = dev.lighting.get(&z) {
                        self.light = l.clone();
                        self.hues[0] = to_hue(l.color);
                    }
                }
                ui.add_space(10.0);
            }
            if let Effect::Other(_) = self.light.effect {
                hint(ui, &format!("Now: {}. Pick an effect to store one on the device.", self.light.effect.label()));
                ui.add_space(4.0);
            }
            let t = self.clock(ui.ctx(), true);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                use Effect::*;
                for e in [Static, Breathing, Spectrum, Wave, Reactive, Starlight, Off] {
                    // Off always works: devices without it are set to black.
                    if e != Off && !model.offers(e.code()) {
                        continue;
                    }
                    let show = Lighting { effect: e, brightness: 255, direction: self.light.direction, speed: 2, color: self.light.color };
                    if effect_tile(ui, self.light.effect == e, e.label(), |x| tile_color(&show, x, t)).clicked() {
                        if self.light.effect == Off && e != Off && self.light.brightness == 0 {
                            self.light.brightness = 255;
                        }
                        self.light.effect = e;
                        send = true;
                    }
                }
            });
            ui.add_space(14.0);
            ui.columns(2, |c| {
                let mut side = 0;
                if self.light.effect.uses_color() {
                    c[0].label(RichText::new("Color").color(MUTED));
                    send |= color_picker(&mut c[0], &mut self.light.color, &mut self.hues[0]);
                    side = 1;
                }
                let ui = &mut c[side];
                if self.light.effect != Effect::Off {
                    let mut pct = (self.light.brightness as f32 / 255.0 * 100.0).round();
                    if wide_slider(ui, &mut pct, 0.0..=100.0, "Brightness", "%") {
                        self.light.brightness = (pct / 100.0 * 255.0).round() as u8;
                        bright = true;
                    }
                    if self.light.brightness == 0 {
                        hint(ui, "At 0% this profile is dark. Synapse sometimes stores 0% while it draws the lighting itself.");
                    }
                    ui.add_space(8.0);
                }
                if self.light.effect == Effect::Wave {
                    ui.label(RichText::new("Direction").color(MUTED));
                    send |= segmented(ui, &mut self.light.direction, &[(1, "Left".into()), (2, "Right".into())]);
                }
                if matches!(self.light.effect, Effect::Reactive | Effect::Starlight) {
                    ui.label(RichText::new("Speed").color(MUTED));
                    let speeds = [(1, "Fast".into()), (2, "Medium".into()), (3, "Slow".into()), (4, "Slower".into())];
                    send |= segmented(ui, &mut self.light.speed, &speeds);
                }
            });
        });
        if send {
            if self.light.effect == Effect::Wave && self.light.speed < 5 {
                self.light.speed = 0x28;
            }
            if matches!(self.light.effect, Effect::Reactive | Effect::Starlight) && !(1..=4).contains(&self.light.speed) {
                self.light.speed = 2;
            }
            self.send_soon(Op::SetLighting { zones: zones.clone(), lighting: self.light.clone() }, 150);
        } else if bright {
            self.send_soon(Op::SetBrightness { zones: zones.clone(), brightness: self.light.brightness }, 200);
        }
        if !dev.profile_lighting.is_empty() || dev.has_profiles() {
            self.offline_lighting_card(ui, dev, &zones);
        }
        self.lighting_off_card(ui);
    }

    /// Every onboard profile keeps its own lighting, which the device loads
    /// by itself on any PC. Show it, flag what won't work offline, fix it.
    pub(super) fn offline_lighting_card(&mut self, ui: &mut egui::Ui, dev: &DeviceState, zones: &[u8]) {
        card(ui, "Lighting saved on the device", |ui| {
            hint(
                ui,
                "Each onboard profile stores its own lighting. The device loads it by itself, with no Keytier or Synapse, \
                 on this PC or any other. Switching profiles with the profile button switches the lighting too.",
            );
            ui.add_space(8.0);
            let ident = dev.ident();
            let protected = self.pins.iter().any(|p| p.device == ident);
            let mut ops: Vec<Op> = vec![];
            let zone_name = |z: u8| dev.model.zones.iter().find(|(id, _)| *id == z).map(|(_, n)| *n).unwrap_or("Zone");
            egui::Grid::new(("offline", &dev.key)).num_columns(3).spacing([16.0, 8.0]).show(ui, |ui| {
                for prof in &dev.profiles {
                    let Some(stored) = dev.profile_lighting.get(&prof.id) else { continue };
                    let active = prof.id == dev.active_profile;
                    ui.label(RichText::new(dev.profile_name(prof.id)).font(semi(14.0)).color(
                        if active { accent() } else { TEXT },
                    ));
                    ui.vertical(|ui| {
                        for (z, l) in stored {
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                                let lit = l.effect != Effect::Off && l.brightness > 0;
                                let col = if l.effect.uses_color() && lit {
                                    Color32::from_rgb(l.color[0], l.color[1], l.color[2])
                                } else if lit {
                                    Color32::from_rgb(120, 120, 140)
                                } else {
                                    Color32::from_rgb(25, 25, 28)
                                };
                                ui.painter().rect(r, 6.0, col, Stroke::new(1.0_f32, BORDER), StrokeKind::Outside);
                                let pct = (l.brightness as u32 * 100 + 127) / 255;
                                let mut text = String::new();
                                if dev.model.zones.len() > 1 {
                                    text += &format!("{}: ", zone_name(*z));
                                }
                                text += &format!("{} · {pct}%", l.effect.label());
                                ui.label(RichText::new(text).size(12.5));
                                if let Some(why) = DeviceState::offline_issue(l) {
                                    ui.label(RichText::new(why).size(13.0).color(WARN));
                                }
                            });
                        }
                    });
                    if prof.locked() {
                        ui.label(RichText::new("Read-only").size(13.0).color(MUTED));
                        ui.end_row();
                        continue;
                    }
                    ui.horizontal(|ui| {
                        if ui
                            .small_button("Use the lighting above")
                            .on_hover_text("Store the effect, color and brightness chosen above in this profile")
                            .clicked()
                        {
                            for z in zones {
                                ops.push(Op::SetProfileLighting { profile: prof.id, zone: *z, lighting: self.light.clone() });
                            }
                        }
                        let broken: Vec<(u8, Lighting)> = stored
                            .iter()
                            .filter(|(_, l)| DeviceState::offline_issue(l).is_some())
                            .map(|(z, l)| (*z, l.clone()))
                            .collect();
                        if !broken.is_empty() && ui.small_button("Fix").on_hover_text("Make this profile light up without software").clicked() {
                            for (z, mut l) in broken {
                                if let Effect::Other(_) = l.effect {
                                    l.effect = Effect::Static;
                                    l.speed = 1;
                                }
                                if l.brightness == 0 {
                                    l.brightness = 255;
                                }
                                if l.color == [0, 0, 0] {
                                    l.color = [255, 255, 255];
                                }
                                ops.push(Op::SetProfileLighting { profile: prof.id, zone: z, lighting: l });
                            }
                        }
                    });
                    ui.end_row();
                }
            });
            if dev.profile_lighting.is_empty() {
                hint(ui, "Reading the profiles…");
            }
            ui.add_space(8.0);
            let mut keep = protected;
            if switch(ui, &mut keep, "Keep this lighting even if Synapse resets the brightness to 0")
                .on_hover_text(
                    "Synapse writes 0 % into profiles it lights from software. With this on, Keytier's guardian puts your \
                     brightness back (without changing what Synapse is showing right now).",
                )
                .changed()
            {
                let pins: Vec<config::Pin> = dev
                    .profile_lighting
                    .iter()
                    .flat_map(|(p, zs)| {
                        let ident = ident.clone();
                        zs.iter().map(move |(z, l)| config::Pin {
                            device: ident.clone(),
                            profile: *p,
                            zone: *z,
                            brightness: if keep { l.brightness } else { 0 },
                        })
                    })
                    .collect();
                config::save_pins(&pins);
                self.pins = config::load_pins();
            }
            if !ops.is_empty() {
                if protected {
                    let pins: Vec<config::Pin> = ops
                        .iter()
                        .filter_map(|o| match o {
                            Op::SetProfileLighting { profile, zone, lighting } => Some(config::Pin {
                                device: ident.clone(),
                                profile: *profile,
                                zone: *zone,
                                brightness: lighting.brightness,
                            }),
                            _ => None,
                        })
                        .collect();
                    config::save_pins(&pins);
                    self.pins = config::load_pins();
                }
                self.send_batch(&dev.key, ops, "Profile lighting");
            }
        });
    }

    pub(super) fn lighting_off_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Switch off lighting", |ui| {
            hint(ui, "Applies to all devices. Done by Keytier's guardian while Synapse isn't running (Synapse uses its own setting).");
            ui.add_space(6.0);
            let s = &mut self.settings;
            let mut changed = switch(ui, &mut s.display_off, "When the display turns off").changed();
            let mut idle = s.idle_off_minutes > 0;
            ui.horizontal(|ui| {
                if switch(ui, &mut idle, "When idle for").changed() {
                    s.idle_off_minutes = if idle { 7 } else { 0 };
                    changed = true;
                }
                ui.add_enabled_ui(idle, |ui| {
                    let mut m = s.idle_off_minutes.max(1);
                    if ui.add(egui::Slider::new(&mut m, 1..=15).suffix(" min")).changed() {
                        s.idle_off_minutes = m;
                        changed = true;
                    }
                });
            });
            if changed {
                self.save_settings();
            }
        });
    }
}

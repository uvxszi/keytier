//! Settings and recovery.

use super::*;

impl App {
    // ------------------------------------------------------------- settings
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        ui.label(title("Settings", 24.0));
        ui.add_space(12.0);
        if !self.backups_loaded {
            self.backups = self.devices.iter().map(|d| (d.key.clone(), config::list_backups(d))).collect();
            self.backups_loaded = true;
        }
        self.look_card(ui);
        {
            card(ui, "Synapse & the background guardian", |ui| {
                hint(
                    ui,
                    "Keytier works next to Razer Synapse. The guardian is a tiny background process (no window, no tray icon). \
                     It watches Synapse and, if Synapse isn't running, gets closed, crashes or freezes, switches your devices \
                     back to their onboard settings so buttons, DPI and lighting keep working. It also runs gaming mode and \
                     lighting-off.",
                );
                ui.add_space(8.0);
                let mut on = self.settings.background;
                if switch(ui, &mut on, "Run the guardian in the background (starts with Windows)").changed() {
                    self.settings.background = on;
                    self.save_settings();
                }
                ui.add_space(6.0);
                let c = self.control.clone();
                let line = |ok: bool, t: &str| RichText::new(t).color(if ok { accent() } else { MUTED });
                ui.label(line(c.background_running, if c.background_running { "Guardian is running" } else { "Guardian is not running" }));
                ui.label(line(c.synapse.running, if c.synapse.running { "Synapse is running" } else { "Synapse is not running" }));
                if c.synapse.hung {
                    ui.label(RichText::new("Synapse is frozen. Keytier has taken over.").color(WARN));
                }
                if let Some(t) = &c.last_takeover {
                    ui.label(RichText::new(format!("Last takeover: {t}")).size(12.0).color(MUTED));
                }
                ui.add_space(6.0);
                let held: Vec<String> = self.devices.iter().filter(|d| d.held_by_software()).map(|d| d.key.clone()).collect();
                if ui
                    .add_enabled(!held.is_empty(), egui::Button::new("Switch devices to onboard settings now"))
                    .on_hover_text("Takes the devices away from Synapse right now (Synapse takes them back when it restarts).")
                    .on_disabled_hover_text("Devices are already on their onboard settings")
                    .clicked()
                {
                    for k in held {
                        let _ = self.worker.tx.send(Request::Apply { device: k, op: Op::TakeControl });
                    }
                }
                ui.add_space(10.0);
                let mut wd = self.settings.watchdog;
                if switch(ui, &mut wd, "Watchdog: recover even if Keytier itself gets killed")
                    .on_hover_text(
                        "Windows Task Scheduler runs Keytier for a split second every minute and at sign-in. If Synapse and \
                         Keytier were both killed, it switches the devices back to their onboard settings and restarts the guardian.",
                    )
                    .changed()
                {
                    self.settings.watchdog = wd;
                    self.save_settings();
                    if !self.demo {
                        std::thread::spawn(move || if wd { system::install_watchdog() } else { system::remove_watchdog() });
                    }
                    self.watchdog_on = Some(wd);
                }
                let installed = *self.watchdog_on.get_or_insert_with(|| !self.demo && system::watchdog_installed());
                ui.label(
                    RichText::new(if installed { "Watchdog task is installed (no admin needed)" } else { "Watchdog task is not installed" })
                        .color(if installed { accent() } else { MUTED }),
                );
                hint(
                    ui,
                    "If the guardian is killed, a tiny partner process restarts it right away (and the other way round). \
                     Keytier also adds the missing restore entry to Synapse's own crash recovery, so Razer's recovery \
                     works for both devices even after Keytier is removed.",
                );
            });

            self.lighting_off_card(ui);
            self.gaming_mode_card(ui);

            card(ui, "Recovery", |ui| {
                hint(ui, "Keytier saves a backup the first time it sees each device/profile (\"Original\") and every time you open it.");
                ui.add_space(8.0);
                let devs = self.devices.clone();
                for d in &devs {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{}: {}", d.model.name, d.profile_name(d.active_profile))).font(semi(14.0)));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Factory reset profile…").clicked() {
                                self.ask_reset(d, Scope::ALL, "everything on this profile");
                            }
                            if ui.button("Reset key/button bindings…").clicked() {
                                self.ask_reset(d, Scope::BINDINGS, "all bindings");
                            }
                            if ui.button("Save backup now").clicked() {
                                self.save_backup_now(d);
                            }
                        });
                    });
                    let list: Vec<(std::path::PathBuf, String)> = self
                        .backups
                        .iter()
                        .find(|(k, _)| *k == d.key)
                        .map(|(_, l)| l.iter().take(8).map(|b| (b.path.clone(), b.label.clone())).collect())
                        .unwrap_or_default();
                    if list.is_empty() {
                        hint(ui, "No backups yet.");
                    }
                    for (path, label) in list {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&label).size(12.5).color(MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("Restore…").clicked() {
                                    match std::fs::read_to_string(&path).ok().and_then(|t| parse_backup(&t, d)) {
                                        Some(target) => {
                                            let ops = diff_ops(d, &target, Scope::ALL);
                                            if ops.is_empty() {
                                                self.status = Some(("Device already matches this backup".into(), false, Instant::now()));
                                            } else {
                                                let body = format!(
                                                    "{} setting(s) on {} will be set back to this backup ({label}). Ctrl+Z undoes it.",
                                                    ops.len(),
                                                    d.model.name,
                                                );
                                                self.ask("Restore backup?", &body, &d.key, ops, "Restore backup");
                                            }
                                        }
                                        None => self.status = Some(("That backup could not be read".into(), true, Instant::now())),
                                    }
                                }
                            });
                        });
                    }
                    ui.add_space(8.0);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.demo, egui::Button::new("Open backup folder")).clicked() {
                        let _ = std::process::Command::new("explorer").arg(config::dir().join("backups")).spawn();
                    }
                    if ui.button("Refresh list").clicked() {
                        self.backups_loaded = false;
                    }
                });
                ui.add_space(8.0);
                let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or("Keytier.exe".into());
                ui.label(RichText::new("If a binding locks you out").font(semi(14.0)));
                hint(
                    ui,
                    &format!(
                        "• Ctrl+Z here undoes the last change (works with mouse or keyboard).\n\
                         • Switch to another onboard profile with the profile button on the device.\n\
                         • Press Win+R and run:  \"{exe}\" --reset-bindings\n\
                         • Start menu → \"Keytier - Reset key bindings\"."
                    ),
                );
            });

            card(ui, "Keyboard shortcuts", |ui| {
                hint(ui, "Tab / arrows move, Enter selects, Del resets the focused key, Ctrl+Z undoes, F1 shows everything.");
                if ui.button("Show all shortcuts  (F1)").clicked() {
                    self.show_help = true;
                }
            });
            card(ui, "Removing Keytier", |ui| {
                hint(
                    ui,
                    "Everything you set is saved on the devices themselves: key bindings, DPI stages, polling, actuation, \
                     rapid trigger, Snap Tap and each profile's lighting. They keep working with no software installed, \
                     on any PC. Before deleting Keytier, check \"Lighting saved on the device\" on the Lighting tab \
                     shows no warnings.",
                );
                ui.add_space(6.0);
                if ui
                    .add_enabled(!self.demo, egui::Button::new("Remove Keytier from Windows…"))
                    .on_hover_text("Removes autostart, the watchdog and shortcuts. Device settings are kept.")
                    .clicked()
                {
                    self.ask_uninstall = true;
                }
            });

            self.about_card(ui);
        }
    }

    fn look_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Appearance", |ui| {
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Accent color");
                ui.add_space(8.0);
                for (name, c) in theme::ACCENTS {
                    let (r, resp) = area(ui, Vec2::splat(28.0), Sense::click());
                    let sel = self.settings.accent == name;
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, sel, name));
                    ui.painter().circle_filled(r.center(), 10.0, rgb(c));
                    if sel {
                        ui.painter().circle_stroke(r.center(), 13.0, Stroke::new(2.0_f32, TEXT));
                    }
                    focus_ring(ui, &resp, r);
                    if resp.on_hover_text(name).clicked() {
                        self.settings.accent = name.into();
                        theme::set_accent(name);
                        theme::apply(ui.ctx());
                        changed = true;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Size");
                ui.add_space(8.0);
                let sizes = [90, 100, 110, 125, 150].map(|n| (n, format!("{n}%")));
                if segmented(ui, &mut self.settings.ui_scale, &sizes) {
                    ui.ctx().set_zoom_factor(self.settings.ui_scale as f32 / 100.0);
                    changed = true;
                }
            });
            ui.add_space(6.0);
            changed |= switch(ui, &mut self.settings.animate, "Moving light previews").changed();
            if changed {
                self.save_settings();
            }
        });
    }

    fn about_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "About", |ui| {
            ui.label(format!("Keytier {}", env!("CARGO_PKG_VERSION")));
            hint(
                ui,
                &format!(
                    "Knows {} Razer devices, and works out newer ones by asking them. Not affiliated with or endorsed by Razer.",
                    crate::catalog::CATALOG.len()
                ),
            );
            ui.add_space(4.0);
            ui.hyperlink_to("Source code, help and bug reports", "https://github.com/uvxszi/keytier");
        });
    }
}

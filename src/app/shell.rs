//! Side bar, header, status bar and dialogs.

use super::*;

impl App {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
            let p = ui.painter();
            p.rect_filled(r, 7.0, accent());
            p.text(r.center(), Align2::CENTER_CENTER, "K", semi(17.0), Color32::BLACK);
            ui.label(title("Keytier", 19.0));
            if self.demo {
                pill(ui, "Demo", WARN).on_hover_text("Simulated devices. Nothing here touches your hardware or your settings.");
            }
        });
        ui.add_space(16.0);

        let foot = egui::TopBottomPanel::bottom("nav_foot").show_separator_line(false).frame(egui::Frame::NONE);
        foot.show_inside(ui, |ui| {
            self.control_line(ui);
            if nav(ui, self.page == Page::Settings, icon::SETTINGS, "Settings", None, None).on_hover_text("Ctrl+,").clicked() {
                self.page = Page::Settings;
                self.backups_loaded = false;
            }
        });

        let home = nav(ui, self.page == Page::Home, icon::HOME, "Home", None, None).on_hover_text("Ctrl+0");
        if self.page != Page::Device {
            self.first_focus = Some(home.id);
        }
        if home.clicked() {
            self.page = Page::Home;
        }
        let (dot, sub) = if self.sync_cfg.enabled {
            (self.sync_dot(), Some((self.sync_cfg.effect.label(), accent())))
        } else {
            (None, None)
        };
        if nav(ui, self.page == Page::Sync, icon::SYNC, "Light sync", sub, dot).on_hover_text("Ctrl+L").clicked() {
            self.page = Page::Sync;
        }

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Devices").size(12.5).color(MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = egui::Button::new(icon_text(icon::REFRESH, 12.0).color(MUTED)).frame(false);
                if ui.add(b).on_hover_text("Look for devices again (F5)").clicked() {
                    let _ = self.worker.tx.send(Request::Refresh);
                    self.devices.clear();
                }
            });
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt("nav_list").show(ui, |ui| {
            if self.devices.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    hint(ui, "Looking for devices…");
                });
            }
            let mut clicked = None;
            for d in &self.devices {
                let selected = self.page == Page::Device && self.selected.as_deref() == Some(&d.key);
                let (sub, col) = device_line(d);
                let lit = if self.synced(&d.key) {
                    if self.kept_dark(&d.key) { None } else { self.sync_dot() }
                } else {
                    d.lighting.values().find(|l| l.effect.uses_color() && l.brightness > 0).map(|l| rgb(l.color))
                };
                let r = nav(ui, selected, art::glyph(d.model.kind), short_name(d), Some((&sub, col)), lit);
                if r.on_hover_text(d.model.name).clicked() {
                    clicked = Some(d.key.clone());
                }
            }
            if let Some(k) = clicked {
                self.select_device(k);
            }
        });
    }

    /// Who's in charge: Synapse, Keytier, or nobody needed.
    fn control_line(&mut self, ui: &mut egui::Ui) {
        if self.demo || !self.control_known {
            return;
        }
        let c = self.control.clone();
        let (name, body, col) = if c.synapse.running && c.synapse.hung {
            ("Synapse stopped responding", "Your devices run on their onboard settings until Synapse recovers.", WARN)
        } else if c.synapse.running && c.synapse_driving {
            ("Synapse is driving", "Synapse draws the lighting. If it closes, crashes or freezes, Keytier steps in.", INFO)
        } else if c.synapse.running {
            ("Synapse is running", "Your devices are on their onboard settings. Both programs can be used.", INFO)
        } else {
            ("Onboard settings active", "Synapse isn't running. Your devices use the settings stored on them.", accent())
        };
        let guard = if c.background_running { "Guardian is on" } else { "Guardian is off" };
        let r = egui::Frame::NONE.fill(CARD).corner_radius(8.0).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).font(semi(13.0)).color(col));
            ui.label(RichText::new(guard).size(12.0).color(if c.background_running { MUTED } else { WARN }));
        });
        let tip = match &c.last_takeover {
            Some(t) => format!("{body}\nLast time Keytier stepped in: {t}"),
            None => body.to_string(),
        };
        r.response.on_hover_text(tip);
        if !c.background_running && ui.button("Turn guardian on").clicked() {
            self.settings.background = true;
            self.save_settings();
        }
        ui.add_space(8.0);
    }

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if self.busy || !self.pending.is_empty() {
                ui.add(egui::Spinner::new().size(13.0).color(accent()));
                ui.label(RichText::new("Saving to the device…").size(13.0).color(MUTED));
            } else if let Some((msg, err, at)) = &self.status {
                let left = Duration::from_secs(10).saturating_sub(at.elapsed());
                if !left.is_zero() {
                    ui.ctx().request_repaint_after(left);
                    let (c, g) = if *err { (ERROR, icon::WARNING) } else { (accent(), icon::CHECK) };
                    ui.label(icon_text(g, 12.0).color(c));
                    ui.label(RichText::new(msg).size(13.0).color(if *err { ERROR } else { TEXT }));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = egui::Button::new(RichText::new("Shortcuts  F1").size(12.5).color(MUTED)).frame(false);
                if ui.add(b).clicked() {
                    self.show_help = true;
                }
            });
        });
    }

    pub(super) fn device_page(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        self.header(ui, dev);
        ui.add_space(12.0);
        let id = format!("dev{:?}", self.tab);
        self.scroll(ui, &id, |s, ui| {
            // The Lighting tab has its own, more exact note.
            if dev.held_by_software() && s.control.synapse.running && s.tab != Tab::Lighting {
                notice(
                    ui,
                    INFO,
                    icon::INFO,
                    "Synapse is driving this device. Changes are stored in the onboard profile; Synapse may apply its own again when it restarts.",
                );
            }
            if tabs_for(dev).is_empty() {
                card(ui, "Nothing to set here", |ui| {
                    hint(ui, "This device was recognised, but it doesn't answer to any setting Keytier knows.");
                });
                return;
            }
            let locked = dev.active_locked() && s.tab != Tab::Profiles;
            if locked {
                s.locked_banner(ui, dev);
            }
            ui.add_enabled_ui(!locked, |ui| match s.tab {
                Tab::Sensitivity => {
                    if !dev.dpi_stages.is_empty() {
                        s.tab_sensitivity(ui, dev);
                    }
                    s.smart_tracking_card(ui, dev);
                }
                Tab::Buttons => s.tab_buttons(ui, dev),
                Tab::Actuation => s.tab_actuation(ui, dev),
                Tab::Keys => s.tab_keys(ui, dev),
                Tab::Lighting => s.tab_lighting(ui, dev),
                Tab::Performance => s.tab_performance(ui, dev),
                Tab::Profiles => s.tab_profiles(ui, dev),
            });
        });
    }

    fn header(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let r = ui.label(title(dev.model.name, 24.0));
                    let mut tip = format!("Firmware {}  ·  USB 1532:{:04X}", dev.firmware, dev.model.pid);
                    if !dev.serial.is_empty() {
                        tip += &format!("\nSerial {}", dev.serial);
                    }
                    r.on_hover_text(tip);
                    if !dev.model.tested {
                        pill(ui, "Not tested on this model", WARN).on_hover_text(
                            "Nobody has confirmed Keytier on this exact device yet. It only shows settings the device answered for, \
                             and every change can be undone.",
                        );
                    }
                });
                let (line, col) = device_line(dev);
                ui.label(RichText::new(line).size(13.0).color(col));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                ui.menu_button("Reset and backup", |ui| {
                    let tab_scope = match self.tab {
                        Tab::Sensitivity => Some((Scope::DPI, "DPI stages")),
                        Tab::Buttons => Some((Scope::BINDINGS, "button assignments")),
                        Tab::Actuation => Some((Scope::ANALOG, "actuation, rapid trigger & Snap Tap")),
                        Tab::Keys => Some((Scope::BINDINGS, "key remaps (both layers)")),
                        Tab::Lighting => Some((Scope::LIGHTING, "lighting")),
                        _ => None,
                    };
                    if let Some((scope, what)) = tab_scope
                        && ui.button(format!("Reset {what}")).clicked() {
                            self.ask_reset(dev, scope, what);
                            ui.close();
                        }
                    if ui.button("Reset everything on this profile").clicked() {
                        self.ask_reset(dev, Scope::ALL, "everything on this profile");
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Restore a backup…").clicked() {
                        self.page = Page::Settings;
                        self.backups_loaded = false;
                        ui.close();
                    }
                    if ui.button("Save a backup now  (Ctrl+S)").clicked() {
                        self.save_backup_now(dev);
                        ui.close();
                    }
                });
                let undo_label = match self.undo.iter().rev().find(|u| u.device == dev.key) {
                    Some(u) => format!("Undo: {}  (Ctrl+Z)", u.label),
                    None => "Nothing to undo".into(),
                };
                ui.add_enabled_ui(self.can_undo(), |ui| {
                    if icon_button(ui, icon::UNDO, &undo_label).on_disabled_hover_text("Nothing to undo").clicked() {
                        self.do_undo();
                    }
                });
                if dev.has_profiles() {
                    let mut chosen = dev.active_profile;
                    let mut manage = false;
                    egui::ComboBox::from_id_salt("profile").width(190.0).selected_text(profile_title(dev, dev.active_profile)).show_ui(ui, |ui| {
                        for p in &dev.profiles {
                            ui.selectable_value(&mut chosen, p.id, profile_title(dev, p.id));
                        }
                        ui.separator();
                        manage = ui.selectable_label(false, "Add, rename or delete…").clicked();
                    });
                    ui.label(RichText::new("Profile").color(MUTED));
                    if manage {
                        self.tab = Tab::Profiles;
                    }
                    if chosen != dev.active_profile {
                        self.send_now(Op::SetProfile(chosen));
                    }
                }
            });
        });
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 22.0;
            for (i, t) in tabs_for(dev).into_iter().enumerate() {
                let sel = self.tab == t;
                let color = if sel { TEXT } else { MUTED };
                let galley = ui.painter().layout_no_wrap(t.label().into(), semi(14.5), color);
                let (rect, resp) = area(ui, Vec2::new(galley.size().x, 34.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, sel, t.label()));
                let at = Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0);
                let color = if resp.hovered() { TEXT } else { color };
                ui.painter().galley_with_override_text_color(at, galley, color);
                if sel {
                    let bar = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 2.5), rect.right_bottom());
                    ui.painter().rect_filled(bar, 1.0, accent());
                }
                focus_ring(ui, &resp, rect.expand2(Vec2::new(6.0, -2.0)));
                if i == 0 {
                    self.first_focus = Some(resp.id);
                }
                if resp.on_hover_text(format!("Ctrl+{}", i + 1)).clicked() {
                    self.tab = t;
                    self.editor = ActionEditor::default();
                }
            }
        });
        let y = ui.cursor().top() - ui.spacing().item_spacing.y;
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0_f32, BORDER));
    }

    pub(super) fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.confirm else { return };
        let (title, body) = (c.title.clone(), c.body.clone());
        // Say what the button does, not just "yes".
        let yes_text = match title.split_whitespace().next() {
            Some("Delete") => "Delete  (Enter)",
            Some("Restore") => "Restore  (Enter)",
            _ => "Reset  (Enter)",
        };
        let mut result = None;
        let resp = egui::Modal::new(egui::Id::new("confirm")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.label(theme::title(title, 17.0));
            ui.add_space(6.0);
            ui.label(RichText::new(body).color(TEXT));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let yes = ui.add(
                    egui::Button::new(RichText::new(yes_text).font(semi(14.0)).color(Color32::BLACK)).fill(WARN).stroke(Stroke::NONE),
                );
                yes.request_focus();
                if yes.clicked() {
                    result = Some(true);
                }
                if ui.add(egui::Button::new("Cancel  (Esc)")).clicked() {
                    result = Some(false);
                }
            });
        });
        if resp.should_close() && result.is_none() {
            result = Some(false);
        }
        match result {
            Some(true) => {
                let c = self.confirm.take().unwrap();
                self.send_batch(&c.device, c.ops, &c.label);
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }

    pub(super) fn help_window(&mut self, ctx: &egui::Context) {
        if !self.show_help {
            return;
        }
        let resp = egui::Modal::new(egui::Id::new("help")).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label(theme::title("Keyboard shortcuts", 17.0));
            ui.add_space(8.0);
            egui::Grid::new("keys").num_columns(2).spacing([18.0, 6.0]).show(ui, |ui| {
                for (k, d) in [
                    ("Tab / Shift+Tab", "Next / previous control"),
                    ("Arrow keys", "Move between controls (also across the keyboard drawing)"),
                    ("Enter / Space", "Press the focused control, select the focused key"),
                    ("Delete", "Reset the focused key or button to its default"),
                    ("Right-click", "Reset menu on any key or button"),
                    ("Esc", "Close editor / clear selection / close dialogs"),
                    ("Ctrl+Z", "Undo the last change"),
                    ("Ctrl+1 … Ctrl+7", "Switch tab of the current device"),
                    ("Ctrl+0 / Ctrl+L / Ctrl+,", "Home / Light sync / Settings"),
                    ("Ctrl+PgUp / PgDn", "Previous / next tab"),
                    ("F6 / Shift+F6", "Next / previous device"),
                    ("Ctrl+S", "Save a backup of the current device"),
                    ("F5", "Rescan devices"),
                    ("F1", "This help"),
                ] {
                    ui.label(RichText::new(k).strong().color(accent()));
                    ui.label(d);
                    ui.end_row();
                }
            });
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "Locked out by a bad binding? Undo with Ctrl+Z, use the other device, switch onboard profile with the profile button, or run  Keytier.exe --reset-bindings  from Win+R.",
                )
                .size(12.0)
                .color(MUTED),
            );
            ui.add_space(8.0);
            if ui.button("Close  (Esc)").clicked() {
                self.show_help = false;
            }
        });
        if resp.should_close() {
            self.show_help = false;
        }
    }

    pub(super) fn uninstall_dialog(&mut self, ctx: &egui::Context) {
        if !self.ask_uninstall {
            return;
        }
        let mut close = false;
        let mut go = None;
        egui::Modal::new(egui::Id::new("uninstall")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(theme::title("Remove Keytier from Windows?", 17.0));
            ui.add_space(6.0);
            ui.label("Stops the guardian, removes start with Windows, the watchdog task and the Start menu / desktop shortcuts. \
                      If Synapse isn't running, your devices are switched to their onboard settings first.");
            ui.add_space(4.0);
            hint(ui, "Settings on the devices are kept. Afterwards you can delete Keytier.exe (or, if you used the installer, uninstall it under Windows Settings > Apps).");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let keep = ui.button("Remove, keep backups");
                if self.first_focus.is_none() {
                    keep.request_focus();
                }
                if keep.clicked() {
                    go = Some(false);
                }
                if ui.button("Remove and delete backups").clicked() {
                    go = Some(true);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
        });
        if let Some(delete) = go {
            self.settings.background = false;
            self.settings.watchdog = false;
            self.save_settings();
            let mut lines = crate::rescue();
            lines.extend(system::uninstall(delete));
            let msg = if lines.is_empty() { "Keytier is removed from Windows".to_string() } else { lines.join(" · ") };
            self.status = Some((format!("{msg}. You can close Keytier and delete Keytier.exe."), false, Instant::now()));
            self.watchdog_on = Some(false);
            close = true;
        }
        if close {
            self.ask_uninstall = false;
        }
    }
}

/// Profile name for menus, with a lock on read-only profiles.
pub(super) fn profile_title(dev: &DeviceState, id: u8) -> String {
    let name = dev.profile_name(id);
    match dev.profile(id) {
        Some(p) if p.locked() => format!("{name} (read-only)"),
        _ => name,
    }
}

pub(super) fn copy_name(dev: &DeviceState, id: u8) -> String {
    let base = dev.profile_name(id);
    let base = base.trim_end_matches(" (working copy)");
    format!("{base} copy")
}

pub(super) fn short_name(d: &DeviceState) -> &'static str {
    d.model.name.trim_start_matches("Razer ")
}

/// One line about a device: battery, who drives it, or what it is.
pub(super) fn device_line(d: &DeviceState) -> (String, Color32) {
    let mut s = d.model.kind.label().to_string();
    if let Some((pct, charging)) = d.battery {
        s += &format!("  ·  {}{pct}%", if charging { "charging, " } else { "battery " });
        if pct <= 15 && !charging {
            return (s, WARN);
        }
    }
    if d.held_by_software() {
        s += "  ·  Synapse";
        return (s, INFO);
    }
    (s, MUTED)
}

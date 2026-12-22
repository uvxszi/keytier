//! Onboard profiles.

use super::shell::copy_name;
use super::*;

const PROFILE_STORAGE_HINT: &str = "Each profile takes one slot and holds a full set of settings: keys, actuation or DPI, and lighting. Slots are what runs out; the memory holds names and macros.";

fn kb(bytes: u32) -> String {
    if bytes >= 10 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{:.1} KB", bytes as f32 / 1024.0)
    }
}


impl App {
    pub(super) fn locked_banner(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        card(ui, "", |ui| {
            ui.label(title("Factory Default is read-only", 16.0).color(WARN));
            hint(
                ui,
                "This is Razer's built-in failsafe profile, so Keytier never changes it. Switch to another profile to make changes, or start a new profile from a copy of it.",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if let Some(to) = dev.profiles.iter().find(|p| !p.locked())
                    && ui.button(format!("Switch to {}", dev.profile_name(to.id))).clicked() {
                        self.send_now(Op::SetProfile(to.id));
                    }
                let copy = ui
                    .add_enabled(dev.free_slot().is_some(), egui::Button::new("Make an editable copy"))
                    .on_disabled_hover_text("All profile slots are used. Delete a profile under Profiles first.");
                if copy.clicked() {
                    self.send_now(Op::CreateProfile { name: copy_name(dev, dev.active_profile), from: None, copy_of: Some(dev.active_profile) });
                }
                if ui.button("Manage profiles").clicked() {
                    self.tab = Tab::Profiles;
                }
            });
        });
    }

    pub(super) fn tab_profiles(&mut self, ui: &mut egui::Ui, dev: &DeviceState) {
        let free = dev.free_slot();
        let max = dev.storage.map(|s| s.max_profiles).unwrap_or(dev.profiles.len() as u8).max(1);
        card(ui, "Space on the device", |ui| {
            let used = dev.profiles.len();
            meter(ui, used as f32 / max as f32, &format!("Profile slots: {used} of {max} used"), free.is_none());
            if let Some(s) = dev.storage.filter(|s| s.memory_total > 0) {
                ui.add_space(8.0);
                let used = s.memory_total.saturating_sub(s.memory_free);
                meter(
                    ui,
                    used as f32 / s.memory_total as f32,
                    &format!("Onboard memory: {} used, {} free of {}", kb(used), kb(s.memory_free), kb(s.memory_total)),
                    s.memory_free < s.memory_total / 10,
                );
            }
            ui.add_space(4.0);
            hint(ui, PROFILE_STORAGE_HINT);
        });

        let mut action: Option<Op> = None;
        let mut ask_delete: Option<u8> = None;
        card(ui, "Profiles on the device", |ui| {
            hint(
                ui,
                "Stored in the device itself, so they work on any PC without Keytier or Synapse. The profile button on the device cycles through them.",
            );
            ui.add_space(8.0);
            egui::Grid::new(("profiles", &dev.key)).num_columns(3).spacing([16.0, 10.0]).show(ui, |ui| {
                for p in &dev.profiles {
                    let active = p.id == dev.active_profile;
                    let renaming = matches!(&self.renaming, Some((k, id, _)) if *k == dev.key && *id == p.id);
                    if renaming {
                        let mut commit = None;
                        let mut cancel = false;
                        if let Some((_, _, text)) = self.renaming.as_mut() {
                            let r = ui.add(egui::TextEdit::singleline(text).desired_width(190.0).char_limit(40));
                            if self.rename_focus {
                                r.request_focus();
                                self.rename_focus = false;
                            }
                            if r.lost_focus() {
                                if ui.input(|i| i.key_pressed(Key::Enter)) {
                                    commit = Some(text.trim().to_string());
                                } else {
                                    cancel = true;
                                }
                            }
                        }
                        let done = commit.is_some() || cancel;
                        if let Some(name) = commit.filter(|n| !n.is_empty() && *n != p.name) {
                            action = Some(Op::RenameProfile { id: p.id, name });
                        }
                        if done {
                            self.renaming = None;
                        }
                    } else {
                        ui.label(RichText::new(dev.profile_name(p.id)).font(semi(14.0)).color(if active { accent() } else { TEXT }));
                    }
                    ui.horizontal(|ui| {
                        if active {
                            pill(ui, "Active", accent());
                        }
                        let badge = |ui: &mut egui::Ui, t: &str, c: Color32, tip: &str| {
                            ui.label(RichText::new(t).size(12.5).color(c)).on_hover_text(tip);
                        };
                        match p.kind {
                            ProfileKind::Factory => badge(
                                ui,
                                "Factory, read-only",
                                WARN,
                                "Razer's built-in failsafe profile. Keytier never changes, renames or deletes it. Use Copy to start a new profile from it.",
                            ),
                            ProfileKind::Base => badge(
                                ui,
                                "Default slot",
                                MUTED,
                                "Slot 1 is always there and can't be renamed or deleted, but you can change its settings. Synapse keeps a copy of its current profile here while it runs.",
                            ),
                            ProfileKind::Normal => {}
                        }
                        if p.synapse_owned() {
                            badge(ui, "Synapse account", INFO, "Made by Synapse for your Razer account. Synapse may put it back the next time it runs.");
                        }
                    });
                    ui.horizontal(|ui| {
                        if !active && ui.small_button("Switch to").clicked() {
                            action = Some(Op::SetProfile(p.id));
                        }
                        if p.can_rename() && !renaming && ui.small_button("Rename").clicked() {
                            self.renaming = Some((dev.key.clone(), p.id, p.name.clone()));
                            self.rename_focus = true;
                        }
                        let copy = ui
                            .add_enabled(free.is_some(), egui::Button::new("Copy").small())
                            .on_hover_text("Add a new profile with the same settings and lighting")
                            .on_disabled_hover_text("No free slot. Delete a profile first.");
                        if copy.clicked() {
                            action = Some(Op::CreateProfile { name: copy_name(dev, p.id), from: None, copy_of: Some(p.id) });
                        }
                        if p.can_delete() && ui.small_button("Delete…").clicked() {
                            ask_delete = Some(p.id);
                        }
                    });
                    ui.end_row();
                }
            });
        });

        card(ui, "Add a profile", |ui| {
            if free.is_none() {
                ui.label(RichText::new(format!("All {max} slots are used. Delete a profile to make room.")).color(WARN));
                ui.add_space(4.0);
            }
            let default_name = format!("Profile {}", free.unwrap_or(max));
            ui.add_enabled_ui(free.is_some(), |ui| {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.add(egui::TextEdit::singleline(&mut self.new_profile_name).hint_text(&default_name).desired_width(220.0).char_limit(40));
                });
                ui.add_space(6.0);
                let name = match self.new_profile_name.trim() {
                    "" => default_name.clone(),
                    n => n.to_string(),
                };
                ui.horizontal(|ui| {
                    if ui.button("Add with factory settings").clicked() {
                        action = Some(Op::CreateProfile { name: name.clone(), from: None, copy_of: None });
                    }
                    if ui.button("Add as a copy of the current profile").clicked() {
                        action = Some(Op::CreateProfile { name: name.clone(), from: None, copy_of: Some(dev.active_profile) });
                    }
                    ui.menu_button("Add from a backup…", |ui| {
                        let list = config::list_backups(dev);
                        if list.is_empty() {
                            ui.label("No backups yet");
                        }
                        for b in list {
                            if ui.button(&b.label).clicked() {
                                match std::fs::read_to_string(&b.path).ok().and_then(|t| parse_backup(&t, dev)) {
                                    Some(st) => {
                                        action = Some(Op::CreateProfile {
                                            name: name.clone(),
                                            from: Some(Snapshot(Box::new(st))),
                                            copy_of: None,
                                        })
                                    }
                                    None => self.status = Some(("That backup can't be read".into(), true, Instant::now())),
                                }
                                ui.close();
                            }
                        }
                    });
                });
            });
            hint(ui, "The new profile becomes the active one. Ctrl+Z removes it again.");
        });

        if let Some(op) = action {
            if matches!(op, Op::CreateProfile { .. }) {
                self.new_profile_name.clear();
            }
            self.send_now(op);
        }
        if let Some(id) = ask_delete {
            let name = dev.profile_name(id);
            let mut body = format!("\"{name}\" and all of its settings are removed from the {}.", dev.model.name);
            if id == dev.active_profile {
                let _ = config::save_backup(dev, "before-delete");
                body += " A backup was saved first; Profiles → Add from a backup brings it back.";
            } else {
                body += " Ctrl+Z can't bring it back. Switch to it and save a backup first if you might want it again.";
            }
            self.ask(&format!("Delete \"{name}\"?"), &body, &dev.key, vec![Op::DeleteProfile { id }], "Delete profile");
        }
    }
}

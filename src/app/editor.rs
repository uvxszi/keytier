//! "What should this key or button do": the editor behind Buttons and Keys.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Category {
    Default,
    Keyboard,
    Mouse,
    Media,
    Dpi,
    Profile,
    Razer,
    System,
    Disabled,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MouseKind {
    Button,
    DoubleClick,
    ScrollMode,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DpiKind {
    Change,
    Stage,
    Clutch,
}

/// Editing state for "what should this button/key do".
pub(super) struct ActionEditor {
    pub(super) target: Option<u8>,
    pub(super) category: Category,
    pub(super) mouse_kind: MouseKind,
    pub(super) mouse: u8,
    pub(super) key_usage: u8,
    pub(super) key_mods: u8,
    pub(super) turbo: bool,
    pub(super) turbo_rate: u16,
    pub(super) media: u16,
    pub(super) dpi_kind: DpiKind,
    pub(super) dpi: DpiAction,
    pub(super) dpi_stage: u8,
    pub(super) clutch: u16,
    pub(super) profile: ProfileAction,
    pub(super) razer: u8,
    system: (bool, u8), // (is power key, code)
    pub(super) capturing: bool,
}

impl Default for ActionEditor {
    fn default() -> Self {
        ActionEditor {
            target: None,
            category: Category::Default,
            mouse_kind: MouseKind::Button,
            mouse: 1,
            key_usage: 0x04,
            key_mods: 0,
            turbo: false,
            turbo_rate: 10,
            media: 0xCD,
            dpi_kind: DpiKind::Change,
            dpi: DpiAction::CycleUp,
            dpi_stage: 1,
            clutch: 400,
            profile: ProfileAction::CycleUp,
            razer: 3,
            system: (false, 99),
            capturing: false,
        }
    }
}

impl ActionEditor {
    pub(super) fn load(&mut self, target: u8, current: &Action, default: &Action) {
        *self = ActionEditor { target: Some(target), ..Default::default() };
        let is_default = current == default;
        let cat = |c| if is_default { Category::Default } else { c };
        self.category = match current {
            Action::Mouse(b) => {
                self.mouse = *b;
                cat(Category::Mouse)
            }
            Action::TurboButton { button, period_ms } => {
                self.mouse = *button;
                self.turbo = true;
                self.turbo_rate = rate_from_period(*period_ms).max(1);
                cat(Category::Mouse)
            }
            Action::DoubleClick => {
                self.mouse_kind = MouseKind::DoubleClick;
                cat(Category::Mouse)
            }
            Action::ScrollMode => {
                self.mouse_kind = MouseKind::ScrollMode;
                cat(Category::Mouse)
            }
            Action::Key { mods, usage } => {
                self.key_mods = *mods;
                self.key_usage = *usage;
                cat(Category::Keyboard)
            }
            Action::TurboKey { mods, usage, period_ms } => {
                self.key_mods = *mods;
                self.key_usage = *usage;
                self.turbo = true;
                self.turbo_rate = rate_from_period(*period_ms).max(1);
                cat(Category::Keyboard)
            }
            Action::Media(u) => {
                self.media = *u;
                cat(Category::Media)
            }
            Action::Dpi(d) => {
                self.dpi = *d;
                cat(Category::Dpi)
            }
            Action::DpiStage(n) => {
                self.dpi_kind = DpiKind::Stage;
                self.dpi_stage = *n;
                cat(Category::Dpi)
            }
            Action::Clutch(x, _) => {
                self.dpi_kind = DpiKind::Clutch;
                self.clutch = *x;
                cat(Category::Dpi)
            }
            Action::Profile(p) => {
                self.profile = *p;
                cat(Category::Profile)
            }
            Action::Razer(c) => {
                self.razer = *c;
                cat(Category::Razer)
            }
            Action::Shortcut(c) => {
                self.system = (false, *c);
                cat(Category::System)
            }
            Action::Power(c) => {
                self.system = (true, *c);
                cat(Category::System)
            }
            Action::Disabled => Category::Disabled,
            _ => Category::Default,
        };
    }

    pub(super) fn build(&self, default: &Action) -> Action {
        let period = period_from_rate(self.turbo_rate);
        match self.category {
            Category::Default => default.clone(),
            Category::Mouse => match self.mouse_kind {
                MouseKind::DoubleClick => Action::DoubleClick,
                MouseKind::ScrollMode => Action::ScrollMode,
                MouseKind::Button if self.turbo => Action::TurboButton { button: self.mouse, period_ms: period },
                MouseKind::Button => Action::Mouse(self.mouse),
            },
            Category::Keyboard if self.turbo && self.key_usage != 0 => {
                Action::TurboKey { mods: self.key_mods, usage: self.key_usage, period_ms: period }
            }
            Category::Keyboard => Action::Key { mods: self.key_mods, usage: self.key_usage },
            Category::Media => Action::Media(self.media),
            Category::Dpi => match self.dpi_kind {
                DpiKind::Change => Action::Dpi(self.dpi),
                DpiKind::Stage => Action::DpiStage(self.dpi_stage),
                DpiKind::Clutch => Action::Clutch(self.clutch, self.clutch),
            },
            Category::Profile => Action::Profile(self.profile),
            Category::Razer => Action::Razer(self.razer),
            Category::System if self.system.0 => Action::Power(self.system.1),
            Category::System => Action::Shortcut(self.system.1),
            Category::Disabled => Action::Disabled,
        }
    }
}

impl App {
    /// Returns Some(action) when the user presses Apply.
    pub(super) fn action_editor(&mut self, ui: &mut egui::Ui, dev: &DeviceState, default: &Action, is_mouse: bool) -> Option<Action> {
        let mut cats = vec![
            (Category::Default, "Default".to_string()),
            (Category::Keyboard, "Keyboard".to_string()),
            (Category::Mouse, "Mouse".to_string()),
            (Category::Media, "Media".to_string()),
        ];
        if is_mouse {
            cats.push((Category::Dpi, "Sensitivity".to_string()));
        }
        cats.push((Category::Profile, "Profile".to_string()));
        if !is_mouse {
            cats.push((Category::Razer, "Razer".to_string()));
        }
        cats.push((Category::System, "Windows".to_string()));
        cats.push((Category::Disabled, "Disable".to_string()));
        segmented(ui, &mut self.editor.category, &cats);
        ui.add_space(8.0);
        let profiles = dev.profiles.len().max(1) as u8;
        let stages = dev.dpi_stages.len().max(1) as u8;
        let e = &mut self.editor;
        match e.category {
            Category::Default => {
                ui.label(RichText::new(format!("Factory function: {}", default.label())).color(MUTED));
            }
            Category::Mouse => {
                ui.horizontal(|ui| {
                    let text = match e.mouse_kind {
                        MouseKind::Button => crate::actions::mouse_button_name(e.mouse),
                        MouseKind::DoubleClick => "Double click".into(),
                        MouseKind::ScrollMode => "Toggle scroll mode".into(),
                    };
                    egui::ComboBox::from_id_salt("mouse_btn").width(220.0).selected_text(text).show_ui(ui, |ui| {
                        for (id, name) in MOUSE_BUTTONS {
                            if ui.selectable_label(e.mouse_kind == MouseKind::Button && e.mouse == *id, *name).clicked() {
                                e.mouse_kind = MouseKind::Button;
                                e.mouse = *id;
                            }
                        }
                        ui.selectable_value(&mut e.mouse_kind, MouseKind::DoubleClick, "Double click");
                        if is_mouse {
                            ui.selectable_value(&mut e.mouse_kind, MouseKind::ScrollMode, "Toggle scroll mode");
                        }
                    });
                });
                if e.mouse_kind == MouseKind::Button {
                    turbo_row(ui, &mut e.turbo, &mut e.turbo_rate);
                }
            }
            Category::Keyboard => {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    for (bit, name) in MODIFIERS {
                        let mut on = e.key_mods & bit != 0;
                        if switch(ui, &mut on, name).changed() {
                            e.key_mods ^= bit;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("hid_key")
                        .width(180.0)
                        .height(320.0)
                        .selected_text(if e.key_usage == 0 { "(modifiers only)".into() } else { hid_name(e.key_usage) })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut e.key_usage, 0, "(modifiers only)");
                            for (id, name) in HID_KEYS {
                                ui.selectable_value(&mut e.key_usage, *id, *name);
                            }
                        });
                    let cap_text = if e.capturing { "Press a key… (Esc = cancel)" } else { "Detect key" };
                    let b = egui::Button::new(cap_text).fill(if e.capturing { accent_dim() } else { CARD_HI });
                    if ui.add(b).clicked() {
                        e.capturing = !e.capturing;
                    }
                    egui::ComboBox::from_id_salt("presets").width(230.0).selected_text("Shortcut presets…").show_ui(ui, |ui| {
                        for (name, m, u) in KEY_PRESETS {
                            if ui.selectable_label(false, *name).clicked() {
                                e.key_mods = *m;
                                e.key_usage = *u;
                            }
                        }
                    });
                });
                if e.capturing {
                    let captured = ui.input_mut(|i| {
                        let found = i.events.iter().find_map(|ev| match ev {
                            egui::Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                            _ => None,
                        });
                        if found.is_some() {
                            i.events.retain(|ev| !matches!(ev, egui::Event::Key { .. }));
                        }
                        found
                    });
                    if let Some((k, m)) = captured {
                        if k != Key::Escape
                            && let Some(u) = egui_key_to_hid(k) {
                                e.key_usage = u;
                                let mut bits = 0;
                                if m.ctrl {
                                    bits |= crate::actions::mods::LCTRL;
                                }
                                if m.shift {
                                    bits |= crate::actions::mods::LSHIFT;
                                }
                                if m.alt {
                                    bits |= crate::actions::mods::LALT;
                                }
                                e.key_mods = bits;
                            }
                        e.capturing = false;
                    }
                }
                turbo_row(ui, &mut e.turbo, &mut e.turbo_rate);
            }
            Category::Media => {
                egui::ComboBox::from_id_salt("media")
                    .width(240.0)
                    .height(320.0)
                    .selected_text(crate::actions::media_name(e.media))
                    .show_ui(ui, |ui| {
                        for (id, name) in MEDIA_KEYS {
                            ui.selectable_value(&mut e.media, *id, *name);
                        }
                    });
            }
            Category::Dpi => {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut e.dpi_kind, DpiKind::Change, "Change stage");
                    ui.radio_value(&mut e.dpi_kind, DpiKind::Stage, "Jump to stage");
                    ui.radio_value(&mut e.dpi_kind, DpiKind::Clutch, "Sensitivity clutch (hold)");
                });
                match e.dpi_kind {
                    DpiKind::Change => {
                        egui::ComboBox::from_id_salt("dpi_act").width(220.0).selected_text(e.dpi.label()).show_ui(ui, |ui| {
                            for d in DpiAction::ALL {
                                ui.selectable_value(&mut e.dpi, d, d.label());
                            }
                        });
                    }
                    DpiKind::Stage => {
                        segmented(ui, &mut e.dpi_stage, &(1..=stages).map(|n| (n, format!("Stage {n}"))).collect::<Vec<_>>());
                    }
                    DpiKind::Clutch => {
                        ui.add(egui::DragValue::new(&mut e.clutch).range(100..=26000).speed(10).suffix(" DPI while held"));
                    }
                }
            }
            Category::Profile => {
                let label = e.profile.label();
                egui::ComboBox::from_id_salt("profile_act").width(240.0).selected_text(label).show_ui(ui, |ui| {
                    for p in ProfileAction::LIST {
                        ui.selectable_value(&mut e.profile, p, p.label());
                    }
                    for n in 1..=profiles {
                        let p = ProfileAction::Specific(n);
                        ui.selectable_value(&mut e.profile, p, p.label());
                    }
                });
            }
            Category::Razer => {
                egui::ComboBox::from_id_salt("razer")
                    .width(260.0)
                    .selected_text(crate::actions::razer_name(e.razer))
                    .show_ui(ui, |ui| {
                        for (id, name) in RAZER_FUNCTIONS {
                            ui.selectable_value(&mut e.razer, *id, *name);
                        }
                    });
                hint(ui, "Built into the keyboard — works with or without Synapse.");
            }
            Category::System => {
                let text = if e.system.0 {
                    POWER_KEYS.iter().find(|p| p.0 == e.system.1).map(|p| p.1).unwrap_or("Power")
                } else {
                    WIN_SHORTCUTS.iter().find(|p| p.0 == e.system.1).map(|p| p.1).unwrap_or("Shortcut")
                };
                egui::ComboBox::from_id_salt("system").width(220.0).selected_text(text).show_ui(ui, |ui| {
                    for (id, name) in WIN_SHORTCUTS {
                        ui.selectable_value(&mut e.system, (false, *id), *name);
                    }
                    for (id, name) in POWER_KEYS {
                        ui.selectable_value(&mut e.system, (true, *id), *name);
                    }
                });
                hint(ui, "For other Windows shortcuts (Win+D, Ctrl+C …) use Keyboard → Shortcut presets.");
            }
            Category::Disabled => {
                ui.label(RichText::new("It will do nothing.").color(MUTED));
            }
        }
        ui.add_space(8.0);
        let mut out = None;
        ui.horizontal(|ui| {
            let apply = primary("Apply")
                .min_size(Vec2::new(90.0, 30.0));
            if ui.add(apply).on_hover_text("Saved to the device right away").clicked() {
                out = Some(self.editor.build(default));
            }
            if ui.add(egui::Button::new("Reset to default").min_size(Vec2::new(0.0, 30.0))).clicked() {
                out = Some(default.clone());
                self.editor.category = Category::Default;
            }
            if ui.add(egui::Button::new("Close").min_size(Vec2::new(0.0, 30.0))).on_hover_text("Esc").clicked() {
                self.editor = ActionEditor::default();
            }
        });
        out
    }
}
fn turbo_row(ui: &mut egui::Ui, turbo: &mut bool, rate: &mut u16) {
    ui.horizontal(|ui| {
        switch(ui, turbo, "Turbo (repeat while held)");
        if *turbo {
            ui.add(egui::Slider::new(rate, 1..=50).suffix(" per second"));
        }
    });
}


pub(super) fn egui_key_to_hid(k: Key) -> Option<u8> {
    use Key::*;
    let letters = [A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z];
    if let Some(i) = letters.iter().position(|x| *x == k) {
        return Some(0x04 + i as u8);
    }
    let digits = [Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9, Num0];
    if let Some(i) = digits.iter().position(|x| *x == k) {
        return Some(0x1E + i as u8);
    }
    let fkeys = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(i) = fkeys.iter().position(|x| *x == k) {
        return Some(0x3A + i as u8);
    }
    let fhigh = [F13, F14, F15, F16, F17, F18, F19, F20, F21, F22, F23, F24];
    if let Some(i) = fhigh.iter().position(|x| *x == k) {
        return Some(0x68 + i as u8);
    }
    Some(match k {
        Enter => 0x28,
        Escape => 0x29,
        Backspace => 0x2A,
        Tab => 0x2B,
        Space => 0x2C,
        Minus => 0x2D,
        Equals => 0x2E,
        OpenBracket => 0x2F,
        CloseBracket => 0x30,
        Backslash => 0x31,
        Semicolon => 0x33,
        Quote => 0x34,
        Backtick => 0x35,
        Comma => 0x36,
        Period => 0x37,
        Slash => 0x38,
        Insert => 0x49,
        Home => 0x4A,
        PageUp => 0x4B,
        Delete => 0x4C,
        End => 0x4D,
        PageDown => 0x4E,
        ArrowRight => 0x4F,
        ArrowLeft => 0x50,
        ArrowDown => 0x51,
        ArrowUp => 0x52,
        _ => return None,
    })
}

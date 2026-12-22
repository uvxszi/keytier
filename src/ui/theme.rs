//! Colours, type and icons.

use std::sync::atomic::{AtomicU32, Ordering};

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, RichText, Stroke, Vec2};

pub const BG: Color32 = Color32::from_rgb(0x0f, 0x11, 0x14);
pub const PANEL: Color32 = Color32::from_rgb(0x14, 0x17, 0x1b);
pub const CARD: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x22);
pub const CARD_HI: Color32 = Color32::from_rgb(0x25, 0x2a, 0x31);
pub const HOVER: Color32 = Color32::from_rgb(0x2f, 0x35, 0x3e);
pub const BORDER: Color32 = Color32::from_rgb(0x2a, 0x2f, 0x37);
/// Outline of controls: must stand out from a card.
pub const OUTLINE: Color32 = Color32::from_rgb(0x55, 0x5d, 0x69);
/// Behind device drawings, so their light reads as light.
pub const STAGE: Color32 = Color32::from_rgb(0x0a, 0x0b, 0x0d);
pub const TEXT: Color32 = Color32::from_rgb(0xea, 0xec, 0xef);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa2, 0xad);
pub const WARN: Color32 = Color32::from_rgb(0xff, 0xb4, 0x4c);
pub const ERROR: Color32 = Color32::from_rgb(0xff, 0x7b, 0x7b);
pub const INFO: Color32 = Color32::from_rgb(0x7a, 0xbc, 0xff);
pub const FOCUS: Color32 = Color32::WHITE;

/// Accent colours to choose from. All are light enough for black text.
pub const ACCENTS: [(&str, [u8; 3]); 6] = [
    ("Green", [0x3d, 0xdc, 0x84]),
    ("Blue", [0x5b, 0xb0, 0xff]),
    ("Violet", [0xb3, 0x9b, 0xff]),
    ("Pink", [0xff, 0x8f, 0xc0]),
    ("Orange", [0xff, 0xa2, 0x5c]),
    ("White", [0xe4, 0xe7, 0xec]),
];

static ACCENT: AtomicU32 = AtomicU32::new(0x3d_dc_84);

pub fn accent() -> Color32 {
    let v = ACCENT.load(Ordering::Relaxed);
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The accent, darkened for fills behind normal text.
pub fn accent_dim() -> Color32 {
    let a = accent();
    let f = |c: u8, base: u8| (base as f32 + (c as f32 - base as f32) * 0.30) as u8;
    Color32::from_rgb(f(a.r(), CARD.r()), f(a.g(), CARD.g()), f(a.b(), CARD.b()))
}

pub fn set_accent(name: &str) {
    let c = ACCENTS.iter().find(|a| a.0 == name).unwrap_or(&ACCENTS[0]).1;
    ACCENT.store((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32, Ordering::Relaxed);
}

/// Glyphs of the Windows icon fonts (Segoe Fluent Icons / MDL2 Assets).
pub mod icon {
    pub const HOME: &str = "\u{E80F}";
    pub const SYNC: &str = "\u{E790}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const MOUSE: &str = "\u{E962}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const LAPTOP: &str = "\u{E7F8}";
    pub const KEYPAD: &str = "\u{E7FC}";
    pub const MOUSEPAD: &str = "\u{EFA5}";
    pub const HEADSET: &str = "\u{E7F6}";
    pub const SPEAKER: &str = "\u{E7F5}";
    pub const LIGHT: &str = "\u{EA80}";
    pub const MONITOR: &str = "\u{E7F4}";
    pub const MICROPHONE: &str = "\u{E720}";
    pub const CHIP: &str = "\u{E950}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const REFRESH: &str = "\u{E72C}";
    pub const HELP: &str = "\u{E897}";
    pub const LOCK: &str = "\u{E72E}";
    pub const DELETE: &str = "\u{E74D}";
    pub const RENAME: &str = "\u{E8AC}";
    pub const COPY: &str = "\u{E8C8}";
    pub const ADD: &str = "\u{E710}";
    pub const CLOSE: &str = "\u{E711}";
    pub const CHECK: &str = "\u{E73E}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const INFO: &str = "\u{E946}";
    pub const BATTERY: &str = "\u{E83F}";
    pub const CHARGING: &str = "\u{EA93}";
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn semi(size: f32) -> FontId {
    FontId::new(size, semibold())
}

pub fn title(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(semi(size)).color(TEXT)
}

pub fn icon_text(glyph: &str, size: f32) -> RichText {
    RichText::new(glyph).font(icon_font(size))
}

pub fn setup(ctx: &egui::Context) {
    // Segoe UI and the Windows icon font, with egui's own as fallback.
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or("C:\\Windows".into()).join("Fonts");
    let mut load = |name: &str, file: &str| {
        let ok = std::fs::read(dir.join(file)).map(|b| fonts.font_data.insert(name.into(), egui::FontData::from_owned(b).into()));
        ok.is_ok()
    };
    let (regular, semi, symbol) = (load("segoe", "segoeui.ttf"), load("segoe_semi", "seguisb.ttf"), load("symbol", "seguisym.ttf"));
    let icons = load("icons", "SegoeIcons.ttf") || load("icons", "segmdl2.ttf");
    let base = fonts.families[&FontFamily::Proportional].clone();
    let stack = |first: &[(bool, &str)]| {
        let mut v: Vec<String> = first.iter().filter(|f| f.0).map(|f| f.1.to_string()).collect();
        v.extend(base.iter().cloned());
        if symbol {
            v.push("symbol".into());
        }
        v
    };
    fonts.families.insert(FontFamily::Proportional, stack(&[(regular, "segoe")]));
    fonts.families.insert(semibold(), stack(&[(semi, "segoe_semi"), (regular, "segoe")]));
    fonts.families.insert(FontFamily::Name("icons".into()), stack(&[(icons, "icons")]));
    ctx.set_fonts(fonts);
    apply(ctx);
}

/// (Re)apply the style, e.g. after the accent changed.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals(egui::Visuals::dark());
    ctx.style_mut(|s| {
        // Controls react where they are drawn, not near it.
        s.interaction.interact_radius = 0.0;
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_rail_height = 5.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.5));
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.window_stroke = Stroke::new(1.0_f32, BORDER);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = STAGE;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = accent_dim();
        v.selection.stroke = Stroke::new(1.0_f32, accent());
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        let r = CornerRadius::same(7);
        let w = &mut v.widgets;
        w.inactive.bg_fill = CARD_HI;
        w.inactive.weak_bg_fill = CARD_HI;
        w.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(0x3a, 0x41, 0x4b));
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = HOVER;
        w.hovered.weak_bg_fill = HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0_f32, OUTLINE);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        // Focused widgets use the "active" look: a clear white outline, so
        // keyboard users always see where they are.
        w.active.bg_fill = accent_dim();
        w.active.weak_bg_fill = accent_dim();
        w.active.bg_stroke = Stroke::new(2.0_f32, FOCUS);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open.bg_fill = HOVER;
        w.open.weak_bg_fill = HOVER;
        w.open.corner_radius = r;
    });
}

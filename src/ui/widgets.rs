//! Controls shared by the pages. All of them take keyboard focus and show it.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Mesh, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, WidgetType,
};

use super::theme::*;
use crate::sync::effects::{bytes, hsv, to_hsv};

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Space for a control that reacts exactly where it is drawn. (egui's own
/// `allocate_exact_size` reacts across the whole column in some layouts.)
pub fn area(ui: &mut Ui, size: Vec2, sense: Sense) -> (Rect, Response) {
    let (rect, r) = ui.allocate_exact_size(size, Sense::hover());
    let resp = ui.interact(rect, r.id.with("area"), sense);
    (rect, resp)
}

/// Where the left button holds or clicked a control.
fn held_at(ui: &Ui, r: &Response) -> Option<Pos2> {
    let held = r.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    (held || r.clicked_by(egui::PointerButton::Primary)).then(|| r.interact_pointer_pos()).flatten()
}

pub fn focus_ring(ui: &Ui, resp: &Response, rect: Rect) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(1.0), 8.0, Stroke::new(2.0_f32, FOCUS), StrokeKind::Outside);
    }
}

pub fn card<R>(ui: &mut Ui, heading: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = egui::Frame::NONE
        .fill(CARD)
        .corner_radius(12.0)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !heading.is_empty() {
                ui.label(title(heading, 16.0));
                ui.add_space(6.0);
            }
            add(ui)
        })
        .inner;
    ui.add_space(14.0);
    r
}

pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(MUTED));
}

/// A message with an icon, on a tinted strip.
pub fn notice(ui: &mut Ui, color: Color32, glyph: &str, text: &str) {
    let bg = Color32::from_rgb(
        ((CARD.r() as u16 * 5 + color.r() as u16) / 6) as u8,
        ((CARD.g() as u16 * 5 + color.g() as u16) / 6) as u8,
        ((CARD.b() as u16 * 5 + color.b() as u16) / 6) as u8,
    );
    egui::Frame::NONE.fill(bg).corner_radius(8.0).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.label(icon_text(glyph, 15.0).color(color));
            ui.add(egui::Label::new(RichText::new(text).size(13.0)).wrap());
        });
    });
    ui.add_space(8.0);
}

pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> Response {
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(12.0), color);
    let (r, resp) = ui.allocate_exact_size(g.size() + Vec2::new(16.0, 5.0), Sense::hover());
    ui.painter().rect_stroke(r, r.height() / 2.0, Stroke::new(1.0_f32, color.gamma_multiply(0.55)), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
    resp
}

/// One line of text that ends in "…" when it doesn't fit.
pub fn line(ui: &Ui, at: Pos2, width: f32, text: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(at, g, color);
}

pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).font(semi(14.0)).color(Color32::BLACK)).fill(accent()).stroke(Stroke::NONE)
}

pub fn icon_button(ui: &mut Ui, glyph: &str, name: &str) -> Response {
    let r = ui.add(egui::Button::new(icon_text(glyph, 14.0)).min_size(Vec2::splat(32.0)));
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    r.on_hover_text(name)
}

/// On/off switch with its label. The whole row is clickable.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let font = FontId::proportional(14.0);
    let track = Vec2::new(38.0, 22.0);
    let gap = if label.is_empty() { 0.0 } else { 10.0 };
    let color = if ui.is_enabled() { TEXT } else { MUTED };
    let wrap = (ui.available_width() - track.x - gap).max(40.0);
    let text = ui.painter().layout(label.to_owned(), font, color, wrap);
    let size = Vec2::new(track.x + gap + text.size().x, track.y.max(text.size().y));
    let (rect, mut resp) = area(ui, size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, label));
    let k = ui.ctx().animate_bool_with_time(resp.id, *on, 0.12);
    let t = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - track.y / 2.0), track);
    let off = if resp.hovered() { HOVER } else { CARD_HI };
    let p = ui.painter();
    let dim = if ui.is_enabled() { 1.0 } else { 0.45 };
    p.rect(t, 11.0, off.lerp_to_gamma(accent(), k).gamma_multiply(dim), Stroke::new(1.0_f32, OUTLINE.lerp_to_gamma(accent(), k).gamma_multiply(dim)), StrokeKind::Inside);
    let knob = Color32::from_rgb(0xc8, 0xcd, 0xd4).lerp_to_gamma(Color32::BLACK, k);
    p.circle_filled(Pos2::new(t.left() + 11.0 + k * (track.x - 22.0), t.center().y), 7.0, knob.gamma_multiply(dim));
    p.galley(Pos2::new(t.right() + gap, rect.center().y - text.size().y / 2.0), text, color);
    focus_ring(ui, &resp, t);
    resp
}

/// One choice out of a few, as a single joined control.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, String)]) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        for (v, label) in options {
            let sel = *value == *v;
            let mut text = RichText::new(label).color(if sel { Color32::BLACK } else { TEXT });
            if sel {
                text = text.font(semi(14.0));
            }
            let btn = egui::Button::new(text).fill(if sel { accent() } else { CARD_HI }).min_size(Vec2::new(54.0, 30.0));
            let btn = if sel { btn.stroke(Stroke::NONE) } else { btn };
            if ui.add(btn).clicked() && !sel {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

/// A thin usage bar with a caption.
pub fn meter(ui: &mut Ui, frac: f32, text: &str, warn: bool) {
    ui.label(RichText::new(text).size(13.0).color(TEXT));
    let w = ui.available_width().min(520.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 8.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 4.0, CARD_HI);
    let mut f = r;
    f.set_width((r.width() * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { 8.0 } else { 0.0 }));
    p.rect_filled(f, 4.0, if warn { WARN } else { accent() });
}

/// Entry in the side bar: icon, title, optional second line and light dot.
pub fn nav(ui: &mut Ui, selected: bool, glyph: &str, name: &str, sub: Option<(&str, Color32)>, dot: Option<Color32>) -> Response {
    let h = if sub.is_some() { 50.0 } else { 38.0 };
    let (rect, resp) = area(ui, Vec2::new(ui.available_width(), h), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, name));
    let p = ui.painter();
    let fill = if selected { CARD_HI } else if resp.hovered() { CARD } else { Color32::TRANSPARENT };
    p.rect_filled(rect, 8.0, fill);
    let tint = if selected { accent() } else { MUTED };
    p.text(rect.left_center() + Vec2::new(22.0, 0.0), Align2::CENTER_CENTER, glyph, icon_font(17.0), tint);
    let right = if dot.is_some() { 26.0 } else { 10.0 };
    let x = rect.left() + 44.0;
    let w = rect.right() - right - x;
    match sub {
        Some((s, c)) => {
            line(ui, Pos2::new(x, rect.top() + 7.0), w, name, semi(14.0), TEXT);
            line(ui, Pos2::new(x, rect.top() + 26.0), w, s, FontId::proportional(12.0), c);
        }
        None => line(ui, Pos2::new(x, rect.center().y - 9.5), w, name, semi(14.0), TEXT),
    }
    if let Some(c) = dot {
        let at = rect.right_center() - Vec2::new(16.0, 0.0);
        p.circle_filled(at, 7.5, c.gamma_multiply(0.22));
        p.circle_filled(at, 4.0, c);
    }
    focus_ring(ui, &resp, rect);
    ui.add_space(2.0);
    resp
}

/// Effect choice with a small live strip.
pub fn effect_tile(ui: &mut Ui, selected: bool, name: &str, color: impl Fn(f32) -> Color32) -> Response {
    let (rect, resp) = area(ui, Vec2::new(100.0, 62.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, ui.is_enabled(), selected, name));
    let p = ui.painter();
    let fill = if selected { accent_dim() } else if resp.hovered() { HOVER } else { CARD_HI };
    let edge = if selected { Stroke::new(1.5_f32, accent()) } else { Stroke::new(1.0_f32, BORDER) };
    p.rect(rect, 9.0, fill, edge, StrokeKind::Inside);
    let strip = Rect::from_min_size(rect.min + Vec2::new(10.0, 11.0), Vec2::new(rect.width() - 20.0, 14.0));
    p.rect_filled(strip, 7.0, STAGE);
    let n = 9;
    for i in 0..n {
        let x = i as f32 / (n - 1) as f32;
        p.circle_filled(Pos2::new(strip.left() + 8.0 + x * (strip.width() - 16.0), strip.center().y), 3.4, color(x));
    }
    p.text(Pos2::new(rect.center().x, rect.bottom() - 17.0), Align2::CENTER_CENTER, name, FontId::proportional(13.0), TEXT);
    focus_ring(ui, &resp, rect);
    resp
}

pub const SWATCHES: [[u8; 3]; 10] = [
    [255, 255, 255],
    [255, 170, 90],
    [255, 0, 0],
    [255, 90, 0],
    [255, 200, 0],
    [0, 255, 70],
    [0, 200, 255],
    [0, 60, 255],
    [150, 0, 255],
    [255, 0, 140],
];

/// Colour picker: saturation/brightness field, hue bar, hex, swatches.
/// `hue` keeps the hue while the colour is grey or black.
pub fn color_picker(ui: &mut Ui, value: &mut [u8; 3], hue: &mut f32) -> bool {
    let old = *value;
    let [h, mut s, mut v] = to_hsv(*value);
    if s > 0.0 && v > 0.0 && bytes(hsv(*hue, s, v)) != *value {
        *hue = h;
    }
    let w = ui.available_width().min(340.0);
    let (field, r) = area(ui, Vec2::new(w, 120.0), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, true, "Saturation and brightness"));
    let step = arrows(ui, &r);
    if let Some(at) = held_at(ui, &r) {
        s = ((at.x - field.left()) / field.width()).clamp(0.0, 1.0);
        v = 1.0 - ((at.y - field.top()) / field.height()).clamp(0.0, 1.0);
        *value = bytes(hsv(*hue, s, v));
    } else if step != Vec2::ZERO {
        (s, v) = ((s + step.x * 0.05).clamp(0.0, 1.0), (v - step.y * 0.05).clamp(0.0, 1.0));
        *value = bytes(hsv(*hue, s, v));
    }
    let full = *hue;
    gradient(ui, field, 16, 10, |x, y| rgb(bytes(hsv(full, x, 1.0 - y))));
    let knob = Pos2::new(field.left() + s * field.width(), field.top() + (1.0 - v) * field.height());
    ui.painter().circle(knob, 7.0, rgb(*value), Stroke::new(2.0_f32, if v > 0.6 && s < 0.5 { Color32::BLACK } else { Color32::WHITE }));
    focus_ring(ui, &r, field);
    ui.add_space(4.0);

    let (bar, r) = area(ui, Vec2::new(w, 16.0), Sense::click_and_drag());
    r.widget_info(|| WidgetInfo::slider(true, (*hue * 360.0) as f64, "Hue"));
    let step = arrows(ui, &r);
    let new = match held_at(ui, &r) {
        Some(at) => Some(((at.x - bar.left()) / bar.width()).clamp(0.0, 0.999)),
        None if step.x != 0.0 => Some((*hue + step.x * 0.02).rem_euclid(1.0)),
        None => None,
    };
    if let Some(h) = new {
        *hue = h;
        // Picking a hue on white or black should show that hue.
        if s < 0.05 || v < 0.05 {
            (s, v) = (1.0, 1.0);
        }
        *value = bytes(hsv(h, s, v));
    }
    gradient(ui, bar, 24, 1, |x, _| rgb(bytes(hsv(x, 1.0, 1.0))));
    ui.painter().circle(Pos2::new(bar.left() + *hue * bar.width(), bar.center().y), 8.0, rgb(bytes(hsv(*hue, 1.0, 1.0))), Stroke::new(2.0_f32, Color32::WHITE));
    focus_ring(ui, &r, bar);
    ui.add_space(8.0);

    ui.horizontal_wrapped(|ui| {
        for c in SWATCHES {
            let (r, resp) = area(ui, Vec2::splat(24.0), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::ColorButton, true, format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])));
            let hi = *value == c || resp.has_focus();
            ui.painter().circle(r.center(), 10.0, rgb(c), Stroke::new(if hi { 2.5_f32 } else { 1.0 }, if hi { TEXT } else { OUTLINE }));
            if resp.clicked() {
                *value = c;
                *hue = to_hsv(c)[0];
            }
        }
    });
    ui.horizontal(|ui| {
        hint(ui, "Hex");
        let id = ui.id().with("hex");
        let mut text: String = ui
            .data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| format!("#{:02X}{:02X}{:02X}", value[0], value[1], value[2]));
        let e = ui.add(egui::TextEdit::singleline(&mut text).desired_width(86.0).char_limit(7));
        if e.changed() {
            let t = text.trim_start_matches('#');
            if let (6, Ok(n)) = (t.len(), u32::from_str_radix(t, 16)) {
                *value = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            }
        }
        // Keep what is being typed; otherwise follow the colour.
        let typing = e.has_focus();
        ui.data_mut(|d| if typing { d.insert_temp(id, text) } else { d.remove::<String>(id) });
    });
    *value != old
}

/// Arrow keys on a focused control (they don't move the focus meanwhile).
fn arrows(ui: &Ui, r: &Response) -> Vec2 {
    if !r.has_focus() {
        return Vec2::ZERO;
    }
    ui.memory_mut(|m| {
        let f = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        m.set_focus_lock_filter(r.id, f);
    });
    ui.input(|i| {
        let k = |key| i.num_presses(key) as f32;
        Vec2::new(k(egui::Key::ArrowRight) - k(egui::Key::ArrowLeft), k(egui::Key::ArrowDown) - k(egui::Key::ArrowUp))
    })
}

fn gradient(ui: &Ui, rect: Rect, nx: usize, ny: usize, color: impl Fn(f32, f32) -> Color32) {
    let mut m = Mesh::default();
    for y in 0..=ny {
        for x in 0..=nx {
            let (u, v) = (x as f32 / nx as f32, y as f32 / ny as f32);
            m.colored_vertex(Pos2::new(rect.left() + u * rect.width(), rect.top() + v * rect.height()), color(u, v));
            if x < nx && y < ny {
                let i = (y * (nx + 1) + x) as u32;
                let j = i + nx as u32 + 1;
                m.add_triangle(i, i + 1, j);
                m.add_triangle(i + 1, j + 1, j);
            }
        }
    }
    ui.painter().add(Shape::mesh(m));
    // Rounded look: paint the card colour over the corners.
    ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(3.0_f32, CARD), StrokeKind::Outside);
}

/// Slider that fills the width, with its caption and value above.
pub fn wide_slider(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, label: &str, suffix: &str) -> bool {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{value:.0}{suffix}")).font(semi(14.0)));
        });
    });
    ui.spacing_mut().slider_width = ui.available_width();
    bright_slider(ui);
    let r = ui.add(egui::Slider::new(value, range).step_by(1.0).show_value(false));
    r.widget_info(|| WidgetInfo::slider(true, 0.0, label));
    r.changed()
}

/// Sliders added to this `ui` fill with the full accent colour.
pub fn bright_slider(ui: &mut Ui) {
    ui.visuals_mut().selection.bg_fill = accent();
    ui.visuals_mut().widgets.inactive.bg_fill = CARD_HI;
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton};

    /// Draws `add` in the first of two columns, clicks at `pos`, and returns
    /// the rectangles of everything clickable.
    fn click(ctx: &egui::Context, pos: Pos2, button: PointerButton, mut add: impl FnMut(&mut Ui)) {
        let press = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Modifiers::NONE };
        for events in [vec![], vec![Event::PointerMoved(pos)], vec![press(true)], vec![press(false)], vec![]] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 500.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| ui.columns(2, |c| add(&mut c[0])));
            });
        }
    }

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        setup(&ctx);
        ctx
    }

    const START: [u8; 3] = [200, 100, 50];

    fn pick(ctx: &egui::Context, x: f32, y: f32, button: PointerButton) -> [u8; 3] {
        let (mut c, mut h) = (START, to_hsv(START)[0]);
        click(ctx, Pos2::new(x, y), button, |ui| {
            color_picker(ui, &mut c, &mut h);
        });
        c
    }

    #[test]
    fn color_box_reacts_only_inside() {
        let ctx = context();
        // The picker is 340 wide and starts at the panel's margin (8, 8).
        assert_ne!(pick(&ctx, 100.0, 60.0, PointerButton::Primary), START, "inside the box");
        assert_ne!(pick(&ctx, 100.0, 141.0, PointerButton::Primary), START, "hue bar");
        assert_eq!(pick(&ctx, 100.0, 60.0, PointerButton::Secondary), START, "right button");
        for (x, y) in [(350.0, 60.0), (355.0, 60.0), (450.0, 60.0), (580.0, 60.0), (450.0, 141.0), (4.0, 60.0), (100.0, 4.0), (450.0, 175.0), (800.0, 60.0)] {
            assert_eq!(pick(&ctx, x, y, PointerButton::Primary), START, "outside at {x},{y}");
        }
    }

    #[test]
    fn switch_reacts_only_on_itself() {
        let ctx = context();
        for (x, want) in [(20.0, true), (70.0, true), (300.0, false), (560.0, false)] {
            let mut on = false;
            click(&ctx, Pos2::new(x, 20.0), PointerButton::Primary, |ui| drop(switch(ui, &mut on, "Some setting")));
            assert_eq!(on, want, "at {x}");
        }
    }
}

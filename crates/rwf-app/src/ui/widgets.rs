// RWildFire - a fractal flame editor written in Rust
// Copyright (C) 2026 Christian Nielebock
//
// Ported from JWildfire - an image and animation processor written in Java
// Copyright (C) 1995-2026 Andreas Maschke
//
// This program is free software: you can redistribute it and/or modify it under the terms of
// the GNU Lesser General Public License as published by the Free Software Foundation, either
// version 3 of the License, or (at your option) any later version.
//
// This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY;
// without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
// See the GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License along with this
// program. If not, see <https://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Small reusable widgets.

use egui::{Color32, CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use rwf_core::Gradient;

use crate::theme;

pub fn gradient_color(g: &Gradient, t: f64) -> Color32 {
    let i = ((t.clamp(0.0, 1.0)) * (g.colors.len() - 1) as f64).round() as usize;
    let c = g.colors[i.min(g.colors.len() - 1)];
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Paints a horizontal gradient strip; returns the response (clickable).
pub fn gradient_strip(ui: &mut Ui, g: &Gradient, height: f32, marker: Option<f64>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    paint_gradient(ui, rect, g);
    if let Some(m) = marker {
        let x = rect.left() + rect.width() * m.clamp(0.0, 1.0) as f32;
        let p = ui.painter();
        p.line_segment([pos2(x, rect.top() - 2.0), pos2(x, rect.bottom() + 2.0)], Stroke::new(3.0, Color32::BLACK));
        p.line_segment([pos2(x, rect.top() - 2.0), pos2(x, rect.bottom() + 2.0)], Stroke::new(1.5, Color32::WHITE));
    }
    resp
}

pub fn paint_gradient(ui: &Ui, rect: Rect, g: &Gradient) {
    let p = ui.painter();
    let n = g.colors.len();
    let w = rect.width() / n as f32;
    let mut mesh = egui::Mesh::default();
    for (i, c) in g.colors.iter().enumerate() {
        let r = Rect::from_min_max(pos2(rect.left() + i as f32 * w, rect.top()), pos2(rect.left() + (i + 1) as f32 * w + 0.5, rect.bottom()));
        mesh.add_colored_rect(r, Color32::from_rgb(c[0], c[1], c[2]));
    }
    p.add(egui::Shape::mesh(mesh));
    p.rect_stroke(rect, CornerRadius::same(3), Stroke::new(1.0, theme::BORDER), StrokeKind::Outside);
}

/// Two-column property grid helper.
pub fn grid(ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([10.0, 6.0]).min_col_width(92.0).show(ui, add);
}

pub fn label(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(theme::TEXT_MUTED));
}

/// A section header: open or closed, and whether its reset button was clicked.
pub struct Section {
    pub open: bool,
    pub reset: bool,
}

/// Keys of the closed sections (kept in the preferences, see [`set_closed_sections`]).
static CLOSED: std::sync::Mutex<std::collections::BTreeSet<String>> = std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Sets the closed sections (from the preferences, at start).
pub fn set_closed_sections(keys: &[String]) {
    if let Ok(mut c) = CLOSED.lock() {
        *c = keys.iter().cloned().collect();
    }
}

/// The closed sections (to keep in the preferences).
pub fn closed_sections() -> Vec<String> {
    CLOSED.lock().map(|c| c.iter().cloned().collect()).unwrap_or_default()
}

/// Section header: a full-width bar with a bold title; a click opens or closes the section,
/// with an optional reset button at its right end. The caller draws the content only when
/// `open`.
pub fn section(ui: &mut Ui, text: &str, reset: bool) -> Section {
    let id = ui.id().with(("section", text));
    let key = format!("{:016x}", id.value());
    let mut open = CLOSED.lock().map(|c| !c.contains(&key)).unwrap_or(true);
    ui.add_space(10.0);
    let font = egui::FontId::proportional(theme::fs(13.5));
    let h = ui.fonts_mut(|f| f.row_height(&font)) + 10.0;
    let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let reset_rect = Rect::from_min_max(pos2(rect.right() - h, rect.top()), rect.max);
    let reset_r = (reset && open).then(|| ui.interact(reset_rect, id.with("reset"), Sense::click()));
    let on_reset = reset_r.as_ref().is_some_and(|r| r.hovered());
    let bar = bar.on_hover_text(if open { "Click to close this section" } else { "Click to open this section" });
    if bar.clicked() && !reset_r.as_ref().is_some_and(|r| r.clicked()) {
        open = !open;
        if let Ok(mut c) = CLOSED.lock() {
            if open {
                c.remove(&key);
            } else {
                c.insert(key.clone());
            }
        }
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let fill = if bar.hovered() && !on_reset { theme::SURFACE_HOVER } else { theme::SURFACE };
        p.rect_filled(rect, CornerRadius::same(4), fill);
        p.rect_filled(Rect::from_min_size(rect.min, vec2(3.0, h)), CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, theme::ACCENT);
        let arrow = if open { crate::icons::CARET_DOWN } else { crate::icons::CARET_RIGHT };
        p.text(pos2(rect.left() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, arrow, egui::FontId::proportional(theme::fs(12.0)), theme::TEXT_MUTED);
        bold_text(p, pos2(rect.left() + 10.0 + theme::fs(18.0), rect.center().y), text, font, theme::TEXT);
        if let Some(r) = &reset_r {
            let c = if r.hovered() { theme::TEXT } else { theme::TEXT_MUTED };
            p.text(reset_rect.center(), egui::Align2::CENTER_CENTER, crate::icons::REFRESH, egui::FontId::proportional(theme::fs(12.0)), c);
        }
    }
    let clicked = reset_r.is_some_and(|r| r.on_hover_text(format!("Reset {} to the defaults", text.to_lowercase())).clicked());
    ui.add_space(4.0);
    Section { open, reset: clicked }
}

/// Sub-section inside a section: a lighter, inset bar with a smaller bold title; a click opens
/// or closes it. `id` keeps the state when the title changes (counts, "on"). Draws `add`
/// (indented) when open. A state the user picked is kept in the preferences next to the closed
/// sections ("o:" / "c:" + key); until then `default_open` decides.
pub fn sub_section<R>(ui: &mut Ui, id: &str, title: &str, default_open: bool, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let key = format!("{:016x}", ui.id().with(("sub-section", id)).value());
    let (open_key, closed_key) = (format!("o:{key}"), format!("c:{key}"));
    let mut open = CLOSED
        .lock()
        .map(|c| if c.contains(&open_key) { true } else if c.contains(&closed_key) { false } else { default_open })
        .unwrap_or(default_open);
    ui.add_space(6.0);
    let font = egui::FontId::proportional(theme::fs(12.5));
    let h = ui.fonts_mut(|f| f.row_height(&font)) + 7.0;
    let width = ui.available_width();
    let (full, bar) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    let rect = Rect::from_min_max(pos2(full.left() + 6.0, full.top()), full.max);
    let bar = bar.on_hover_text(if open { "Click to close this part" } else { "Click to open this part" });
    if bar.clicked() {
        open = !open;
        if let Ok(mut c) = CLOSED.lock() {
            c.remove(&open_key);
            c.remove(&closed_key);
            c.insert(if open { open_key } else { closed_key });
        }
    }
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let fill = if bar.hovered() { theme::SURFACE_HOVER } else { theme::SURFACE.gamma_multiply(0.7) };
        p.rect_filled(rect, CornerRadius::same(3), fill);
        p.rect_filled(Rect::from_min_size(rect.min, vec2(2.0, h)), CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }, theme::ACCENT_DIM);
        let arrow = if open { crate::icons::CARET_DOWN } else { crate::icons::CARET_RIGHT };
        p.text(pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, arrow, egui::FontId::proportional(theme::fs(11.0)), theme::TEXT_MUTED);
        bold_text(p, pos2(rect.left() + 8.0 + theme::fs(16.0), rect.center().y), title, font, theme::TEXT);
    }
    ui.add_space(3.0);
    if !open {
        return None;
    }
    let r = egui::Frame::NONE.inner_margin(egui::Margin { left: 10, ..Default::default() }).show(ui, add).inner;
    Some(r)
}

/// Text drawn twice, a fraction of a pixel apart: bold without a bold font.
fn bold_text(p: &egui::Painter, pos: egui::Pos2, text: &str, font: egui::FontId, color: Color32) {
    p.text(pos, egui::Align2::LEFT_CENTER, text, font.clone(), color);
    p.text(pos + vec2(0.7, 0.0), egui::Align2::LEFT_CENTER, text, font, color);
}

/// Labeled slider row inside a [`grid`]. Values outside the range can still be typed in; a
/// double-click resets the value to `default`.
pub fn slider(ui: &mut Ui, text: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, default: f64) -> Response {
    label(ui, text);
    let r = ui.add(egui::Slider::new(v, range).clamping(egui::SliderClamping::Never).max_decimals(4));
    ui.end_row();
    reset_on_double_click(r, v, default)
}

/// [`slider`] on a logarithmic scale.
pub fn slider_log(ui: &mut Ui, text: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, default: f64) -> Response {
    label(ui, text);
    let r = ui.add(egui::Slider::new(v, range).logarithmic(true).clamping(egui::SliderClamping::Never).max_decimals(3));
    ui.end_row();
    reset_on_double_click(r, v, default)
}

/// Sets `v` to `default` when the widget of `r` was double-clicked (and reports the change).
/// The pointer input is checked as well: a slider's track only senses drags.
pub fn reset_on_double_click<T: Copy + PartialEq>(mut r: Response, v: &mut T, default: T) -> Response {
    let on_widget = r.ctx.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary) && i.pointer.interact_pos().is_some_and(|p| r.rect.contains(p)));
    if (r.double_clicked() || on_widget) && *v != default {
        *v = default;
        r.mark_changed();
    }
    r
}

/// The default flame, for the defaults of the flame's sliders.
pub fn flame_defaults() -> &'static rwf_core::Flame {
    static FLAME: std::sync::LazyLock<rwf_core::Flame> = std::sync::LazyLock::new(rwf_core::Flame::default);
    &FLAME
}

/// The default transform, for the defaults of the transform sliders.
pub fn xform_defaults() -> &'static rwf_core::model::XForm {
    static XFORM: std::sync::LazyLock<rwf_core::model::XForm> = std::sync::LazyLock::new(rwf_core::model::XForm::default);
    &XFORM
}

pub fn drag(ui: &mut Ui, text: &str, v: &mut f64, speed: f64) -> Response {
    label(ui, text);
    let r = ui.add(egui::DragValue::new(v).speed(speed).max_decimals(5));
    ui.end_row();
    r
}

/// Color picker for a `[u8; 3]`.
pub fn color_rgb(ui: &mut Ui, c: &mut [u8; 3]) -> Response {
    let mut col = Color32::from_rgb(c[0], c[1], c[2]);
    let r = egui::color_picker::color_edit_button_srgba(ui, &mut col, egui::color_picker::Alpha::Opaque);
    *c = [col.r(), col.g(), col.b()];
    r
}

/// Segmented control (tab bar).
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    egui::Frame::new().fill(theme::BG).corner_radius(8).inner_margin(3).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let w = (ui.available_width() - 2.0 * (options.len() as f32 - 1.0)) / options.len() as f32;
            for (opt, text) in options {
                let selected = *value == *opt;
                let fill = if selected { theme::SURFACE_HOVER } else { Color32::TRANSPARENT };
                let txt = egui::RichText::new(*text).color(if selected { theme::TEXT } else { theme::TEXT_MUTED });
                if ui.add_sized([w, 26.0], egui::Button::new(txt).fill(fill).corner_radius(6)).clicked() {
                    *value = *opt;
                }
            }
        });
    });
}

/// Flat icon-ish button with tooltip.
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str) -> Response {
    ui.add(egui::Button::new(egui::RichText::new(icon).size(theme::fs(14.0))).frame(false).min_size(vec2(24.0, 24.0))).on_hover_text(tip)
}

/// Combo box of the random symmetry generators.
pub fn symmetry_combo(ui: &mut Ui, id: &str, value: &mut rwf_core::random::SymmetryGen) {
    egui::ComboBox::from_id_salt(id).width(120.0).selected_text(value.label()).show_ui(ui, |ui| {
        for g in rwf_core::random::SymmetryGen::ALL {
            ui.selectable_value(value, *g, g.label());
        }
    });
}

/// Combo box of the random gradient generators.
pub fn gradient_gen_combo(ui: &mut Ui, id: &str, value: &mut rwf_core::random::gradients::GradientGenerator) {
    egui::ComboBox::from_id_salt(id).width(120.0).selected_text(value.label()).show_ui(ui, |ui| {
        for g in rwf_core::random::gradients::GradientGenerator::ALL {
            ui.selectable_value(value, *g, g.label());
        }
    });
}

/// Combo box of the random weighting field generators.
pub fn weighting_combo(ui: &mut Ui, id: &str, value: &mut rwf_core::random::WeightingGen) {
    egui::ComboBox::from_id_salt(id).width(120.0).selected_text(value.label()).show_ui(ui, |ui| {
        for g in rwf_core::random::WeightingGen::ALL {
            ui.selectable_value(value, *g, g.label());
        }
    });
}

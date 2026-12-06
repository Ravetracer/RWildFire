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

//! The shared flat, dark theme (`rtc_common::theme`) with RWildFire's orange accent.

use egui::Color32;

pub use rtc_common::theme::{BG, BORDER, CANVAS, FONT_PERCENT_RANGE, PANEL, SURFACE, SURFACE_HOVER, TEXT, TEXT_MUTED, WARN, fs};

pub const ACCENT: Color32 = rtc_common::theme::ORANGE.color;
pub const ACCENT_DIM: Color32 = rtc_common::theme::ORANGE.dim;

/// Sets the theme; `font_percent` scales every font of the UI.
pub fn apply(ctx: &egui::Context, font_percent: u32) {
    rtc_common::theme::apply(ctx, font_percent, rtc_common::theme::ORANGE);
}

/// Small uppercase section label.
pub fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text.to_uppercase()).size(fs(10.5)).color(TEXT_MUTED).strong());
    ui.add_space(2.0);
}

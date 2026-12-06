// RWildFire - a fractal flame editor written in Rust
// Copyright (C) 2026 Christian Nielebock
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

//! The image effects of [`super::effects`] for images too large to hold in memory at once
//! (quilts), processed in horizontal bands.
//!
//! Per-pixel effects get the pixel's position in the whole image, so vignette and grain match
//! a single render. The wide blurs (dark channel for dehaze, tone mask, clarity) are computed
//! on a copy of the whole image downscaled to at most `max_field` pixels and read back
//! bilinearly; their blurs are smooth, so the result looks the same as at full size (and is
//! the same, up to rounding, when no downscaling is needed). The fine texture blur runs at full
//! size on each band, which needs [`BandedEffects::margin`] rows of overlap above and below.
//!
//! Use: [`BandedEffects::passes`] lists the passes over the whole image (rows in any order,
//! each row once per pass) that must come before [`BandedEffects::apply_rows`].

use rayon::prelude::*;

use super::effects::{
    FLAG_CLARITY, FLAG_CURVES, FLAG_DEHAZE, FLAG_TEXTURE, FLAG_TONES, ImageEffects, Local, Prepared, SIGMA_CLARITY, SIGMA_HAZE, SIGMA_TEXTURE,
    SIGMA_TONES, base, blur, box_radii, finish, lum, to_u8,
};

/// Default size of the downscaled helper images (2048 × 2048 pixels).
pub const FIELD_PIXELS: usize = 1 << 22;

/// A pass over the whole image before the effects are applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Collects the dark channel (dehaze).
    Dark,
    /// Collects the luminance after dehaze, exposure and contrast (tone mask, clarity).
    Lum,
}

/// Effects of one image, applied band by band.
pub struct BandedEffects {
    p: Prepared,
    lut: Vec<f32>,
    width: usize,
    height: usize,
    /// Downscale factor of the helper images and their size.
    scale: usize,
    lw: usize,
    lh: usize,
    /// Sums and pixel counts of the pass in progress, per helper pixel.
    sum: Vec<f32>,
    count: Vec<u32>,
    dark: Vec<f32>,
    mask: Vec<f32>,
    clarity: Vec<f32>,
    texture_radii: [u32; 3],
}

impl BandedEffects {
    /// The effects for a `width` × `height` image, with helper images of at most `max_field`
    /// pixels; `None` when no effect changes the image.
    pub fn new(fx: &ImageEffects, width: u32, height: u32, max_field: usize) -> Option<Self> {
        let p = Prepared::new(fx, width, height);
        if p.flags == 0 || width == 0 || height == 0 {
            return None;
        }
        let (w, h) = (width as usize, height as usize);
        let mut scale = 1;
        while w.div_ceil(scale) * h.div_ceil(scale) > max_field.max(1) {
            scale += 1;
        }
        let (lw, lh) = (w.div_ceil(scale), h.div_ceil(scale));
        let lut = if p.has(FLAG_CURVES) { fx.curve_lut() } else { Vec::new() };
        let texture_radii = box_radii((SIGMA_TEXTURE * h as f64).max(0.6));
        Some(Self {
            p,
            lut,
            width: w,
            height: h,
            scale,
            lw,
            lh,
            sum: Vec::new(),
            count: Vec::new(),
            dark: Vec::new(),
            mask: Vec::new(),
            clarity: Vec::new(),
            texture_radii,
        })
    }

    /// Downscale factor of the helper images (1: full size, the same as
    /// [`super::effects::apply`] on the whole image).
    pub fn scale(&self) -> usize {
        self.scale
    }

    /// The passes needed before [`Self::apply_rows`], in this order.
    pub fn passes(&self) -> Vec<Pass> {
        let mut out = Vec::new();
        if self.p.has(FLAG_DEHAZE) {
            out.push(Pass::Dark);
        }
        if self.p.flags & (FLAG_TONES | FLAG_CLARITY) != 0 {
            out.push(Pass::Lum);
        }
        out
    }

    /// Rows of overlap [`Self::apply_rows`] needs above and below the rows it changes.
    pub fn margin(&self) -> usize {
        if self.p.has(FLAG_TEXTURE) { self.texture_radii.iter().map(|r| *r as usize).sum() } else { 0 }
    }

    /// Adds full-width RGBA rows starting at row `y0` to `pass`.
    pub fn add_rows(&mut self, pass: Pass, y0: usize, rgba: &[u8]) {
        if self.sum.is_empty() {
            self.sum = vec![0.0; self.lw * self.lh];
            self.count = vec![0; self.lw * self.lh];
        }
        let w = self.width;
        for (dy, row) in rgba.chunks_exact(w * 4).enumerate() {
            let y = y0 + dy;
            let ly = y / self.scale;
            let values: Vec<f32> = (0..w)
                .into_par_iter()
                .map(|x| {
                    let c = color(row, x);
                    match pass {
                        Pass::Dark => c.into_iter().fold(1f32, f32::min),
                        Pass::Lum => lum(base(&self.p, c, self.dark_at(x, y))),
                    }
                })
                .collect();
            for (x, v) in values.into_iter().enumerate() {
                let i = ly * self.lw + x / self.scale;
                self.sum[i] += v;
                self.count[i] += 1;
            }
        }
    }

    /// Finishes `pass`: averages and blurs its helper images.
    pub fn end_pass(&mut self, pass: Pass) {
        let mean: Vec<f32> = self.sum.iter().zip(&self.count).map(|(s, n)| if *n > 0 { s / *n as f32 } else { 0.0 }).collect();
        self.sum.clear();
        self.count.clear();
        let (lw, lh) = (self.lw, self.lh);
        let field = |radii: [u32; 3]| blur(&mean, lw, lh, radii);
        match pass {
            Pass::Dark => self.dark = field(self.radii(SIGMA_HAZE)),
            Pass::Lum => {
                if self.p.has(FLAG_TONES) {
                    self.mask = field(self.radii(SIGMA_TONES));
                }
                if self.p.has(FLAG_CLARITY) {
                    self.clarity = field(self.radii(SIGMA_CLARITY));
                }
            }
        }
    }

    /// Box radii on the helper images for a blur of `sigma` (fraction of the image height):
    /// the downscaling already averaged `scale` pixels (variance (scale² - 1) / 12).
    fn radii(&self, sigma: f64) -> [u32; 3] {
        let s = sigma * self.height as f64;
        let rest = (s * s - ((self.scale * self.scale) as f64 - 1.0) / 12.0).max(0.0).sqrt();
        box_radii((rest / self.scale as f64).max(0.6))
    }

    /// A helper image at the full-size pixel `x`, `y` (bilinear; 0 when not computed).
    fn field(&self, f: &[f32], x: usize, y: usize) -> f32 {
        if f.is_empty() {
            return 0.0;
        }
        if self.scale == 1 {
            return f[y * self.lw + x];
        }
        let s = self.scale as f32;
        let u = ((x as f32 + 0.5) / s - 0.5).clamp(0.0, (self.lw - 1) as f32);
        let v = ((y as f32 + 0.5) / s - 0.5).clamp(0.0, (self.lh - 1) as f32);
        let (x0, y0) = (u as usize, v as usize);
        let (x1, y1) = ((x0 + 1).min(self.lw - 1), (y0 + 1).min(self.lh - 1));
        let (fx, fy) = (u - x0 as f32, v - y0 as f32);
        let at = |x: usize, y: usize| f[y * self.lw + x];
        let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
        let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
        top + (bottom - top) * fy
    }

    fn dark_at(&self, x: usize, y: usize) -> f32 {
        self.field(&self.dark, x, y)
    }

    /// Applies the effects to `rows` (full-width RGBA rows of the image from row `y0` on).
    /// `above` and `below` are the image rows right before and after them, up to
    /// [`Self::margin`] each where the image has them; they are only read. Alpha stays.
    pub fn apply_rows(&self, above: &[u8], rows: &mut [u8], below: &[u8], y0: usize) {
        let w = self.width;
        let line = w * 4;
        let (na, nr, nb) = (above.len() / line, rows.len() / line, below.len() / line);
        let needs_lum = self.p.flags & (FLAG_TONES | FLAG_TEXTURE | FLAG_CLARITY) != 0;
        // Texture: the luminance of all given rows, blurred at full size.
        let texture = if self.p.has(FLAG_TEXTURE) {
            let rows: &[u8] = rows;
            let lums: Vec<f32> = (0..(na + nr + nb) * w)
                .into_par_iter()
                .map(|i| {
                    let (x, r) = (i % w, i / w);
                    let src = if r < na {
                        &above[r * line..]
                    } else if r < na + nr {
                        &rows[(r - na) * line..]
                    } else {
                        &below[(r - na - nr) * line..]
                    };
                    lum(base(&self.p, color(src, x), self.dark_at(x, y0 + r - na)))
                })
                .collect();
            blur(&lums, w, na + nr + nb, self.texture_radii)
        } else {
            Vec::new()
        };
        rows.par_chunks_exact_mut(line).enumerate().for_each(|(r, row)| {
            let y = y0 + r;
            for x in 0..w {
                let c = color(row, x);
                let dark = self.dark_at(x, y);
                let l = Local {
                    dark,
                    lum: if needs_lum { lum(base(&self.p, c, dark)) } else { 0.0 },
                    mask: self.field(&self.mask, x, y),
                    texture: texture.get((na + r) * w + x).copied().unwrap_or(0.0),
                    clarity: self.field(&self.clarity, x, y),
                };
                let out = finish(&self.p, &self.lut, x as u32, y as u32, c, l).map(to_u8);
                row[x * 4..x * 4 + 3].copy_from_slice(&out);
            }
        });
    }
}

/// The color (0..1) of pixel `x` of an RGBA row.
#[inline]
fn color(row: &[u8], x: usize) -> [f32; 3] {
    [row[x * 4] as f32 / 255.0, row[x * 4 + 1] as f32 / 255.0, row[x * 4 + 2] as f32 / 255.0]
}

#[cfg(test)]
mod tests {
    use super::super::effects::apply;
    use super::*;

    /// A test image with gradients, edges and fine detail.
    fn image(w: usize, h: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let fine = ((x * 7 + y * 13) % 17) as f32 / 17.0;
                let disc = (((x as f32 - 0.6 * w as f32).powi(2) + (y as f32 - 0.4 * h as f32).powi(2)).sqrt() < 0.25 * h as f32) as u8 as f32;
                let r = 0.15 + 0.6 * x as f32 / w as f32 + 0.1 * fine;
                let g = 0.1 + 0.5 * y as f32 / h as f32 + 0.3 * disc;
                let b = 0.3 + 0.2 * fine + 0.2 * disc;
                out.extend([r, g, b].map(to_u8));
                out.push(255 - (x % 3) as u8);
            }
        }
        out
    }

    fn all_effects() -> ImageEffects {
        let mut fx = ImageEffects {
            exposure: 0.4,
            contrast: 0.3,
            highlights: -0.4,
            shadows: 0.5,
            whites: 0.2,
            blacks: -0.3,
            texture: 0.6,
            clarity: 0.5,
            dehaze: 0.4,
            vignette: -0.5,
            grain: 0.3,
            ..Default::default()
        };
        fx.curves[1].y[1] *= 0.8;
        fx
    }

    /// The image processed in bands of the given heights.
    fn banded(fx: &ImageEffects, img: &[u8], w: usize, h: usize, bands: &[usize], max_field: usize) -> (Vec<u8>, usize) {
        let mut e = BandedEffects::new(fx, w as u32, h as u32, max_field).unwrap();
        let mut ranges = Vec::new();
        let mut y = 0;
        for &b in bands.iter().cycle() {
            if y >= h {
                break;
            }
            ranges.push((y, (y + b).min(h)));
            y += b;
        }
        for pass in e.passes() {
            // Any order of the rows.
            for &(a, b) in ranges.iter().rev() {
                e.add_rows(pass, a, &img[a * w * 4..b * w * 4]);
            }
            e.end_pass(pass);
        }
        let m = e.margin();
        let mut out = img.to_vec();
        for &(a, b) in &ranges {
            let (ba, bb) = (a.saturating_sub(m), (b + m).min(h));
            let mut rows = img[a * w * 4..b * w * 4].to_vec();
            e.apply_rows(&img[ba * w * 4..a * w * 4], &mut rows, &img[b * w * 4..bb * w * 4], a);
            out[a * w * 4..b * w * 4].copy_from_slice(&rows);
        }
        (out, e.scale())
    }

    fn diffs(a: &[u8], b: &[u8]) -> (u8, f64) {
        let d: Vec<u8> = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).collect();
        (*d.iter().max().unwrap(), d.iter().map(|v| *v as f64).sum::<f64>() / d.len() as f64)
    }

    #[test]
    fn bands_match_the_whole_image() {
        let (w, h) = (300, 200);
        let img = image(w, h);
        for fx in
            [all_effects(), ImageEffects { texture: -0.8, vignette: 0.6, ..Default::default() }, ImageEffects { dehaze: 1.0, ..Default::default() }]
        {
            let mut whole = img.clone();
            apply(&fx, &mut whole, w as u32, h as u32);
            let (bands, scale) = banded(&fx, &img, w, h, &[37, 64, 99], FIELD_PIXELS);
            assert_eq!(scale, 1);
            let (max, mean) = diffs(&whole, &bands);
            eprintln!("full size: max {max}, mean {mean:.4}, changed {:.3}", diffs(&whole, &img).1);
            assert!(max <= 1, "{fx:?}: max {max}, mean {mean}");
            assert!(bands.chunks(4).zip(img.chunks(4)).all(|(a, b)| a[3] == b[3]), "alpha kept");
        }
        assert!(BandedEffects::new(&ImageEffects::default(), 10, 10, FIELD_PIXELS).is_none());
    }

    #[test]
    fn downscaled_helper_images_look_the_same() {
        let (w, h) = (480, 320);
        let img = image(w, h);
        let fx = all_effects();
        let mut whole = img.clone();
        apply(&fx, &mut whole, w as u32, h as u32);
        // About 5 × 5 pixels per helper pixel.
        let (bands, scale) = banded(&fx, &img, w, h, &[100], w * h / 25);
        assert_eq!(scale, 5);
        let (max, mean) = diffs(&whole, &bands);
        eprintln!("downscaled: max {max}, mean {mean:.4}, changed {:.3}", diffs(&whole, &img).1);
        assert!(mean < 0.5 && max <= 12, "max {max}, mean {mean}");
    }
}

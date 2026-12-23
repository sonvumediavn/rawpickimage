//! «Màu kiểu Camera Raw»: the colour panels photographers know from Lightroom and Camera Raw,
//! and «Bắt chước màu»: copying the colours of ONE sample photo (anyone's photo, no pair
//! needed), the way SS Photo / Evoto «AI Color Match» do.
//!
//! Develop panels, in the order they run:
//! - White balance (temperature, tint) and exposure, in linear light.
//! - Dehaze (haze map from the darkest channel, large radius).
//! - Tone: whites, blacks, highlights, shadows (local: on a blurred base, so detail stays),
//!   contrast, then clarity and texture (local contrast at two sizes).
//! - Tone curve (point curve: master, red, green, blue).
//! - HSL (8 colour bands: hue, saturation, luminance), colour grading (shadows, midtones,
//!   highlights, global; blending, balance), vibrance, saturation — in OKLab, so a hue shift
//!   keeps brightness and greys stay grey.
//! - Effects: sharpening, vignette, grain.
//!
//! [`apply_colour`] and [`effects`] (and rawdev's RAW render) are mirrored line for line by the
//! live GPU preview in app/ui/gpu.js: change both together, then run scripts/kiem-tra-gpu/run.js.
//!
//! All sizes are fractions of the long side: the preview, the zoomed view and the saved photo
//! look the same.
//!
//! Colour match: a sample photo is reduced to a few numbers (`Style`: brightness percentiles,
//! the colour cast of near-neutral pixels in shadows / midtones / highlights, per colour band
//! how colourful, bright and which way its hue leans, overall colourfulness, mean skin colour).
//! For each photo the match is worked out again from that photo's own numbers (`fit`), so a
//! dark photo and a bright one both end up looking like the sample instead of getting the same
//! fixed sliders. The fit is a few rounds of "apply, measure, correct", so the panels' effects
//! on each other (a curve also changes saturation) are corrected for. Its result is ordinary
//! develop sliders: it can be turned into sliders, tweaked, saved as a preset, exported.

use crate::retouch::{soft_blur, Plane};
use image::RgbImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// One tone curve: points (input, output), 0–1, sorted by input. Empty = straight line.
pub type Curve = Vec<[f32; 2]>;

/// The colour bands of the HSL panel.
pub const BANDS: [&str; 8] = ["Đỏ", "Cam", "Vàng", "Xanh lá", "Xanh ngọc", "Xanh dương", "Tím", "Hồng tím"];
/// Their centres as OKLab hue angles (degrees): where sRGB red, orange, yellow… fall.
const BAND_HUE: [f32; 8] = [29.0, 58.0, 105.0, 142.0, 195.0, 255.0, 295.0, 330.0];

/// Sliders like Lightroom's. −100…100 unless said otherwise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Develop {
    pub temp: f32,
    pub tint: f32,
    /// Stops (EV), −4…4.
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub texture: f32,
    pub clarity: f32,
    pub dehaze: f32,
    pub vibrance: f32,
    pub saturation: f32,
    pub curve: Curve,
    pub curve_r: Curve,
    pub curve_g: Curve,
    pub curve_b: Curve,
    pub hue: [f32; 8],
    pub sat: [f32; 8],
    pub lum: [f32; 8],
    /// Colour grading: [hue 0–360, saturation 0–100, luminance −100–100] per zone.
    pub grade_shadows: [f32; 3],
    pub grade_mids: [f32; 3],
    pub grade_highs: [f32; 3],
    pub grade_global: [f32; 3],
    /// 0–100, how far the zones overlap.
    pub grade_blending: f32,
    /// Where shadows end and highlights start.
    pub grade_balance: f32,
    /// 0–150.
    pub sharpen: f32,
    pub vignette: f32,
    /// 0–100.
    pub grain: f32,
}

impl Default for Develop {
    fn default() -> Self {
        Develop {
            temp: 0.0,
            tint: 0.0,
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            curve: vec![],
            curve_r: vec![],
            curve_g: vec![],
            curve_b: vec![],
            hue: [0.0; 8],
            sat: [0.0; 8],
            lum: [0.0; 8],
            grade_shadows: [0.0; 3],
            grade_mids: [0.0; 3],
            grade_highs: [0.0; 3],
            grade_global: [0.0; 3],
            grade_blending: 50.0,
            grade_balance: 0.0,
            sharpen: 0.0,
            vignette: 0.0,
            grain: 0.0,
        }
    }
}

fn curve_flat(c: &Curve) -> bool {
    c.iter().all(|p| (p[0] - p[1]).abs() < 1e-4)
}

impl Develop {
    pub fn is_identity(&self) -> bool {
        let d = Develop::default();
        let curves = curve_flat(&self.curve) && curve_flat(&self.curve_r) && curve_flat(&self.curve_g) && curve_flat(&self.curve_b);
        let mut a = self.clone();
        a.curve = vec![];
        a.curve_r = vec![];
        a.curve_g = vec![];
        a.curve_b = vec![];
        a.grade_blending = d.grade_blending;
        curves && a == d
    }

    pub(crate) fn needs_lab(&self) -> bool {
        self.hue.iter().chain(&self.sat).chain(&self.lum).any(|v| *v != 0.0)
            || [self.grade_shadows, self.grade_mids, self.grade_highs, self.grade_global].iter().any(|g| g[1] != 0.0 || g[2] != 0.0)
            || self.vibrance != 0.0
            || self.saturation != 0.0
    }

    pub(crate) fn local_tone(&self) -> bool {
        self.highlights != 0.0 || self.shadows != 0.0
    }

    /// Only the per-colour panels (no neighbours): what a .cube can hold.
    pub fn global_only(&self) -> Develop {
        Develop { texture: 0.0, clarity: 0.0, dehaze: 0.0, sharpen: 0.0, vignette: 0.0, grain: 0.0, ..self.clone() }
    }

    /// This develop at `k` (0–1) of its strength: sliders scaled, curves pulled to the line.
    pub fn scaled(&self, k: f32) -> Develop {
        let k = k.clamp(0.0, 1.0);
        let c = |c: &Curve| c.iter().map(|p| [p[0], p[0] + (p[1] - p[0]) * k]).collect::<Curve>();
        let g = |g: [f32; 3]| [g[0], g[1] * k, g[2] * k];
        Develop {
            temp: self.temp * k,
            tint: self.tint * k,
            exposure: self.exposure * k,
            contrast: self.contrast * k,
            highlights: self.highlights * k,
            shadows: self.shadows * k,
            whites: self.whites * k,
            blacks: self.blacks * k,
            texture: self.texture * k,
            clarity: self.clarity * k,
            dehaze: self.dehaze * k,
            vibrance: self.vibrance * k,
            saturation: self.saturation * k,
            curve: c(&self.curve),
            curve_r: c(&self.curve_r),
            curve_g: c(&self.curve_g),
            curve_b: c(&self.curve_b),
            hue: self.hue.map(|v| v * k),
            sat: self.sat.map(|v| v * k),
            lum: self.lum.map(|v| v * k),
            grade_shadows: g(self.grade_shadows),
            grade_mids: g(self.grade_mids),
            grade_highs: g(self.grade_highs),
            grade_global: g(self.grade_global),
            grade_blending: self.grade_blending,
            grade_balance: self.grade_balance * k,
            sharpen: self.sharpen * k,
            vignette: self.vignette * k,
            grain: self.grain * k,
        }
    }

    /// `self` with `o`'s changes on top (sliders add, `o`'s curve follows `self`'s).
    pub fn plus(&self, o: &Develop) -> Develop {
        let add8 = |a: [f32; 8], b: [f32; 8]| {
            let mut r = [0.0; 8];
            for i in 0..8 {
                r[i] = (a[i] + b[i]).clamp(-100.0, 100.0);
            }
            r
        };
        let cl = |v: f32| v.clamp(-100.0, 100.0);
        let chain = |a: &Curve, b: &Curve| -> Curve {
            if curve_flat(b) {
                return a.clone();
            }
            if curve_flat(a) {
                return b.clone();
            }
            let (ca, cb) = (Spline::new(a), Spline::new(b));
            (0..=8).map(|i| i as f32 / 8.0).map(|x| [x, cb.at(ca.at(x))]).collect()
        };
        let grade = |a: [f32; 3], b: [f32; 3]| {
            let (ax, ay) = (a[1] * a[0].to_radians().cos(), a[1] * a[0].to_radians().sin());
            let (bx, by) = (b[1] * b[0].to_radians().cos(), b[1] * b[0].to_radians().sin());
            let (x, y) = (ax + bx, ay + by);
            let h = y.atan2(x).to_degrees().rem_euclid(360.0);
            [if x == 0.0 && y == 0.0 { a[0] } else { h }, (x * x + y * y).sqrt().min(100.0), cl(a[2] + b[2])]
        };
        Develop {
            temp: cl(self.temp + o.temp),
            tint: cl(self.tint + o.tint),
            exposure: (self.exposure + o.exposure).clamp(-4.0, 4.0),
            contrast: cl(self.contrast + o.contrast),
            highlights: cl(self.highlights + o.highlights),
            shadows: cl(self.shadows + o.shadows),
            whites: cl(self.whites + o.whites),
            blacks: cl(self.blacks + o.blacks),
            texture: cl(self.texture + o.texture),
            clarity: cl(self.clarity + o.clarity),
            dehaze: cl(self.dehaze + o.dehaze),
            vibrance: cl(self.vibrance + o.vibrance),
            saturation: cl(self.saturation + o.saturation),
            curve: chain(&self.curve, &o.curve),
            curve_r: chain(&self.curve_r, &o.curve_r),
            curve_g: chain(&self.curve_g, &o.curve_g),
            curve_b: chain(&self.curve_b, &o.curve_b),
            hue: add8(self.hue, o.hue),
            sat: add8(self.sat, o.sat),
            lum: add8(self.lum, o.lum),
            grade_shadows: grade(self.grade_shadows, o.grade_shadows),
            grade_mids: grade(self.grade_mids, o.grade_mids),
            grade_highs: grade(self.grade_highs, o.grade_highs),
            grade_global: grade(self.grade_global, o.grade_global),
            grade_blending: if o.grade_blending != 50.0 { o.grade_blending } else { self.grade_blending },
            grade_balance: cl(self.grade_balance + o.grade_balance),
            sharpen: (self.sharpen + o.sharpen).clamp(0.0, 150.0),
            vignette: cl(self.vignette + o.vignette),
            grain: (self.grain + o.grain).clamp(0.0, 100.0),
        }
    }
}

// ------------------------------------------------------------------ colour maths

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn srgb_to_lin(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn lin_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

pub(crate) struct Tables {
    pub(crate) to_lin: [f32; 256],
    /// lin → sRGB for 0–1 in 4096 steps.
    pub(crate) to_srgb: Vec<f32>,
}

pub(crate) fn tables() -> &'static Tables {
    static T: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut to_lin = [0f32; 256];
        for (i, v) in to_lin.iter_mut().enumerate() {
            *v = srgb_to_lin(i as f32 / 255.0);
        }
        Tables { to_lin, to_srgb: (0..=4096).map(|i| lin_to_srgb(i as f32 / 4096.0)).collect() }
    })
}

#[inline]
fn enc(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    if v >= 1.0 {
        return lin_to_srgb(v);
    }
    let t = &tables().to_srgb;
    let f = v * 4096.0;
    let i = f as usize;
    let a = f - i as f32;
    t[i] + (t[(i + 1).min(4096)] - t[i]) * a
}

#[inline]
fn lum_lin(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Linear sRGB → OKLab (Björn Ottosson).
#[inline]
pub fn oklab(c: [f32; 3]) -> [f32; 3] {
    let l = 0.4122214708 * c[0] + 0.5363325363 * c[1] + 0.0514459929 * c[2];
    let m = 0.2119034982 * c[0] + 0.6806995451 * c[1] + 0.1073969566 * c[2];
    let s = 0.0883024619 * c[0] + 0.2817188376 * c[1] + 0.6299787005 * c[2];
    let (l, m, s) = (l.max(0.0).cbrt(), m.max(0.0).cbrt(), s.max(0.0).cbrt());
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

#[inline]
pub fn oklab_to_lin(c: [f32; 3]) -> [f32; 3] {
    let l = c[0] + 0.3963377774 * c[1] + 0.2158037573 * c[2];
    let m = c[0] - 0.1055613458 * c[1] - 0.0638541728 * c[2];
    let s = c[0] - 0.0894841775 * c[1] - 1.2914855480 * c[2];
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
    ]
}

/// OKLab back to linear sRGB, pulling the chroma in (same hue, same lightness) until it fits.
fn oklab_to_lin_fit(c: [f32; 3]) -> [f32; 3] {
    let o = oklab_to_lin(c);
    if o.iter().all(|v| (-0.0005..=1.0005).contains(v)) || c[0] >= 1.0 || c[0] <= 0.0 {
        return o;
    }
    let (mut lo, mut hi) = (0f32, 1f32);
    for _ in 0..6 {
        let k = (lo + hi) * 0.5;
        let t = oklab_to_lin([c[0], c[1] * k, c[2] * k]);
        if t.iter().all(|v| (-0.0005..=1.0005).contains(v)) {
            lo = k;
        } else {
            hi = k;
        }
    }
    oklab_to_lin([c[0], c[1] * lo, c[2] * lo])
}

/// A colour-wheel hue (0 red, 60 yellow, 120 green, 240 blue) as an OKLab hue angle, and back.
const WHEEL: [(f32, f32); 7] = [(0.0, 29.0), (60.0, 110.0), (120.0, 142.0), (180.0, 195.0), (240.0, 264.0), (300.0, 328.0), (360.0, 389.0)];

pub fn wheel_to_ok(h: f32) -> f32 {
    let h = h.rem_euclid(360.0);
    for w in WHEEL.windows(2) {
        if h <= w[1].0 {
            let t = (h - w[0].0) / (w[1].0 - w[0].0);
            return (w[0].1 + (w[1].1 - w[0].1) * t).rem_euclid(360.0);
        }
    }
    29.0
}

pub fn ok_to_wheel(h: f32) -> f32 {
    let mut h = h.rem_euclid(360.0);
    if h < 29.0 {
        h += 360.0;
    }
    for w in WHEEL.windows(2) {
        if h <= w[1].1 {
            let t = (h - w[0].1) / (w[1].1 - w[0].1);
            return (w[0].0 + (w[1].0 - w[0].0) * t).rem_euclid(360.0);
        }
    }
    0.0
}

/// How much each of the 8 bands owns an OKLab hue (two neighbours share, weights add to 1).
fn band_weights(h: f32) -> [(usize, f32); 2] {
    let h = h.rem_euclid(360.0);
    for i in 0..8 {
        let a = BAND_HUE[i];
        let b = if i == 7 { BAND_HUE[0] + 360.0 } else { BAND_HUE[i + 1] };
        let hh = if h < BAND_HUE[0] { h + 360.0 } else { h };
        if hh >= a && hh < b {
            let t = (hh - a) / (b - a);
            let t = t * t * (3.0 - 2.0 * t);
            return [(i, 1.0 - t), ((i + 1) % 8, t)];
        }
    }
    [(0, 1.0), (1, 0.0)]
}

// ------------------------------------------------------------------ curves

/// Monotone cubic through the points (Fritsch–Carlson): never overshoots, never folds back.
pub struct Spline {
    x: Vec<f32>,
    y: Vec<f32>,
    m: Vec<f32>,
}

impl Spline {
    pub fn new(pts: &[[f32; 2]]) -> Spline {
        let mut p: Vec<[f32; 2]> = pts.iter().map(|p| [p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0)]).collect();
        p.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
        p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-4);
        if p.is_empty() || p[0][0] > 0.0 {
            p.insert(0, [0.0, if p.is_empty() { 0.0 } else { p[0][1].min(p[0][0]) }]);
        }
        if p.last().unwrap()[0] < 1.0 {
            let l = *p.last().unwrap();
            p.push([1.0, if p.len() == 1 { 1.0 } else { l[1].max(l[0]) }]);
        }
        let n = p.len();
        let x: Vec<f32> = p.iter().map(|q| q[0]).collect();
        let y: Vec<f32> = p.iter().map(|q| q[1]).collect();
        let d: Vec<f32> = (0..n - 1).map(|i| (y[i + 1] - y[i]) / (x[i + 1] - x[i]).max(1e-6)).collect();
        let mut m = vec![0f32; n];
        m[0] = d[0];
        m[n - 1] = d[n - 2];
        for i in 1..n - 1 {
            m[i] = if d[i - 1] * d[i] <= 0.0 { 0.0 } else { (d[i - 1] + d[i]) * 0.5 };
        }
        for i in 0..n - 1 {
            if d[i] == 0.0 {
                m[i] = 0.0;
                m[i + 1] = 0.0;
                continue;
            }
            let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
            let s = a * a + b * b;
            if s > 9.0 {
                let t = 3.0 / s.sqrt();
                m[i] = t * a * d[i];
                m[i + 1] = t * b * d[i];
            }
        }
        Spline { x, y, m }
    }

    pub fn at(&self, v: f32) -> f32 {
        let n = self.x.len();
        if v <= self.x[0] {
            return self.y[0];
        }
        if v >= self.x[n - 1] {
            return self.y[n - 1];
        }
        let i = self.x.partition_point(|x| *x <= v).saturating_sub(1).min(n - 2);
        let h = self.x[i + 1] - self.x[i];
        let t = (v - self.x[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.y[i] + (t3 - 2.0 * t2 + t) * h * self.m[i] + (-2.0 * t3 + 3.0 * t2) * self.y[i + 1] + (t3 - t2) * h * self.m[i + 1]
    }
}

/// A curve as a 1024-step table, or None when it is the straight line.
pub(crate) fn curve_table(c: &Curve) -> Option<Vec<f32>> {
    if curve_flat(c) {
        return None;
    }
    let s = Spline::new(c);
    Some((0..=1023).map(|i| s.at(i as f32 / 1023.0)).collect())
}

#[inline]
fn lookup(t: &[f32], v: f32) -> f32 {
    let f = v.clamp(0.0, 1.0) * 1023.0;
    let i = f as usize;
    let a = f - i as f32;
    t[i] + (t[(i + 1).min(1023)] - t[i]) * a
}

// ------------------------------------------------------------------ tone

/// Global part of the tone sliders on a perceptual lightness x (≈ 0–1, may exceed 1).
fn tone_global(x: f32, d: &Develop) -> f32 {
    let (wh, bl, c) = (d.whites / 100.0, d.blacks / 100.0, d.contrast / 100.0);
    let mut y = x;
    if wh != 0.0 {
        let t = y.clamp(0.0, 1.0);
        y += wh * 0.22 * t * t * t * t;
    }
    if bl != 0.0 {
        let t = 1.0 - y.clamp(0.0, 1.0);
        y += bl * 0.12 * t * t * t * t;
    }
    if c != 0.0 {
        // S-curve around the middle grey (0.46 perceptual), monotone for |c| ≤ 1.
        let p = 0.46;
        let t = y.clamp(0.0, 1.0);
        let s = if t < p { p * (t / p).powf(1.0 + c * 0.55) } else { 1.0 - (1.0 - p) * ((1.0 - t) / (1.0 - p)).powf(1.0 + c * 0.55) };
        y = s + (y - t);
    }
    y
}

/// How the highlights / shadows sliders move a base lightness b.
fn tone_local(b: f32, d: &Develop) -> f32 {
    let (hl, sh) = (d.highlights / 100.0, d.shadows / 100.0);
    let t = b.clamp(0.0, 1.0);
    let mut dl = 0.0;
    if sh != 0.0 {
        dl += sh * 0.95 * t * (1.0 - t) * (1.0 - t);
    }
    if hl != 0.0 {
        dl += hl * 0.95 * t * t * (1.0 - t);
        // Past white: negative highlights bring the clipped part back.
        if b > 1.0 && hl < 0.0 {
            dl += (b - 1.0) * hl * 0.6;
        }
    }
    dl
}

/// Soft shoulder: values past `k` roll toward 1 instead of clipping.
#[inline]
fn shoulder(v: f32) -> f32 {
    let k = 0.92;
    if v <= k {
        v
    } else {
        k + (1.0 - k) * (1.0 - (-(v - k) / (1.0 - k)).exp())
    }
}

/// Lightroom-like "Auto": exposure, contrast, highlights, shadows, whites, blacks, vibrance for
/// this photo, from its histogram.
pub fn auto(img: &RgbImage) -> Develop {
    let t = tables();
    let step = ((img.width() as u64 * img.height() as u64) / 300_000).max(1) as usize;
    let mut ls: Vec<f32> = img.pixels().step_by(step).map(|p| enc(lum_lin([t.to_lin[p[0] as usize], t.to_lin[p[1] as usize], t.to_lin[p[2] as usize]]))).collect();
    if ls.is_empty() {
        return Develop::default();
    }
    ls.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |f: f32| ls[((ls.len() - 1) as f32 * f) as usize];
    let (p01, p25, p50, p75, p995) = (q(0.005), q(0.25), q(0.5), q(0.75), q(0.995));
    let clipped = ls.iter().rev().take_while(|v| **v > 0.985).count() as f32 / ls.len() as f32;
    let mut d = Develop::default();
    // Median toward 0.45 perceptual (in stops, linear light), never more than ±1.5 EV.
    let want = 0.45f32;
    d.exposure = ((srgb_to_lin(want) / srgb_to_lin(p50.max(0.02))).log2() * 0.7).clamp(-1.5, 1.5);
    let ev = 2f32.powf(d.exposure);
    let after = |v: f32| enc(srgb_to_lin(v) * ev);
    let (a01, a25, a75, a995) = (after(p01), after(p25), after(p75), after(p995));
    d.whites = ((0.97 - a995) * 250.0).clamp(-40.0, 50.0);
    d.blacks = ((a01 - 0.03) * -250.0).clamp(-40.0, 30.0);
    d.highlights = (-(clipped * 400.0) - (a995 - 0.95).max(0.0) * 300.0).clamp(-70.0, 0.0);
    d.shadows = ((0.25 - a25) * 200.0).clamp(0.0, 50.0);
    let spread = a75 - a25;
    d.contrast = ((0.36 - spread) * 120.0).clamp(-20.0, 30.0);
    d.vibrance = 15.0;
    d
}

// ------------------------------------------------------------------ apply

/// Pixels of the long side that a size given as a fraction of it means.
pub(crate) fn px(img_long: usize, frac: f32) -> usize {
    ((img_long as f32 * frac).round() as usize).max(1)
}

/// Apply the develop sliders to a picture (on the graphics card when there is one, see gpu.rs).
pub fn apply(img: &mut RgbImage, d: &Develop) {
    #[cfg(feature = "gpu")]
    if crate::gpu::develop(img, d, true, true) {
        return;
    }
    apply_on_cpu(img, d);
}

/// [`apply`] on the CPU only, whatever the card: what the card's result is checked against.
pub fn apply_on_cpu(img: &mut RgbImage, d: &Develop) {
    colour_cpu(img, d);
    effects_cpu(img, d);
}

/// The colour steps do nothing (sharpening, vignette and grain are not part of them).
pub(crate) fn colour_is_identity(d: &Develop) -> bool {
    (Develop { sharpen: 0.0, vignette: 0.0, grain: 0.0, ..d.clone() }).is_identity()
}

pub(crate) fn has_effects(d: &Develop) -> bool {
    d.sharpen > 0.0 || d.vignette != 0.0 || d.grain > 0.0
}

/// Linear-light gains of the white balance and exposure sliders.
pub(crate) fn gains(d: &Develop) -> [f32; 3] {
    let (tk, tn) = (d.temp / 100.0, d.tint / 100.0);
    let g = [(tk * 0.30 + tn * 0.10).exp(), (-tn * 0.22).exp(), (-tk * 0.40 + tn * 0.10).exp()];
    let y = lum_lin(g);
    let ev = 2f32.powf(d.exposure);
    [g[0] / y * ev, g[1] / y * ev, g[2] / y * ev]
}

/// Everything but sharpening, vignette and grain (which go after the skin work).
pub fn apply_colour(img: &mut RgbImage, d: &Develop) {
    if colour_is_identity(d) || img.width() == 0 || img.height() == 0 {
        return;
    }
    #[cfg(feature = "gpu")]
    if crate::gpu::develop(img, d, true, false) {
        return;
    }
    colour_cpu(img, d);
}

fn colour_cpu(img: &mut RgbImage, d: &Develop) {
    if colour_is_identity(d) || img.width() == 0 || img.height() == 0 {
        return;
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let long = w.max(h);
    let t = tables();
    // Linear light with white balance and exposure.
    let gains = gains(d);
    let mut lin: Vec<[f32; 3]> = img.as_raw().par_chunks_exact(3).map(|p| [t.to_lin[p[0] as usize] * gains[0], t.to_lin[p[1] as usize] * gains[1], t.to_lin[p[2] as usize] * gains[2]]).collect();
    // Dehaze: haze = the darkest channel, smoothed wide; airlight = the bright end of it.
    if d.dehaze != 0.0 {
        let dark = Plane { w, h, d: lin.par_iter().map(|c| c[0].min(c[1]).min(c[2])).collect() };
        let haze = soft_blur(&dark, px(long, 0.02));
        let mut hs: Vec<f32> = haze.d.iter().step_by((w * h / 50_000).max(1)).copied().collect();
        hs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let air = hs[(hs.len() as f32 * 0.98) as usize].clamp(0.3, 1.0);
        let k = d.dehaze / 100.0;
        lin.par_iter_mut().zip(haze.d.par_iter()).for_each(|(c, hz)| {
            if k > 0.0 {
                let tr = (1.0 - k * 0.8 * (hz / air).min(1.0)).max(0.2);
                for v in c.iter_mut() {
                    *v = ((*v - air * (1.0 - tr)) / tr).max(0.0);
                }
            } else {
                let f = -k * 0.45;
                for v in c.iter_mut() {
                    *v = *v * (1.0 - f) + air * 0.85 * f;
                }
            }
        });
    }
    // Tone on lightness (gamma 2.2 of luminance), colours kept by scaling RGB together.
    let needs_tone = d.contrast != 0.0 || d.whites != 0.0 || d.blacks != 0.0 || d.local_tone() || d.clarity != 0.0 || d.texture != 0.0;
    if needs_tone {
        let l0 = Plane { w, h, d: lin.par_iter().map(|c| lum_lin(*c).max(0.0).powf(1.0 / 2.2)).collect() };
        let mut l = Plane { w, h, d: l0.d.par_iter().map(|x| tone_global(*x, d)).collect() };
        if d.local_tone() {
            // Base: wide smooth; a part of the pixel's own value keeps halos away from edges.
            let base = soft_blur(&l, px(long, 0.025));
            l.d.par_iter_mut().zip(base.d.par_iter()).for_each(|(x, b)| {
                let bb = b * 0.65 + *x * 0.35;
                *x += tone_local(bb, d);
            });
        }
        if d.clarity != 0.0 {
            let b = soft_blur(&l, px(long, 0.012));
            let k = d.clarity / 100.0;
            l.d.par_iter_mut().zip(b.d.par_iter()).for_each(|(x, b)| {
                let mid = (4.0 * b.clamp(0.0, 1.0) * (1.0 - b.clamp(0.0, 1.0))).powf(0.7);
                let det = (*x - b).clamp(-0.25, 0.25);
                *x += det * k * if k > 0.0 { 0.9 } else { 0.8 } * mid;
            });
        }
        if d.texture != 0.0 {
            let b = soft_blur(&l, px(long, 0.0025));
            let k = d.texture / 100.0;
            l.d.par_iter_mut().zip(b.d.par_iter()).for_each(|(x, b)| {
                let det = (*x - b).clamp(-0.15, 0.15);
                *x += det * k * if k > 0.0 { 1.1 } else { 0.85 };
            });
        }
        lin.par_iter_mut().zip(l0.d.par_iter().zip(l.d.par_iter())).for_each(|(c, (a, b))| {
            let y0 = a.max(1e-4).powf(2.2);
            let y1 = b.max(0.0).powf(2.2);
            // Near black the ratio is unreliable: lift toward grey instead of amplifying noise.
            if *a < 0.02 {
                let add = (y1 - y0).max(0.0);
                let r = (y1 / y0).min(4.0);
                for v in c.iter_mut() {
                    *v = *v * r.min(1.0).max(if y1 < y0 { r } else { 1.0 }) + add;
                }
            } else {
                let r = y1 / y0;
                for v in c.iter_mut() {
                    *v *= r;
                }
            }
        });
    }
    // Over white: keep the hue, give up saturation (instead of turning yellow / cyan).
    lin.par_iter_mut().for_each(|c| {
        let m = c[0].max(c[1]).max(c[2]);
        if m > 0.92 {
            let y = lum_lin(*c);
            let target = shoulder(m);
            if y >= target {
                *c = [target; 3];
            } else {
                // Mix toward grey until the brightest channel fits under the shoulder.
                let k = ((m - target) / (m - y).max(1e-6)).clamp(0.0, 1.0);
                for v in c.iter_mut() {
                    *v += (y - *v) * k;
                }
            }
        }
    });
    let cm = curve_table(&d.curve);
    let cr = curve_table(&d.curve_r);
    let cg = curve_table(&d.curve_g);
    let cb = curve_table(&d.curve_b);
    let lab = d.needs_lab();
    // Colour grading in OKLab: a chroma push in each zone's direction.
    let zone = |g: [f32; 3]| {
        let a = wheel_to_ok(g[0]).to_radians();
        let s = g[1] / 100.0 * 0.07;
        [s * a.cos(), s * a.sin(), g[2] / 100.0 * 0.12]
    };
    let (gs, gm, gh, gg) = (zone(d.grade_shadows), zone(d.grade_mids), zone(d.grade_highs), zone(d.grade_global));
    let split = 0.5 + d.grade_balance / 100.0 * 0.22;
    let width = 0.12 + d.grade_blending / 100.0 * 0.3;
    let (vib, sat) = (d.vibrance / 100.0, d.saturation / 100.0);
    let any_hsl = d.hue.iter().chain(&d.sat).chain(&d.lum).any(|v| *v != 0.0);
    let out = img.as_mut();
    out.par_chunks_mut(w * 3).zip(lin.par_chunks(w)).for_each(|(row, lrow)| {
        for (p, c) in row.chunks_exact_mut(3).zip(lrow) {
            let mut s = [enc(c[0]), enc(c[1]), enc(c[2])];
            if let Some(t) = &cm {
                for v in s.iter_mut() {
                    *v = lookup(t, *v);
                }
            }
            if let Some(t) = &cr {
                s[0] = lookup(t, s[0]);
            }
            if let Some(t) = &cg {
                s[1] = lookup(t, s[1]);
            }
            if let Some(t) = &cb {
                s[2] = lookup(t, s[2]);
            }
            if lab {
                let li = [srgb_to_lin(s[0].clamp(0.0, 1.0)), srgb_to_lin(s[1].clamp(0.0, 1.0)), srgb_to_lin(s[2].clamp(0.0, 1.0))];
                let mut o = oklab(li);
                let mut chroma = (o[1] * o[1] + o[2] * o[2]).sqrt();
                let mut hue = o[2].atan2(o[1]).to_degrees();
                // Skin hues (orange, mid lightness) are held back from vibrance, like Lightroom.
                let skin = smoothstep(35.0, 15.0, (hue - 55.0).abs()) * smoothstep(0.02, 0.05, chroma) * smoothstep(0.16, 0.10, chroma);
                if any_hsl && chroma > 1e-4 {
                    let bw = band_weights(hue);
                    let pick = |a: &[f32; 8]| bw[0].1 * a[bw[0].0] + bw[1].1 * a[bw[1].0];
                    let (dh, ds, dl) = (pick(&d.hue), pick(&d.sat), pick(&d.lum));
                    // Weak colours move less: greys never pick up a band's change.
                    let colour = smoothstep(0.0, 0.06, chroma);
                    hue += dh / 100.0 * 28.0 * colour;
                    chroma *= (1.0 + ds / 100.0 * colour).max(0.0);
                    o[0] += dl / 100.0 * 0.22 * smoothstep(0.0, 0.12, chroma) * o[0].clamp(0.2, 1.0);
                }
                if vib != 0.0 {
                    let f = 1.0 + vib * 0.75 * (1.0 - smoothstep(0.02, 0.22, chroma)) * (1.0 - 0.6 * skin);
                    chroma *= f.max(0.0);
                }
                if sat != 0.0 {
                    chroma *= (1.0 + sat).max(0.0);
                }
                let hr = hue.to_radians();
                o[1] = chroma * hr.cos();
                o[2] = chroma * hr.sin();
                let lv = o[0].clamp(0.0, 1.0);
                let tt = smoothstep(split - width, split + width, lv);
                let ws = (1.0 - tt) * (1.0 - tt);
                let wh = tt * tt;
                let wm = 2.0 * tt * (1.0 - tt);
                for (z, wgt) in [(gs, ws), (gm, wm), (gh, wh), (gg, 1.0)] {
                    if wgt > 0.0 && (z[0] != 0.0 || z[1] != 0.0 || z[2] != 0.0) {
                        // Pure white and black stay neutral.
                        let edge = smoothstep(0.0, 0.08, lv) * smoothstep(1.0, 0.92, lv);
                        o[1] += z[0] * wgt * edge;
                        o[2] += z[1] * wgt * edge;
                        o[0] += z[2] * wgt * lv.max(0.05) * (1.0 - lv).max(0.05) * 4.0;
                    }
                }
                let back = oklab_to_lin_fit(o);
                s = [enc(back[0].max(0.0)), enc(back[1].max(0.0)), enc(back[2].max(0.0))];
            }
            for ch in 0..3 {
                p[ch] = (s[ch] * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    });
}

/// Sharpening, vignette, grain: on the finished colours.
pub fn effects(img: &mut RgbImage, d: &Develop) {
    if !has_effects(d) || img.width() == 0 || img.height() == 0 {
        return;
    }
    #[cfg(feature = "gpu")]
    if crate::gpu::develop(img, d, false, true) {
        return;
    }
    effects_cpu(img, d);
}

fn effects_cpu(img: &mut RgbImage, d: &Develop) {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let long = w.max(h);
    if d.sharpen > 0.0 {
        let l = Plane { w, h, d: img.as_raw().par_chunks_exact(3).map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0).collect() };
        // About one pixel at 24 MP, scaled with the picture so the preview looks the same.
        let r = ((long as f32 / 6000.0).round() as usize).max(1);
        let b = soft_blur(&l, r);
        let k = d.sharpen / 100.0 * 1.2;
        img.as_mut().par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            for (x, p) in row.chunks_exact_mut(3).enumerate() {
                let i = y * w + x;
                let det = (l.d[i] - b.d[i]).clamp(-0.12, 0.12);
                // Flat areas (noise) less.
                let gate = smoothstep(0.004, 0.02, det.abs());
                let add = det * k * gate * 255.0;
                for c in p.iter_mut() {
                    *c = (*c as f32 + add).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    }
    if d.vignette != 0.0 {
        let k = d.vignette / 100.0;
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
        let rmax = (cx * cx + cy * cy).sqrt();
        img.as_mut().par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            for (x, p) in row.chunks_exact_mut(3).enumerate() {
                let (dx, dy) = ((x as f32 - cx) / cx, (y as f32 - cy) / cy);
                let r = ((dx * dx + dy * dy) * 0.5).sqrt().min(1.0) * (cx * cx + cy * cy).sqrt() / rmax;
                let f = smoothstep(0.35, 1.0, r);
                for c in p.iter_mut() {
                    let v = *c as f32 / 255.0;
                    let o = if k < 0.0 { v * (1.0 + k * 0.75 * f) } else { v + (1.0 - v) * k * 0.75 * f };
                    *c = (o * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        });
    }
    if d.grain > 0.0 {
        let k = d.grain / 100.0 * 0.07;
        // Grain size follows the picture: one grain ≈ 1/1500 of the long side.
        let cell = (long as f32 / 1500.0).max(1.0);
        img.as_mut().par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            for (x, p) in row.chunks_exact_mut(3).enumerate() {
                let (gx, gy) = ((x as f32 / cell) as u32, (y as f32 / cell) as u32);
                let n = hash(gx, gy) - 0.5;
                let v = (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0;
                let mid = 0.4 + 2.4 * v * (1.0 - v);
                for c in p.iter_mut() {
                    *c = (*c as f32 + n * k * mid * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    }
}

fn hash(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263);
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    h ^= h >> 16;
    (h & 0xffff) as f32 / 65535.0
}

/// The per-colour part of `d` as a 3D table (for a .cube file).
pub fn to_lut(d: &Develop, n: usize) -> crate::lut::Lut {
    let g = d.global_only();
    // Local tone sliders become their global equivalent in a table.
    let mut img = RgbImage::new((n * n) as u32, n as u32);
    for b in 0..n {
        for gg in 0..n {
            for r in 0..n {
                let v = |i: usize| ((i as f32 / (n - 1) as f32) * 255.0).round() as u8;
                img.put_pixel((b * n + gg) as u32, r as u32, image::Rgb([v(r), v(gg), v(b)]));
            }
        }
    }
    apply_pointwise(&mut img, &g);
    let mut lut = crate::lut::Lut::identity(n);
    for b in 0..n {
        for gg in 0..n {
            for r in 0..n {
                let p = img.get_pixel((b * n + gg) as u32, r as u32);
                lut.d[r + gg * n + b * n * n] = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
            }
        }
    }
    lut
}

/// `apply` with highlights / shadows taken per pixel (no neighbours), for tables.
fn apply_pointwise(img: &mut RgbImage, d: &Develop) {
    let mut g = d.clone();
    let (hl, sh) = (g.highlights, g.shadows);
    g.highlights = 0.0;
    g.shadows = 0.0;
    if hl != 0.0 || sh != 0.0 {
        let probe = Develop { highlights: hl, shadows: sh, ..Develop::default() };
        // As a curve on lightness.
        let pts: Curve = (0..=16).map(|i| i as f32 / 16.0).map(|x| [x, (x + tone_local(x, &probe)).clamp(0.0, 1.0)]).collect();
        g.curve = if curve_flat(&g.curve) {
            pts
        } else {
            let (a, b) = (Spline::new(&pts), Spline::new(&g.curve));
            (0..=16).map(|i| i as f32 / 16.0).map(|x| [x, b.at(a.at(x))]).collect()
        };
    }
    apply(img, &g);
}

// ------------------------------------------------------------------ colour match

/// What a sample photo's colours are like, in a few numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Style {
    /// OKLab lightness at PCT.
    pub l: Vec<f32>,
    /// Mean (a, b) of near-neutral pixels in shadows, midtones, highlights, and how many there
    /// were (share of the picture).
    pub cast: [[f32; 3]; 3],
    /// Per band: share of the picture, mean chroma, mean lightness, mean (a, b) direction.
    pub bands: [[f32; 5]; 8],
    /// Median and 90th percentile chroma of the colourful pixels.
    pub chroma: [f32; 2],
    /// Mean OKLab of skin, when the sample has faces (L, a, b, share).
    pub skin: Option<[f32; 4]>,
    /// How much colour (not skin) there is at each OKLab hue, 36 steps of 10°.
    pub hues: Vec<f32>,
}

const PCT: [f32; 11] = [0.01, 0.05, 0.10, 0.20, 0.35, 0.50, 0.65, 0.80, 0.90, 0.95, 0.99];
/// Photos are measured at this long side.
pub const MEASURE_LONG: u32 = 384;

fn small(img: &RgbImage) -> RgbImage {
    let long = img.width().max(img.height());
    if long <= MEASURE_LONG {
        return img.clone();
    }
    let k = MEASURE_LONG as f32 / long as f32;
    image::imageops::resize(img, ((img.width() as f32 * k).round() as u32).max(1), ((img.height() as f32 * k).round() as u32).max(1), image::imageops::FilterType::Triangle)
}

/// Measure a picture. `skin(x, y)` (0–1, in the picture's own pixels) says where skin is.
pub fn measure(img: &RgbImage, skin: Option<&dyn Fn(u32, u32) -> f32>) -> Style {
    let t = tables();
    let sm = small(img);
    let k = img.width() as f32 / sm.width().max(1) as f32;
    let mut labs: Vec<([f32; 3], f32)> = Vec::with_capacity((sm.width() * sm.height()) as usize);
    for (x, y, p) in sm.enumerate_pixels() {
        let o = oklab([t.to_lin[p[0] as usize], t.to_lin[p[1] as usize], t.to_lin[p[2] as usize]]);
        let s = skin.map(|f| f(((x as f32 + 0.5) * k) as u32, ((y as f32 + 0.5) * k) as u32)).unwrap_or(0.0);
        labs.push((o, s));
    }
    measure_labs(&labs)
}

fn measure_labs(labs: &[([f32; 3], f32)]) -> Style {
    let mut st = Style::default();
    if labs.is_empty() {
        return st;
    }
    let mut ls: Vec<f32> = labs.iter().map(|(o, _)| o[0]).collect();
    ls.sort_by(|a, b| a.partial_cmp(b).unwrap());
    st.l = PCT.iter().map(|p| ls[((ls.len() - 1) as f32 * p) as usize]).collect();
    let n = labs.len() as f32;
    let (lo, hi) = (st.l[3], st.l[8]);
    // Near-neutral: the least colourful 35 % (but under a hard cap), so a red dress or green
    // grass does not count as a colour cast.
    let mut cs: Vec<f32> = labs.iter().map(|(o, _)| (o[1] * o[1] + o[2] * o[2]).sqrt()).collect();
    let mut sorted = cs.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let ncap = sorted[((sorted.len() - 1) as f32 * 0.35) as usize].min(0.05);
    let mut cast = [[0f32; 3]; 3];
    let mut bands = [[0f32; 5]; 8];
    let mut skin = [0f32; 4];
    let mut colourful = vec![];
    let mut hues = vec![0f32; 36];
    for ((o, s), c) in labs.iter().zip(cs.iter_mut()) {
        let z = if o[0] < lo { 0 } else if o[0] > hi { 2 } else { 1 };
        if *c <= ncap && *s < 0.3 && o[0] > 0.08 && o[0] < 0.97 {
            cast[z][0] += o[1];
            cast[z][1] += o[2];
            cast[z][2] += 1.0;
        }
        if *s > 0.5 {
            skin[0] += o[0];
            skin[1] += o[1];
            skin[2] += o[2];
            skin[3] += 1.0;
            continue;
        }
        if *c > 0.03 {
            colourful.push(*c);
            let hue = o[2].atan2(o[1]).to_degrees();
            // Colourful pixels count more: they are the ones that show the band's colour.
            let wgt = smoothstep(0.03, 0.08, *c);
            hues[(hue.rem_euclid(360.0) / 10.0) as usize % 36] += wgt / n;
            for (bi, bw) in band_weights(hue) {
                let ww = bw * wgt;
                let b = &mut bands[bi];
                b[0] += ww;
                b[1] += c.min(0.35) * ww;
                b[2] += o[0] * ww;
                b[3] += o[1] / *c * ww;
                b[4] += o[2] / *c * ww;
            }
        }
    }
    for z in cast.iter_mut() {
        if z[2] > 0.0 {
            z[0] /= z[2];
            z[1] /= z[2];
            z[2] /= n;
        }
    }
    for b in bands.iter_mut() {
        if b[0] > 0.0 {
            b[1] /= b[0];
            b[2] /= b[0];
            let m = (b[3] * b[3] + b[4] * b[4]).sqrt().max(1e-6);
            b[3] /= m;
            b[4] /= m;
            b[0] /= n;
        }
    }
    st.cast = cast;
    st.bands = bands;
    st.hues = hues;
    colourful.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if !colourful.is_empty() {
        st.chroma = [colourful[colourful.len() / 2], colourful[((colourful.len() - 1) as f32 * 0.9) as usize]];
    }
    if skin[3] > n * 0.003 {
        st.skin = Some([skin[0] / skin[3], skin[1] / skin[3], skin[2] / skin[3], skin[3] / n]);
    }
    st
}

/// The mean hue of the colour in `hues` (36 bins) within `reach` degrees of `h`, weighted by
/// closeness; None when there is (almost) none.
fn hue_near(hues: &[f32], h: f32, reach: f32) -> Option<f32> {
    if hues.len() != 36 {
        return None;
    }
    let (mut x, mut y, mut m) = (0f32, 0f32, 0f32);
    for (i, w) in hues.iter().enumerate() {
        let c = i as f32 * 10.0 + 5.0;
        let dist = ((c - h + 540.0).rem_euclid(360.0) - 180.0).abs();
        if dist >= reach {
            continue;
        }
        let k = w * (1.0 - dist / reach);
        x += k * c.to_radians().cos();
        y += k * c.to_radians().sin();
        m += k;
    }
    (m > 0.004).then(|| y.atan2(x).to_degrees())
}

/// Grey value (sRGB, 0–1) whose OKLab lightness is `l`.
fn grey_of_l(l: f32) -> f32 {
    enc(l.max(0.0).powi(3))
}

/// Work out the develop sliders that make `img` look like the sample `want`. Skin is left out
/// of the measurements when `skin` tells where it is (the caller moves skin on its own).
pub fn fit(img: &RgbImage, want: &Style, skin: Option<&dyn Fn(u32, u32) -> f32>) -> Develop {
    // Remembered: dragging any other slider renders the same photo with the same sample again.
    static MEMO: std::sync::Mutex<Vec<(u64, Develop)>> = std::sync::Mutex::new(Vec::new());
    let key = {
        let mut h = crc32fast::Hasher::new();
        h.update(&img.width().to_le_bytes());
        h.update(&img.height().to_le_bytes());
        let raw = img.as_raw();
        let step = (raw.len() / 4096).max(1);
        for i in (0..raw.len()).step_by(step) {
            h.update(&[raw[i]]);
        }
        h.update(serde_json::to_string(want).unwrap_or_default().as_bytes());
        h.update(&[skin.is_some() as u8]);
        h.finalize() as u64
    };
    if let Some(d) = MEMO.lock().unwrap().iter().find(|m| m.0 == key).map(|m| m.1.clone()) {
        return d;
    }
    let d = fit_now(img, want, skin);
    let mut m = MEMO.lock().unwrap();
    m.push((key, d.clone()));
    if m.len() > 8 {
        m.remove(0);
    }
    d
}

fn fit_now(img: &RgbImage, want: &Style, skin: Option<&dyn Fn(u32, u32) -> f32>) -> Develop {
    let sm = small(img);
    let k = img.width() as f32 / sm.width().max(1) as f32;
    let skin_small: Option<Vec<f32>> = skin.map(|f| sm.enumerate_pixels().map(|(x, y, _)| f(((x as f32 + 0.5) * k) as u32, ((y as f32 + 0.5) * k) as u32)).collect());
    let meas = |d: &Develop| {
        let mut a = sm.clone();
        apply_pointwise(&mut a, d);
        let t = tables();
        let labs: Vec<([f32; 3], f32)> = a
            .pixels()
            .enumerate()
            .map(|(i, p)| (oklab([t.to_lin[p[0] as usize], t.to_lin[p[1] as usize], t.to_lin[p[2] as usize]]), skin_small.as_ref().map(|s| s[i]).unwrap_or(0.0)))
            .collect();
        measure_labs(&labs)
    };
    let orig = meas(&Develop::default());
    if orig.l.len() != PCT.len() || want.l.len() != PCT.len() {
        return Develop::default();
    }
    let mut d = Develop::default();
    // Tone: a curve that sends this photo's lightness percentiles toward the sample's. Only
    // three quarters of the way: two photos of different scenes (a white dress, a dark suit)
    // never have the same histogram, and a full match would blow out or crush them.
    const TONE: f32 = 0.75;
    const IDX: [usize; 5] = [1, 3, 5, 7, 9];
    let mut ys: Vec<f32> = (0..PCT.len()).map(|i| orig.l[i] + (want.l[i] - orig.l[i]) * TONE).collect();
    let tone_curve = |ys: &[f32]| -> Curve {
        let mut pts: Vec<[f32; 2]> = vec![];
        // Black and white points: a faded sample (lifted blacks, dimmed whites) keeps that.
        let lift = (grey_of_l(want.l[0]) - grey_of_l(orig.l[0])).clamp(0.0, 0.15) * TONE;
        let dim = (grey_of_l(orig.l[10]) - grey_of_l(want.l[10])).clamp(0.0, 0.15) * TONE;
        pts.push([0.0, lift]);
        for &i in &IDX {
            pts.push([grey_of_l(orig.l[i]), grey_of_l(ys[i])]);
        }
        pts.push([1.0, 1.0 - dim]);
        // Sorted, distinct, rising, and between 0.55 and 1.8 steep: no posterised bands, no
        // flattened shadows, no burnt skin.
        pts.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
        let mut out: Vec<[f32; 2]> = vec![];
        for p in pts {
            if let Some(l) = out.last() {
                if p[0] - l[0] < 0.04 {
                    continue;
                }
                let dx = p[0] - l[0];
                let y = p[1].clamp(l[1] + dx * 0.55, l[1] + dx * 1.8);
                out.push([p[0], y.min(1.0)]);
            } else {
                out.push(p);
            }
        }
        out
    };
    for round in 0..4 {
        d.curve = tone_curve(&ys);
        let now = meas(&d);
        for &i in &IDX {
            let goal = orig.l[i] + (want.l[i] - orig.l[i]) * TONE;
            ys[i] = (ys[i] + (goal - now.l[i]) * 0.8).clamp(0.0, 1.0);
        }
        // Colour cast of the near-neutrals, per zone → colour grading (gently: a cream wall
        // and a white dress are both "neutral" and need not be the same white).
        let mut zones = [d.grade_shadows, d.grade_mids, d.grade_highs];
        for z in 0..3 {
            if want.cast[z][2] < 0.01 || now.cast[z][2] < 0.01 {
                continue;
            }
            let (da, db) = ((want.cast[z][0] - now.cast[z][0]) * 0.6, (want.cast[z][1] - now.cast[z][1]) * 0.6);
            let cur = zones[z];
            let a = wheel_to_ok(cur[0]).to_radians();
            let (ca, cb) = (cur[1] / 100.0 * 0.07 * a.cos() + da, cur[1] / 100.0 * 0.07 * a.sin() + db);
            let m = (ca * ca + cb * cb).sqrt();
            let sat = (m / 0.07 * 100.0).min(30.0);
            let hue = if m > 1e-5 { ok_to_wheel(cb.atan2(ca).to_degrees()) } else { cur[0] };
            zones[z] = [hue, sat, 0.0];
        }
        d.grade_shadows = zones[0];
        d.grade_mids = zones[1];
        d.grade_highs = zones[2];
        // Overall colourfulness first (round 0), then the bands correct per colour.
        if round == 0 && want.chroma[0] > 0.0 && now.chroma[0] > 0.0 {
            let r = want.chroma[0] / now.chroma[0];
            d.saturation = ((r - 1.0) * 100.0 * 0.7).clamp(-40.0, 35.0);
        }
        for b in 0..8 {
            let nb = now.bands[b];
            if nb[0] < 0.01 {
                continue;
            }
            // Hue: where the sample's colour mass sits near this band's colour. An olive
            // background (yellow band) next to a sample whose background is fresh green finds
            // that green and moves toward it, even though the sample has little "yellow".
            let here = nb[4].atan2(nb[3]).to_degrees();
            if let Some(there) = hue_near(&want.hues, here, 45.0) {
                let dh = (there - here + 540.0).rem_euclid(360.0) - 180.0;
                let sure = smoothstep(0.005, 0.04, nb[0]);
                d.hue[b] = (d.hue[b] + dh.clamp(-30.0, 30.0) / 28.0 * 100.0 * 0.6 * sure).clamp(-100.0, 100.0);
            }
            // Saturation and lightness: compare with the sample's colours at the hue this band
            // is moving to.
            let to = band_weights(here + d.hue[b] / 100.0 * 28.0);
            let (mut share, mut wc, mut wl) = (0f32, 0f32, 0f32);
            for (bi, k) in to {
                let w = k * want.bands[bi][0];
                share += w;
                wc += w * want.bands[bi][1];
                wl += w * want.bands[bi][2];
            }
            if share < 0.01 {
                continue;
            }
            let (wc, wl) = (wc / share, wl / share);
            let sure = smoothstep(0.01, 0.06, share.min(nb[0]));
            let r = wc / nb[1].max(1e-4);
            let cur = 1.0 + d.sat[b] / 100.0;
            d.sat[b] = (d.sat[b] + ((cur * r.powf(0.8) - 1.0) * 100.0 - d.sat[b]) * sure).clamp(-50.0, 40.0);
            let dl = wl - nb[2];
            d.lum[b] = (d.lum[b] + dl / 0.22 * 100.0 * 0.5 * sure).clamp(-30.0, 30.0);
        }
    }
    d.curve = tone_curve(&ys);
    d
}

/// What the match does on skin: the tone and a little of the colourfulness, none of the
/// per-colour changes (a band moved for the background must not tint a face).
pub fn for_skin(d: &Develop) -> Develop {
    Develop { hue: [0.0; 8], sat: [0.0; 8], lum: [0.0; 8], grade_shadows: [0.0; 3], grade_mids: [0.0; 3], grade_highs: [0.0; 3], grade_global: [0.0; 3], saturation: d.saturation * 0.5, vibrance: 0.0, ..d.clone() }
}

/// Move skin toward the sample's skin: lightness by the difference of the means (limited),
/// colour pulled part of the way to the sample's skin colour for every skin pixel, so blotchy
/// or uneven skin also comes out as even as the sample's. `amount` 0–1.
pub fn pull_skin<F: Fn(u32, u32) -> f32 + Sync>(img: &mut RgbImage, want: &Style, now: [f32; 3], amount: f32, weight: F) {
    let Some(w) = want.skin else { return };
    let dl = ((w[0] - now[0]) * 0.8).clamp(-0.10, 0.10) * amount;
    // Colour: half way for each pixel, but never more than 0.04 from where it was.
    let pull = 0.5 * amount;
    let t = tables();
    let wd = img.width() as usize;
    img.as_mut().par_chunks_mut(wd * 3).enumerate().for_each(|(y, row)| {
        for (x, p) in row.chunks_exact_mut(3).enumerate() {
            let k = weight(x as u32, y as u32);
            if k <= 0.01 {
                continue;
            }
            let mut o = oklab([t.to_lin[p[0] as usize], t.to_lin[p[1] as usize], t.to_lin[p[2] as usize]]);
            // Dark parts (brows, nostrils, shadow lines) keep their own colour.
            let lit = smoothstep(now[0] - 0.25, now[0] - 0.08, o[0]);
            let kk = k * lit;
            o[0] += dl * k;
            o[1] += ((w[1] - o[1]) * pull).clamp(-0.04, 0.04) * kk;
            o[2] += ((w[2] - o[2]) * pull).clamp(-0.04, 0.04) * kk;
            let c = oklab_to_lin_fit(o);
            for ch in 0..3 {
                p[ch] = (enc(c[ch].max(0.0)) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    });
}

/// Mean OKLab of the pixels `weight` calls skin (over 0.5), or None when there are few.
pub fn skin_mean<F: Fn(u32, u32) -> f32>(img: &RgbImage, weight: F) -> Option<[f32; 3]> {
    let t = tables();
    let step = ((img.width() as u64 * img.height() as u64) / 200_000).max(1) as u32;
    let (mut s, mut n) = ([0f32; 3], 0f32);
    let mut i = 0u32;
    for (x, y, p) in img.enumerate_pixels() {
        i += 1;
        if i % step != 0 {
            continue;
        }
        if weight(x, y) > 0.5 {
            let o = oklab([t.to_lin[p[0] as usize], t.to_lin[p[1] as usize], t.to_lin[p[2] as usize]]);
            s[0] += o[0];
            s[1] += o[1];
            s[2] += o[2];
            n += 1.0;
        }
    }
    (n > 30.0).then(|| [s[0] / n, s[1] / n, s[2] / n])
}

/// How close a matched photo came to the sample, and what to nudge next.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Closeness {
    /// Mean colour difference, in 0–255 steps (like "lệch 4,94/255").
    pub off: f32,
    /// Under this the match counts as done.
    pub matched: bool,
    pub hints: Vec<Hint>,
}

/// One suggested tweak: what is still off, and the slider change that fixes it (added to the
/// Camera Raw sliders when the user taps it). `beauty`: a «Làm đẹp» slider instead.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Hint {
    pub text: String,
    pub dev: std::collections::BTreeMap<String, f32>,
    pub beauty: std::collections::BTreeMap<String, f32>,
}

/// An RGB grey of lightness `l` with OKLab tint (a, b), 0–255.
fn rgb_of_lab(l: f32, a: f32, b: f32) -> [f32; 3] {
    let c = oklab_to_lin_fit([l, a, b]);
    [enc(c[0].max(0.0)) * 255.0, enc(c[1].max(0.0)) * 255.0, enc(c[2].max(0.0)) * 255.0]
}

fn rgb_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()) / 3.0
}

/// Compare the finished photo (measured as `now`) with the sample `want`.
pub fn closeness(now: &Style, want: &Style) -> Closeness {
    let mut parts: Vec<(f32, f32)> = vec![];
    if now.l.len() == PCT.len() && want.l.len() == PCT.len() {
        // Tone: the grey levels at the main percentiles.
        for &i in &[1usize, 3, 5, 7, 9] {
            parts.push(((grey_of_l(now.l[i]) - grey_of_l(want.l[i])).abs() * 255.0, 1.0));
        }
    }
    // Colour cast of the neutrals, per zone.
    for z in 0..3 {
        if now.cast[z][2] > 0.01 && want.cast[z][2] > 0.01 {
            let l = [0.35, 0.6, 0.85][z];
            parts.push((rgb_dist(rgb_of_lab(l, now.cast[z][0], now.cast[z][1]), rgb_of_lab(l, want.cast[z][0], want.cast[z][1])), 1.0));
        }
    }
    // Colours both photos have: same hue mass, how colourful and bright.
    for b in 0..8 {
        let (n, w) = (now.bands[b], want.bands[b]);
        if n[0] > 0.02 && w[0] > 0.02 {
            let pn = rgb_of_lab(n[2], n[1] * n[3], n[1] * n[4]);
            let pw = rgb_of_lab(w[2], w[1] * w[3], w[1] * w[4]);
            parts.push((rgb_dist(pn, pw), n[0].min(w[0]).sqrt() * 3.0));
        }
    }
    if let (Some(a), Some(b)) = (now.skin, want.skin) {
        parts.push((rgb_dist(rgb_of_lab(a[0], a[1], a[2]), rgb_of_lab(b[0], b[1], b[2])), 2.0));
    }
    let wsum: f32 = parts.iter().map(|p| p.1).sum();
    let off = if wsum > 0.0 { parts.iter().map(|p| p.0 * p.1).sum::<f32>() / wsum } else { 0.0 };
    let mut hints = vec![];
    let mut hint = |text: String, dev: &[(&str, f32)], beauty: &[(&str, f32)]| {
        hints.push(Hint { text, dev: dev.iter().map(|(k, v)| (k.to_string(), *v)).collect(), beauty: beauty.iter().map(|(k, v)| (k.to_string(), *v)).collect() });
    };
    if now.l.len() == PCT.len() && want.l.len() == PCT.len() {
        let (gn, gw) = (grey_of_l(now.l[5]), grey_of_l(want.l[5]));
        let d = (gw - gn) * 255.0;
        if d.abs() > 6.0 {
            let ev = ((srgb_to_lin(gw.max(0.01)) / srgb_to_lin(gn.max(0.01))).log2() * 0.8).clamp(-1.5, 1.5);
            let ev = (ev * 20.0).round() / 20.0;
            hint(format!("Ảnh còn {} hơn mẫu ({:+.0}/255 ở vùng giữa): {} phơi sáng {:+.2} EV", if d > 0.0 { "tối" } else { "sáng" }, d, if d > 0.0 { "tăng" } else { "giảm" }, ev), &[("exposure", ev)], &[]);
        }
        let sn = grey_of_l(now.l[8]) - grey_of_l(now.l[2]);
        let sw = grey_of_l(want.l[8]) - grey_of_l(want.l[2]);
        if (sw - sn).abs() * 255.0 > 12.0 {
            let c = ((sw - sn) * 255.0 * 0.9).round().clamp(-40.0, 40.0);
            hint(format!("Độ tương phản {} mẫu: {} tương phản {:+.0}", if sw > sn { "còn thấp hơn" } else { "còn cao hơn" }, if c > 0.0 { "tăng" } else { "giảm" }, c), &[("contrast", c)], &[]);
        }
        let (bn, bw) = (grey_of_l(now.l[0]), grey_of_l(want.l[0]));
        if (bw - bn) * 255.0 > 10.0 {
            let v = ((bw - bn) * 255.0 * 1.5).round().clamp(5.0, 50.0);
            hint(format!("Màu đen của mẫu nhạt hơn (kiểu ảnh phim, mờ đen): nâng đen {:+.0}", v), &[("blacks", v)], &[]);
        }
    }
    if now.cast[1][2] > 0.01 && want.cast[1][2] > 0.01 {
        let (da, db) = (want.cast[1][0] - now.cast[1][0], want.cast[1][1] - now.cast[1][1]);
        if db.abs() > 0.006 {
            let t = (db / 0.0012).round().clamp(-30.0, 30.0);
            hint(format!("Màu trắng/xám còn {} hơn mẫu: nhiệt độ màu {:+.0}", if db > 0.0 { "lạnh (xanh)" } else { "ấm (vàng)" }, t), &[("temp", t)], &[]);
        }
        if da.abs() > 0.006 {
            let t = (da / 0.0012).round().clamp(-30.0, 30.0);
            hint(format!("Màu trắng/xám còn {} hơn mẫu: sắc thái {:+.0}", if da > 0.0 { "ngả xanh lá" } else { "ngả hồng" }, t), &[("tint", t)], &[]);
        }
    }
    if now.chroma[0] > 0.0 && want.chroma[0] > 0.0 {
        let r = want.chroma[0] / now.chroma[0];
        if (r - 1.0).abs() > 0.12 {
            let v = ((r - 1.0) * 100.0).round().clamp(-40.0, 40.0);
            hint(format!("Màu {} mẫu: độ rực tự nhiên {:+.0}", if r > 1.0 { "còn nhạt hơn" } else { "còn rực hơn" }, v), &[("vibrance", v)], &[]);
        }
    }
    if let (Some(a), Some(b)) = (now.skin, want.skin) {
        if b[0] - a[0] > 0.03 {
            let v = ((b[0] - a[0]) * 400.0).round().clamp(10.0, 40.0);
            hint(format!("Da còn tối hơn da trong mẫu: «Làm trắng & sáng da» +{v:.0}"), &[], &[("skinLight", v)]);
        }
        let (ca, cb) = ((a[1] * a[1] + a[2] * a[2]).sqrt(), (b[1] * b[1] + b[2] * b[2]).sqrt());
        if a[2] - b[2] > 0.012 || ca - cb > 0.015 {
            hint("Da còn vàng / đậm màu hơn da trong mẫu: «Đều màu da» +25".into(), &[], &[("evenTone", 25.0)]);
        }
    }
    Closeness { matched: off < 6.0, off: (off * 100.0).round() / 100.0, hints }
}

// ------------------------------------------------------------------ Lightroom preset

/// The sliders as Camera Raw / Lightroom fields (`crs:`). `wb`: for a RAW file, the light the
/// sliders give (kelvin, tint), written as Lightroom's own white balance («As Shot» when the
/// sliders are at 0); None writes them as nudges (IncrementalTemperature / Tint, what a preset
/// or a JPEG uses). Our sliders are close to Lightroom's but not the same maths, so the look is
/// near, not exact.
pub fn to_crs(d: &Develop, wb: Option<(f64, f64)>) -> crate::xmp::CrsDevelop {
    let r = |v: f32| v.round() as i32;
    let signed = |v: i32| if v > 0 { format!("+{v}") } else { v.to_string() };
    let mut a: Vec<(String, String)> = vec![];
    let mut put = |k: &str, v: String| a.push((k.to_string(), v));
    put("Version", "15.0".into());
    put("ProcessVersion", "11.0".into());
    match wb {
        Some(_) if d.temp == 0.0 && d.tint == 0.0 => put("WhiteBalance", "As Shot".into()),
        Some((k, t)) => {
            put("WhiteBalance", "Custom".into());
            put("Temperature", (k.round() as i64).clamp(2000, 50000).to_string());
            put("Tint", signed((t.round() as i32).clamp(-150, 150)));
        }
        None => {
            put("IncrementalTemperature", r(d.temp).to_string());
            put("IncrementalTint", r(d.tint).to_string());
        }
    }
    put("Exposure2012", format!("{:+.2}", d.exposure));
    put("Contrast2012", r(d.contrast).to_string());
    put("Highlights2012", r(d.highlights).to_string());
    put("Shadows2012", r(d.shadows).to_string());
    put("Whites2012", r(d.whites).to_string());
    put("Blacks2012", r(d.blacks).to_string());
    put("Texture", r(d.texture).to_string());
    put("Clarity2012", r(d.clarity).to_string());
    put("Dehaze", r(d.dehaze).to_string());
    put("Vibrance", r(d.vibrance).to_string());
    put("Saturation", r(d.saturation).to_string());
    let lr = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];
    for (i, n) in lr.iter().enumerate() {
        put(&format!("HueAdjustment{n}"), r(d.hue[i]).to_string());
        put(&format!("SaturationAdjustment{n}"), r(d.sat[i]).to_string());
        put(&format!("LuminanceAdjustment{n}"), r(d.lum[i]).to_string());
    }
    for (k, g) in [("Shadow", d.grade_shadows), ("Midtone", d.grade_mids), ("Highlight", d.grade_highs), ("Global", d.grade_global)] {
        put(&format!("ColorGrade{k}Hue"), r(g[0]).to_string());
        put(&format!("ColorGrade{k}Sat"), r(g[1]).to_string());
        put(&format!("ColorGrade{k}Lum"), r(g[2]).to_string());
    }
    put("ColorGradeBlending", r(d.grade_blending).to_string());
    put("SplitToningBalance", r(d.grade_balance).to_string());
    put("Sharpness", r(d.sharpen).to_string());
    put("PostCropVignetteAmount", r(d.vignette).to_string());
    put("GrainAmount", r(d.grain).to_string());
    put("ToneCurveName2012", "Custom".into());
    put("HasSettings", "True".into());
    let pts = |c: &Curve| -> Vec<[i32; 2]> {
        let pts: Curve = if curve_flat(c) { vec![[0.0, 0.0], [1.0, 1.0]] } else { c.clone() };
        let s = Spline::new(&pts);
        let mut xs: Vec<f32> = pts.iter().map(|p| p[0]).collect();
        xs.insert(0, 0.0);
        xs.push(1.0);
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        xs.dedup_by(|a, b| (*a - *b).abs() < 0.004);
        xs.iter().map(|x| [(x * 255.0).round() as i32, (s.at(*x) * 255.0).round() as i32]).collect()
    };
    let curves = vec![
        ("ToneCurvePV2012".to_string(), pts(&d.curve)),
        ("ToneCurvePV2012Red".to_string(), pts(&d.curve_r)),
        ("ToneCurvePV2012Green".to_string(), pts(&d.curve_g)),
        ("ToneCurvePV2012Blue".to_string(), pts(&d.curve_b)),
    ];
    crate::xmp::CrsDevelop { attrs: a, curves }
}

/// A Lightroom / Camera Raw preset (.xmp) with these sliders. Our sliders are close to theirs
/// but not the same maths, so the look is near, not exact.
pub fn to_xmp(d: &Develop, name: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let mut a = String::new();
    let mut put = |k: &str, v: &str| a.push_str(&format!("   crs:{k}=\"{}\"\n", esc(v)));
    put("PresetType", "Normal");
    put("Cluster", "");
    put("UUID", &format!("{:032X}", crc(name) as u128 * 0x9E3779B97F4A7C15u128));
    put("SupportsAmount", "False");
    put("SupportsColor", "True");
    put("SupportsMonochrome", "True");
    put("SupportsHighDynamicRange", "True");
    put("SupportsNormalDynamicRange", "True");
    put("SupportsSceneReferred", "True");
    put("SupportsOutputReferred", "True");
    put("CameraModelRestriction", "");
    put("Copyright", "");
    put("ContactInfo", "");
    let crs = to_crs(d, None);
    for (k, v) in &crs.attrs {
        put(k, v);
    }
    let seq = |name: &str| -> String {
        crs.curves.iter().find(|(n, _)| n == name).map(|(_, p)| p.iter().map(|p| format!("     <rdf:li>{}, {}</rdf:li>\n", p[0], p[1])).collect()).unwrap_or_default()
    };
    format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Son Vu Media\">\n <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  <rdf:Description rdf:about=\"\"\n    xmlns:crs=\"http://ns.adobe.com/camera-raw-settings/1.0/\"\n{a}   >\n   <crs:Name>\n    <rdf:Alt>\n     <rdf:li xml:lang=\"x-default\">{n}</rdf:li>\n    </rdf:Alt>\n   </crs:Name>\n   <crs:Group>\n    <rdf:Alt>\n     <rdf:li xml:lang=\"x-default\">SonVu</rdf:li>\n    </rdf:Alt>\n   </crs:Group>\n   <crs:ToneCurvePV2012>\n    <rdf:Seq>\n{c0}    </rdf:Seq>\n   </crs:ToneCurvePV2012>\n   <crs:ToneCurvePV2012Red>\n    <rdf:Seq>\n{c1}    </rdf:Seq>\n   </crs:ToneCurvePV2012Red>\n   <crs:ToneCurvePV2012Green>\n    <rdf:Seq>\n{c2}    </rdf:Seq>\n   </crs:ToneCurvePV2012Green>\n   <crs:ToneCurvePV2012Blue>\n    <rdf:Seq>\n{c3}    </rdf:Seq>\n   </crs:ToneCurvePV2012Blue>\n  </rdf:Description>\n </rdf:RDF>\n</x:xmpmeta>\n",
        n = esc(name),
        c0 = seq("ToneCurvePV2012"),
        c1 = seq("ToneCurvePV2012Red"),
        c2 = seq("ToneCurvePV2012Green"),
        c3 = seq("ToneCurvePV2012Blue"),
    )
}

fn crc(s: &str) -> u32 {
    crc32fast::hash(s.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient() -> RgbImage {
        RgbImage::from_fn(96, 64, |x, y| image::Rgb([(x * 255 / 95) as u8, (y * 255 / 63) as u8, ((x + y) * 255 / 158) as u8]))
    }

    #[test]
    fn identity_leaves_picture() {
        let mut a = gradient();
        apply(&mut a, &Develop::default());
        assert_eq!(a, gradient());
        assert!(Develop::default().is_identity());
    }

    #[test]
    fn oklab_round_trip() {
        for c in [[0.2f32, 0.5, 0.8], [1.0, 0.0, 0.0], [0.01, 0.02, 0.03]] {
            let b = oklab_to_lin(oklab(c));
            for i in 0..3 {
                assert!((b[i] - c[i]).abs() < 1e-3, "{c:?} {b:?}");
            }
        }
    }

    #[test]
    fn spline_is_monotone_and_hits_points() {
        let s = Spline::new(&[[0.0, 0.0], [0.25, 0.4], [0.5, 0.45], [1.0, 1.0]]);
        assert!((s.at(0.25) - 0.4).abs() < 1e-4);
        let mut last = -1.0;
        for i in 0..=100 {
            let v = s.at(i as f32 / 100.0);
            assert!(v >= last - 1e-5);
            last = v;
        }
    }

    #[test]
    fn exposure_brightens_and_tone_is_monotone() {
        let mut a = gradient();
        apply(&mut a, &Develop { exposure: 1.0, ..Default::default() });
        let mean = |i: &RgbImage| i.pixels().map(|p| p[1] as u64).sum::<u64>();
        assert!(mean(&a) > mean(&gradient()));
        let d = Develop { contrast: 100.0, whites: 100.0, blacks: -100.0, ..Default::default() };
        let mut last = -1.0;
        for i in 0..=100 {
            let v = tone_global(i as f32 / 100.0, &d);
            assert!(v >= last);
            last = v;
        }
    }

    #[test]
    fn saturation_minus_100_is_grey() {
        let mut a = gradient();
        apply(&mut a, &Develop { saturation: -100.0, ..Default::default() });
        for p in a.pixels() {
            assert!((p[0] as i32 - p[1] as i32).abs() <= 2 && (p[1] as i32 - p[2] as i32).abs() <= 2, "{p:?}");
        }
    }

    #[test]
    fn wheel_mapping_round_trips() {
        for h in [0.0f32, 30.0, 90.0, 200.0, 359.0] {
            assert!((ok_to_wheel(wheel_to_ok(h)) - h).abs() < 0.5, "{h}");
        }
    }

    #[test]
    fn fit_moves_toward_the_sample() {
        // Sample: warm and bright. Photo: cool and dark.
        let warm = RgbImage::from_fn(80, 60, |x, y| {
            // x + y reaches 138: add as u32 and clip, or a test build overflows the u8.
            let v = (120 + x + y).min(255) as u8;
            image::Rgb([v.saturating_add(25), v, v.saturating_sub(20)])
        });
        let cool = RgbImage::from_fn(80, 60, |x, y| {
            let v = 50 + (x + y) as u8;
            image::Rgb([v.saturating_sub(10), v, v.saturating_add(15)])
        });
        let want = measure(&warm, None);
        let d = fit(&cool, &want, None);
        let mut out = cool.clone();
        apply(&mut out, &d);
        let got = measure(&out, None);
        let before = measure(&cool, None);
        assert!((got.l[5] - want.l[5]).abs() < (before.l[5] - want.l[5]).abs() * 0.4, "{:?} {:?} {:?}", before.l[5], got.l[5], want.l[5]);
        // Warmer: b (yellow) up in the midtones.
        assert!(got.cast[1][1] > before.cast[1][1]);
    }

    #[test]
    fn xmp_has_sliders() {
        let x = to_xmp(&Develop { exposure: 0.5, contrast: 20.0, ..Default::default() }, "Thử");
        assert!(x.contains("crs:Exposure2012=\"+0.50\""));
        assert!(x.contains("crs:Contrast2012=\"20\""));
        assert!(x.contains("Thử"));
    }

    #[test]
    fn lut_of_identity_is_identity() {
        let l = to_lut(&Develop::default(), 9);
        let id = crate::lut::Lut::identity(9);
        for (a, b) in l.d.iter().zip(&id.d) {
            for c in 0..3 {
                assert!((a[c] - b[c]).abs() < 0.01);
            }
        }
    }
}

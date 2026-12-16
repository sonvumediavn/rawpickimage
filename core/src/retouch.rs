//! «Chỉnh ảnh»: portrait retouching that runs on the CPU, built for event photos.
//!
//! - Skin smoothing: a skin mask per face (YuNet box + landmarks, skin colour sampled from the
//!   cheeks and forehead of that same face, eyes / brows / mouth left out), an edge-preserving
//!   guided filter inside it, then the fine texture (pores) put back so skin never looks plastic.
//! - Small blemishes: dark spots smaller than a few percent of the face are filled from around them.
//! - Brighter skin, brighter eyes, whiter teeth.
//! - Light and colour: auto levels, exposure, contrast, warmth.
//! - Background: U²-Net human segmentation (Apache-2.0, 176 MB, downloaded on first use), the
//!   mask refined at full size with a guided filter (hair), then blur, a plain colour, or a
//!   transparent PNG.
//!
//! Every size is relative to the face or the picture, so the small preview and the full-size
//! photo saved look the same.

use crate::faces::RawFace;
use image::{GrayImage, RgbImage};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

mod cdb;
mod glare;
mod makeup;
mod plate;
mod reshape;
pub use makeup::{hex_colour, MAKEUP_BLUSH, MAKEUP_EYESHADOW, MAKEUP_LIPSTICK};
pub use cdb::{blend as blend_delta, Delta, FaceCrop};
pub use plate::{plate, Plate, PlateTiles};
pub use reshape::Reshape;

/// What to do with the background.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Background {
    #[default]
    Keep,
    /// Blur it like a wide-open lens.
    Blur,
    /// A plain colour (`bg_color`).
    Color,
    /// Cut the people out: PNG with a transparent background.
    Transparent,
}

/// Sliders of the «Chỉnh ảnh» tab. Amounts are 0–100, the light sliders −100–100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Làm mịn da.
    pub smooth: f32,
    /// AI làm đều da: the skin retouch model's light-and-shade layer over each face (50 = as the
    /// model gives it, 100 = twice as strong).
    pub skin_ai: f32,
    /// Xoá mụn, nốt ruồi nhỏ, vết thâm.
    pub blemish: f32,
    /// Đều màu da: less redness and blotches.
    pub even_tone: f32,
    /// Xoá nếp nhăn: trán, quanh mắt, khoé miệng, cổ.
    pub wrinkle_forehead: f32,
    pub wrinkle_eyes: f32,
    pub wrinkle_mouth: f32,
    pub wrinkle_neck: f32,
    /// Xoá quầng thâm mắt.
    pub dark_circles: f32,
    /// Làm trắng & sáng da.
    pub skin_light: f32,
    /// Giảm bóng dầu.
    pub oil: f32,
    /// Môi hồng, căng bóng.
    pub lips: f32,
    /// Làm đẹp ánh mắt.
    pub eyes: f32,
    /// Trắng răng.
    pub teeth: f32,
    /// Xoá tia máu mắt: the red veins in the whites of the eyes.
    pub red_veins: f32,
    /// Khử lóa kính: the light a pair of glasses reflects (bright spots, a coloured or whitish
    /// sheen) taken off the face seen through the lenses.
    pub glasses_glare: f32,
    /// Trang điểm, drawn along the face mesh: lipstick, blush, eyeshadow (how much, and the
    /// colour as #rrggbb), and fuller, darker brows.
    pub lipstick: f32,
    pub lipstick_color: String,
    pub blush: f32,
    pub blush_color: String,
    pub eyeshadow: f32,
    pub eyeshadow_color: String,
    pub brow_fill: f32,
    /// Tăng nét mặt (eyes, brows, lips, hair line; not the skin).
    pub sharpen: f32,
    /// Thon mặt, each side (left/right as seen in the picture).
    pub slim_left: f32,
    pub slim_right: f32,
    /// Khử khuyết điểm trên thân (cổ, vai, tay).
    pub blemish_body: f32,
    /// Đồng nhất màu da: body skin toward the face's colour.
    pub body_even: f32,
    /// Xoá cằm đôi.
    pub double_chin: f32,
    /// Khử vàng răng (separate from whitening).
    pub teeth_yellow: bool,
    /// Tạo khối (dodge & burn on the scale of the face): its own light and shade a little
    /// deeper, light on the T-zone and cheekbones, a little shade at the jaw.
    pub highlight: f32,
    /// Dodge & Burn (làm đều sáng tối): the light and shade under the grain evened out, bumps
    /// and patches lifted or darkened toward the skin around them, pores and the face's shape
    /// kept (frequency separation).
    pub dodge_burn: f32,
    /// Da căng bóng: a soft sheen where the light already falls on the face.
    pub glow: f32,
    /// Vân da: the pores and fine grain, −100 (softer) … 100 (crisper); 0 keeps them as shot.
    pub skin_texture: f32,
    /// Điểm thái dương (fuller temples), gò má (narrower cheekbones), cằm (narrower chin).
    pub temples_left: f32,
    pub temples_right: f32,
    pub cheek_left: f32,
    pub cheek_right: f32,
    pub chin_left: f32,
    pub chin_right: f32,
    /// Làm mượt khuôn mặt: a smoother, slightly V-shaped jaw line.
    pub face_smooth: f32,
    /// Tự nắn dáng (auto liquify): a little of every face and body slider at once, face
    /// slimmer and smoother, neck, arms, waist and legs thinner, taller only when the feet are
    /// in the picture with room below them (needs the body landmarks for the body part).
    pub body_auto: f32,
    pub slim_neck: f32,
    pub slim_arms: f32,
    pub slim_waist: f32,
    pub slim_legs: f32,
    pub height: f32,
    pub long_legs: f32,
    /// Giữ phông nền khi nắn: only the person moves, the background stays as shot (the person
    /// mask and the inpainter's background plate); off, the background beside them bends along.
    pub keep_bg: bool,
    /// Chỉnh tóc (needs the person mask).
    pub hair_smooth: f32,
    pub hair_flyaway: f32,
    /// Khử nhiễu (like Neat Image): grain in the brightness, and coloured speckles / blotches.
    pub denoise: f32,
    pub denoise_color: f32,
    /// Là phẳng quần áo (like Retouch4me Fabric): creases and folds on clothes.
    pub fabric: f32,
    /// Tự cân sáng (levels).
    pub auto_tone: bool,
    pub exposure: f32,
    pub contrast: f32,
    /// Ấm (+) / lạnh (−).
    pub warmth: f32,
    /// Bão hoà màu (vibrance: dull colours more than bright ones, skin less).
    pub saturation: f32,
    /// Cây cỏ xanh tươi hơn.
    pub greens: f32,
    /// Vùng tối sáng lên (+) / tối đi (−).
    pub shadows: f32,
    pub background: Background,
    /// How strong the background blur is.
    pub bg_blur: f32,
    /// "#rrggbb" for `Background::Color`.
    pub bg_color: String,
    /// A colour look learned from photo pairs or imported (.cube), by name; empty for none.
    pub look: String,
    /// How much of that look, 0–100.
    pub look_amount: f32,
    /// The look's table, filled in by the app from `look` (never saved).
    #[serde(skip)]
    pub lut: Option<std::sync::Arc<crate::lut::Lut>>,
    /// Its table for skin, when it was learned apart.
    #[serde(skip)]
    pub lut_skin: Option<std::sync::Arc<crate::lut::Lut>>,
    /// When `look` names a colour match from one sample photo: what the sample is like (filled
    /// in by the app, never saved). The match is worked out for each photo from its own colours.
    #[serde(skip)]
    pub style: Option<std::sync::Arc<crate::develop::Style>>,
    /// The Camera Raw / Lightroom-like panels, on top of everything else.
    pub dev: crate::develop::Develop,
    /// Phase 5: the settings of each face, in the order of the faces given to the render, when
    /// the people marked in the album get their own (see `people`); a face past its end uses
    /// these. Filled in by the app, never saved.
    #[serde(skip)]
    pub per_face: Option<std::sync::Arc<Vec<Settings>>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            smooth: 0.0,
            skin_ai: 0.0,
            blemish: 0.0,
            even_tone: 0.0,
            wrinkle_forehead: 0.0,
            wrinkle_eyes: 0.0,
            wrinkle_mouth: 0.0,
            wrinkle_neck: 0.0,
            dark_circles: 0.0,
            skin_light: 0.0,
            oil: 0.0,
            lips: 0.0,
            eyes: 0.0,
            teeth: 0.0,
            red_veins: 0.0,
            glasses_glare: 0.0,
            lipstick: 0.0,
            lipstick_color: MAKEUP_LIPSTICK.into(),
            blush: 0.0,
            blush_color: MAKEUP_BLUSH.into(),
            eyeshadow: 0.0,
            eyeshadow_color: MAKEUP_EYESHADOW.into(),
            brow_fill: 0.0,
            sharpen: 0.0,
            slim_left: 0.0,
            slim_right: 0.0,
            blemish_body: 0.0,
            body_even: 0.0,
            double_chin: 0.0,
            teeth_yellow: false,
            highlight: 0.0,
            dodge_burn: 0.0,
            glow: 0.0,
            skin_texture: 0.0,
            temples_left: 0.0,
            temples_right: 0.0,
            cheek_left: 0.0,
            cheek_right: 0.0,
            chin_left: 0.0,
            chin_right: 0.0,
            face_smooth: 0.0,
            body_auto: 0.0,
            slim_neck: 0.0,
            slim_arms: 0.0,
            slim_waist: 0.0,
            slim_legs: 0.0,
            height: 0.0,
            long_legs: 0.0,
            keep_bg: true,
            hair_smooth: 0.0,
            hair_flyaway: 0.0,
            denoise: 0.0,
            denoise_color: 0.0,
            fabric: 0.0,
            auto_tone: false,
            exposure: 0.0,
            contrast: 0.0,
            warmth: 0.0,
            saturation: 0.0,
            greens: 0.0,
            shadows: 0.0,
            background: Background::Keep,
            bg_blur: 50.0,
            bg_color: "#ffffff".into(),
            look: String::new(),
            look_amount: 100.0,
            style: None,
            dev: crate::develop::Develop::default(),
            lut: None,
            lut_skin: None,
            per_face: None,
        }
    }
}

impl Settings {
    /// Natural portrait retouch: what one click on «Chỉnh nhanh» gives.
    pub fn quick() -> Self {
        Settings {
            smooth: 45.0,
            skin_ai: 70.0,
            blemish: 60.0,
            even_tone: 45.0,
            wrinkle_forehead: 35.0,
            wrinkle_eyes: 35.0,
            wrinkle_mouth: 30.0,
            wrinkle_neck: 35.0,
            dark_circles: 50.0,
            skin_light: 30.0,
            oil: 35.0,
            dodge_burn: 40.0,
            highlight: 20.0,
            glow: 20.0,
            lips: 20.0,
            eyes: 35.0,
            teeth: 50.0,
            sharpen: 25.0,
            slim_left: 25.0,
            slim_right: 25.0,
            fabric: 40.0,
            auto_tone: true,
            saturation: 10.0,
            ..Default::default()
        }
    }

    /// The settings of face `i` (of the faces given to the render).
    pub fn face(&self, i: usize) -> &Settings {
        self.per_face.as_ref().and_then(|v| v.get(i)).unwrap_or(self)
    }

    /// Whether these settings, or those of any face, ask for `f`.
    pub fn any(&self, f: impl Fn(&Settings) -> bool) -> bool {
        f(self) || self.per_face.as_ref().is_some_and(|v| v.iter().any(&f))
    }

    fn skin_work(&self) -> bool {
        self.smooth > 0.0
            || self.skin_ai > 0.0
            || self.blemish > 0.0
            || self.even_tone > 0.0
            || self.wrinkle_forehead > 0.0
            || self.wrinkle_eyes > 0.0
            || self.wrinkle_mouth > 0.0
            || self.wrinkle_neck > 0.0
            || self.dark_circles > 0.0
            || self.skin_light > 0.0
            || self.oil > 0.0
            || self.blemish_body > 0.0
            || self.body_even > 0.0
            || self.double_chin > 0.0
            || self.highlight > 0.0
            || self.dodge_burn > 0.0
            || self.glow > 0.0
            || self.skin_texture != 0.0
    }

    /// Whether any make-up is asked for.
    pub fn makeup(&self) -> bool {
        [self.lipstick, self.blush, self.eyeshadow, self.brow_fill].iter().any(|v| *v > 0.0)
    }

    pub fn face_shape(&self) -> bool {
        [self.body_auto, self.slim_left, self.slim_right, self.temples_left, self.temples_right, self.cheek_left, self.cheek_right, self.chin_left, self.chin_right, self.face_smooth].iter().any(|v| *v > 0.0)
    }

    pub fn needs_body(&self) -> bool {
        [self.body_auto, self.slim_neck, self.slim_arms, self.slim_waist, self.slim_legs, self.height, self.long_legs].iter().any(|v| *v > 0.0)
    }

    /// Whether the face or the body is pushed or squeezed (taller and longer legs only stretch).
    pub fn moves_shape(&self) -> bool {
        self.face_shape() || [self.slim_neck, self.slim_arms, self.slim_waist, self.slim_legs].iter().any(|v| *v > 0.0)
    }

    pub fn needs_hair(&self) -> bool {
        self.hair_smooth > 0.0 || self.hair_flyaway > 0.0
    }

    pub fn needs_faces(&self) -> bool {
        self.skin_work() || self.lips > 0.0 || self.eyes > 0.0 || self.teeth > 0.0 || self.teeth_yellow || self.sharpen > 0.0 || self.red_veins > 0.0 || self.glasses_glare > 0.0 || self.makeup() || self.face_shape() || self.needs_body() || self.needs_hair() || self.fabric > 0.0
    }

    pub fn needs_mask(&self) -> bool {
        self.background != Background::Keep
    }

    fn tone_is_identity(&self) -> bool {
        !self.auto_tone && self.exposure == 0.0 && self.contrast == 0.0 && self.warmth == 0.0 && self.shadows == 0.0
    }

    fn bg_rgb(&self) -> [f32; 3] {
        let h = self.bg_color.trim_start_matches('#');
        let p = |i: usize| h.get(i..i + 2).and_then(|s| u8::from_str_radix(s, 16).ok()).unwrap_or(255) as f32 / 255.0;
        if h.len() == 6 {
            [p(0), p(2), p(4)]
        } else {
            [1.0; 3]
        }
    }
}

/// The edited picture; `alpha` is set for a transparent background.
pub struct Rendered {
    pub rgb: RgbImage,
    pub alpha: Option<GrayImage>,
}

impl Rendered {
    /// PNG with transparency, or the plain picture.
    pub fn to_rgba(&self) -> Option<image::RgbaImage> {
        let a = self.alpha.as_ref()?;
        let mut out = image::RgbaImage::new(self.rgb.width(), self.rgb.height());
        for (o, (c, m)) in out.pixels_mut().zip(self.rgb.pixels().zip(a.pixels())) {
            *o = image::Rgba([c[0], c[1], c[2], m[0]]);
        }
        Some(out)
    }
}

// ------------------------------------------------------------------ float planes and filters

/// One channel of floats, row by row.
#[derive(Clone)]
pub struct Plane {
    pub w: usize,
    pub h: usize,
    pub d: Vec<f32>,
}

impl Plane {
    pub fn new(w: usize, h: usize, v: f32) -> Self {
        Plane { w, h, d: vec![v; w * h] }
    }

    #[inline]
    fn at(&self, x: usize, y: usize) -> f32 {
        self.d[y * self.w + x]
    }

    fn map2(&self, o: &Plane, f: impl Fn(f32, f32) -> f32) -> Plane {
        Plane { w: self.w, h: self.h, d: self.d.iter().zip(&o.d).map(|(a, b)| f(*a, *b)).collect() }
    }

    /// Bilinear resize.
    pub fn resize(&self, w: usize, h: usize) -> Plane {
        let mut out = Plane::new(w, h, 0.0);
        let sx = self.w as f32 / w as f32;
        let sy = self.h as f32 / h as f32;
        for y in 0..h {
            let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (self.h - 1) as f32);
            let y0 = fy as usize;
            let y1 = (y0 + 1).min(self.h - 1);
            let ty = fy - y0 as f32;
            for x in 0..w {
                let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (self.w - 1) as f32);
                let x0 = fx as usize;
                let x1 = (x0 + 1).min(self.w - 1);
                let tx = fx - x0 as f32;
                let top = self.at(x0, y0) * (1.0 - tx) + self.at(x1, y0) * tx;
                let bot = self.at(x0, y1) * (1.0 - tx) + self.at(x1, y1) * tx;
                out.d[y * w + x] = top * (1.0 - ty) + bot * ty;
            }
        }
        out
    }
}

/// Mean over a (2r+1)² box, edges averaged over the pixels that exist. O(1) per pixel, on
/// every core: nearly every skin step is a few of these, so they set the speed of a preview.
pub fn box_blur(p: &Plane, r: usize) -> Plane {
    if r == 0 || p.w == 0 || p.h == 0 {
        return p.clone();
    }
    let (w, h) = (p.w, p.h);
    // Small planes on one thread: handing them out costs more than it saves.
    let par = w * h >= 1 << 16;
    // Along each row: a running sum (in f64, so long rows do not drift).
    let mut tmp = vec![0f32; w * h];
    let row = |(dst, src): (&mut [f32], &[f32])| {
        let mut acc = 0f64;
        for v in &src[..(r + 1).min(w)] {
            acc += *v as f64;
        }
        for x in 0..w {
            let n = (x + r + 1).min(w) - x.saturating_sub(r);
            dst[x] = (acc / n as f64) as f32;
            if x + r + 1 < w {
                acc += src[x + r + 1] as f64;
            }
            if x >= r {
                acc -= src[x - r] as f64;
            }
        }
    };
    if par {
        tmp.par_chunks_mut(w).zip(p.d.par_chunks(w)).for_each(row);
    } else {
        tmp.chunks_mut(w).zip(p.d.chunks(w)).for_each(row);
    }
    // Down the columns: a band of rows at a time, the whole width at once, so memory is read
    // row by row (a column at a time misses the cache on every pixel).
    let mut out = vec![0f32; w * h];
    let band = if par { (h / (rayon::current_num_threads() * 3)).max(2 * r + 1).max(16) } else { h };
    let col = |(bi, dst): (usize, &mut [f32])| {
        let y0 = bi * band;
        let rows = dst.len() / w;
        let mut acc = vec![0f64; w];
        for y in y0.saturating_sub(r)..(y0 + r + 1).min(h) {
            for (a, v) in acc.iter_mut().zip(&tmp[y * w..(y + 1) * w]) {
                *a += *v as f64;
            }
        }
        for k in 0..rows {
            let y = y0 + k;
            let inv = 1.0 / ((y + r + 1).min(h) - y.saturating_sub(r)) as f64;
            for (o, a) in dst[k * w..(k + 1) * w].iter_mut().zip(&acc) {
                *o = (*a * inv) as f32;
            }
            if y + r + 1 < h {
                for (a, v) in acc.iter_mut().zip(&tmp[(y + r + 1) * w..(y + r + 2) * w]) {
                    *a += *v as f64;
                }
            }
            if y >= r {
                for (a, v) in acc.iter_mut().zip(&tmp[(y - r) * w..(y - r + 1) * w]) {
                    *a -= *v as f64;
                }
            }
        }
    };
    if par {
        out.par_chunks_mut(w * band).enumerate().for_each(col);
    } else {
        out.chunks_mut(w * band).enumerate().for_each(col);
    }
    Plane { w, h, d: out }
}

/// Close to a Gaussian of sigma ≈ r·0.8: three box passes.
pub fn soft_blur(p: &Plane, r: usize) -> Plane {
    let r3 = (r as f32 / 1.6).round().max(1.0) as usize;
    if r == 0 {
        return p.clone();
    }
    box_blur(&box_blur(&box_blur(p, r3), r3), r3)
}

/// He's guided filter: smooths `p` but keeps the edges that `guide` has.
pub fn guided(guide: &Plane, p: &Plane, r: usize, eps: f32) -> Plane {
    let mi = box_blur(guide, r);
    let mp = box_blur(p, r);
    let ip = box_blur(&guide.map2(p, |a, b| a * b), r);
    let ii = box_blur(&guide.map2(guide, |a, b| a * b), r);
    let n = guide.d.len();
    let mut a = Plane::new(guide.w, guide.h, 0.0);
    let mut b = Plane::new(guide.w, guide.h, 0.0);
    for i in 0..n {
        let var = ii.d[i] - mi.d[i] * mi.d[i];
        let cov = ip.d[i] - mi.d[i] * mp.d[i];
        let ai = cov / (var + eps);
        a.d[i] = ai;
        b.d[i] = mp.d[i] - ai * mi.d[i];
    }
    let ma = box_blur(&a, r);
    let mb = box_blur(&b, r);
    Plane { w: guide.w, h: guide.h, d: (0..n).map(|i| ma.d[i] * guide.d[i] + mb.d[i]).collect() }
}

fn planes_of(img: &RgbImage, x0: u32, y0: u32, w: u32, h: u32) -> [Plane; 3] {
    let mut out = [Plane::new(w as usize, h as usize, 0.0), Plane::new(w as usize, h as usize, 0.0), Plane::new(w as usize, h as usize, 0.0)];
    for y in 0..h {
        for x in 0..w {
            let p = img.get_pixel(x0 + x, y0 + y);
            let i = (y * w + x) as usize;
            for c in 0..3 {
                out[c].d[i] = p[c] as f32 / 255.0;
            }
        }
    }
    out
}

fn gray_of(img: &RgbImage) -> Plane {
    let (w, h) = (img.width() as usize, img.height() as usize);
    Plane { w, h, d: img.pixels().map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0).collect() }
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn ycc(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    (y, (b - y) * 0.564, (r - y) * 0.713)
}

/// Chroma relative to brightness.
#[inline]
fn nchroma(y: f32, cb: f32, cr: f32) -> (f32, f32) {
    (cb / (y + 0.08), cr / (y + 0.08))
}

#[inline]
fn rgb_of(y: f32, cb: f32, cr: f32) -> (f32, f32, f32) {
    let r = y + 1.403 * cr;
    let b = y + 1.773 * cb;
    let g = (y - 0.299 * r - 0.114 * b) / 0.587;
    (r, g, b)
}

// ------------------------------------------------------------------ light and colour

/// Three 256-entry curves for auto levels, exposure, contrast and warmth.
fn tone_luts(img: &RgbImage, s: &Settings) -> [[u8; 256]; 3] {
    let (mut black, mut white, mut gamma) = (0.0f32, 1.0f32, 1.0f32);
    if s.auto_tone {
        let mut hist = [0u64; 256];
        let step = ((img.width() as u64 * img.height() as u64) / 400_000).max(1) as usize;
        for p in img.pixels().step_by(step) {
            hist[((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as usize] += 1;
        }
        let n: u64 = hist.iter().sum::<u64>().max(1);
        let pct = |q: f64| {
            let mut acc = 0u64;
            for (i, h) in hist.iter().enumerate() {
                acc += h;
                if acc as f64 >= q * n as f64 {
                    return i as f32 / 255.0;
                }
            }
            1.0
        };
        // Gentle: never crush more than a little, never stretch a dark stage into daylight.
        black = pct(0.004).min(0.08);
        white = pct(0.996).max(0.80);
        let mid = ((pct(0.5) - black) / (white - black).max(0.1)).clamp(0.05, 0.95);
        // Move the median toward 0.46, at most half the way.
        let want = 0.46f32;
        let g = (want.ln() / mid.ln()).clamp(0.6, 1.0);
        gamma = 1.0 + (g - 1.0) * 0.5;
    }
    let ev = 2f32.powf(s.exposure / 100.0 * 1.5);
    let k = s.contrast / 100.0;
    let warm = s.warmth / 100.0;
    let mut out = [[0u8; 256]; 3];
    for v in 0..256 {
        let mut x = v as f32 / 255.0;
        x = ((x - black) / (white - black)).clamp(0.0, 1.0).powf(gamma);
        // Exposure in (roughly) linear light.
        x = (x.powf(2.2) * ev).powf(1.0 / 2.2);
        // Highlights roll off instead of clipping hard.
        if x > 0.9 {
            x = 0.9 + 0.1 * (1.0 - (-(x - 0.9) * 10.0).exp());
        }
        x = x + k * 2.0 * x * (1.0 - x) * (2.0 * x - 1.0);
        x = x + s.shadows / 100.0 * 0.9 * x * (1.0 - x).powi(3);
        for c in 0..3 {
            let m = match c {
                0 => 1.0 + 0.10 * warm,
                1 => 1.0 + 0.02 * warm,
                _ => 1.0 - 0.12 * warm,
            };
            out[c][v] = to_u8(x * m);
        }
    }
    out
}

// ------------------------------------------------------------------ faces

/// Where things are on one face, in picture pixels.
struct FaceGeo {
    eyes: [(f32, f32); 2],
    nose: (f32, f32),
    mouth: [(f32, f32); 2],
    /// Distance between the eyes.
    ed: f32,
    /// Unit vector along the eyes (from the right eye to the left one) and the one "up" the face.
    ux: (f32, f32),
    uy: (f32, f32),
    face: RawFace,
    /// Exact outlines from the 478-point face mesh, when it found the face.
    mesh: Option<MeshGeo>,
    /// Which pixels are face skin, body skin, hair, clothes around this face.
    parse: Option<std::sync::Arc<Parse>>,
    /// The close look at the eyes, for glasses (`FaceExtra::glasses`).
    glasses: Option<std::sync::Arc<Parse>>,
    /// Its place among the faces given to the render (for its own settings).
    fi: usize,
}

/// What a face knows beyond the detector: its mesh and the skin / hair / clothes map around it.
#[derive(Clone, Default)]
pub struct FaceExtra {
    /// The 478 mesh points (empty when the mesh found no face).
    pub mesh: Vec<(f32, f32)>,
    pub parse: Option<std::sync::Arc<Parse>>,
    /// The clothes over the whole body (`FaceParser::parse_body`), for «Là phẳng quần áo»;
    /// only made when that slider is used.
    pub clothes: Option<std::sync::Arc<Parse>>,
    /// A close look at the eyes (`FaceParser::parse_eyes`), where a glasses frame shows clearly,
    /// for «Khử lóa kính»; only made when that slider is used.
    pub glasses: Option<std::sync::Arc<Parse>>,
}

impl FaceExtra {
    /// The same on the picture scaled by `f`.
    pub fn scaled(&self, f: f32) -> FaceExtra {
        let sc = |p: &Option<std::sync::Arc<Parse>>| p.as_ref().map(|p| std::sync::Arc::new(p.scaled(f)));
        FaceExtra { mesh: self.mesh.iter().map(|(x, y)| (x * f, y * f)).collect(), parse: sc(&self.parse), clothes: sc(&self.clothes), glasses: sc(&self.glasses) }
    }
}

/// Classes of the MediaPipe multiclass selfie segmenter.
pub const P_BG: usize = 0;
pub const P_HAIR: usize = 1;
pub const P_BODY: usize = 2;
pub const P_FACE: usize = 3;
pub const P_CLOTHES: usize = 4;
pub const P_SIDE: usize = 256;
/// MediaPipe multiclass selfie segmenter (Apache-2.0), converted to ONNX.
pub const PARSE_MODEL: &str = "selfie_multiclass_256x256.onnx";

/// Class probabilities on a square grid laid over the picture around one face.
#[derive(Clone)]
pub struct Parse {
    x0: f32,
    y0: f32,
    /// Picture pixels per grid cell.
    k: f32,
    p: Vec<[f32; 6]>,
}

impl Parse {
    /// A map from its grid: `P_SIDE`² cells of class probabilities, `k` picture pixels each,
    /// the first at (`x0`, `y0`).
    pub fn new(x0: f32, y0: f32, k: f32, p: Vec<[f32; 6]>) -> Option<Parse> {
        (p.len() == P_SIDE * P_SIDE && k > 0.0).then_some(Parse { x0, y0, k, p })
    }

    /// The square it covers, in picture pixels: [x0, y0, x1, y1].
    pub fn bounds(&self) -> [f32; 4] {
        [self.x0, self.y0, self.x0 + self.k * P_SIDE as f32, self.y0 + self.k * P_SIDE as f32]
    }

    /// The same map on the picture scaled by `f`.
    pub fn scaled(&self, f: f32) -> Parse {
        Parse { x0: self.x0 * f, y0: self.y0 * f, k: self.k * f, p: self.p.clone() }
    }

    /// Class probabilities at a picture point; None outside the grid.
    pub fn at(&self, pt: (f32, f32)) -> Option<[f32; 6]> {
        let gx = (pt.0 - self.x0) / self.k - 0.5;
        let gy = (pt.1 - self.y0) / self.k - 0.5;
        let n = P_SIDE as f32;
        if gx < -0.5 || gy < -0.5 || gx > n - 0.5 || gy > n - 0.5 {
            return None;
        }
        let (gx, gy) = (gx.clamp(0.0, n - 1.0), gy.clamp(0.0, n - 1.0));
        let (fx, fy) = (gx.floor(), gy.floor());
        let (ax, ay) = (gx - fx, gy - fy);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(P_SIDE - 1), (y0 + 1).min(P_SIDE - 1));
        let mut o = [0f32; 6];
        for c in 0..6 {
            let v = |x: usize, y: usize| self.p[y * P_SIDE + x][c];
            o[c] = (v(x0, y0) * (1.0 - ax) + v(x1, y0) * ax) * (1.0 - ay) + (v(x0, y1) * (1.0 - ax) + v(x1, y1) * ax) * ay;
        }
        Some(o)
    }
}

/// How much each pixel is skin (face or body), from the face parses; 0 where none reaches.
pub struct SkinCover<'a> {
    parts: Vec<(&'a Parse, [f32; 4])>,
}

impl<'a> SkinCover<'a> {
    pub fn new(parses: impl Iterator<Item = &'a Parse>) -> Option<Self> {
        let parts: Vec<_> = parses.map(|p| (p, [p.x0, p.y0, p.x0 + p.k * P_SIDE as f32, p.y0 + p.k * P_SIDE as f32])).collect();
        (!parts.is_empty()).then_some(SkinCover { parts })
    }

    pub fn at(&self, x: u32, y: u32) -> f32 {
        let pt = (x as f32 + 0.5, y as f32 + 0.5);
        let mut best = 0f32;
        for (p, b) in &self.parts {
            if pt.0 < b[0] || pt.1 < b[1] || pt.0 >= b[2] || pt.1 >= b[3] {
                continue;
            }
            if let Some(c) = p.at(pt) {
                best = best.max((c[P_FACE] + c[P_BODY]).min(1.0));
            }
        }
        best
    }
}

/// Skin over a whole picture (255 = skin), from the parser run on its biggest faces.
#[cfg(feature = "faces")]
pub fn skin_map(img: &RgbImage, faces: &[RawFace], parser: &FaceParser) -> Option<GrayImage> {
    let mut big: Vec<&RawFace> = faces.iter().collect();
    big.sort_by(|a, b| b.w.partial_cmp(&a.w).unwrap_or(std::cmp::Ordering::Equal));
    let parses: Vec<Parse> = big.iter().take(6).filter_map(|f| parser.parse(img, f)).collect();
    let cover = SkinCover::new(parses.iter())?;
    Some(GrayImage::from_fn(img.width(), img.height(), |x, y| image::Luma([(cover.at(x, y) * 255.0).round() as u8])))
}

/// MI-GAN (Picsart AI Research, MIT licence), the 512 Places2 model converted to ONNX: fills
/// holes with matching texture. Results are remembered (same picture and hole → same fill), so
/// moving other sliders does not run it again.
pub const INPAINT_MODEL: &str = "migan_512_places2.onnx";

#[cfg(feature = "faces")]
pub struct MiGan {
    model: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>,
    memo: std::sync::Mutex<Vec<(u64, RgbImage)>>,
}

#[cfg(feature = "faces")]
impl MiGan {
    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        use tract_onnx::prelude::*;
        let s = INPAINT_SIDE as usize;
        let model = tract_onnx::onnx().model_for_path(path)?.with_input_fact(0, f32::fact([1, 4, s, s]).into())?.into_optimized()?.into_runnable()?;
        Ok(Self { model, memo: std::sync::Mutex::new(vec![]) })
    }
}

#[cfg(feature = "faces")]
impl Inpainter for MiGan {
    fn fill(&self, rgb: &RgbImage, hole: &GrayImage) -> Option<RgbImage> {
        use tract_onnx::prelude::*;
        let s = INPAINT_SIDE as usize;
        if rgb.width() as usize != s || rgb.height() as usize != s || hole.dimensions() != rgb.dimensions() {
            return None;
        }
        // FNV-1a over both inputs.
        let mut key: u64 = 0xcbf29ce484222325;
        for b in rgb.as_raw().iter().chain(hole.as_raw().iter()) {
            key ^= *b as u64;
            key = key.wrapping_mul(0x100000001b3);
        }
        if let Some((_, img)) = self.memo.lock().ok()?.iter().find(|(k, _)| *k == key) {
            return Some(img.clone());
        }
        // Channel 0: 0.5 − hole; then the picture in −1..1 with the hole blanked.
        let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, 4, s, s), |(_, c, y, x)| {
            let m = if hole.get_pixel(x as u32, y as u32)[0] > 120 { 1.0 } else { 0.0 };
            if c == 0 {
                0.5 - m
            } else {
                (rgb.get_pixel(x as u32, y as u32)[c - 1] as f32 / 127.5 - 1.0) * (1.0 - m)
            }
        })
        .into();
        let out = self.model.run(tvec!(input.into())).ok()?;
        let v = out[0].to_plain_array_view::<f32>().ok()?;
        let img = RgbImage::from_fn(s as u32, s as u32, |x, y| {
            let px = |c: usize| (v[[0, c, y as usize, x as usize]] * 127.5 + 127.5).round().clamp(0.0, 255.0) as u8;
            image::Rgb([px(0), px(1), px(2)])
        });
        if let Ok(mut m) = self.memo.lock() {
            if m.len() >= 24 {
                m.remove(0);
            }
            m.push((key, img.clone()));
        }
        Some(img)
    }
}

/// The skin retouch models of ModelScope's damo/cv_unet_skin-retouching (Alibaba DAMO, Apache-2.0),
/// converted by scripts/skin-models: a light-and-shade layer for a whole face, and a blemish finder.
pub const SKIN_GEN_MODEL: &str = "skin_gen.onnx";
pub const SKIN_DET_MODEL: &str = "skin_det.onnx";
const GEN_SIDE: usize = 512;
const DET_SIDE: usize = 768;

/// MI-GAN and the skin models, each when it could be loaded. Results are remembered by their
/// input, so moving a slider does not run a model again.
#[cfg(feature = "faces")]
pub struct FaceAi {
    fill: Option<MiGan>,
    gen: Option<std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>>,
    det: Option<std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>>,
    memo: std::sync::Mutex<Vec<(u64, std::sync::Arc<Vec<f32>>)>>,
}

#[cfg(feature = "faces")]
impl FaceAi {
    /// The models found in `dir`; None when none of them loads.
    pub fn load(dir: &std::path::Path) -> Option<Self> {
        use tract_onnx::prelude::*;
        let net = |name: &str, side: usize| -> Option<std::sync::Arc<TypedRunnableModel>> {
            tract_onnx::onnx().model_for_path(dir.join(name)).ok()?.with_input_fact(0, f32::fact([1, 3, side, side]).into()).ok()?.into_optimized().ok()?.into_runnable().ok()
        };
        let ai = FaceAi { fill: MiGan::load(&dir.join(INPAINT_MODEL)).ok(), gen: net(SKIN_GEN_MODEL, GEN_SIDE), det: net(SKIN_DET_MODEL, DET_SIDE), memo: std::sync::Mutex::new(vec![]) };
        (ai.fill.is_some() || ai.gen.is_some() || ai.det.is_some()).then_some(ai)
    }

    pub fn has_skin_model(&self) -> bool {
        self.gen.is_some()
    }

    /// One run of `net` on `crop` (in −1..1), all CPU cores on it; the output as plain floats.
    fn run(&self, net: &std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>, tag: u64, crop: &RgbImage) -> Option<std::sync::Arc<Vec<f32>>> {
        use tract_onnx::prelude::*;
        let (w, h) = (crop.width() as usize, crop.height() as usize);
        let mut key: u64 = 0xcbf29ce484222325 ^ tag;
        for b in crop.as_raw() {
            key ^= *b as u64;
            key = key.wrapping_mul(0x100000001b3);
        }
        if let Some((_, v)) = self.memo.lock().ok()?.iter().find(|(k, _)| *k == key) {
            return Some(v.clone());
        }
        let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, 3, h, w), |(_, c, y, x)| crop.get_pixel(x as u32, y as u32)[c] as f32 / 127.5 - 1.0).into();
        let out = tract_linalg::multithread::multithread_tract_scope(tract_linalg::multithread::Executor::RayonGlobal, || net.run(tvec!(input.into()))).ok()?;
        let v = std::sync::Arc::new(out[0].to_plain_array_view::<f32>().ok()?.iter().copied().collect::<Vec<f32>>());
        if let Ok(mut m) = self.memo.lock() {
            // Each is 3 MB at most: a few photos' worth of faces.
            if m.len() >= 16 {
                m.remove(0);
            }
            m.push((key, v.clone()));
        }
        Some(v)
    }
}

#[cfg(feature = "faces")]
impl Inpainter for FaceAi {
    fn fill(&self, rgb: &RgbImage, hole: &GrayImage) -> Option<RgbImage> {
        self.fill.as_ref()?.fill(rgb, hole)
    }

    fn skin_layer(&self, crop: &RgbImage) -> Option<std::sync::Arc<Vec<f32>>> {
        if crop.width() as usize != GEN_SIDE || crop.height() as usize != GEN_SIDE {
            return None;
        }
        let v = self.run(self.gen.as_ref()?, 1, crop)?;
        (v.len() == 3 * GEN_SIDE * GEN_SIDE).then_some(v)
    }

    fn spots(&self, crop: &RgbImage) -> Option<std::sync::Arc<Vec<f32>>> {
        if crop.width() as usize != DET_SIDE || crop.height() as usize != DET_SIDE {
            return None;
        }
        let v = self.run(self.det.as_ref()?, 2, crop)?;
        (v.len() == DET_SIDE * DET_SIDE).then(|| std::sync::Arc::new(v.iter().map(|l| 1.0 / (1.0 + (-l).exp())).collect()))
    }
}

#[cfg(feature = "faces")]
pub struct FaceParser {
    model: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>,
}

#[cfg(feature = "faces")]
impl FaceParser {
    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        use tract_onnx::prelude::*;
        let model = tract_onnx::onnx().model_for_path(path)?.with_input_fact(0, f32::fact([1, P_SIDE, P_SIDE, 3]).into())?.into_optimized()?.into_runnable()?;
        Ok(Self { model })
    }

    /// Skin, hair and clothes around `f`: a square five faces wide, from above the hair down to
    /// the chest and hands.
    pub fn parse(&self, img: &RgbImage, f: &RawFace) -> Option<Parse> {
        self.parse_square(img, f, 5.0, 0.3)
    }

    /// The clothes of the person under `f`: a square nine faces wide, from above the head down
    /// to the knees of someone standing (coarser than `parse`, the whole outfit).
    pub fn parse_body(&self, img: &RgbImage, f: &RawFace) -> Option<Parse> {
        self.parse_square(img, f, 9.0, 0.2)
    }

    /// The eyes and brows close up, from the 478-point `mesh`: a square 2.6 eye distances wide
    /// around the eyes (a bit below them, for big lenses). At that size a glasses frame comes out
    /// as its own class (5, accessories) along its whole rim, where the face-wide `parse` only
    /// sees bits of it. None without the mesh or on a face too small for glasses to matter.
    pub fn parse_eyes(&self, img: &RgbImage, mesh: &[(f32, f32)]) -> Option<Parse> {
        if mesh.len() < 478 {
            return None;
        }
        let (r, l) = (mesh[468], mesh[473]);
        let ed = ((l.0 - r.0).powi(2) + (l.1 - r.1).powi(2)).sqrt();
        if ed < 16.0 {
            return None;
        }
        // Down the face: across the eye line, toward the mouth.
        let (ux, uy) = ((l.0 - r.0) / ed, (l.1 - r.1) / ed);
        let mut down = (-uy, ux);
        let mid = ((r.0 + l.0) / 2.0, (r.1 + l.1) / 2.0);
        if (mesh[13].0 - mid.0) * down.0 + (mesh[13].1 - mid.1) * down.1 < 0.0 {
            down = (uy, -ux);
        }
        let side = 2.6 * ed;
        let c = (mid.0 + down.0 * 0.15 * ed, mid.1 + down.1 * 0.15 * ed);
        self.parse_box(img, c.0 - side / 2.0, c.1 - side / 2.0, side)
    }

    /// A square `mul` faces wide, its top `up` of the side above the face's centre.
    fn parse_square(&self, img: &RgbImage, f: &RawFace, mul: f32, up: f32) -> Option<Parse> {
        let s = f.w.max(f.h);
        if s < 24.0 {
            return None;
        }
        let side = s * mul;
        self.parse_box(img, f.x + f.w / 2.0 - side / 2.0, f.y + f.h / 2.0 - side * up, side)
    }

    /// The square of `side` picture pixels from (`x0`, `y0`), read at the model's 256².
    fn parse_box(&self, img: &RgbImage, x0: f32, y0: f32, side: f32) -> Option<Parse> {
        use tract_onnx::prelude::*;
        let k = side / P_SIDE as f32;
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        // Average the picture over each cell (area sampling), black outside it.
        let step = (k / 2.0).max(1.0).ceil() as usize;
        let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, P_SIDE, P_SIDE, 3), |(_, r, c, ch)| {
            let mut sum = 0.0;
            let mut n = 0.0;
            for j in 0..step {
                for i in 0..step {
                    let sx = x0 + (c as f32 + (i as f32 + 0.5) / step as f32) * k;
                    let sy = y0 + (r as f32 + (j as f32 + 0.5) / step as f32) * k;
                    if sx >= 0.0 && sy >= 0.0 && sx < iw && sy < ih {
                        sum += img.get_pixel(sx as u32, sy as u32)[ch] as f32;
                    }
                    n += 1.0;
                }
            }
            sum / n / 127.5 - 1.0
        })
        .into();
        let out = self.model.run(tvec!(input.into())).ok()?;
        let v: Vec<f32> = out[0].to_plain_array_view::<f32>().ok()?.iter().copied().collect();
        if v.len() != P_SIDE * P_SIDE * 6 {
            return None;
        }
        let p = v
            .chunks(6)
            .map(|c| {
                let m = c.iter().cloned().fold(f32::MIN, f32::max);
                let e: Vec<f32> = c.iter().map(|x| (x - m).exp()).collect();
                let sum: f32 = e.iter().sum();
                let mut o = [0f32; 6];
                for i in 0..6 {
                    o[i] = e[i] / sum;
                }
                o
            })
            .collect();
        Some(Parse { x0, y0, k, p })
    }
}

/// A closed outline in picture pixels.
struct Poly {
    pts: Vec<(f32, f32)>,
    bb: [f32; 4],
}

impl Poly {
    fn of(m: &[(f32, f32)], idx: &[usize]) -> Self {
        Poly::from_pts(idx.iter().map(|&i| m[i]).collect())
    }

    fn from_pts(pts: Vec<(f32, f32)>) -> Self {
        let mut bb = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for p in &pts {
            bb = [bb[0].min(p.0), bb[1].min(p.1), bb[2].max(p.0), bb[3].max(p.1)];
        }
        Poly { pts, bb }
    }

    /// Signed distance from the outline: negative inside.
    fn sd(&self, p: (f32, f32)) -> f32 {
        let n = self.pts.len();
        let mut d2 = f32::MAX;
        let mut inside = false;
        for i in 0..n {
            let a = self.pts[i];
            let b = self.pts[(i + 1) % n];
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let (wx, wy) = (p.0 - a.0, p.1 - a.1);
            let l = ex * ex + ey * ey;
            let t = if l > 0.0 { ((wx * ex + wy * ey) / l).clamp(0.0, 1.0) } else { 0.0 };
            let (dx, dy) = (wx - ex * t, wy - ey * t);
            d2 = d2.min(dx * dx + dy * dy);
            if (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * ex {
                inside = !inside;
            }
        }
        if inside { -d2.sqrt() } else { d2.sqrt() }
    }

    /// 1 inside (grown by `grow` px), fading to 0 over `feather` px either side of the edge.
    fn mask(&self, p: (f32, f32), grow: f32, feather: f32) -> f32 {
        let m = grow + feather;
        if p.0 < self.bb[0] - m || p.0 > self.bb[2] + m || p.1 < self.bb[1] - m || p.1 > self.bb[3] + m {
            return 0.0;
        }
        1.0 - smoothstep(grow - feather, grow + feather, self.sd(p))
    }

    fn area(&self) -> f32 {
        let n = self.pts.len();
        (0..n).map(|i| { let (a, b) = (self.pts[i], self.pts[(i + 1) % n]); a.0 * b.1 - b.0 * a.1 }).sum::<f32>().abs() / 2.0
    }
}

// MediaPipe face mesh outlines.
const OVAL: [usize; 36] = [10, 338, 297, 332, 284, 251, 389, 356, 454, 323, 361, 288, 397, 365, 379, 378, 400, 377, 152, 148, 176, 149, 150, 136, 172, 58, 132, 93, 234, 127, 162, 21, 54, 103, 67, 109];
const EYE_R: [usize; 16] = [33, 7, 163, 144, 145, 153, 154, 155, 133, 173, 157, 158, 159, 160, 161, 246];
const EYE_L: [usize; 16] = [263, 249, 390, 373, 374, 380, 381, 382, 362, 398, 384, 385, 386, 387, 388, 466];
const BROW_R: [usize; 10] = [46, 53, 52, 65, 55, 107, 66, 105, 63, 70];
const BROW_L: [usize; 10] = [276, 283, 282, 295, 285, 336, 296, 334, 293, 300];
const LIPS_OUT: [usize; 20] = [61, 146, 91, 181, 84, 17, 314, 405, 321, 375, 291, 409, 270, 269, 267, 0, 37, 39, 40, 185];
const LIPS_IN: [usize; 20] = [78, 95, 88, 178, 87, 14, 317, 402, 318, 324, 308, 415, 310, 311, 312, 13, 82, 81, 80, 191];

struct MeshGeo {
    oval: Poly,
    /// Subject's right eye first, as `FaceGeo::eyes`.
    eyes: [Poly; 2],
    brows: [Poly; 2],
    lips_out: Poly,
    lips_in: Poly,
    /// Iris centre and radius.
    iris: [((f32, f32), f32); 2],
    /// The wings of the nose (subject's right, left), its tip and the point under it.
    alae: [(f32, f32); 2],
    nose_tip: (f32, f32),
    subnasale: (f32, f32),
    /// The apples of the cheeks (subject's right, left), where blush goes: the middle of the
    /// cheek below the eye, between the nose and the cheekbone.
    cheeks: [(f32, f32); 2],
    /// The inner corners of the eyes (by the nose), where the pink caruncle is.
    inner: [(f32, f32); 2],
    /// The top of the nose between the eyes, where a glasses frame's bridge sits.
    bridge: (f32, f32),
}

impl MeshGeo {
    fn new(m: &[(f32, f32)]) -> Option<Self> {
        if m.len() < 478 {
            return None;
        }
        let d = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        let iris = |c: usize| (m[c], (1..5).map(|k| d(m[c], m[c + k])).sum::<f32>() / 4.0);
        let avg = |ix: &[usize]| {
            let n = ix.len() as f32;
            (ix.iter().map(|&i| m[i].0).sum::<f32>() / n, ix.iter().map(|&i| m[i].1).sum::<f32>() / n)
        };
        Some(MeshGeo {
            oval: Poly::of(m, &OVAL),
            eyes: [Poly::of(m, &EYE_R), Poly::of(m, &EYE_L)],
            brows: [Poly::of(m, &BROW_R), Poly::of(m, &BROW_L)],
            lips_out: Poly::of(m, &LIPS_OUT),
            lips_in: Poly::of(m, &LIPS_IN),
            iris: [iris(468), iris(473)],
            alae: [m[64], m[294]],
            nose_tip: m[1],
            subnasale: m[2],
            cheeks: [avg(&[50, 101, 118]), avg(&[280, 330, 347])],
            inner: [m[133], m[362]],
            bridge: m[168],
        })
    }
}

impl FaceGeo {
    /// Use the mesh when it agrees with the detector (its eyes near the detector's eyes).
    fn with_mesh(mut self, m: &[(f32, f32)]) -> Self {
        if let Some(g) = MeshGeo::new(m) {
            let ok = g.iris.iter().zip(&self.eyes).all(|((c, _), e)| ((c.0 - e.0).powi(2) + (c.1 - e.1).powi(2)).sqrt() < 0.3 * self.ed);
            if ok {
                self.mesh = Some(g);
            }
        }
        self
    }

    fn new(f: &RawFace) -> Option<Self> {
        let [re, le, nose, rm, lm] = f.lm;
        let dx = le.0 - re.0;
        let dy = le.1 - re.1;
        let ed = (dx * dx + dy * dy).sqrt();
        if ed < 6.0 {
            return None;
        }
        let ux = (dx / ed, dy / ed);
        // Up the face: perpendicular, pointing away from the mouth.
        let mut uy = (ux.1, -ux.0);
        let mid = ((re.0 + le.0) / 2.0, (re.1 + le.1) / 2.0);
        let mm = ((rm.0 + lm.0) / 2.0, (rm.1 + lm.1) / 2.0);
        if (mm.0 - mid.0) * uy.0 + (mm.1 - mid.1) * uy.1 > 0.0 {
            uy = (-uy.0, -uy.1);
        }
        Some(FaceGeo { eyes: [re, le], nose, mouth: [rm, lm], ed, ux, uy, face: *f, mesh: None, parse: None, glasses: None, fi: 0 })
    }

    fn eye_mid(&self) -> (f32, f32) {
        ((self.eyes[0].0 + self.eyes[1].0) / 2.0, (self.eyes[0].1 + self.eyes[1].1) / 2.0)
    }

    fn mouth_mid(&self) -> (f32, f32) {
        ((self.mouth[0].0 + self.mouth[1].0) / 2.0, (self.mouth[0].1 + self.mouth[1].1) / 2.0)
    }

    /// Point `a` along the eye line and `b` up the face from `o`, in eye distances.
    fn at(&self, o: (f32, f32), a: f32, b: f32) -> (f32, f32) {
        (o.0 + (self.ux.0 * a + self.uy.0 * b) * self.ed, o.1 + (self.ux.1 * a + self.uy.1 * b) * self.ed)
    }

    /// Squared "ellipse distance" of p from an ellipse centred on c with half-axes (along the
    /// eyes, up the face) in eye distances: ≤ 1 inside.
    fn ell(&self, p: (f32, f32), c: (f32, f32), ax: f32, ay: f32) -> f32 {
        let (dx, dy) = (p.0 - c.0, p.1 - c.1);
        let u = (dx * self.ux.0 + dy * self.ux.1) / (ax * self.ed);
        let v = (dx * self.uy.0 + dy * self.uy.1) / (ay * self.ed);
        u * u + v * v
    }

    /// The part of the picture to work on (face, forehead, neck), clipped.
    fn region(&self, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
        let f = &self.face;
        let s = f.w.max(f.h).max(self.ed * 2.2);
        let cx = f.x + f.w / 2.0;
        let cy = f.y + f.h / 2.0;
        let x0 = (cx - s * 0.95).max(0.0) as u32;
        let y0 = (cy - s * 1.0).max(0.0) as u32;
        let x1 = ((cx + s * 0.95) as u32).min(w);
        let y1 = ((cy + s * 1.45) as u32).min(h);
        (x1 > x0 + 8 && y1 > y0 + 8).then_some((x0, y0, x1 - x0, y1 - y0))
    }

    /// Wider and down to the body: where skin colour work (lighter, even) also goes.
    fn body_region(&self, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
        let f = &self.face;
        let s = f.w.max(f.h).max(self.ed * 2.2);
        let cx = f.x + f.w / 2.0;
        let cy = f.y + f.h / 2.0;
        let x0 = (cx - s * 2.2).max(0.0) as u32;
        let y0 = (cy - s * 1.0).max(0.0) as u32;
        let x1 = ((cx + s * 2.2) as u32).min(w);
        let y1 = ((cy + s * 4.5) as u32).min(h);
        (x1 > x0 + 8 && y1 > y0 + 8).then_some((x0, y0, x1 - x0, y1 - y0))
    }
}

/// Skin colour of one face: mean and inverse covariance of (Cb, Cr), and the brightness spread.
struct SkinTone {
    /// Mean (Cb, Cr) relative to brightness, so skin in shadow still matches.
    mean: (f32, f32),
    /// Mean absolute (Cb, Cr).
    abs: (f32, f32),
    inv: [f32; 3],
    y_mean: f32,
    y_sd: f32,
}

fn skin_tone(img: &RgbImage, g: &FaceGeo) -> Option<SkinTone> {
    let em = g.eye_mid();
    let n = g.nose;
    // Cheeks (below each eye, outside the nose), forehead, nose bridge.
    let spots = [
        g.at(g.eyes[0], -0.08, -0.45),
        g.at(g.eyes[1], 0.08, -0.45),
        g.at(em, 0.0, 0.42),
        ((em.0 + n.0) / 2.0, (em.1 + n.1) / 2.0),
    ];
    let r = (g.ed * 0.09).max(1.5);
    let mut v: Vec<(f32, f32, f32)> = vec![];
    for (cx, cy) in spots {
        let (x0, x1) = ((cx - r).floor() as i64, (cx + r).ceil() as i64);
        let (y0, y1) = ((cy - r).floor() as i64, (cy + r).ceil() as i64);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if x < 0 || y < 0 || x >= img.width() as i64 || y >= img.height() as i64 {
                    continue;
                }
                let p = img.get_pixel(x as u32, y as u32);
                let (yy, cb, cr) = ycc(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
                v.push((yy, cb, cr));
            }
        }
    }
    if v.len() < 12 {
        return None;
    }
    // Leave out the darkest / brightest fifth (shadow under the eye, glare on the forehead).
    v.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let cut = v.len() / 5;
    let v = &v[cut..v.len() - cut];
    let n = v.len() as f32;
    let abs = (v.iter().map(|p| p.1).sum::<f32>() / n, v.iter().map(|p| p.2).sum::<f32>() / n);
    let v: Vec<(f32, f32, f32)> = v.iter().map(|p| { let (a, b) = nchroma(p.0, p.1, p.2); (p.0, a, b) }).collect();
    let v = &v[..];
    let (mut my, mut mb, mut mr) = (0.0, 0.0, 0.0);
    for p in v {
        my += p.0;
        mb += p.1;
        mr += p.2;
    }
    my /= n;
    mb /= n;
    mr /= n;
    let (mut sbb, mut srr, mut sbr, mut syy) = (0.0, 0.0, 0.0, 0.0);
    for p in v {
        sbb += (p.1 - mb) * (p.1 - mb);
        srr += (p.2 - mr) * (p.2 - mr);
        sbr += (p.1 - mb) * (p.2 - mr);
        syy += (p.0 - my) * (p.0 - my);
    }
    // A floor on the spread: lighting changes across a face more than four spots show.
    let floor = 0.025f32 * 0.025;
    let (bb, rr, br) = (sbb / n + floor, srr / n + floor, sbr / n);
    let det = bb * rr - br * br;
    if det <= 0.0 {
        return None;
    }
    Some(SkinTone { mean: (mb, mr), abs, inv: [rr / det, -br / det, bb / det], y_mean: my, y_sd: (syy / n).sqrt().max(0.04) })
}

/// Skin weight (0–1) for every pixel of a region, and where the wrinkle zones are.
struct Zones {
    skin: Plane,
    /// Skin anywhere near (face, neck, shoulders, arms), soft: for colour work only.
    tone: Plane,
    forehead: Plane,
    under_eye: Plane,
    mouth: Plane,
    neck: Plane,
    /// The fold under the chin.
    chin: Plane,
    /// Where light goes (forehead, nose bridge, chin, cheekbones) and shade (jaw sides): + / −.
    contour: Plane,
}

fn skin_mask(img: &RgbImage, g: &FaceGeo, t: &SkinTone, (x0, y0, w, h): (u32, u32, u32, u32), person: Option<&Plane>) -> Zones {
    let t_hue = t.abs.1.atan2(t.abs.0);
    let t_sat = (t.mean.0 * t.mean.0 + t.mean.1 * t.mean.1).sqrt();
    let f = &g.face;
    let fc = (f.x + f.w / 2.0, f.y + f.h * 0.52);
    let neck = g.at(g.mouth_mid(), 0.0, -0.95);
    let em = g.eye_mid();
    let mm = g.mouth_mid();
    let mw = {
        let (a, b) = (g.mouth[0], g.mouth[1]);
        (((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() / g.ed).max(0.5)
    };
    // Face half-axes in eye distances, from the detector box.
    let fa = (f.w / g.ed * 0.55).clamp(0.9, 1.6);
    let fb = (f.h / g.ed * 0.62).clamp(1.1, 2.1);
    let forehead = g.at(em, 0.0, 0.62);
    let n = (w * h) as usize;
    let mut z = Zones {
        skin: Plane::new(w as usize, h as usize, 0.0),
        tone: Plane::new(w as usize, h as usize, 0.0),
        forehead: Plane::new(w as usize, h as usize, 0.0),
        under_eye: Plane::new(w as usize, h as usize, 0.0),
        mouth: Plane::new(w as usize, h as usize, 0.0),
        neck: Plane::new(w as usize, h as usize, 0.0),
        chin: Plane::new(w as usize, h as usize, 0.0),
        contour: Plane::new(w as usize, h as usize, 0.0),
    };
    let _ = n;
    for y in 0..h {
        for x in 0..w {
            let pt = ((x0 + x) as f32 + 0.5, (y0 + y) as f32 + 0.5);
            // Where: the face oval (fading out past it) and the neck under the chin.
            let face = match &g.mesh {
                // The mesh outline stops at the hairline and jaw: grow it a little and fade.
                Some(m) => m.oval.mask(pt, 0.03 * g.ed, 0.12 * g.ed),
                None => 1.0 - smoothstep(0.85, 1.35, g.ell(pt, fc, fa, fb)),
            };
            let nk = 0.9 * (1.0 - smoothstep(0.6, 1.15, g.ell(pt, neck, fa * 0.9, 1.0)));
            let place = face.max(nk);
            let i = (y * w + x) as usize;
            // Fade the body area out toward the region's edges.
            let ex = (x.min(w - 1 - x) as f32 / (w as f32 * 0.12)).min(1.0);
            let ey = ((h - 1 - y) as f32 / (h as f32 * 0.12)).min(1.0);
            // With the person cut out, all of their skin; without, the face, neck and just around.
            let body_place = match person {
                Some(pm) => pm.d[(y0 + y) as usize * pm.w + (x0 + x) as usize],
                None => (1.0 - smoothstep(1.0, 2.2, g.ell(((x0 + x) as f32 + 0.5, (y0 + y) as f32 + 0.5), neck, fa * 1.6, 1.8))).max(place),
            }
            .min(ex.min(ey).max(place));
            let px = img.get_pixel(x0 + x, y0 + y);
            let (yy, cb, cr) = ycc(px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
            let (ncb, ncr) = nchroma(yy, cb, cr);
            let (db, dr) = (ncb - t.mean.0, ncr - t.mean.1);
            let d2 = db * db * t.inv[0] + 2.0 * db * dr * t.inv[1] + dr * dr * t.inv[2];
            let colour = 1.0 - smoothstep(5.0, 14.0, d2);
            // Hair, brows, nostrils are much darker than the skin around them.
            let light = smoothstep(t.y_mean - 4.0 * t.y_sd - 0.14, t.y_mean - 2.0 * t.y_sd - 0.05, yy);
            // Skin in shadow still counts for colour; hair and dark clothes do not.
            let light_soft = smoothstep(t.y_mean * 0.35, t.y_mean * 0.55, yy);
            // Never the eyes, brows, lips.
            let mut keep = 1.0f32;
            if let Some(m) = &g.mesh {
                for k in 0..2 {
                    keep = keep.min(1.0 - m.eyes[k].mask(pt, 0.07 * g.ed, 0.05 * g.ed));
                    keep = keep.min(1.0 - m.brows[k].mask(pt, 0.04 * g.ed, 0.04 * g.ed));
                }
                keep = keep.min(1.0 - m.lips_out.mask(pt, 0.03 * g.ed, 0.04 * g.ed));
            } else {
                for (k, e) in g.eyes.iter().enumerate() {
                    keep = keep.min(smoothstep(0.7, 1.4, g.ell(pt, *e, 0.30, 0.17)));
                    let brow = g.at(*e, if k == 0 { -0.04 } else { 0.04 }, 0.30);
                    keep = keep.min(smoothstep(0.6, 1.3, g.ell(pt, brow, 0.36, 0.11)));
                }
                keep = keep.min(smoothstep(0.65, 1.3, g.ell(pt, g.at(mm, 0.0, -0.02), mw * 0.58, 0.24)));
            }
            // Skin colour by hue (the same in light and shadow, with or without make-up).
            let sat = (ncb * ncb + ncr * ncr).sqrt();
            let dh = {
                let d = (cr.atan2(cb) - t_hue).abs();
                d.min(std::f32::consts::TAU - d)
            };
            let hue = (1.0 - smoothstep(0.28, 0.5, dh)) * smoothstep(t_sat * 0.25, t_sat * 0.45, sat) * (1.0 - smoothstep(t_sat * 2.2, t_sat * 3.0, sat));
            // The segmenter knows skin from hair, clothes and a skin-coloured wall; the colour
            // test only fills in where it has nothing to say. There, near white is never body
            // skin, however close to a pale face's colour: below the segmenter's square, a white
            // dress came out a band of pink.
            let q = g.parse.as_ref().and_then(|p| p.at(pt));
            let (tone_is, skin_is) = match q {
                Some(q) => {
                    let sk = smoothstep(0.3, 0.7, q[P_FACE] + q[P_BODY]);
                    (sk * light_soft.max(0.5), sk * (0.6 + 0.4 * colour) * light.max(0.6))
                }
                None => (hue.max(colour * smoothstep(t_sat * 0.12, t_sat * 0.25, sat)) * light_soft, colour * light),
            };
            z.tone.d[i] = body_place * tone_is * keep;
            let skin = place * skin_is * keep;
            z.skin.d[i] = skin;
            if skin <= 0.0 {
                continue;
            }
            z.forehead.d[i] = 1.0 - smoothstep(0.5, 1.2, g.ell(pt, forehead, 0.95, 0.36));
            let mut ue = 0f32;
            for (k, e) in g.eyes.iter().enumerate() {
                // Under the eye and the crow's feet beside it.
                ue = ue.max(1.0 - smoothstep(0.5, 1.2, g.ell(pt, g.at(*e, 0.0, -0.26), 0.36, 0.15)));
                ue = ue.max(1.0 - smoothstep(0.4, 1.2, g.ell(pt, g.at(*e, if k == 0 { -0.42 } else { 0.42 }, -0.02), 0.13, 0.2)));
            }
            z.under_eye.d[i] = ue;
            // Smile lines from the nose to the corners of the mouth.
            let mut ml = 0f32;
            for (k, c) in g.mouth.iter().enumerate() {
                let side = if k == 0 { -0.12 } else { 0.12 };
                let mid = ((c.0 + g.nose.0) / 2.0, (c.1 + g.nose.1) / 2.0);
                ml = ml.max(1.0 - smoothstep(0.5, 1.2, g.ell(pt, g.at(mid, side, 0.0), 0.2, 0.36)));
            }
            z.mouth.d[i] = ml;
            z.neck.d[i] = nk / 0.9 * (1.0 - face);
            z.chin.d[i] = 1.0 - smoothstep(0.4, 1.2, g.ell(pt, g.at(mm, 0.0, -1.3), 0.8, 0.32));
            let mut lit = 0f32;
            lit = lit.max(1.0 - smoothstep(0.3, 1.1, g.ell(pt, g.at(em, 0.0, 0.55), 0.38, 0.2)));
            lit = lit.max(1.0 - smoothstep(0.3, 1.1, g.ell(pt, ((em.0 + g.nose.0) / 2.0, (em.1 + g.nose.1) / 2.0), 0.1, 0.32)));
            lit = lit.max(1.0 - smoothstep(0.3, 1.1, g.ell(pt, g.at(mm, 0.0, -0.55), 0.22, 0.12)));
            for (k, e) in g.eyes.iter().enumerate() {
                let sd = if k == 0 { -1.0 } else { 1.0 };
                lit = lit.max(0.8 * (1.0 - smoothstep(0.3, 1.1, g.ell(pt, g.at(*e, sd * 0.15, -0.38), 0.26, 0.12))));
            }
            let mut shade = 0f32;
            for sd in [-1.0f32, 1.0] {
                shade = shade.max(1.0 - smoothstep(0.3, 1.1, g.ell(pt, g.at(mm, sd * 0.95, -0.3), 0.2, 0.5)));
            }
            z.contour.d[i] = lit - shade;
        }
    }
    let r = (g.ed * 0.04).round().max(1.0) as usize;
    z.skin = soft_blur(&z.skin, r);
    // A glasses frame, hair across the face, a chain: no skin, though the segmenter often calls
    // a clear frame skin. Out of the mask, so no step blurs, fills or recolours them.
    let guard = thin_lines(img, &z.skin, g.ed, (x0, y0, w, h));
    z.skin = z.skin.map2(&guard, |s, k| s * (1.0 - k));
    // Smooth and whole inside, following the picture's edges (no blotches).
    let guide = {
        let c = planes_of(img, x0, y0, w, h);
        c[0].map2(&c[1], |r, g| 0.299 * r + 0.587 * g).map2(&c[2], |a, b| a + 0.114 * b)
    };
    let t = guided(&guide, &soft_blur(&z.tone, (g.ed * 0.03).round().max(1.0) as usize), (g.ed * 0.15).round().max(2.0) as usize, 0.004);
    z.tone = Plane { w: t.w, h: t.h, d: t.d.iter().zip(&guard.d).map(|(b, k)| smoothstep(0.15, 0.7, *b) * (1.0 - k)).collect() };
    z
}

/// Thin lines over the skin that are not skin: off-colour (a clear or metal glasses frame, a
/// strand of hair), much brighter (the frame's shine) or much darker (a black frame) than the
/// skin around, long and thin. A wrinkle is a darker line of the skin's own colour: it stays.
/// 1 on the line, soft at its edge.
fn thin_lines(img: &RgbImage, skin: &Plane, ed: f32, (x0, y0, w, h): (u32, u32, u32, u32)) -> Plane {
    let (wu, hu) = (w as usize, h as usize);
    let n = wu * hu;
    let c = planes_of(img, x0, y0, w, h);
    let mut yp = Plane::new(wu, hu, 0.0);
    let mut ub = Plane::new(wu, hu, 0.0);
    let mut vr = Plane::new(wu, hu, 0.0);
    for i in 0..n {
        let (y, cb, cr) = ycc(c[0].d[i], c[1].d[i], c[2].d[i]);
        let (u, v) = nchroma(y, cb, cr);
        yp.d[i] = y;
        ub.d[i] = u;
        vr.d[i] = v;
    }
    let r = (ed * 0.15).round().max(3.0) as usize;
    let mb = soft_blur(skin, r);
    let (ry, ru, rv) = (masked_blur(&yp, skin, &mb, r), masked_blur(&ub, skin, &mb, r), masked_blur(&vr, skin, &mb, r));
    let cand: Vec<bool> = (0..n)
        .map(|i| {
            if skin.d[i] <= 0.15 {
                return false;
            }
            let dc = ((ub.d[i] - ru.d[i]).powi(2) + (vr.d[i] - rv.d[i]).powi(2)).sqrt();
            let dl = yp.d[i] - ry.d[i];
            dc > 0.07 || dl > 0.07 || dl < -0.2
        })
        .collect();
    let mut guard = Plane::new(wu, hu, 0.0);
    let mut seen = vec![false; n];
    let mut stack = vec![];
    let mut comp = vec![];
    for s in 0..n {
        if !cand[s] || seen[s] {
            continue;
        }
        comp.clear();
        stack.push(s);
        seen[s] = true;
        let (mut bx0, mut by0, mut bx1, mut by1) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % wu, i / wu);
            bx0 = bx0.min(x);
            by0 = by0.min(y);
            bx1 = bx1.max(x);
            by1 = by1.max(y);
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= wu as i64 || ny >= hu as i64 {
                    continue;
                }
                let j = ny as usize * wu + nx as usize;
                if cand[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        let long = (bx1 - bx0 + 1).max(by1 - by0 + 1) as f32;
        if long > 0.3 * ed && (comp.len() as f32) < 0.3 * long * long {
            for &i in &comp {
                guard.d[i] = 1.0;
            }
        }
    }
    if std::env::var("RT_DEBUG").is_ok() {
        let img = RgbImage::from_fn(w, h, |x, y| {
            let i = (y * w + x) as usize;
            image::Rgb([(guard.d[i] * 255.0) as u8, if cand[i] { 160 } else { 0 }, (skin.d[i] * 120.0) as u8])
        });
        let _ = img.save(std::env::temp_dir().join("rt_lines_debug.png"));
    }
    // A pixel more around the line, soft.
    let grown = box_blur(&guard, 1);
    let grown = Plane { w: wu, h: hu, d: grown.d.iter().map(|v| if *v > 0.0 { 1.0 } else { 0.0 }).collect() };
    soft_blur(&grown, 1)
}

/// Mean of `p` over the skin only, `r` wide.
fn masked_blur(p: &Plane, m: &Plane, mb: &Plane, r: usize) -> Plane {
    let pm = soft_blur(&p.map2(m, |a, b| a * b), r);
    Plane { w: p.w, h: p.h, d: pm.d.iter().zip(&mb.d).zip(&p.d).map(|((a, b), o)| if *b > 1e-3 { a / b } else { *o }).collect() }
}

/// Radius of the skin's fine texture (pores, grain) for a face `face_w` wide.
fn texture_radius(face_w: f32) -> usize {
    (face_w * 0.008).round().max(1.0) as usize
}

/// The skin's own grain around each pixel: how much its finest detail (pores, fine texture)
/// swings, over the skin `m` nearby.
fn grain(lum: &Plane, m: &Plane, face_w: f32) -> Plane {
    let low = box_blur(lum, texture_radius(face_w));
    let sq = lum.map2(&low, |a, b| (a - b) * (a - b));
    let r = (face_w * 0.06).round().max(3.0) as usize;
    let v = masked_blur(&sq, m, &soft_blur(m, r), r);
    Plane { w: v.w, h: v.h, d: v.d.iter().map(|x| x.max(0.0).sqrt()).collect() }
}

/// How many times the grain a mark must be darker than the skin around it to count as a
/// blemish: fewer on a strong slider.
fn grain_factor(bl: f32) -> f32 {
    3.2 - 1.2 * bl
}

/// Healing-brush sources for the pixels of the spots `sp`: for each, a pixel of clear skin a
/// little way off (none outside the spots), whose texture is laid over the filled spot so it
/// keeps the grain of the skin around it.
fn heal_sources(sp: &Plane, mask: &Plane, face_w: f32) -> Vec<Option<usize>> {
    let (w, h) = (sp.w as i64, sp.h as i64);
    let d = (face_w * 0.07).round().max(3.0) as i64;
    let dirs: [(i64, i64); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, -1), (1, -1), (-1, 1)];
    (0..sp.d.len())
        .map(|i| {
            if sp.d[i] <= 0.0 {
                return None;
            }
            let (x, y) = (i as i64 % w, i as i64 / w);
            for k in 1..=3 {
                for (dx, dy) in dirs {
                    let (sx, sy) = (x + dx * d * k, y + dy * d * k);
                    if sx < 0 || sy < 0 || sx >= w || sy >= h {
                        continue;
                    }
                    let j = (sy * w + sx) as usize;
                    if sp.d[j] < 0.05 && mask.d[j] > 0.6 {
                        return Some(j);
                    }
                }
            }
            None
        })
        .collect()
}

/// All the skin work for one face: blemishes, smoothing, wrinkles, even tone, dark circles,
/// shine, lighter skin.
/// Dark spots (acne, moles, marks): darker than the skin around them by more than texture.
/// Returns how much of a spot each pixel is, how hard each pixel may be cleaned, and the area
/// searched (face skin, plus the body's when `blb` > 0).
fn find_spots(lum: &Plane, mask: &Plane, tm: &Plane, face_w: f32, bl: f32, blb: f32) -> (Option<Plane>, Vec<f32>, Plane) {
    let n = mask.d.len();
    let r_b = (face_w * 0.05).round().max(3.0) as usize;
    let spot_mask = if blb > 0.0 { mask.map2(tm, |a, b| a.max(b)) } else { mask.clone() };
    let on = |v: f32| if v > 0.0 { 1.0 } else { 0.0 };
    let spot_k: Vec<f32> = (0..n).map(|i| mask.d[i] * (0.7 + 0.3 * bl) * on(bl) + (tm.d[i] - mask.d[i]).max(0.0) * (0.7 + 0.3 * blb) * on(blb)).collect();
    let mb_s = soft_blur(&spot_mask, r_b);
    let spots = (bl > 0.0 || blb > 0.0).then(|| {
        let base = masked_blur(lum, &spot_mask, &mb_s, (face_w * 0.04).round().max(2.0) as usize);
        let t = 0.03 - 0.016 * bl.max(blb);
        // Pores and the skin's own grain are no blemishes: a spot has to stand out of the grain
        // around it, or textured skin comes out flat as wax.
        let gr = grain(lum, &spot_mask, face_w);
        let ks = grain_factor(bl.max(blb));
        let sp = Plane { w: lum.w, h: lum.h, d: (0..n).map(|i| {
            let th = t.max(ks * gr.d[i]);
            smoothstep(th, th + 0.035, base.d[i] - lum.d[i])
        }).collect() };
        // Only spot-shaped marks: lines (a glasses frame, hair across the face, wrinkles) and wide
        // shadows are left alone.
        let mut hard = Plane { w: sp.w, h: sp.h, d: sp.d.iter().map(|v| if *v > 0.25 { 1.0 } else { 0.0 }).collect() };
        let dark = base.map2(lum, |b, l| b - l);
        drop_line_bits(&mut hard, &dark, &|i| 0.5 * t.max(ks * gr.d[i]), &spot_mask, face_w);
        spot_pass(&mut hard, face_w);
        lone_spots(&mut hard, &dark, &spot_mask, &|i| t.max(ks * gr.d[i]), face_w, true);
        let near_kept = box_blur(&hard, (face_w * 0.01).round().max(1.0) as usize);
        let sp = sp.map2(&near_kept, |s, k| if k > 0.0 { s } else { 0.0 });
        // Grow a little so the edge of the spot goes too.
        let grown = box_blur(&sp, (face_w * 0.008).round().max(1.0) as usize);
        Plane { w: sp.w, h: sp.h, d: grown.d.iter().map(|v| (v * 2.5).min(1.0)).collect() }
    });
    let spots = spots.map(|p| soft_blur(&p, (face_w * 0.01).round().max(1.0) as usize));
    (spots, spot_k, spot_mask)
}

/// Keeps the small, roundish parts of a 0/1 mask (blemishes, moles), drops lines and big areas.
/// A dropped part gets a second look at a higher darkness (`dark` ≥ `t2`): a mole touching a fold
/// is darker than the fold and comes out on its own.
fn keep_spots(m: &mut Plane, dark: &Plane, t2: f32, face_w: f32) {
    let cleared = spot_pass(m, face_w);
    // Within each dropped part, only what is nearly as dark as its darkest point.
    let mut again = Plane::new(m.w, m.h, 0.0);
    for comp in &cleared {
        let top = comp.iter().map(|&i| dark.d[i]).fold(0f32, f32::max);
        let cut = t2.max(0.55 * top);
        for &i in comp {
            if dark.d[i] >= cut {
                again.d[i] = 1.0;
            }
        }
    }
    spot_pass(&mut again, face_w);
    for (a, b) in m.d.iter_mut().zip(&again.d) {
        if *b > 0.0 {
            *a = 1.0;
        }
    }
}

/// Drops the marks of `hard` that are bits of a line: where the skin is a little darker
/// (`low_th`) they join up into something long and thin (a wrinkle, a smile fold, a lid crease,
/// a glasses frame), which is no blemish. A part much darker than the line it sits on (a mole on
/// a fold) stays.
fn drop_line_bits(hard: &mut Plane, dark: &Plane, low_th: &dyn Fn(usize) -> f32, area: &Plane, face_w: f32) {
    let (w, h) = (dark.w, dark.h);
    let low: Vec<bool> = (0..w * h).map(|i| area.d[i] > 0.3 && dark.d[i] >= low_th(i)).collect();
    let mut seen = vec![false; w * h];
    let mut stack = vec![];
    let mut comp = vec![];
    for s in 0..w * h {
        if !low[s] || seen[s] {
            continue;
        }
        comp.clear();
        stack.push(s);
        seen[s] = true;
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if low[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        let long = (x1 - x0 + 1).max(y1 - y0 + 1) as f32;
        let line = long > 0.05 * face_w && (comp.len() as f32) < 0.25 * long * long;
        if !line {
            continue;
        }
        let mut v: Vec<f32> = comp.iter().map(|&i| dark.d[i]).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med = v[v.len() / 2];
        for &i in &comp {
            if hard.d[i] > 0.0 && dark.d[i] < 2.0 * med {
                hard.d[i] = 0.0;
            }
        }
    }
}

/// Clears every part of `m` (8-connected) that touches a `touch` pixel.
fn drop_touching(m: &mut Plane, touch: &[bool]) {
    let (w, h) = (m.w, m.h);
    let mut stack: Vec<usize> = (0..w * h).filter(|&i| touch[i]).collect();
    let mut seen = touch.to_vec();
    while let Some(i) = stack.pop() {
        m.d[i] = 0.0;
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        for dy in -1..=1i64 {
            for dx in -1..=1i64 {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if !seen[j] && m.d[j] != 0.0 {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
    }
}

/// Keeps only the marks of `hard` that stand alone on clear skin: the ring around each part must
/// be skin (`skin` ≥ 0.5) with hardly anything else in it about as dark as the mark (`dark` ≥
/// 0.7 × `th` and ≥ half the mark's own darkness). Long thin bits and specks go too. A bit of a
/// hair strand, beard stubble, a lash, the edge of a glasses frame or a freckle among freckles
/// has dark company around it and stays as it is; a pimple or a mole on its own goes. Filling
/// the others smeared skin colour into hair and frames.
/// `by_darkness`: the marks were found by how dark they are (the AI finder's red marks need not be).
fn lone_spots(hard: &mut Plane, dark: &Plane, skin: &Plane, th: &dyn Fn(usize) -> f32, face_w: f32, by_darkness: bool) {
    // Smaller than this (about a millimetre on the face): a dark pore or a dot along a fine hair,
    // unless it is very dark (a tiny mole).
    let tiny = if by_darkness { (face_w * 0.008).round().max(2.0) as usize } else { 0 };
    let (w, h) = (hard.w, hard.h);
    let mut seen = vec![false; w * h];
    let mut stack = vec![];
    let mut comp = vec![];
    for s in 0..w * h {
        if hard.d[s] == 0.0 || seen[s] {
            continue;
        }
        comp.clear();
        stack.push(s);
        seen[s] = true;
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if hard.d[j] != 0.0 && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        // A bit of a strand is long and thin even when short: a pimple or mole is roundish.
        let size = (x1 - x0 + 1).max(y1 - y0 + 1);
        if size < tiny && !comp.iter().any(|&i| dark.d[i] >= 2.0 * th(i)) {
            for &i in &comp {
                hard.d[i] = 0.0;
            }
            continue;
        }
        if size >= 4 {
            let k = comp.len() as f32;
            let (mx, my) = (comp.iter().map(|&i| (i % w) as f32).sum::<f32>() / k, comp.iter().map(|&i| (i / w) as f32).sum::<f32>() / k);
            let (mut sxx, mut syy, mut sxy) = (0f32, 0f32, 0f32);
            for &i in comp.iter() {
                let (dx, dy) = ((i % w) as f32 - mx, (i / w) as f32 - my);
                sxx += dx * dx;
                syy += dy * dy;
                sxy += dx * dy;
            }
            let (a, b, c) = (sxx / k + 0.08, syy / k + 0.08, sxy / k);
            let root = ((a - b) * (a - b) / 4.0 + c * c).sqrt();
            let (big, small) = ((a + b) / 2.0 + root, ((a + b) / 2.0 - root).max(1e-3));
            if (big / small).sqrt() > 2.6 {
                for &i in &comp {
                    hard.d[i] = 0.0;
                }
                continue;
            }
        }
        // The ring: past the mark's own soft edge, about as wide as the mark.
        let inner = (size / 2).max(2);
        let outer = inner + size.max(3);
        let (rx0, ry0, rx1, ry1) = (x0.saturating_sub(outer), y0.saturating_sub(outer), (x1 + outer).min(w - 1), (y1 + outer).min(h - 1));
        // Dark company counts when it is about as dark as the mark: faint freckles around a dark
        // mole don't, the rest of a hair strand around a bit of it does.
        let peak = comp.iter().map(|&i| dark.d[i]).fold(0f32, f32::max);
        let (mut n, mut bad) = (0usize, 0usize);
        for y in ry0..=ry1 {
            for x in rx0..=rx1 {
                if x + inner >= x0 && x <= x1 + inner && y + inner >= y0 && y <= y1 + inner {
                    continue;
                }
                let j = y * w + x;
                n += 1;
                // Another mark of the same kind nearby is fine (acne comes in groups).
                if hard.d[j] == 0.0 && (skin.d[j] < 0.5 || dark.d[j] >= (0.7 * th(j)).max(0.5 * peak)) {
                    bad += 1;
                }
            }
        }
        if n == 0 || bad as f32 > 0.12 * n as f32 {
            for &i in &comp {
                hard.d[i] = 0.0;
            }
        }
    }
}

/// One labelling pass: clears parts that are not spot-like, returns the parts cleared.
fn spot_pass(m: &mut Plane, face_w: f32) -> Vec<Vec<usize>> {
    let (w, h) = (m.w, m.h);
    // A big mole with its halo is up to ~13 % of the face wide; lines are long and thin.
    let dmax = 0.13 * face_w;
    let amax = 0.785 * dmax * dmax;
    let mut seen = vec![false; w * h];
    let mut cleared = vec![];
    let mut stack = vec![];
    let mut comp = vec![];
    for s in 0..w * h {
        if m.d[s] == 0.0 || seen[s] {
            continue;
        }
        comp.clear();
        stack.push(s);
        seen[s] = true;
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        while let Some(i) = stack.pop() {
            comp.push(i);
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            let mut go = |j: usize| {
                if m.d[j] != 0.0 && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 { go(i - 1); }
            if x + 1 < w { go(i + 1); }
            if y > 0 { go(i - w); }
            if y + 1 < h { go(i + w); }
        }
        let long = (x1 - x0 + 1).max(y1 - y0 + 1) as f32;
        let thin = (comp.len() as f32 / (long * long)) < 0.25 && long > 0.04 * face_w;
        if comp.len() as f32 > amax || long > dmax * 1.3 || thin {
            for &i in &comp {
                m.d[i] = 0.0;
            }
            cleared.push(comp.clone());
        }
    }
    cleared
}

/// The AI models the retouch uses on faces.
pub trait Inpainter: Sync {
    /// Fills holes in a 512 × 512 picture: `hole` is 255 where to fill. None when it failed.
    fn fill(&self, rgb: &RgbImage, hole: &GrayImage) -> Option<RgbImage>;
    /// The skin retouch layer for a 512 × 512 face crop: 3 × 512 × 512 values, channel by
    /// channel, 0.5 where nothing changes (soft-light blend). None without the model.
    fn skin_layer(&self, _crop: &RgbImage) -> Option<std::sync::Arc<Vec<f32>>> {
        None
    }
    /// Blemish probability (0–1) over a 768 × 768 face crop. None without the model.
    fn spots(&self, _crop: &RgbImage) -> Option<std::sync::Arc<Vec<f32>>> {
        None
    }
}

/// Side of the inpainting window, and the margin of context kept around the part pasted back.
const INPAINT_SIDE: u32 = 512;
const INPAINT_MARGIN: u32 = 48;

/// The skin model's light-and-shade layer over one face, by Crop-Delta-Blend (`cdb`): the model
/// sees the face square at 512, its soft-light change is worked out there and brought back to
/// the photo's pixels (Catmull-Rom), faded at the square's edges, kept to skin where the face
/// parser saw some. `k` = 1 is the model's own strength.
fn ai_skin(img: &mut RgbImage, g: &FaceGeo, k: f32, ai: &dyn Inpainter) -> bool {
    // 1.5 times the face box, as the model was tuned on; square even at the photo's edge.
    let Some(crop) = FaceCrop::around(&g.face, 0.25) else { return false };
    let small = crop.to_model(img, GEN_SIDE as u32);
    let Some(layer) = ai.skin_layer(&small) else { return false };
    // What the layer does to the model's picture: soft light, out − in = 2 (L − ½) v (1 − v).
    let n = GEN_SIDE;
    let delta = Delta::from_fn(crop, n as u32, |c, i| {
        let v = small.as_raw()[i * 3 + c] as f32 / 255.0;
        2.0 * (layer[c * n * n + i] - 0.5) * v * (1.0 - v)
    });
    let Some(((l, t, w, h), up)) = delta.up(img.width(), img.height()) else { return false };
    if w < 8 || h < 8 {
        return false;
    }
    // The layer evens skin out: it lightens what is darker than the skin around it and darkens
    // what is lighter. Pushed past that (a strong slider, a layer a little wider than the spot)
    // a mole turns into a white dot: never past the colour around, plus a hair.
    let r = ((crop.side as f32) * 0.03).round().max(2.0) as usize;
    let around = planes_of(img, l, t, w, h).map(|p| box_blur(&p, r));
    const PAST: f32 = 0.03;
    let parse = g.parse.as_deref();
    // Skin only, as the skin steps see it: the parser alone let the layer lighten strands of hair
    // and the edges of glasses frames and beards lying on the face (pale, smeared patches).
    let skin = skin_tone(img, g).map(|tone| skin_mask(img, g, &tone, (l, t, w, h), None).skin);
    let src = planes_of(img, l, t, w, h);
    // The change the layer asks for, channel by channel.
    let (wu, hu) = (w as usize, h as usize);
    let mut delta = [Plane::new(wu, hu, 0.0), Plane::new(wu, hu, 0.0), Plane::new(wu, hu, 0.0)];
    let rows: Vec<Vec<Option<[f32; 3]>>> = (0..h)
        .into_par_iter()
        .map(|y| {
            (0..w)
                .map(|x| {
                    let (px, py) = (l + x, t + y);
                    // ModelScope's fade: over 4% of the square at each edge.
                    let mut wgt = k * crop.feather(px, py, 0.04);
                    if let Some(p) = parse {
                        wgt *= p.at((px as f32 + 0.5, py as f32 + 0.5)).map(|c| (c[P_FACE] + c[P_BODY]).min(1.0)).unwrap_or(0.0);
                    }
                    if let Some(sk) = &skin {
                        wgt *= smoothstep(0.15, 0.6, sk.d[(y * w + x) as usize]);
                    }
                    let mut d = [0f32; 3];
                    if wgt <= 0.002 {
                        return None;
                    }
                    let i = (y * w + x) as usize;
                    for (ch, dv) in d.iter_mut().enumerate() {
                        let v = src[ch].d[i];
                        let mut out = (v + up[ch].d[i] * wgt).clamp(0.0, 1.0);
                        let near = around[ch].d[i];
                        out = if out > v { out.min(v.max(near + PAST)) } else { out.max(v.min(near - PAST)) };
                        *dv = out - v;
                    }
                    Some(d)
                })
                .collect()
        })
        .collect();
    let mut on = vec![false; wu * hu];
    for (y, row) in rows.iter().enumerate() {
        for (x, d) in row.iter().enumerate() {
            if let Some(d) = d {
                on[y * wu + x] = true;
                for c in 0..3 {
                    delta[c].d[y * wu + x] = d[c];
                }
            }
        }
    }
    // Evened light and colour, not wiped grain: of the change, what is finer than a few times
    // the skin's texture goes in at a quarter, so pores, glasses frames and lashes stay.
    let r_x = texture_radius(g.ed * 2.4) * 3;
    for (c, dp) in delta.iter().enumerate() {
        let low = box_blur(dp, r_x);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let d = low.d[i] + (dp.d[i] - low.d[i]) * 0.25;
                if on[i] {
                    let p = img.get_pixel_mut(l + x, t + y);
                    p[c] = to_u8(src[c].d[i] + d);
                }
            }
        }
    }
    true
}

/// Where the AI blemish finder sees marks on one face: its square and the probability map (768²).
fn ai_spots(img: &RgbImage, g: &FaceGeo, ai: &dyn Inpainter) -> Option<(FaceCrop, std::sync::Arc<Vec<f32>>)> {
    let crop = FaceCrop::around(&g.face, 0.25)?;
    let small = crop.to_model(img, DET_SIDE as u32);
    Some((crop, ai.spots(&small)?))
}

/// Blemishes and moles filled by the AI on the untouched picture (before any colour work), at the
/// picture's own resolution so the filled skin has the same grain. True when it did the work.
fn ai_blemishes(img: &mut RgbImage, g: &FaceGeo, s: &Settings, person: Option<&Plane>, ai: &dyn Inpainter, finder: bool) -> bool {
    let a = |v: f32| (v / 100.0).clamp(0.0, 1.0);
    let (bl, blb) = (a(s.blemish), a(s.blemish_body));
    if bl <= 0.0 && blb <= 0.0 {
        return false;
    }
    let Some(reg) = g.body_region(img.width(), img.height()) else { return false };
    let Some(tone) = skin_tone(img, g) else { return false };
    let z = skin_mask(img, g, &tone, reg, person);
    let (x0, y0, w, h) = reg;
    let ch = planes_of(img, x0, y0, w, h);
    let lum = ch[0].map2(&ch[1], |r, g| 0.299 * r + 0.587 * g).map2(&ch[2], |a, b| a + 0.114 * b);
    let face_w = g.ed * 2.4;
    let (spots, spot_k, spot_mask) = find_spots(&lum, &z.skin, &z.tone, face_w, bl, blb);
    let Some(sp) = spots else { return false };
    let k: Vec<f32> = sp.d.iter().zip(&spot_k).map(|(a, b)| (a * b).min(1.0)).collect();
    // The marks themselves, not grown: clearly darker than the skin around them.
    let r_b = (face_w * 0.05).round().max(3.0) as usize;
    let around = masked_blur(&lum, &spot_mask, &soft_blur(&spot_mask, r_b), (face_w * 0.04).round().max(2.0) as usize);
    let t = 0.03 - 0.016 * bl.max(blb) + 0.012;
    // On textured skin a mark has to stand out of the grain too: pores are left alone.
    let gr = grain(&lum, &spot_mask, face_w);
    let ks = grain_factor(bl.max(blb));
    let th = |i: usize| t.max(ks * gr.d[i]);
    // A dark mole punches a hole in the skin mask itself: count it as skin when skin is all around.
    let skin_near = box_blur(&Plane { w: w as usize, h: h as usize, d: spot_k.clone() }, (face_w * 0.03).round().max(2.0) as usize);
    // What to fill: away from the eyes, brows, lips and nostrils (dark on purpose).
    let Some(m) = &g.mesh else { return false };
    let nose = {
        let (l, r) = (m.alae[0], m.alae[1]);
        let c = ((m.nose_tip.0 + m.subnasale.0) / 2.0, (m.nose_tip.1 + m.subnasale.1) / 2.0);
        (c, ((l.0 - r.0).powi(2) + (l.1 - r.1).powi(2)).sqrt() * 0.62)
    };
    let mut hard = Plane::new(w as usize, h as usize, 0.0);
    // Marks the AI finder sees (red spots, faint acne the darkness test misses), on skin only.
    let found = if finder { ai_spots(img, g, ai) } else { None };
    let found_thr = 0.65 - 0.25 * bl.max(blb);
    let mut hard_ai = Plane::new(w as usize, h as usize, 0.0);
    let mut touch = vec![false; (w * h) as usize];
    let feature_dist = |pt: (f32, f32)| (m.eyes[0].sd(pt).min(m.eyes[1].sd(pt)), m.brows[0].sd(pt).min(m.brows[1].sd(pt)), m.lips_out.sd(pt));
    // The eye, brow and lip themselves (with their lash line and rim): never filled.
    let on_feature = |(eye, brow, lip): (f32, f32, f32)| eye < 0.035 * g.ed || brow < 0.015 * g.ed || lip < 0.02 * g.ed;
    let debug = std::env::var("RT_DEBUG").is_ok();
    let mut dbg = debug.then(|| RgbImage::new(w, h));
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if let Some(d) = dbg.as_mut() {
                let dark = ((around.d[i] - lum.d[i]) / t * 120.0).clamp(0.0, 255.0) as u8;
                d.put_pixel(x, y, image::Rgb([dark, (spot_k[i] * 120.0) as u8, 0]));
            }
            let by_ai = found.as_ref().is_some_and(|(sq, p)| {
                let (px, py) = (x0 + x, y0 + y);
                let inside = px as i64 >= sq.x && py as i64 >= sq.y && (px as i64) < sq.x + sq.side as i64 && (py as i64) < sq.y + sq.side as i64;
                inside && z.skin.d[i] >= 0.25 && p[sq.cell(px, py, DET_SIDE as u32)] >= found_thr
            });
            if !by_ai && (spot_k[i].max(skin_near.d[i]) <= 0.3 || around.d[i] - lum.d[i] < th(i)) {
                continue;
            }
            let pt = ((x0 + x) as f32 + 0.5, (y0 + y) as f32 + 0.5);
            let (eye, brow, lip) = feature_dist(pt);
            let in_nose = ((pt.0 - nose.0 .0).powi(2) + (pt.1 - nose.0 .1).powi(2)).sqrt() < nose.1;
            // Close to the eyes, brows and lips, only a clearly dark mark standing on its own.
            let close = eye < 0.12 * g.ed || brow < 0.06 * g.ed || lip < 0.06 * g.ed;
            let strong = around.d[i] - lum.d[i] >= th(i) * 1.8;
            if on_feature((eye, brow, lip)) || in_nose {
                if strong && !in_nose {
                    touch[i] = true;
                }
                if let Some(d) = dbg.as_mut() {
                    d.put_pixel(x, y, image::Rgb([0, 0, 255]));
                }
            } else {
                if by_ai {
                    hard_ai.d[i] = 1.0;
                }
                if (!close || strong) && around.d[i] - lum.d[i] >= th(i) && spot_k[i].max(skin_near.d[i]) > 0.3 {
                    hard.d[i] = 1.0;
                }
            }
        }
    }
    // A dark mark joined to an eye, brow or lip (an eye corner, a lash line, the shadow at a
    // lip corner) belongs to it: drop every part that touches one.
    drop_touching(&mut hard, &touch);
    drop_touching(&mut hard_ai, &touch);
    let before = hard.d.iter().filter(|v| **v > 0.0).count();
    // Only spot-sized marks: lines (wrinkles, folds) and big dark areas are not blemishes.
    let dark = Plane { w: w as usize, h: h as usize, d: around.d.iter().zip(&lum.d).map(|(a, l)| a - l).collect() };
    drop_line_bits(&mut hard, &dark, &|i| 0.5 * th(i), &spot_mask, face_w);
    drop_line_bits(&mut hard_ai, &dark, &|i| 0.5 * th(i), &spot_mask, face_w);
    keep_spots(&mut hard, &dark, t * 1.8, face_w);
    // What the AI finder marks gets the same test of shape: a glasses frame or a strand of hair
    // is no blemish.
    spot_pass(&mut hard_ai, face_w);
    let shaped = hard.d.iter().zip(&hard_ai.d).filter(|(a, b)| **a > 0.0 || **b > 0.0).count();
    lone_spots(&mut hard, &dark, &z.skin, &th, face_w, true);
    lone_spots(&mut hard_ai, &dark, &z.skin, &th, face_w, false);
    let by_ai = hard_ai.d.iter().zip(hard.d.iter_mut()).filter(|(a, h)| **a > 0.0 && **h == 0.0).map(|(_, h)| *h = 1.0).count();
    if let Some(mut d) = dbg {
        for (i, v) in hard.d.iter().enumerate() {
            if *v > 0.0 {
                d.put_pixel(i as u32 % w, i as u32 / w, image::Rgb([255, 255, 255]));
            }
        }
        let _ = d.save(std::env::temp_dir().join("rt_ai_debug.png"));
    }
    if std::env::var("RT_DEBUG").is_ok() {
        let kk = k.iter().filter(|v| **v > 0.2).count();
        let kmax = k.iter().cloned().fold(0f32, f32::max);
        eprintln!("ai_blemishes: k>0.2 {kk} (max {kmax:.2}), not near features {before}, spot-like {shaped}, of which only the AI finder saw {by_ai}, alone on clear skin {}", hard.d.iter().filter(|v| **v > 0.0).count());
    }
    let grow = (face_w * 0.012).round().max(2.0) as usize;
    let hole = {
        let b = box_blur(&hard, grow);
        let keep = |i: usize| on_feature(feature_dist(((x0 + i as u32 % w) as f32 + 0.5, (y0 + i as u32 / w) as f32 + 0.5)));
        Plane { w: b.w, h: b.h, d: b.d.iter().enumerate().map(|(i, v)| if *v > 0.01 && !keep(i) { 1.0 } else { 0.0 }).collect() }
    };
    if hole.d.iter().all(|v| *v == 0.0) {
        return true;
    }
    // How much of the AI fill each pixel takes: the hole, soft at its rim, as strong as the slider.
    let blend = soft_blur(&hole, 1);
    let strength: Vec<f32> = blend.d.iter().zip(&k).map(|(b, kk)| b * (0.75 + 0.25 * kk.max(*b))).collect();
    fill_ai(img, reg, &hole, &blend, &strength, &z.skin, face_w, ai);
    true
}

/// Fills `hole` (1 where to fill, over the region `reg` of `img`) with the inpainter, in
/// windows of 512 at the picture's own resolution. `blend` is the hole softened at its rim and
/// `strength` how much of the fill each pixel takes. The fill keeps its light and colour; its
/// fine detail is swapped for the grain of `skin` a little way off (a healing brush), so a filled
/// patch does not show as a waxy one.
#[allow(clippy::too_many_arguments)]
fn fill_ai(img: &mut RgbImage, reg: (u32, u32, u32, u32), hole: &Plane, blend: &Plane, strength: &[f32], skin: &Plane, face_w: f32, ai: &dyn Inpainter) {
    let (x0, y0, w, h) = reg;
    let ch = planes_of(img, x0, y0, w, h);
    // Windows of 512 at full resolution over the holes, each pasting back its middle part; the
    // windows run side by side on the CPU cores.
    let step = INPAINT_SIDE - 2 * INPAINT_MARGIN;
    let (iw, ih) = (img.width(), img.height());
    let side = INPAINT_SIDE.min(iw).min(ih);
    let mut jobs = vec![];
    let mut wy = 0;
    while wy < h {
        let mut wx = 0;
        while wx < w {
            let (cw, chh) = (step.min(w - wx), step.min(h - wy));
            let any = (wy..wy + chh).any(|y| (wx..wx + cw).any(|x| hole.d[(y * w + x) as usize] > 0.0));
            if any && jobs.len() < 24 {
                let cx = (x0 + wx + cw / 2) as i64;
                let cy = (y0 + wy + chh / 2) as i64;
                let lx = (cx - side as i64 / 2).clamp(0, (iw - side) as i64) as u32;
                let ly = (cy - side as i64 / 2).clamp(0, (ih - side) as i64) as u32;
                jobs.push((wx, wy, cw, chh, lx, ly));
            }
            wx += step;
        }
        wy += step;
    }
    // The AI fill gives the right light and colour but smooth skin: its fine detail is swapped
    // for the grain of clear skin nearby (a healing brush), so a filled mark does not show as a
    // waxy patch.
    let r_h = texture_radius(face_w) * 2;
    let src = heal_sources(blend, skin, face_w);
    let low_orig: Vec<Plane> = ch.iter().map(|p| box_blur(p, r_h)).collect();
    let orig = img.clone();
    let fills: Vec<Option<RgbImage>> = jobs
        .par_iter()
        .map(|&(_, _, _, _, lx, ly)| {
            let crop = image::imageops::crop_imm(&orig, lx, ly, side, side).to_image();
            let mut hm = GrayImage::new(side, side);
            for y in 0..side {
                for x in 0..side {
                    let (px, py) = (lx + x, ly + y);
                    if px >= x0 && py >= y0 && px < x0 + w && py < y0 + h && hole.d[((py - y0) * w + (px - x0)) as usize] > 0.0 {
                        hm.put_pixel(x, y, image::Luma([255]));
                    }
                }
            }
            if side == INPAINT_SIDE {
                ai.fill(&crop, &hm)
            } else {
                let c = crate::metrics::resize(&crop, INPAINT_SIDE, INPAINT_SIDE);
                let m = image::imageops::resize(&hm, INPAINT_SIDE, INPAINT_SIDE, image::imageops::FilterType::Nearest);
                ai.fill(&c, &m).map(|f| crate::metrics::resize(&f, side, side))
            }
        })
        .collect();
    for (&(wx, wy, cw, chh, lx, ly), fill) in jobs.iter().zip(&fills) {
        let Some(fill) = fill else { continue };
        let fp = planes_of(fill, 0, 0, side, side);
        let fill_low: Vec<Plane> = fp.iter().map(|p| box_blur(p, r_h)).collect();
        for y in wy..wy + chh {
            for x in wx..wx + cw {
                let i = (y * w + x) as usize;
                let t = strength[i];
                if t <= 0.0 {
                    continue;
                }
                let (px, py) = (x0 + x, y0 + y);
                if px < lx || py < ly || px >= lx + side || py >= ly + side {
                    continue;
                }
                let fi = ((py - ly) * side + (px - lx)) as usize;
                let o = orig.get_pixel(px, py);
                let v = |c: usize| {
                    let tex = match src[i] {
                        Some(j) => (ch[c].d[j] - low_orig[c].d[j]).clamp(-0.06, 0.06),
                        None => fp[c].d[fi] - fill_low[c].d[fi],
                    };
                    let f = fill_low[c].d[fi] + tex;
                    let o = o[c] as f32 / 255.0;
                    to_u8(o + (f - o) * t)
                };
                img.put_pixel(px, py, image::Rgb([v(0), v(1), v(2)]));
            }
        }
    }
}

/// Dodge & burn as a retoucher paints it over a frequency-separated face. The brightness under
/// the grain comes apart in bands: bumps and blotches (from a few pores to a few millimetres),
/// patches (up to about a twelfth of the face), and above that the face's own light and shade.
/// `db` evens the first two toward the light around them: all of a small swing, a tenth of a
/// big one, so the side of a nose or the hollow of an eye stays. `hl` deepens the third, the
/// face's volume following its own light (not the shadows of eye bags, smile lines or the
/// neck). `gl` lays a soft, whiter sheen where that light is brightest. Every change is a
/// smooth factor on the pixel: the pores ride along as they are.
#[allow(clippy::too_many_arguments)]
fn dodge_burn(out: &mut [Plane; 3], mask: &Plane, z: &Zones, tone: &SkinTone, face_w: f32, db: f32, hl: f32, gl: f32) {
    let (w, h) = (mask.w, mask.h);
    let n = w * h;
    let lum = Plane { w, h, d: (0..n).map(|i| 0.299 * out[0].d[i] + 0.587 * out[1].d[i] + 0.114 * out[2].d[i]).collect() };
    let r_t = texture_radius(face_w);
    let r_m = (r_t * 3).max((face_w * 0.024).round() as usize).max(2);
    let r_p = (face_w * 0.08).round().max(4.0) as usize;
    let r_v = (face_w * 0.3).round().max(8.0) as usize;
    let mb = |r: usize| soft_blur(mask, r);
    let under = masked_blur(&lum, mask, &mb(r_t), r_t);
    let bumps = masked_blur(&under, mask, &mb(r_m), r_m);
    let patch = masked_blur(&under, mask, &mb(r_p), r_p);
    let big = (hl > 0.0 || gl > 0.0).then(|| masked_blur(&under, mask, &mb(r_v), r_v));
    // Even texture: where the bumps swing more than is usual on this face (a coarse cheek
    // beside the nose, open pores), they go further toward the face's usual, so the skin reads
    // alike all over and not smooth in one place and rough in the next.
    let coarse: Option<Vec<f32>> = (db > 0.0).then(|| {
        let sq = Plane { w, h, d: (0..n).map(|i| (under.d[i].max(0.02) / bumps.d[i].max(0.02) - 1.0).powi(2)).collect() };
        let r_a = r_m * 2;
        let amp = masked_blur(&sq, mask, &mb(r_a), r_a);
        let mut usual: Vec<f32> = (0..n).filter(|&i| mask.d[i] > 0.5).map(|i| amp.d[i].max(0.0)).collect();
        if usual.len() < 100 {
            return vec![1.0; n];
        }
        let mid = usual.len() / 2;
        let t = usual.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1.max(1e-8);
        // Squared amplitudes: half the exponent.
        (0..n).map(|i| (t / amp.d[i].max(1e-8)).powf(0.5 * db.min(1.0)).clamp(0.5, 1.0)).collect()
    });
    // How much of a swing goes: all of a small one, a tenth of a big one.
    let take = |x: f32, t: f32| 1.0 - 0.9 * smoothstep(t, 3.0 * t, x.abs());
    // The face's volume, + where its light falls, − in its shade.
    let vol = |i: usize| big.as_ref().map_or(0.0, |b| patch.d[i].max(0.02) / b.d[i].max(0.02) - 1.0);
    // Where the sheen goes: the lit side of the face's shape, brighter than the skin's middle;
    // spread a little so it reads as light on a curve, not as a patch.
    let sheen = (gl > 0.0).then(|| {
        let s = Plane {
            w,
            h,
            d: (0..n)
                .map(|i| mask.d[i] * (1.0 - z.neck.d[i]) * smoothstep(0.01, 0.12, vol(i)) * smoothstep(tone.y_mean - 0.5 * tone.y_sd, tone.y_mean + 1.5 * tone.y_sd, patch.d[i]))
                .collect(),
        };
        soft_blur(&s, (r_p / 3).max(1))
    });
    let fac: Vec<(f32, f32, f32)> = (0..n)
        .into_par_iter()
        .map(|i| {
            let m = mask.d[i];
            if m < 0.003 {
                return (1.0, 0.0, 1.0);
            }
            let (u, b, p) = (under.d[i].max(0.02), bumps.d[i].max(0.02), patch.d[i].max(0.02));
            let mut f = 1.0f32;
            if db > 0.0 {
                // A bump: the brightness under the grain against the band just around it; a
                // patch: that band against the wider one. Each goes back toward its surround.
                let (sb, sp) = (u / b - 1.0, b / p - 1.0);
                // A big swing (a ring, a hair strand, a kept mole) is no coarse skin: it is
                // never evened further.
                let cs = coarse.as_ref().map_or(1.0, |c| 1.0 - (1.0 - c[i]) * (1.0 - smoothstep(0.05, 0.15, sb.abs())));
                let ab = 1.0 - (1.0 - 0.85 * db * take(sb, 0.04)) * cs;
                let ap = 0.8 * db * take(sp, 0.05);
                f *= (1.0 + sb * (1.0 - ab)) / (1.0 + sb);
                f *= (1.0 + sp * (1.0 - ap)) / (1.0 + sp);
            }
            if hl > 0.0 {
                let v = vol(i).clamp(-0.3, 0.3);
                // Deeper shade only where it shapes the face: not eye bags, smile lines, the neck.
                // More light only where there is room for it: a lit nose never goes white.
                let zone = if v < 0.0 {
                    (1.0 - 0.85 * z.under_eye.d[i].max(z.mouth.d[i]).max(z.chin.d[i])) * (1.0 - z.neck.d[i])
                } else {
                    (1.0 - 0.5 * z.neck.d[i]) * (1.0 - smoothstep(tone.y_mean + 0.5 * tone.y_sd, tone.y_mean + 3.0 * tone.y_sd, p))
                };
                f *= 1.0 + 0.4 * hl * v * zone;
            }
            let f = 1.0 + (f - 1.0) * m;
            // The sheen: white light added (less colour in it), more of it on darker skin.
            let (lift, wash) = match &sheen {
                Some(sh) => {
                    let g = sh.d[i] * gl;
                    (g * (0.07 + 0.12 * (1.0 - u)), 1.0 - 0.3 * g)
                }
                None => (0.0, 1.0),
            };
            (f, lift, wash)
        })
        .collect();
    for i in 0..n {
        let (f, lift, wash) = fac[i];
        if f == 1.0 && lift == 0.0 {
            continue;
        }
        let y = lum.d[i];
        let y2 = y * f + lift;
        for c in out.iter_mut() {
            c.d[i] = y2 + (c.d[i] - y) * f * wash;
        }
    }
}

/// Even pores, as a retoucher leaves them: as crisp as the face's usual ones everywhere. The
/// skin's fine texture has two parts: the speckle of single pixels (sensor noise, JPEG blocks),
/// and the pores (from `r_mu` to `r_t`). This gives the factor for each pixel's pores, from the
/// skin's brightness `lum`: softer where they swing more than is usual on this face (open pores
/// beside the nose), stronger where they are fainter (skin an earlier step left too smooth),
/// the deepest rounded off, and the usual ones kept nearly as they are (with less of them the
/// skin reads as «bết», smeared), so the texture reads alike all over the face. `k` 0–1: how
/// far toward alike. Anything far stronger than any pore (a nose ring, a hair strand, a mole kept
/// on purpose) is not skin grain: there the factor is 1 and the second vector, how much of a
/// pixel is such a thing (0–1), keeps its speckle too.
fn pore_factor(lum: &Plane, mask: &Plane, r_mu: usize, r_t: usize, k: f32) -> Option<(Vec<f32>, Vec<f32>)> {
    if k <= 0.0 || r_mu >= r_t {
        return None;
    }
    let k = k.min(1.0);
    let tl = box_blur(lum, r_mu).map2(&box_blur(lum, r_t), |a, b| a - b);
    let r_a = (r_t * 4).max(3);
    let sq = tl.map2(&tl, |a, b| a * b);
    let amp = masked_blur(&sq, mask, &soft_blur(mask, r_a), r_a);
    let mut usual: Vec<f32> = (0..mask.d.len()).filter(|&i| mask.d[i] > 0.5).map(|i| amp.d[i].max(0.0).sqrt()).collect();
    if usual.len() < 100 {
        return None;
    }
    let mid = usual.len() / 2;
    let t = usual.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1.max(1e-4);
    let soft = 1.0 - 0.08 * k;
    let gamma = 0.8 * k;
    let cap = (3.4 - 1.2 * k) * t;
    // The deepest open pore swings a few times `t`; jewellery and hair many times more. The
    // strongest swing nearby decides, so a ring's halo is kept with it.
    let peak = max_filter(&tl.map2(&tl, |a, _| a.abs()), r_t);
    let prot: Vec<f32> = peak.d.par_iter().map(|&p| smoothstep(10.0 * t, 20.0 * t, p)).collect();
    let f = (0..mask.d.len())
        .into_par_iter()
        .map(|i| {
            let g = soft * (t / amp.d[i].max(0.0).sqrt().max(1e-4)).powf(gamma).clamp(0.5, 1.5);
            let v = tl.d[i];
            let f = if v.abs() < 1e-5 { g } else { cap * (v * g / cap).tanh() / v };
            f + (1.0 - f) * prot[i]
        })
        .collect();
    Some((f, prot))
}

/// Largest value over a (2r+1)² box (edges: over the pixels that exist).
pub(crate) fn max_filter(p: &Plane, r: usize) -> Plane {
    let (w, h) = (p.w, p.h);
    if r == 0 || w == 0 || h == 0 {
        return p.clone();
    }
    let mut rows = vec![0.0f32; w * h];
    rows.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
        let src = &p.d[y * w..(y + 1) * w];
        for (x, o) in out.iter_mut().enumerate() {
            *o = src[x.saturating_sub(r)..=(x + r).min(w - 1)].iter().fold(f32::MIN, |m, &v| m.max(v));
        }
    });
    let mut d = vec![0.0f32; w * h];
    d.par_chunks_mut(w).enumerate().for_each(|(y, out)| {
        out.copy_from_slice(&rows[y.saturating_sub(r) * w..y.saturating_sub(r) * w + w]);
        for yy in y.saturating_sub(r) + 1..=(y + r).min(h - 1) {
            for (o, &v) in out.iter_mut().zip(&rows[yy * w..(yy + 1) * w]) {
                *o = o.max(v);
            }
        }
    });
    Plane { w, h, d }
}

fn retouch_skin(img: &mut RgbImage, g: &FaceGeo, s: &Settings, person: Option<&Plane>) {
    let Some(reg) = g.body_region(img.width(), img.height()) else { return };
    let Some(tone) = skin_tone(img, g) else { return };
    let z = skin_mask(img, g, &tone, reg, person);
    let mask = &z.skin;
    let tm = &z.tone;
    if mask.d.iter().all(|v| *v < 0.01) {
        return;
    }
    let (x0, y0, w, h) = reg;
    let ch = planes_of(img, x0, y0, w, h);
    let face_w = g.ed * 2.4;
    let a = |v: f32| (v / 100.0).clamp(0.0, 1.0);
    let (sm, bl, et, li, oil, dc) = (a(s.smooth), a(s.blemish), a(s.even_tone), a(s.skin_light), a(s.oil), a(s.dark_circles));
    let (wf, we, wm, wn) = (a(s.wrinkle_forehead), a(s.wrinkle_eyes), a(s.wrinkle_mouth), a(s.wrinkle_neck));
    let (blb, bev, chn, hl) = (a(s.blemish_body), a(s.body_even), a(s.double_chin), a(s.highlight));
    let n = mask.d.len();
    // How much of the strong (wrinkle) smoothing each pixel gets.
    let wr: Vec<f32> = (0..n).map(|i| (z.forehead.d[i] * wf).max(z.under_eye.d[i] * we).max(z.mouth.d[i] * wm).max(z.neck.d[i] * wn).max(z.chin.d[i] * chn)).collect();
    let any_wr = wr.iter().any(|v| *v > 0.0);

    let lum = ch[0].map2(&ch[1], |r, g| 0.299 * r + 0.587 * g).map2(&ch[2], |a, b| a + 0.114 * b);
    let mblur = |r: usize| soft_blur(mask, r);
    let r_b = (face_w * 0.05).round().max(3.0) as usize;
    let mb_b = mblur(r_b);
    let (spots, spot_k, spot_mask) = find_spots(&lum, mask, tm, face_w, bl, blb);
    // Shine: brighter than the skin around it.
    // Only the broad shine: the bright half of the skin's grain is texture, not oil.
    let shine = (oil > 0.0).then(|| {
        let base = masked_blur(&lum, mask, &mb_b, r_b);
        let soft = box_blur(&lum, texture_radius(face_w));
        base.map2(&soft, |b, l| (l - b).max(0.0) * smoothstep(tone.y_mean - 0.02, tone.y_mean + 0.12, l))
    });
    let r_e = (face_w * 0.14).round().max(4.0) as usize;
    let mb_e = mblur(r_e);

    let r_s = (face_w * (0.018 + 0.03 * sm)).round().max(2.0) as usize;
    let eps = (0.012 + 0.035 * sm).powi(2);
    let r_w = (face_w * 0.06).round().max(3.0) as usize;
    // Pores and fine grain: the band every smoothing step puts back, so skin never turns to wax.
    let r_t = texture_radius(face_w);
    let mut out: [Plane; 3] = ch.clone();
    // Blemishes first: the smoothing then works on clean skin.
    let mut base: [Plane; 3] = ch.clone();
    if let Some(sp) = &spots {
        let clean = spot_mask.map2(sp, |m, s| m * (1.0 - s));
        let mb_clean = soft_blur(&clean, r_b);
        let src = heal_sources(sp, &spot_mask, face_w);
        for c in 0..3 {
            let fill = masked_blur(&ch[c], &clean, &mb_clean, r_b);
            let fine = box_blur(&ch[c], r_t);
            for i in 0..n {
                let k = (sp.d[i] * spot_k[i]).min(1.0);
                if k > 0.0 {
                    // The grain of clear skin nearby (a healing brush), else a trace of its own.
                    let tex = match src[i] {
                        Some(j) => (ch[c].d[j] - fill.d[j]).clamp(-0.06, 0.06),
                        None => (ch[c].d[i] - fine.d[i]) * 0.3,
                    };
                    base[c].d[i] += (fill.d[i] + tex - base[c].d[i]) * k;
                }
            }
        }
    }
    let blum = base[0].map2(&base[1], |r, g| 0.299 * r + 0.587 * g).map2(&base[2], |a, b| a + 0.114 * b);
    let blum_e = (et > 0.0 || dc > 0.0).then(|| masked_blur(&blum, mask, &mb_e, r_e));
    let mut chroma_e: Vec<Plane> = vec![];
    if et > 0.0 || dc > 0.0 {
        for c in 0..3 {
            chroma_e.push(masked_blur(&base[c], mask, &mb_e, r_e));
        }
    }
    for c in 0..3 {
        let p = &base[c];
        // Frequency separation: the smoothing works on the skin under its grain, the pores and
        // fine grain go back over it, so the skin never turns to wax (and an edge the filter
        // keeps is not sharpened twice).
        let fine = box_blur(p, r_t);
        let texture = p.map2(&fine, |a, b| a - b);
        let smooth = (sm > 0.0).then(|| guided(&fine, &fine, r_s, eps));
        let strong = any_wr.then(|| guided(&fine, &fine, r_w, 0.05f32.powi(2)));
        for i in 0..n {
            let m = mask.d[i];
            if m < 0.003 {
                continue;
            }
            let mut v = p.d[i];
            if let Some(sp) = &smooth {
                let target = sp.d[i] + texture.d[i] * (0.95 - 0.3 * sm);
                v += (target - v) * m * (0.25 + 0.55 * sm);
            }
            if let Some(st) = &strong {
                let k = wr[i] * m;
                if k > 0.0 {
                    let target = st.d[i] + texture.d[i] * 0.5;
                    v += (target - v) * k * 0.9;
                }
            }
            out[c].d[i] = v;
        }
    }
    let (dbn, gl) = (a(s.dodge_burn), a(s.glow));
    if dbn > 0.0 || hl > 0.0 || gl > 0.0 {
        dodge_burn(&mut out, mask, &z, &tone, face_w, dbn, hl, gl);
    }
    // Shadows under the eyes and chin lift as a whole: a thin dark line in them (a glasses frame,
    // the lash line) keeps its edge instead of being filled in.
    let lum_low = (dc > 0.0 || chn > 0.0).then(|| {
        let l = out[0].map2(&out[1], |r, g| 0.299 * r + 0.587 * g).map2(&out[2], |a, b| a + 0.114 * b);
        let r_l = (face_w * 0.03).round().max(2.0) as usize;
        masked_blur(&l, mask, &mblur(r_l), r_l)
    });
    // Per pixel colour work in Y Cb Cr.
    for i in 0..n {
        let m = mask.d[i];
        let mt = tm.d[i].max(m);
        if mt < 0.003 {
            continue;
        }
        let (mut yy, mut cb, mut cr) = ycc(out[0].d[i], out[1].d[i], out[2].d[i]);
        if let Some(sh) = &shine {
            yy -= sh.d[i] * 0.85 * oil * m;
        }
        if let Some(be) = &blum_e {
            let (ey, ecb, ecr) = ycc(chroma_e[0].d[i], chroma_e[1].d[i], chroma_e[2].d[i]);
            let _ = ey;
            if et > 0.0 {
                // Only colour blotches (redness, yellow patches) go, toward the skin around them;
                // light and shade (the shape of the face) stay.
                cb += ((ecb * 0.85 + tone.abs.0 * 0.15) - cb) * 0.55 * et * m;
                cr += ((ecr * 0.85 + tone.abs.1 * 0.15) - cr) * 0.6 * et * m;
            }
            if dc > 0.0 {
                let ue = z.under_eye.d[i] * m;
                if ue > 0.0 {
                    // Up to the brightness of the skin right around (not the lit forehead and
                    // nose, which left a pale patch under the eyes), without the purple-brown cast.
                    let low = lum_low.as_ref().map_or(yy, |p| p.d[i]);
                    yy += (be.d[i] - low).max(0.0) * 0.85 * dc * ue;
                    cb += (tone.abs.0 - cb) * 0.6 * dc * ue;
                    cr += (tone.abs.1 - cr) * 0.6 * dc * ue;
                }
            }
        }
        if chn > 0.0 && z.chin.d[i] > 0.0 {
            // The fold under the chin: its shadow lifted to the neck around it.
            let k = z.chin.d[i] * m * chn;
            let low = lum_low.as_ref().map_or(yy, |p| p.d[i]);
            yy += (tone.y_mean * 0.92 - low).max(0.0) * 0.8 * k;
        }
        if hl > 0.0 {
            let c = z.contour.d[i] * m;
            if c > 0.0 {
                yy += (1.0 - yy) * 0.08 * hl * c;
            } else {
                yy *= 1.0 + 0.06 * hl * c;
            }
        }
        if bev > 0.0 {
            // Body skin toward the face's colour (no patchy neck, chest, arms).
            let b = (tm.d[i] - m).max(0.0);
            cb += (tone.abs.0 - cb) * 0.55 * bev * b;
            cr += (tone.abs.1 - cr) * 0.55 * bev * b;
        }
        if li > 0.0 {
            // Lighter, fairer, a little pink: less yellow, the red kept.
            // A gentle lift: shading kept (multiplicative), a little less yellow, never grey.
            yy += (1.0 - yy) * yy * 0.4 * li * mt;
            cb *= 1.0 - 0.22 * li * mt;
        }
        let (r, g, b) = rgb_of(yy, cb, cr);
        out[0].d[i] = r;
        out[1].d[i] = g;
        out[2].d[i] = b;
    }
    // Last, the grain: what the steps above flattened of the skin's fine texture comes back to
    // most of it, so the face keeps the same grain as the neck, hands and clothes. Less of it
    // where a wrinkle slider works.
    // Pores are what make skin look real (with less of them back the face read as «mất hết chi
    // tiết», then «bết»): nearly all of them come back, a little less on a strong smoothing or
    // wrinkle slider.
    let keep = (1.0 - 0.06 * sm) * (1.0 + 0.5 * (s.skin_texture / 100.0).clamp(-1.0, 1.0));
    // The finest speckle only a touch softer; the pores evened out, not faded.
    let r_mu = 1;
    let pores = pore_factor(&blum, mask, r_mu, r_t, sm.max(dbn));
    let speckle = 0.12 * sm.max(dbn);
    for c in 0..3 {
        let of = box_blur(&out[c], r_t);
        let bf = box_blur(&base[c], r_t);
        let bm = pores.as_ref().map(|_| box_blur(&base[c], r_mu));
        for i in 0..n {
            let m = mask.d[i];
            if m < 0.003 {
                continue;
            }
            let cur = out[c].d[i] - of.d[i];
            let fine = match (&bm, &pores) {
                (Some(bm), Some((pf, prot))) => (base[c].d[i] - bm.d[i]) * (1.0 - speckle * (1.0 - prot[i])) + (bm.d[i] - bf.d[i]) * pf[i],
                _ => base[c].d[i] - bf.d[i],
            };
            let want = fine * keep * (1.0 - 0.35 * wr[i]);
            out[c].d[i] += (want - cur) * m;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if mask.d[i].max(tm.d[i]) < 0.003 {
                continue;
            }
            img.put_pixel(x0 + x, y0 + y, image::Rgb([to_u8(out[0].d[i]), to_u8(out[1].d[i]), to_u8(out[2].d[i])]));
        }
    }
}

/// Clearer, slightly brighter eyes.
fn retouch_eyes(img: &mut RgbImage, g: &FaceGeo, amount: f32) {
    let k = (amount / 100.0).clamp(0.0, 1.0);
    let r = (g.ed * 0.42).ceil() as i64;
    for (ei, e) in g.eyes.into_iter().enumerate() {
        let (x0, y0) = ((e.0 as i64 - r).max(0), (e.1 as i64 - r).max(0));
        let (x1, y1) = ((e.0 as i64 + r).min(img.width() as i64), (e.1 as i64 + r).min(img.height() as i64));
        if x1 - x0 < 4 || y1 - y0 < 4 {
            continue;
        }
        let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
        let ch = planes_of(img, x0 as u32, y0 as u32, w, h);
        let rb = (g.ed * 0.04).round().max(1.0) as usize;
        for y in 0..h {
            for x in 0..w {
                let pt = ((x0 as u32 + x) as f32 + 0.5, (y0 as u32 + y) as f32 + 0.5);
                let m = match &g.mesh {
                    Some(mg) => mg.eyes[ei].mask(pt, -0.01 * g.ed, 0.02 * g.ed),
                    None => 1.0 - smoothstep(0.55, 1.0, g.ell(pt, e, 0.27, 0.15)),
                };
                if m <= 0.0 {
                    continue;
                }
                let _ = rb;
                let i = (y * w + x) as usize;
                let (r0, g0, b0) = (ch[0].d[i], ch[1].d[i], ch[2].d[i]);
                let (yy, cb, cr) = ycc(r0, g0, b0);
                // Brighten the white of the eye more than the iris; leave lashes dark.
                let lift = 0.10 * k * m * smoothstep(0.15, 0.45, yy);
                let y2 = yy + (1.0 - yy) * lift * 1.4;
                // Less red in the whites.
                let cr2 = cr * (1.0 - 0.35 * k * m * smoothstep(0.35, 0.6, yy));
                let (r2, g2, b2) = rgb_of(y2, cb, cr2);
                img.put_pixel(x0 as u32 + x, y0 as u32 + y, image::Rgb([to_u8(r2), to_u8(g2), to_u8(b2)]));
            }
        }
        // Local contrast of the iris: a small unsharp mask inside the eye.
        let ch = planes_of(img, x0 as u32, y0 as u32, w, h);
        let rs = (g.ed * 0.035).round().max(1.0) as usize;
        let bl: Vec<Plane> = ch.iter().map(|p| soft_blur(p, rs)).collect();
        for y in 0..h {
            for x in 0..w {
                let pt = ((x0 as u32 + x) as f32 + 0.5, (y0 as u32 + y) as f32 + 0.5);
                let m = match &g.mesh {
                    // The iris, inside the lids.
                    Some(mg) => {
                        let (c, ir) = mg.iris[ei];
                        let d = ((pt.0 - c.0).powi(2) + (pt.1 - c.1).powi(2)).sqrt();
                        (1.0 - smoothstep(ir * 0.9, ir * 1.25, d)) * mg.eyes[ei].mask(pt, 0.0, 0.015 * g.ed)
                    }
                    None => 1.0 - smoothstep(0.5, 1.0, g.ell(pt, e, 0.24, 0.13)),
                };
                if m <= 0.0 {
                    continue;
                }
                let i = (y * w + x) as usize;
                let v: Vec<u8> = (0..3).map(|c| to_u8(ch[c].d[i] + (ch[c].d[i] - bl[c].d[i]) * 0.8 * k * m)).collect();
                img.put_pixel(x0 as u32 + x, y0 as u32 + y, image::Rgb([v[0], v[1], v[2]]));
            }
        }
    }
}

/// Whiter teeth: only bright, not-red pixels inside the mouth.
fn retouch_teeth(img: &mut RgbImage, g: &FaceGeo, amount: f32, yellow: bool) {
    let k = (amount / 100.0).clamp(0.0, 1.0);
    let ky = if yellow { 1.0 } else { 0.0 };
    let mm = g.at(g.mouth_mid(), 0.0, -0.03);
    let mw = {
        let (a, b) = (g.mouth[0], g.mouth[1]);
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() / g.ed
    };
    if mw < 0.2 {
        return;
    }
    // A closed mouth shows no teeth.
    if let Some(m) = &g.mesh {
        if m.lips_in.area() < (0.04 * g.ed).powi(2) * 4.0 {
            return;
        }
    }
    let r = (g.ed * mw * 0.6).ceil() as i64;
    let (x0, y0) = ((mm.0 as i64 - r).max(0), (mm.1 as i64 - r).max(0));
    let (x1, y1) = ((mm.0 as i64 + r).min(img.width() as i64), (mm.1 as i64 + r).min(img.height() as i64));
    // Mean brightness of the mouth: teeth are what is clearly brighter than lips.
    let mut ys = vec![];
    for y in y0..y1 {
        for x in x0..x1 {
            let pt = (x as f32 + 0.5, y as f32 + 0.5);
            let inside = match &g.mesh {
                Some(m) => m.lips_in.sd(pt) < 0.0,
                None => g.ell(pt, mm, mw * 0.5, 0.2) <= 1.0,
            };
            if inside {
                let p = img.get_pixel(x as u32, y as u32);
                ys.push(ycc(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0).0);
            }
        }
    }
    if ys.len() < 10 {
        return;
    }
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = ys[ys.len() / 2];
    for y in y0..y1 {
        for x in x0..x1 {
            let pt = (x as f32 + 0.5, y as f32 + 0.5);
            let place = match &g.mesh {
                Some(m) => m.lips_in.mask(pt, 0.0, 0.015 * g.ed),
                None => 1.0 - smoothstep(0.7, 1.0, g.ell(pt, mm, mw * 0.5, 0.2)),
            };
            if place <= 0.0 {
                continue;
            }
            let p = img.get_pixel(x as u32, y as u32);
            let (yy, cb, cr) = ycc(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
            let tooth = smoothstep(med, med + 0.12, yy) * (1.0 - smoothstep(0.05, 0.11, cr));
            let t = place * tooth * k;
            let ty = place * tooth * ky;
            if t <= 0.0 && ty <= 0.0 {
                continue;
            }
            // Yellow is negative Cb: bring it back to neutral; whitening lifts brightness.
            let cb2 = if cb < 0.0 { cb * (1.0 - 0.8 * ty.max(t * 0.4)) } else { cb };
            let cr2 = cr * (1.0 - 0.3 * ty.max(t * 0.3));
            let y2 = yy + (1.0 - yy) * 0.28 * t;
            let (r2, g2, b2) = rgb_of(y2, cb2, cr2);
            img.put_pixel(x as u32, y as u32, image::Rgb([to_u8(r2), to_u8(g2), to_u8(b2)]));
        }
    }
}

/// Rosier, fuller-looking lips.
fn retouch_lips(img: &mut RgbImage, g: &FaceGeo, amount: f32) {
    let k = (amount / 100.0).clamp(0.0, 1.0);
    let mm = g.at(g.mouth_mid(), 0.0, -0.02);
    let mw = {
        let (a, b) = (g.mouth[0], g.mouth[1]);
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() / g.ed
    };
    if mw < 0.2 {
        return;
    }
    let r = (g.ed * mw * 0.7).ceil() as i64;
    let (x0, y0) = ((mm.0 as i64 - r).max(0), (mm.1 as i64 - r).max(0));
    let (x1, y1) = ((mm.0 as i64 + r).min(img.width() as i64), (mm.1 as i64 + r).min(img.height() as i64));
    for y in y0..y1 {
        for x in x0..x1 {
            let pt = (x as f32 + 0.5, y as f32 + 0.5);
            let place = match &g.mesh {
                Some(m) => m.lips_out.mask(pt, 0.0, 0.02 * g.ed) * (1.0 - m.lips_in.mask(pt, 0.0, 0.015 * g.ed)),
                None => 1.0 - smoothstep(0.6, 1.0, g.ell(pt, mm, mw * 0.6, 0.3)),
            };
            if place <= 0.0 {
                continue;
            }
            let p = img.get_pixel(x as u32, y as u32);
            let (yy, cb, cr) = ycc(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
            // Lips are redder than skin; teeth and the dark inside are left alone.
            let lip = smoothstep(0.045, 0.09, cr) * smoothstep(0.12, 0.25, yy);
            let t = place * lip * k;
            if t <= 0.0 {
                continue;
            }
            let cr2 = cr * (1.0 + 0.35 * t);
            let cb2 = cb + 0.01 * t;
            // A touch of gloss on the brightest part.
            let y2 = yy + smoothstep(0.45, 0.75, yy) * 0.06 * t;
            let (r2, g2, b2) = rgb_of(y2, cb2, cr2);
            img.put_pixel(x as u32, y as u32, image::Rgb([to_u8(r2), to_u8(g2), to_u8(b2)]));
        }
    }
}

/// Crisper eyes, brows, lips and hairline: sharpen the face but not its skin.
fn sharpen_face(img: &mut RgbImage, g: &FaceGeo, amount: f32) {
    let k = (amount / 100.0).clamp(0.0, 1.0);
    let Some((x0, y0, w, h)) = g.region(img.width(), img.height()) else { return };
    let Some(tone) = skin_tone(img, g) else { return };
    let z = skin_mask(img, g, &tone, (x0, y0, w, h), None);
    let ch = planes_of(img, x0, y0, w, h);
    let r = (g.ed * 0.025).round().max(1.0) as usize;
    let f = &g.face;
    let fc = (f.x + f.w / 2.0, f.y + f.h * 0.45);
    for c in 0..3 {
        let b = soft_blur(&ch[c], r);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let pt = ((x0 + x) as f32 + 0.5, (y0 + y) as f32 + 0.5);
                let place = (1.0 - smoothstep(0.8, 1.3, g.ell(pt, fc, 1.2, 1.6))) * (1.0 - z.skin.d[i]);
                if place <= 0.01 {
                    continue;
                }
                let mut p = *img.get_pixel(x0 + x, y0 + y);
                p[c] = to_u8(ch[c].d[i] + (ch[c].d[i] - b.d[i]) * 1.2 * k * place);
                img.put_pixel(x0 + x, y0 + y, p);
            }
        }
    }
}

/// Local translation warp: what was at `c` moves by `m`, fading smoothly to nothing at radius `rr`.
/// (Gustafsson's liquify falloff is not used: for a push much shorter than the radius it moves
/// the whole disc by `m` and stops dead at its rim, which tears a circle into the photo.)
pub fn push(img: &mut RgbImage, c: (f32, f32), m: (f32, f32), rr: f32) {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let m2 = m.0 * m.0 + m.1 * m.1;
    if m2 < 1e-4 || rr < 2.0 {
        return;
    }
    let r2 = rr * rr;
    let (bx0, by0) = (((c.0 - rr) as i64).max(0), ((c.1 - rr) as i64).max(0));
    let (bx1, by1) = (((c.0 + rr) as i64 + 1).min(w), ((c.1 + rr) as i64 + 1).min(h));
    if bx1 <= bx0 || by1 <= by0 {
        return;
    }
    // Sample from a copy of just this area (with a margin as far as the push).
    let pad = (m2.sqrt().ceil() as i64) + 2;
    let (cx0, cy0) = ((bx0 - pad).max(0), (by0 - pad).max(0));
    let (cx1, cy1) = ((bx1 + pad).min(w), (by1 + pad).min(h));
    let cur = image::imageops::crop_imm(img, cx0 as u32, cy0 as u32, (cx1 - cx0) as u32, (cy1 - cy0) as u32).to_image();
    for y in by0..by1 {
        for x in bx0..bx1 {
            let (dx, dy) = (x as f32 + 0.5 - c.0, y as f32 + 0.5 - c.1);
            let d2 = dx * dx + dy * dy;
            if d2 >= r2 {
                continue;
            }
            let f = (1.0 - d2 / r2).powi(2);
            let sx = x as f32 - f * m.0 - cx0 as f32;
            let sy = y as f32 - f * m.1 - cy0 as f32;
            img.put_pixel(x as u32, y as u32, sample(&cur, sx, sy));
        }
    }
}

fn sample(img: &RgbImage, x: f32, y: f32) -> image::Rgb<u8> {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let x = x.clamp(0.0, w - 1.0);
    let y = y.clamp(0.0, h - 1.0);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(img.width() - 1), (y0 + 1).min(img.height() - 1));
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    let mut o = [0u8; 3];
    for k in 0..3 {
        let top = a[k] as f32 * (1.0 - tx) + b[k] as f32 * tx;
        let bot = c[k] as f32 * (1.0 - tx) + d[k] as f32 * tx;
        o[k] = (top * (1.0 - ty) + bot * ty + 0.5).clamp(0.0, 255.0) as u8;
    }
    image::Rgb(o)
}

/// Vibrance and greener greens, per pixel.
fn colour_pass(img: &mut RgbImage, s: &Settings) {
    let sat = (s.saturation / 100.0).clamp(-1.0, 1.0);
    let gr = (s.greens / 100.0).clamp(-1.0, 1.0);
    if sat == 0.0 && gr == 0.0 {
        return;
    }
    for p in img.pixels_mut() {
        let (r, g, b) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let (yy, mut cb, mut cr) = ycc(r, g, b);
        let chroma = (cb * cb + cr * cr).sqrt();
        // Skin (orange-ish: cr > 0, cb < 0, cr ≈ −cb) is protected from vibrance.
        let skin = if cr > 0.0 && cb < 0.0 { smoothstep(0.5, 0.1, ((cr + cb) / (cr - cb)).abs()) } else { 0.0 };
        if sat != 0.0 {
            let f = 1.0 + sat * (1.0 - smoothstep(0.05, 0.25, chroma)) * (1.0 - 0.7 * skin) * if sat > 0.0 { 0.9 } else { 1.0 };
            cb *= f;
            cr *= f;
        }
        let (mut r2, mut g2, mut b2) = rgb_of(yy, cb, cr);
        if gr != 0.0 {
            // Foliage: green above red and blue (yellow-green too).
            let w = smoothstep(0.0, 0.08, g - r.max(b) + 0.03);
            let k = gr * w;
            // Yellow-green to fresh green, deeper.
            r2 -= 0.10 * k * g2.max(0.2);
            g2 -= 0.01 * k;
            b2 -= 0.04 * k * g2.max(0.2);
        }
        p.0 = [to_u8(r2), to_u8(g2), to_u8(b2)];
    }
}

// ------------------------------------------------------------------ body and hair

/// A squeeze across a limb or the waist: points within `rr` of the segment from `a` to `b`
/// are drawn in toward it, most near the middle of `rr`, so the contour comes in and the
/// background beside it bends smoothly. `side` 0 works on both sides of the axis; +1 or −1
/// only on one (`side · d > 0`, `d` along the normal): one contour of a limb, the outer one,
/// so the other side (a waist beside an arm, the other leg) is not pushed out.
struct Squeeze {
    a: (f32, f32),
    u: (f32, f32),
    n: (f32, f32),
    len: f32,
    rr: f32,
    k: f32,
    side: f32,
}

impl Squeeze {
    fn new(a: (f32, f32), b: (f32, f32), rr: f32, k: f32, side: f32) -> Option<Squeeze> {
        let (lx, ly) = (b.0 - a.0, b.1 - a.1);
        let len = (lx * lx + ly * ly).sqrt();
        if len < 4.0 || rr < 2.0 || k <= 0.0 {
            return None;
        }
        let u = (lx / len, ly / len);
        Some(Squeeze { a, u, n: (-u.1, u.0), len, rr, k, side })
    }

    /// The side of the axis away from `from` (a limb's outer contour).
    fn away_from(a: (f32, f32), b: (f32, f32), from: (f32, f32)) -> f32 {
        let (lx, ly) = (b.0 - a.0, b.1 - a.1);
        let m = ((a.0 + b.0) / 2.0 - from.0, (a.1 + b.1) / 2.0 - from.1);
        if -ly * m.0 + lx * m.1 >= 0.0 { 1.0 } else { -1.0 }
    }

    /// Where the picture at `q` comes from, as an offset from `q`. The warp never folds (it
    /// would only from k = 1.25).
    fn off(&self, q: (f32, f32)) -> (f32, f32) {
        let rel = (q.0 - self.a.0, q.1 - self.a.1);
        let t = (rel.0 * self.u.0 + rel.1 * self.u.1) / self.len;
        if !(-0.15..=1.15).contains(&t) {
            return (0.0, 0.0);
        }
        let d = rel.0 * self.n.0 + rel.1 * self.n.1;
        if d.abs() >= self.rr {
            return (0.0, 0.0);
        }
        let along = smoothstep(-0.15, 0.2, t) * (1.0 - smoothstep(0.8, 1.15, t));
        let fall = (1.0 - (d / self.rr).powi(2)).powi(2);
        let one = if self.side == 0.0 { 1.0 } else { smoothstep(-0.1 * self.rr, 0.1 * self.rr, self.side * d) };
        let m = d * self.k * along * fall * one;
        (self.n.0 * m, self.n.1 * m)
    }

    /// The most it moves anything: d · (1 − (d/rr)²)² peaks at 0.286 rr.
    fn reach(&self) -> f32 {
        0.3 * self.k * self.rr
    }

    /// The box it can move, in picture pixels: [x0, y0, x1, y1].
    fn bounds(&self) -> [f32; 4] {
        let b = (self.a.0 + self.u.0 * self.len, self.a.1 + self.u.1 * self.len);
        let pad = self.rr + 0.15 * self.len + 3.0;
        [self.a.0.min(b.0) - pad, self.a.1.min(b.1) - pad, self.a.0.max(b.0) + pad, self.a.1.max(b.1) + pad]
    }
}

/// A limb kept whole through a squeeze meant for something else (an arm beside the waist):
/// within `r` of the segment from `a` to `b` everything moves as the limb's axis does, so it
/// is carried along, never stretched. Beyond `r` the limb's move fades into the squeeze's own
/// over a band five times as wide as the two differ, so what lies around the limb (the
/// background beside an arm, the gap to the waist) is drawn out gently, never smeared (a
/// narrow band left a smeared shelf beside a forearm).
#[derive(Clone)]
struct Keep {
    a: (f32, f32),
    b: (f32, f32),
    r: f32,
}

impl Keep {
    /// The distance from `q` to the limb's axis, and the nearest point of it.
    fn near(&self, q: (f32, f32)) -> (f32, (f32, f32)) {
        let (lx, ly) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
        let l2 = (lx * lx + ly * ly).max(1e-6);
        let t = (((q.0 - self.a.0) * lx + (q.1 - self.a.1) * ly) / l2).clamp(0.0, 1.0);
        let c = (self.a.0 + lx * t, self.a.1 + ly * t);
        (((q.0 - c.0).powi(2) + (q.1 - c.1).powi(2)).sqrt(), c)
    }

    /// The band over which a difference of `m` pixels between two moves fades.
    fn band(&self, m: f32) -> f32 {
        (0.6 * self.r).max(5.0 * m)
    }
}

/// Where the picture at `q` comes from, as an offset from `q`, for a squeeze that carries
/// the limbs in `keep` whole.
fn squeeze_off(sq: &Squeeze, keep: &[Keep], q: (f32, f32)) -> (f32, f32) {
    let mut o = sq.off(q);
    for kp in keep {
        let (d, c) = kp.near(q);
        let oc = sq.off(c);
        let wk = 1.0 - smoothstep(kp.r, kp.r + kp.band(((o.0 - oc.0).powi(2) + (o.1 - oc.1).powi(2)).sqrt()), d);
        if wk > 0.0 {
            o = (o.0 + (oc.0 - o.0) * wk, o.1 + (oc.1 - o.1) * wk);
        }
    }
    o
}

/// Stretch everything below `top` taller by `f` (the bottom edge goes out of the frame).
fn stretch_down(img: &mut RgbImage, top: f32, f: f32) {
    if f <= 1.0 {
        return;
    }
    let cur = img.clone();
    let h = img.height();
    let t0 = top.max(0.0) as u32;
    for y in t0..h {
        let sy = top + (y as f32 + 0.5 - top) / f - 0.5;
        for x in 0..img.width() {
            img.put_pixel(x, y, sample(&cur, x as f32, sy));
        }
    }
}

/// Body shape from the pose landmarks, applied at once (the render keeps it with the face's
/// moves in one `Reshape`).
#[cfg(test)]
fn reshape_body(img: &mut RgbImage, sk: &crate::pose::Skeleton, s: &Settings) {
    let mut r = Reshape::default();
    reshape::body_moves(&mut r, sk, s, img.width() as f32, img.height() as f32);
    r.apply(img, None, None);
}

/// Hair around one face: smoother, and stray strands against the background taken away.
fn retouch_hair(img: &mut RgbImage, g: &FaceGeo, person: &Plane, s: &Settings) {
    let ks = (s.hair_smooth / 100.0).clamp(0.0, 1.0);
    let kf = (s.hair_flyaway / 100.0).clamp(0.0, 1.0);
    let Some(tone) = skin_tone(img, g) else { return };
    let f = &g.face;
    let c = (f.x + f.w / 2.0, f.y + f.h * 0.45);
    let rr = f.w.max(f.h) * 1.5;
    let (w, h) = (img.width(), img.height());
    let x0 = (c.0 - rr).max(0.0) as u32;
    let y0 = (c.1 - rr).max(0.0) as u32;
    let x1 = ((c.0 + rr) as u32).min(w);
    let y1 = ((c.1 + rr) as u32).min(h);
    if x1 <= x0 + 8 || y1 <= y0 + 8 {
        return;
    }
    let (rw, rh) = (x1 - x0, y1 - y0);
    let ch = planes_of(img, x0, y0, rw, rh);
    let mm = g.mouth_mid();
    let n = (rw * rh) as usize;
    let mut hair = Plane::new(rw as usize, rh as usize, 0.0);
    let mut stray = Plane::new(rw as usize, rh as usize, 0.0);
    let mut bgw = Plane::new(rw as usize, rh as usize, 0.0);
    for y in 0..rh {
        for x in 0..rw {
            let i = (y * rw + x) as usize;
            let pt = ((x0 + x) as f32 + 0.5, (y0 + y) as f32 + 0.5);
            let dd = ((pt.0 - c.0).powi(2) + (pt.1 - c.1).powi(2)).sqrt() / rr;
            let place = 1.0 - smoothstep(0.75, 1.0, dd);
            // Above the mouth (hair is on top and the sides of the head).
            let up = ((pt.0 - mm.0) * g.uy.0 + (pt.1 - mm.1) * g.uy.1) / g.ed;
            let top = smoothstep(-0.2, 0.3, up);
            let pa = person.d[(y0 + y) as usize * person.w + (x0 + x) as usize];
            let lum = 0.299 * ch[0].d[i] + 0.587 * ch[1].d[i] + 0.114 * ch[2].d[i];
            let dark = 1.0 - smoothstep(tone.y_mean - 0.2, tone.y_mean - 0.05, lum);
            hair.d[i] = place * top * smoothstep(0.4, 0.8, pa) * dark;
            stray.d[i] = place * top * smoothstep(0.02, 0.08, pa) * (1.0 - smoothstep(0.3, 0.65, pa));
            bgw.d[i] = (1.0 - pa).powi(4);
        }
    }
    let r_s = (g.ed * 0.06).round().max(2.0) as usize;
    let r_b = (g.ed * 0.25).round().max(3.0) as usize;
    let wb = soft_blur(&bgw, r_b);
    let mut out = ch.clone();
    for c in 0..3 {
        if ks > 0.0 {
            let sm = guided(&ch[c], &ch[c], r_s, 0.03f32.powi(2));
            for i in 0..n {
                out[c].d[i] += (sm.d[i] - out[c].d[i]) * hair.d[i] * ks * 0.85;
            }
        }
        if kf > 0.0 {
            let bg = soft_blur(&ch[c].map2(&bgw, |v, m| v * m), r_b);
            for i in 0..n {
                if stray.d[i] > 0.0 && wb.d[i] > 1e-3 {
                    out[c].d[i] += (bg.d[i] / wb.d[i] - out[c].d[i]) * stray.d[i] * kf;
                }
            }
        }
    }
    for y in 0..rh {
        for x in 0..rw {
            let i = (y * rw + x) as usize;
            if hair.d[i] > 0.0 || stray.d[i] > 0.0 {
                img.put_pixel(x0 + x, y0 + y, image::Rgb([to_u8(out[0].d[i]), to_u8(out[1].d[i]), to_u8(out[2].d[i])]));
            }
        }
    }
}

// ------------------------------------------------------------------ background

/// Bring a low-resolution person mask (0–1) up to the picture's size, following its edges (hair).
pub fn refine_mask(img: &RgbImage, low: &Plane) -> Plane {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let up = low.resize(w, h);
    let guide = gray_of(img);
    let r = ((w.max(h) as f32) / 300.0).round().clamp(2.0, 24.0) as usize;
    let mut a = guided(&guide, &up, r, 1e-3);
    for v in a.d.iter_mut() {
        *v = smoothstep(0.08, 0.92, *v);
    }
    a
}

fn apply_background(img: &mut RgbImage, alpha: &Plane, s: &Settings) -> Option<GrayImage> {
    let (w, h) = (img.width(), img.height());
    match s.background {
        Background::Keep => None,
        Background::Transparent => Some(GrayImage::from_fn(w, h, |x, y| image::Luma([to_u8(alpha.d[(y * w + x) as usize])]))),
        Background::Color => {
            let c = s.bg_rgb();
            for (i, p) in img.pixels_mut().enumerate() {
                let a = alpha.d[i];
                for k in 0..3 {
                    p[k] = to_u8(p[k] as f32 / 255.0 * a + c[k] * (1.0 - a));
                }
            }
            None
        }
        Background::Blur => {
            let k = (s.bg_blur / 100.0).clamp(0.0, 1.0);
            let r = ((w.max(h) as f32) * (0.003 + 0.022 * k)).round().max(1.0) as usize;
            // Blur only the background so the person does not bleed into it as a halo.
            let bgw = Plane { w: w as usize, h: h as usize, d: alpha.d.iter().map(|a| (1.0 - a).powi(2)).collect() };
            let wb = soft_blur(&bgw, r);
            let ch = planes_of(img, 0, 0, w, h);
            let mut blurred = vec![];
            for p in ch.iter() {
                blurred.push(soft_blur(&p.map2(&bgw, |v, m| v * m), r));
            }
            for (i, p) in img.pixels_mut().enumerate() {
                let a = alpha.d[i];
                let wt = wb.d[i];
                for c in 0..3 {
                    let b = if wt > 1e-3 { blurred[c].d[i] / wt } else { ch[c].d[i] };
                    p[c] = to_u8(ch[c].d[i] * a + b * (1.0 - a));
                }
            }
            None
        }
    }
}

// ------------------------------------------------------------------ the whole edit

/// Where each face is, with what else is known about it.
fn face_geos(faces: &[RawFace], extras: &[FaceExtra]) -> Vec<FaceGeo> {
    faces
        .iter()
        .enumerate()
        .filter_map(|(fi, f)| {
            let mut g = FaceGeo::new(f)?;
            g.fi = fi;
            if let Some(x) = extras.get(fi) {
                if !x.mesh.is_empty() {
                    g = g.with_mesh(&x.mesh);
                }
                g.parse = x.parse.clone().filter(|p| parse_sees_face(p, &g));
                g.glasses = x.glasses.clone();
            }
            Some(g)
        })
        .collect()
}

/// Whether the segmenter found this face's skin at all. On a small face behind glasses (the back
/// rows of a hall) it can call the whole face background, and trusted, it left those faces
/// untouched: then the colour tests decide alone, as for a face it never saw.
fn parse_sees_face(p: &Parse, g: &FaceGeo) -> bool {
    let em = g.eye_mid();
    let spots = [
        g.at(g.eyes[0], -0.08, -0.45),
        g.at(g.eyes[1], 0.08, -0.45),
        g.at(em, 0.0, 0.42),
        ((em.0 + g.nose.0) / 2.0, (em.1 + g.nose.1) / 2.0),
        g.at(g.mouth_mid(), 0.0, -0.35),
    ];
    let v: Vec<f32> = spots.iter().filter_map(|pt| p.at(*pt)).map(|q| q[P_FACE] + q[P_BODY]).collect();
    if v.is_empty() {
        return false;
    }
    let m = v.iter().sum::<f32>() / v.len() as f32;
    if std::env::var("RT_DEBUG").is_ok() {
        eprintln!("parse sees face {:.0}: {m:.2}", g.face.x);
    }
    m > 0.35
}

/// Which of `faces` is the head of body `sk`: the one around its nose, else the nearest.
fn body_face(sk: &crate::pose::Skeleton, faces: &[RawFace]) -> Option<usize> {
    let nose = sk.pts.first()?;
    let d = |f: &RawFace| {
        let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        ((nose.x - cx) / f.w.max(1.0)).hypot((nose.y - cy) / f.h.max(1.0))
    };
    faces.iter().enumerate().min_by(|a, b| d(a.1).total_cmp(&d(b.1))).filter(|(_, f)| d(f) < 1.5).map(|(i, _)| i)
}

/// The skin models take a second or two a face: the biggest few faces only.
fn big_faces(geos: &[FaceGeo]) -> Vec<usize> {
    let mut v: Vec<usize> = (0..geos.len()).filter(|k| geos[*k].ed > 16.0).collect();
    v.sort_by(|a, b| geos[*b].ed.partial_cmp(&geos[*a].ed).unwrap_or(std::cmp::Ordering::Equal));
    v.truncate(4);
    v
}

fn person_at<'a>(img: &RgbImage, person: Option<&'a Plane>) -> Option<&'a Plane> {
    person.filter(|p| p.w == img.width() as usize && p.h == img.height() as usize)
}

/// The first part of an edit, the slow one: the AI fills blemishes and moles, and takes the glare
/// off glasses, on the untouched colours. It depends on the picture, the person mask, `blemish`,
/// `blemish_body` and `glasses_glare` only, so the app keeps it while the other sliders move
/// (see `render_staged`).
pub fn ai_fill_pass(img: &RgbImage, faces: &[RawFace], extras: &[FaceExtra], person: Option<&Plane>, s: &Settings, ai: &dyn Inpainter) -> RgbImage {
    let person = person_at(img, person);
    let mut out = img.clone();
    if s.any(|x| x.blemish > 0.0 || x.blemish_body > 0.0 || x.glasses_glare > 0.0) {
        let geos = face_geos(faces, extras);
        let big = big_faces(&geos);
        for (k, g) in geos.iter().enumerate() {
            let fs = s.face(g.fi);
            // Glasses first: a glare spot is gone before the skin is searched for marks.
            if g.ed > 14.0 && fs.glasses_glare > 0.0 {
                glare::glare(&mut out, g, fs.glasses_glare / 100.0, Some(ai));
            }
            if g.ed > 14.0 && (fs.blemish > 0.0 || fs.blemish_body > 0.0) {
                ai_blemishes(&mut out, g, fs, person, ai, big.contains(&k));
            }
        }
    }
    out
}

/// The second AI part: the skin model's light and shade over `filled` (what `ai_fill_pass`
/// gave), on the untouched colours as it was trained. Depends on `skin_ai` as well.
pub fn ai_skin_pass(filled: &RgbImage, faces: &[RawFace], extras: &[FaceExtra], s: &Settings, ai: &dyn Inpainter) -> RgbImage {
    let mut out = filled.clone();
    // The model's own layer is mild: the slider's 70 (the presets) is about twice it, which
    // stayed clean on every test face; 100 is three times, where a jaw shadow starts to flatten.
    if s.any(|x| x.skin_ai > 0.0) {
        let geos = face_geos(faces, extras);
        for k in big_faces(&geos) {
            let amount = s.face(geos[k].fi).skin_ai;
            if amount > 0.0 {
                ai_skin(&mut out, &geos[k], amount * 0.03, ai);
            }
        }
    }
    out
}

/// Whether reshaping `s` asks for keeps the background as shot: the person mask and the
/// inpainter's background plate are needed for it (see `plate`).
pub fn keeps_background(s: &Settings) -> bool {
    s.keep_bg && s.background == Background::Keep && s.any(|x| x.moves_shape())
}

/// Every face and body move of `s` on a picture of `w` × `h` (faces first, in their order, then
/// the body of the surest skeleton, with the settings of the face it carries).
pub fn reshape_of(w: u32, h: u32, faces: &[RawFace], extras: &[FaceExtra], bodies: &[crate::pose::Skeleton], s: &Settings) -> Reshape {
    let mut r = Reshape::default();
    if s.any(|x| x.face_shape()) {
        for g in face_geos(faces, extras) {
            let fs = s.face(g.fi);
            if fs.face_shape() {
                reshape::face_moves(&mut r, &g, fs);
            }
        }
    }
    if s.any(|x| x.needs_body()) {
        if let Some(sk) = bodies.iter().max_by(|a, b| a.conf.partial_cmp(&b.conf).unwrap_or(std::cmp::Ordering::Equal)) {
            // The body gets the settings of the face it carries.
            let bs = body_face(sk, faces).map(|i| s.face(i)).unwrap_or(s);
            if bs.needs_body() {
                reshape::body_moves(&mut r, sk, bs, w as f32, h as f32);
            }
        }
    }
    r
}

/// Apply `s` to `img`. `faces` are in `img` pixels; `person` is the person mask at `img` size
/// (only needed for a background change).
/// `extras[i]` is what else is known about `faces[i]` (mesh, skin map); may be shorter.
/// `ai` fills blemishes and moles when given (else they are blended away from the skin around),
/// and with `person` the background behind a reshaped person.
pub fn render(img: &RgbImage, faces: &[RawFace], extras: &[FaceExtra], bodies: &[crate::pose::Skeleton], person: Option<&Plane>, s: &Settings, ai: Option<&dyn Inpainter>) -> Rendered {
    let staged = match ai {
        Some(ai) => {
            let filled = ai_fill_pass(img, faces, extras, person, s, ai);
            ai_skin_pass(&filled, faces, extras, s, ai)
        }
        None => img.clone(),
    };
    let bg = match (ai, person) {
        (Some(ai), Some(pm)) if keeps_background(s) => {
            let moves = reshape_of(img.width(), img.height(), faces, extras, bodies, s);
            plate(img, pm, &moves, ai, &mut PlateTiles::default(), false)
        }
        _ => None,
    };
    render_staged(img, staged, faces, extras, bodies, person, bg.as_ref(), s)
}

/// The rest of an edit, after the AI parts: `staged` is what `ai_skin_pass` gave (or `img`
/// itself without the AI), `img` the untouched picture. `plate`: the background behind the
/// people (made from `img`), for reshaping that keeps the background as shot.
#[allow(clippy::too_many_arguments)]
pub fn render_staged(img: &RgbImage, staged: RgbImage, faces: &[RawFace], extras: &[FaceExtra], bodies: &[crate::pose::Skeleton], person: Option<&Plane>, plate: Option<&Plate>, s: &Settings) -> Rendered {
    render_staged_or_stop(img, staged, faces, extras, bodies, person, plate, s, &|| false).expect("never stopped")
}

/// [`render_staged`] that gives up between its steps (None) once `stop` says so: a big render
/// nobody waits for any more frees the processor for the next one.
#[allow(clippy::too_many_arguments)]
pub fn render_staged_or_stop(img: &RgbImage, staged: RgbImage, faces: &[RawFace], extras: &[FaceExtra], bodies: &[crate::pose::Skeleton], person: Option<&Plane>, plate: Option<&Plate>, s: &Settings, stop: &dyn Fn() -> bool) -> Option<Rendered> {
    let person = person_at(img, person);
    let mut out = staged;
    if stop() {
        return None;
    }
    // Noise first, before any curve or skin step makes it stronger or smears it.
    crate::denoise::denoise(&mut out, s.denoise, s.denoise_color);
    // Clothes next, on the colours as shot (the faces find them), each person's as much as
    // their own settings say.
    if s.any(|x| x.fabric > 0.0) {
        if stop() {
            return None;
        }
        let parts: Vec<(&RawFace, &Parse, f32)> = faces.iter().zip(extras).enumerate().filter_map(|(i, (f, x))| Some((f, x.clothes.as_deref()?, s.face(i).fabric / 100.0))).collect();
        crate::fabric::iron_each(&mut out, &parts, person);
    }
    if stop() {
        return None;
    }
    let geos = face_geos(faces, extras);
    // A learned look stands for the other app's whole colour work: it goes first. Skin takes
    // its own table where the face parser sees skin.
    if let Some(l) = &s.lut {
        let amount = s.look_amount / 100.0;
        let cover = s.lut_skin.as_ref().and_then(|_| SkinCover::new(geos.iter().filter_map(|g| g.parse.as_deref())));
        match (&s.lut_skin, cover) {
            (Some(k), Some(c)) => l.apply_mixed(&mut out, amount, k, |x, y| c.at(x, y)),
            _ => l.apply(&mut out, amount),
        }
    }
    // A colour match from one sample photo: worked out from this photo's own colours, then skin
    // moved on its own toward the sample's skin.
    let mut matched = None;
    if let Some(style) = &s.style {
        let amount = (s.look_amount / 100.0).clamp(0.0, 1.0);
        let cover = SkinCover::new(geos.iter().filter_map(|g| g.parse.as_deref()));
        let skin_fn = cover.as_ref().map(|c| move |x: u32, y: u32| c.at(x, y));
        let d = match &skin_fn {
            Some(f) => crate::develop::fit(img, style, Some(f as &dyn Fn(u32, u32) -> f32)),
            None => crate::develop::fit(img, style, None),
        };
        let d = d.scaled(amount);
        if let Some(c) = &cover {
            let mut skin = out.clone();
            crate::develop::apply(&mut skin, &crate::develop::for_skin(&d));
            crate::develop::apply(&mut out, &d);
            let w = out.width();
            out.as_mut().par_chunks_mut(w as usize * 3).zip(skin.as_raw().par_chunks(w as usize * 3)).enumerate().for_each(|(y, (row, srow))| {
                for (x, (p, q)) in row.chunks_exact_mut(3).zip(srow.chunks_exact(3)).enumerate() {
                    let k = c.at(x as u32, y as u32);
                    if k > 0.0 {
                        for ch in 0..3 {
                            p[ch] = (p[ch] as f32 + (q[ch] as f32 - p[ch] as f32) * k).round() as u8;
                        }
                    }
                }
            });
        } else {
            crate::develop::apply(&mut out, &d);
        }
        if let Some(c) = &cover {
            if let Some(now) = crate::develop::skin_mean(&out, |x, y| c.at(x, y)) {
                crate::develop::pull_skin(&mut out, style, now, amount, |x, y| c.at(x, y));
            }
        }
        matched = Some(d);
    }
    let tone = (!s.tone_is_identity()).then(|| tone_luts(img, s));
    if let Some(lut) = &tone {
        for p in out.pixels_mut() {
            for c in 0..3 {
                p[c] = lut[c][p[c] as usize];
            }
        }
    }
    colour_pass(&mut out, s);
    crate::develop::apply_colour(&mut out, &s.dev);
    if s.any(|x| x.needs_faces()) {
        for g in geos.iter() {
            if stop() {
                return None;
            }
            // Each face with its own settings (a person marked in the album), else the photo's.
            let s = s.face(g.fi);
            // What the AI left (spots right by the eyes, lips, nose) the skin step still softens.
            if s.skin_work() {
                retouch_skin(&mut out, g, s, person);
            }
            if g.ed > 14.0 {
                if s.lips > 0.0 {
                    retouch_lips(&mut out, &g, s.lips);
                }
                if s.eyes > 0.0 {
                    retouch_eyes(&mut out, &g, s.eyes);
                }
                if s.red_veins > 0.0 {
                    makeup::red_veins(&mut out, &g, s.red_veins);
                }
                if s.teeth > 0.0 || s.teeth_yellow {
                    retouch_teeth(&mut out, &g, s.teeth, s.teeth_yellow);
                }
                if s.sharpen > 0.0 {
                    sharpen_face(&mut out, &g, s.sharpen);
                }
                // Make-up last, over the finished skin, eyes and lips.
                if s.makeup() {
                    makeup::makeup(&mut out, &g, s);
                }
            }
            if let (true, Some(pm)) = (s.needs_hair(), person) {
                retouch_hair(&mut out, &g, pm, s);
            }
        }
    }
    if stop() {
        return None;
    }
    // The background before the moves: they carry the person (and a cut-out's edge) along.
    let mut alpha = match person {
        Some(a) if s.needs_mask() => apply_background(&mut out, a, s),
        _ => None,
    };
    // Face and body moves last, all at once. With the background kept, the plate behind the
    // people goes through the same colour steps first (not the skin ones: it is background).
    let moves = reshape_of(img.width(), img.height(), faces, extras, bodies, s);
    if !moves.is_empty() {
        if stop() {
            return None;
        }
        let bg = plate.filter(|p| keeps_background(s) && moves.moves() && p.x0 + p.mask.width() <= img.width() && p.y0 + p.mask.height() <= img.height()).map(|p| {
            let mut p = p.clone();
            if let Some(l) = &s.lut {
                l.apply(&mut p.fill, s.look_amount / 100.0);
            }
            if let Some(d) = &matched {
                crate::develop::apply(&mut p.fill, d);
            }
            if let Some(lut) = &tone {
                for px in p.fill.pixels_mut() {
                    for c in 0..3 {
                        px[c] = lut[c][px[c] as usize];
                    }
                }
            }
            colour_pass(&mut p.fill, s);
            crate::develop::apply_colour(&mut p.fill, &s.dev);
            p
        });
        moves.apply(&mut out, alpha.as_mut(), bg.as_ref());
    }
    crate::develop::effects(&mut out, &s.dev);
    Some(Rendered { rgb: out, alpha })
}

// ------------------------------------------------------------------ person segmentation

/// File name of the segmentation model inside the models folder.
pub const SEG_MODEL: &str = "u2net_human_seg.onnx";
/// Where it is downloaded from on first use (rembg release, Apache-2.0), and its checksum.
pub const SEG_URL: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0/u2net_human_seg.onnx";
pub const SEG_SHA256: &str = "01eb6a29a5c4d8edb30b56adad9bb3a2a0535338e480724a213e0acfd2d1c73c";
pub const SEG_BYTES: u64 = 175_997_641;
const SEG_SIDE: usize = 320;

#[cfg(feature = "faces")]
pub struct Segmenter {
    model: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>,
}

#[cfg(feature = "faces")]
impl Segmenter {
    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        use tract_onnx::prelude::*;
        let s = SEG_SIDE;
        let model = tract_onnx::onnx().model_for_path(path)?.with_input_fact(0, f32::fact([1, 3, s, s]).into())?.into_optimized()?.into_runnable()?;
        Ok(Self { model })
    }

    /// Person mask, 0–1, at 320 × 320 (stretched like the picture was).
    pub fn person(&self, img: &RgbImage) -> anyhow::Result<Plane> {
        use tract_onnx::prelude::*;
        let s = SEG_SIDE;
        let small = crate::metrics::resize(img, s as u32, s as u32);
        let max = small.pixels().flat_map(|p| p.0).max().unwrap_or(255).max(1) as f32;
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const SD: [f32; 3] = [0.229, 0.224, 0.225];
        let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, 3, s, s), |(_, c, y, x)| (small.get_pixel(x as u32, y as u32)[c] as f32 / max - MEAN[c]) / SD[c]).into();
        let out = self.model.run(tvec!(input.into()))?;
        let v: Vec<f32> = out[0].to_plain_array_view::<f32>()?.iter().copied().collect();
        anyhow::ensure!(v.len() == s * s, "kết quả tách nền sai kích thước");
        let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        let span = (hi - lo).max(1e-6);
        Ok(Plane { w: s, h: s, d: v.iter().map(|x| (x - lo) / span).collect() })
    }
}

/// Download the segmentation model into `dir` (once), checking its size and checksum.
pub fn fetch_seg_model(dir: &std::path::Path, progress: &dyn Fn(u64, u64)) -> anyhow::Result<std::path::PathBuf> {
    use std::io::{Read, Write};
    let dst = dir.join(SEG_MODEL);
    if std::fs::metadata(&dst).map(|m| m.len() == SEG_BYTES).unwrap_or(false) {
        return Ok(dst);
    }
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{SEG_MODEL}.part"));
    let resp = ureq::get(SEG_URL).call().map_err(|e| anyhow::anyhow!("không tải được mô hình tách nền (cần mạng Internet lần đầu): {e}"))?;
    let mut rd = resp.into_reader();
    let mut f = std::fs::File::create(&tmp)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut got = 0u64;
    let mut sha = Sha256::new();
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n])?;
        sha.update(&buf[..n]);
        got += n as u64;
        progress(got, SEG_BYTES);
    }
    f.sync_all()?;
    drop(f);
    let sum = sha.hex();
    if got != SEG_BYTES || sum != SEG_SHA256 {
        let _ = std::fs::remove_file(&tmp);
        anyhow::bail!("mô hình tách nền tải về bị lỗi ({got} byte), thử lại sau");
    }
    std::fs::rename(&tmp, &dst)?;
    Ok(dst)
}

/// A small SHA-256 (no extra crate for one checksum).
pub(crate) struct Sha256 {
    h: [u32; 8],
    buf: Vec<u8>,
    len: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    pub(crate) fn new() -> Self {
        Sha256 { h: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], buf: vec![], len: 0 }
    }

    fn block(&mut self, b: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = self.h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(Self::K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            self.h[i] = self.h[i].wrapping_add(v[i]);
        }
    }

    pub(crate) fn update(&mut self, data: &[u8]) {
        self.len += data.len() as u64;
        self.buf.extend_from_slice(data);
        let full = self.buf.len() / 64 * 64;
        let rest = self.buf.split_off(full);
        let blocks = std::mem::replace(&mut self.buf, rest);
        for c in blocks.chunks(64) {
            self.block(c);
        }
    }

    pub(crate) fn hex(mut self) -> String {
        let bits = self.len * 8;
        let mut pad = vec![0x80u8];
        while (self.buf.len() + pad.len()) % 64 != 56 {
            pad.push(0);
        }
        pad.extend_from_slice(&bits.to_be_bytes());
        let mut tail = std::mem::take(&mut self.buf);
        tail.extend(pad);
        for c in tail.chunks(64) {
            self.block(c);
        }
        self.h.iter().map(|x| format!("{x:08x}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_known() {
        let mut s = Sha256::new();
        s.update(b"abc");
        assert_eq!(s.hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let mut s = Sha256::new();
        for _ in 0..1000 {
            s.update(&[b'a'; 1000]);
        }
        assert_eq!(s.hex(), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    fn box_blur_flat_stays_flat() {
        let p = Plane::new(17, 9, 0.4);
        let b = soft_blur(&p, 5);
        assert!(b.d.iter().all(|v| (v - 0.4).abs() < 1e-5));
    }

    /// The fast blur (running sums, bands of rows on every core) against the plain definition,
    /// small planes and ones big enough to be split, radii past the edges included.
    #[test]
    fn box_blur_matches_plain_mean() {
        for (w, h, r) in [(7, 5, 2), (5, 9, 12), (300, 260, 3), (301, 257, 40), (256, 300, 140)] {
            let p = Plane { w, h, d: (0..w * h).map(|i| ((i * 7919) % 1009) as f32 / 1009.0 - 0.3).collect() };
            let b = box_blur(&p, r);
            for &(x, y) in &[(0, 0), (w - 1, h - 1), (w / 2, h / 3), (r.min(w - 1), (h - 1).min(r + 1)), (w - 1, 0)] {
                let (x0, x1, y0, y1) = (x.saturating_sub(r), (x + r).min(w - 1), y.saturating_sub(r), (y + r).min(h - 1));
                let mut sum = 0f64;
                for yy in y0..=y1 {
                    for xx in x0..=x1 {
                        sum += p.at(xx, yy) as f64;
                    }
                }
                let want = sum / ((x1 - x0 + 1) * (y1 - y0 + 1)) as f64;
                assert!((b.at(x, y) as f64 - want).abs() < 1e-5, "{w}x{h} r{r} at {x},{y}: {} vs {want}", b.at(x, y));
            }
        }
    }

    #[test]
    fn guided_keeps_edges() {
        let mut p = Plane::new(40, 10, 0.0);
        for y in 0..10 {
            for x in 20..40 {
                p.d[y * 40 + x] = 1.0;
            }
        }
        let q = guided(&p, &p, 4, 1e-4);
        assert!(q.at(10, 5) < 0.02 && q.at(30, 5) > 0.98);
    }

    #[test]
    fn identity_settings_change_nothing() {
        let img = RgbImage::from_fn(30, 20, |x, y| image::Rgb([(x * 8) as u8, (y * 12) as u8, 90]));
        let r = render(&img, &[], &[], &[], None, &Settings::default(), None);
        assert_eq!(r.rgb, img);
        assert!(r.alpha.is_none());
    }

    #[test]
    fn colour_background_uses_mask() {
        let img = RgbImage::from_pixel(10, 10, image::Rgb([10, 200, 10]));
        let mut a = Plane::new(10, 10, 0.0);
        a.d[0] = 1.0;
        let s = Settings { background: Background::Color, bg_color: "#ff0000".into(), ..Default::default() };
        let r = render(&img, &[], &[], &[], Some(&a), &s, None);
        assert_eq!(r.rgb.get_pixel(0, 0).0, [10, 200, 10]);
        assert_eq!(r.rgb.get_pixel(5, 5).0, [255, 0, 0]);
    }

    #[test]
    fn tone_luts_are_monotonic() {
        let img = RgbImage::from_fn(64, 64, |x, y| image::Rgb([(x * 3) as u8, (y * 3) as u8, 60]));
        let s = Settings { auto_tone: true, exposure: 30.0, contrast: 40.0, warmth: 20.0, ..Default::default() };
        let l = tone_luts(&img, &s);
        for c in 0..3 {
            assert!(l[c].windows(2).all(|w| w[1] >= w[0]));
        }
    }

    /// A stand-in skin model whose layer lightens everything a lot.
    struct Dodge;
    impl Inpainter for Dodge {
        fn fill(&self, _: &RgbImage, _: &GrayImage) -> Option<RgbImage> {
            None
        }
        fn skin_layer(&self, _: &RgbImage) -> Option<std::sync::Arc<Vec<f32>>> {
            Some(std::sync::Arc::new(vec![0.95; 3 * GEN_SIDE * GEN_SIDE]))
        }
    }

    /// A face of even skin with pores (a one-pixel checker), a soft darker patch and light
    /// falling off from left to right (the face's shape).
    fn patchy_face() -> (RgbImage, FaceGeo) {
        let img = RgbImage::from_fn(400, 400, |x, y| {
            let pore = if (x + y) % 2 == 0 { 1.03 } else { 0.97 };
            let d2 = (x as f32 - 175.0).powi(2) + (y as f32 - 225.0).powi(2);
            let patch = 1.0 - 0.07 * (-d2 / (2.0 * 5.0f32.powi(2))).exp();
            let shape = 1.0 + 0.1 * (200.0 - x as f32) / 60.0;
            let k = pore * patch * shape;
            image::Rgb([(200.0 * k).min(255.0) as u8, (160.0 * k).min(255.0) as u8, (140.0 * k).min(255.0) as u8])
        });
        let f = RawFace { x: 140.0, y: 130.0, w: 120.0, h: 140.0, score: 0.9, lm: [(170.0, 180.0), (230.0, 180.0), (200.0, 210.0), (175.0, 240.0), (225.0, 240.0)] };
        (img, FaceGeo::new(&f).unwrap())
    }

    fn mean_lum(img: &RgbImage, cx: u32, cy: u32, r: u32) -> f32 {
        let mut s = 0.0;
        let mut n = 0.0;
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                let p = img.get_pixel(x, y);
                s += 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                n += 1.0;
            }
        }
        s / n
    }

    #[test]
    fn dodge_burn_evens_patches_and_keeps_pores_and_shape() {
        let (img, g) = patchy_face();
        let mut out = img.clone();
        let s = Settings { dodge_burn: 100.0, ..Default::default() };
        retouch_skin(&mut out, &g, &s, None);
        // The patch against the skin just around it (the same light), before and after.
        let dip = |im: &RgbImage| 1.0 - mean_lum(im, 175, 225, 1) / ((mean_lum(im, 163, 225, 1) + mean_lum(im, 187, 225, 1)) / 2.0);
        assert!(dip(&img) > 0.05, "test patch {}", dip(&img));
        assert!(dip(&out) < dip(&img) * 0.5, "patch {} → {}", dip(&img), dip(&out));
        // The pores: one-pixel contrast on clear skin stays.
        let pores = |im: &RgbImage| (190..210).map(|x| (im.get_pixel(x, 200)[1] as f32 - im.get_pixel(x + 1, 200)[1] as f32).abs()).sum::<f32>();
        assert!(pores(&out) > pores(&img) * 0.85, "pores {} → {}", pores(&img), pores(&out));
        // The shape: the light still falls off across the face as much as before.
        let fall = |im: &RgbImage| mean_lum(im, 185, 195, 2) - mean_lum(im, 215, 195, 2);
        assert!(fall(&out) > fall(&img) * 0.85, "shape {} → {}", fall(&img), fall(&out));
    }

    #[test]
    fn pores_come_out_finer_and_alike_all_over_the_face() {
        // Skin with coarse open pores on the left half and fine ones on the right.
        let (w, h) = (200usize, 120usize);
        let lum = Plane {
            w,
            h,
            d: (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as f32, (i / w) as f32);
                    let amp = if x < 100.0 { 0.06 } else { 0.015 };
                    0.6 + amp * ((x * 1.1).sin() * (y * 0.9).cos())
                })
                .collect(),
        };
        let mask = Plane::new(w, h, 1.0);
        let (r_mu, r_t) = (1, 4);
        let (f, _) = pore_factor(&lum, &mask, r_mu, r_t, 0.5).unwrap();
        let band = box_blur(&lum, r_mu).map2(&box_blur(&lum, r_t), |a, b| a - b);
        let rms = |x0: usize, x1: usize, k: bool| {
            let mut s = 0.0;
            let mut n = 0.0;
            for y in 20..h - 20 {
                for x in x0..x1 {
                    let i = y * w + x;
                    let v = band.d[i] * if k { f[i] } else { 1.0 };
                    s += v * v;
                    n += 1.0;
                }
            }
            (s / n as f32).sqrt()
        };
        let (c0, f0, c1, f1) = (rms(15, 85, false), rms(115, 185, false), rms(15, 85, true), rms(115, 185, true));
        // The coarse half comes much nearer the fine one, and the fine one keeps its pores (a
        // little stronger, if anything: skin left too smooth reads as smeared). The coarse ones
        // come down by about a fifth, no more: taken further the skin looked «bết» (2026-12-10).
        assert!(c1 / f1 < 0.65 * (c0 / f0), "coarse/fine {} → {}", c0 / f0, c1 / f1);
        assert!(f1 > 0.95 * f0, "fine pores {f0} → {f1}");
        assert!(c1 < c0 * 0.8 && c1 > c0 * 0.6, "coarse pores {c0} → {c1}");
    }

    #[test]
    fn a_nose_ring_or_hair_strand_keeps_its_contrast_while_the_pores_refine() {
        // Fine pores all over, and a dark line 3 px wide down the middle (a ring, a strand).
        let (w, h) = (200usize, 120usize);
        let lum = Plane {
            w,
            h,
            d: (0..w * h)
                .map(|i| {
                    let (x, y) = ((i % w) as f32, (i / w) as f32);
                    if (98.0..101.0).contains(&x) { 0.15 } else { 0.6 + 0.015 * ((x * 1.1).sin() * (y * 0.9).cos()) }
                })
                .collect(),
        };
        let (f, prot) = pore_factor(&lum, &Plane::new(w, h, 1.0), 1, 4, 1.0).unwrap();
        let at = |x: usize| 60 * w + x;
        for x in [95, 99, 103] {
            assert!(f[at(x)] > 0.97 && prot[at(x)] > 0.95, "line at {x}: {} {}", f[at(x)], prot[at(x)]);
        }
        // Away from it the pores are the face's usual ones: kept nearly as they are, not faded.
        let far = (20..60).map(|x| f[at(x)]).sum::<f32>() / 40.0;
        assert!((0.85..1.05).contains(&far), "{far}");
    }

    #[test]
    fn contour_and_glow_follow_the_faces_own_light() {
        // Light on one cheekbone (a soft hump), none on the other.
        let img = RgbImage::from_fn(400, 400, |x, y| {
            let d2 = (x as f32 - 178.0).powi(2) + (y as f32 - 212.0).powi(2);
            let k = 1.0 + 0.12 * (-d2 / (2.0 * 14.0f32.powi(2))).exp();
            image::Rgb([(170.0 * k) as u8, (132.0 * k) as u8, (115.0 * k) as u8])
        });
        let f = RawFace { x: 140.0, y: 130.0, w: 120.0, h: 140.0, score: 0.9, lm: [(170.0, 180.0), (230.0, 180.0), (200.0, 210.0), (175.0, 240.0), (225.0, 240.0)] };
        let g = FaceGeo::new(&f).unwrap();
        let mut out = img.clone();
        let s = Settings { highlight: 100.0, glow: 100.0, ..Default::default() };
        retouch_skin(&mut out, &g, &s, None);
        // The lit cheekbone stands out more from the skin around it: more volume, some sheen.
        let lift = |im: &RgbImage| mean_lum(im, 178, 212, 2) - mean_lum(im, 222, 212, 2);
        assert!(lift(&out) > lift(&img) * 1.1, "cheekbone {} → {}", lift(&img), lift(&out));
        assert!(mean_lum(&out, 178, 212, 2) > mean_lum(&img, 178, 212, 2));
        // Outside the face region nothing moves.
        assert_eq!(out.get_pixel(5, 5), img.get_pixel(5, 5));
    }

    /// A standing person in a 300×400 picture: shoulders at 100, hips at 200, feet at 360.
    fn standing(feet_y: f32) -> crate::pose::Skeleton {
        let mut pts = vec![crate::pose::Point { x: -1.0, y: -1.0, vis: 0.0, pres: 0.0 }; 33];
        let mut put = |i: usize, x: f32, y: f32| pts[i] = crate::pose::Point { x, y, vis: 0.9, pres: 0.9 };
        put(crate::pose::NOSE, 150.0, 50.0);
        put(crate::pose::L_SHOULDER, 180.0, 100.0);
        put(crate::pose::R_SHOULDER, 120.0, 100.0);
        put(crate::pose::L_HIP, 170.0, 200.0);
        put(crate::pose::R_HIP, 130.0, 200.0);
        put(crate::pose::L_KNEE, 170.0, 280.0);
        put(crate::pose::R_KNEE, 130.0, 280.0);
        put(crate::pose::L_ANKLE, 170.0, feet_y);
        put(crate::pose::R_ANKLE, 130.0, feet_y);
        crate::pose::Skeleton { pts, conf: 0.9 }
    }

    /// A red band three rows deep from `line` (down): where does its top end up?
    fn red_row_after(feet_y: f32, s: &Settings, line: u32) -> Option<u32> {
        let mut img = RgbImage::from_fn(300, 400, |_, y| if (line..line + 3).contains(&y) { image::Rgb([255, 0, 0]) } else { image::Rgb([90, 90, 90]) });
        reshape_body(&mut img, &standing(feet_y), s);
        (0..400).find(|&y| img.get_pixel(20, y)[0] > 200)
    }

    #[test]
    fn taller_never_pushes_the_feet_out_of_the_picture() {
        let all = Settings { height: 100.0, long_legs: 100.0, ..Default::default() };
        // Feet close to the bottom: the line under them is still in the picture.
        let y = red_row_after(375.0, &all, 379).expect("the feet stay in the picture");
        assert!(y > 379 && y < 400, "{y}");
        // «Tự nắn dáng» on a half-length shot (no feet): no stretch at all.
        let auto = Settings { body_auto: 100.0, ..Default::default() };
        let mut half = standing(0.0);
        for i in [crate::pose::L_ANKLE, crate::pose::R_ANKLE] {
            half.pts[i].vis = 0.0;
        }
        let mut img = RgbImage::from_fn(300, 400, |_, y| if y == 300 { image::Rgb([255, 0, 0]) } else { image::Rgb([90, 90, 90]) });
        reshape_body(&mut img, &half, &auto);
        assert_eq!((0..400).find(|&y| img.get_pixel(20, y)[0] > 200), Some(300));
        // With room below the feet it does make the person taller.
        let y = red_row_after(300.0, &auto, 310).expect("still in the picture");
        assert!(y > 312, "taller: {y}");
    }

    #[test]
    fn a_white_dress_below_the_face_is_never_body_skin() {
        // A pale face (with the spread of real skin), a bare arm in that colour and a white
        // dress, a little warm as in daylight, below it; no segmenter.
        let noise = |x: u32, y: u32, k: u32| ((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663) ^ k.wrapping_mul(83492791)) % 1000) as f32 / 500.0 - 1.0;
        let skin = |x: u32, y: u32| {
            let (a, b) = (noise(x, y, 1), noise(x, y, 2));
            image::Rgb([(226.0 + 14.0 * a + 8.0 * b) as u8, (196.0 + 14.0 * a) as u8, (182.0 + 14.0 * a - 8.0 * b) as u8])
        };
        let img = RgbImage::from_fn(400, 640, |x, y| {
            let face = ((x as f32 - 200.0) / 60.0).powi(2) + ((y as f32 - 200.0) / 75.0).powi(2) < 1.0;
            if face || ((70..120).contains(&x) && y > 300) {
                skin(x, y)
            } else if y > 300 {
                image::Rgb([236, 233, 229])
            } else {
                image::Rgb([120, 130, 140])
            }
        });
        let f = RawFace { x: 140.0, y: 125.0, w: 120.0, h: 150.0, score: 0.9, lm: [(175.0, 180.0), (225.0, 180.0), (200.0, 210.0), (178.0, 240.0), (222.0, 240.0)] };
        let g = FaceGeo::new(&f).unwrap();
        let tone = skin_tone(&img, &g).unwrap();
        let reg = g.body_region(img.width(), img.height()).unwrap();
        let person = Plane::new(400, 640, 1.0);
        let z = skin_mask(&img, &g, &tone, reg, Some(&person));
        let at = |x: u32, y: u32| z.tone.d[((y - reg.1) * reg.2 + (x - reg.0)) as usize];
        assert!(at(95, 380) > 0.5, "arm {}", at(95, 380));
        assert!(at(220, 380) < 0.05, "dress {}", at(220, 380));
    }

    #[test]
    fn auto_liquify_makes_the_waist_clearly_thinner_without_folding() {
        // A half-length person (no feet, so nothing stretches): a dark torso 48 px wide.
        let mut half = standing(0.0);
        for i in [crate::pose::L_ANKLE, crate::pose::R_ANKLE, crate::pose::L_KNEE, crate::pose::R_KNEE] {
            half.pts[i].vis = 0.0;
        }
        let width = |s: &Settings| {
            let mut img = RgbImage::from_fn(300, 400, |x, y| if (126..174).contains(&x) && (100..200).contains(&y) { image::Rgb([60, 50, 45]) } else { image::Rgb([220, 220, 220]) });
            reshape_body(&mut img, &half, s);
            let row: Vec<bool> = (0..300).map(|x| img.get_pixel(x, 170)[0] < 140).collect();
            let edges = row.windows(2).filter(|p| p[0] != p[1]).count();
            assert_eq!(edges, 2, "one torso, no fold");
            assert_eq!(img.get_pixel(10, 170), &image::Rgb([220, 220, 220]));
            row.iter().filter(|&&d| d).count() as f32
        };
        let auto = width(&Settings { body_auto: 100.0, ..Default::default() });
        assert!(auto < 48.0 * 0.85 && auto > 48.0 * 0.65, "a clear but believable change at 100: {auto}");
        let some = width(&Settings { body_auto: 40.0, ..Default::default() });
        assert!(some < 48.0 * 0.95 && some > auto, "40: {some}");
        assert_eq!(width(&Settings::default()), 48.0);
    }

    /// `standing` with arms hanging beside the torso: elbows at 160, wrists at 215.
    fn with_arms(mut sk: crate::pose::Skeleton) -> crate::pose::Skeleton {
        use crate::pose::*;
        for (i, x, y) in [(R_ELBOW, 100.0, 160.0), (R_WRIST, 102.0, 215.0), (L_ELBOW, 200.0, 160.0), (L_WRIST, 198.0, 215.0)] {
            sk.pts[i] = Point { x, y, vis: 0.9, pres: 0.9 };
        }
        sk
    }

    #[test]
    fn auto_liquify_slims_the_arms_beside_the_waist_too() {
        // A dark torso 48 px wide and, 11 px beside it, arms 16 px thick (upper arm from the
        // shoulder to the elbow, then the forearm), on a light ground. Half-length: no feet.
        let mut half = with_arms(standing(0.0));
        for i in [crate::pose::L_ANKLE, crate::pose::R_ANKLE, crate::pose::L_KNEE, crate::pose::R_KNEE] {
            half.pts[i].vis = 0.0;
        }
        let near = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| {
            let (lx, ly) = (b.0 - a.0, b.1 - a.1);
            let t = (((p.0 - a.0) * lx + (p.1 - a.1) * ly) / (lx * lx + ly * ly)).clamp(0.0, 1.0);
            ((p.0 - a.0 - lx * t).powi(2) + (p.1 - a.1 - ly * t).powi(2)).sqrt()
        };
        let arm = |p: (f32, f32), sh: (f32, f32), el: (f32, f32), wr: (f32, f32)| p.1 > 105.0 && (near(p, sh, el) < 8.0 || near(p, el, wr) < 8.0);
        let rows = |s: &Settings| {
            let mut img = RgbImage::from_fn(300, 400, |x, y| {
                let p = (x as f32 + 0.5, y as f32 + 0.5);
                let torso = (126..174).contains(&x) && (100..200).contains(&y);
                if torso || arm(p, (120.0, 100.0), (100.0, 160.0), (102.0, 215.0)) || arm(p, (180.0, 100.0), (200.0, 160.0), (198.0, 215.0)) {
                    image::Rgb([60, 50, 45])
                } else {
                    image::Rgb([220, 220, 220])
                }
            });
            reshape_body(&mut img, &half, s);
            // The dark runs along a row: left arm, torso, right arm, each in one piece.
            [140u32, 170].map(|y| {
                let mut runs = vec![];
                let mut start = None;
                for x in 0..300 {
                    let dark = img.get_pixel(x, y)[0] < 140;
                    match (dark, start) {
                        (true, None) => start = Some(x),
                        (false, Some(x0)) => {
                            runs.push((x - x0) as f32);
                            start = None;
                        }
                        _ => {}
                    }
                }
                assert_eq!(runs.len(), 3, "row {y}: two arms and the torso, nothing torn or folded: {runs:?}");
                runs
            })
        };
        let before = rows(&Settings::default());
        let after = rows(&Settings { body_auto: 100.0, ..Default::default() });
        for (b, a) in before.iter().zip(&after) {
            for side in [0, 2] {
                // An arm beside the waist used to come out wider (the waist's squeeze drew it out).
                assert!(a[side] < 0.92 * b[side] && a[side] > 0.6 * b[side], "arm {} -> {}", b[side], a[side]);
            }
        }
        assert!(after[1][1] < 0.85 * before[1][1], "the waist still clearly thinner: {} -> {}", before[1][1], after[1][1]);
    }

    #[test]
    fn a_kept_arm_moves_whole_and_nothing_around_it_is_smeared() {
        // The waist squeeze of a real photo (a bride, arms hanging close beside her waist): a
        // narrow fade around the kept arm drew a smeared shelf beside the forearm.
        let mid = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        let sw = 188.0;
        let sq = Squeeze::new((529.0, 683.0), (529.5, 863.4), 178.6, 0.42, 0.0).unwrap();
        let keep = [
            Keep { a: mid((435.0, 595.0), (403.0, 778.0), 0.15), b: (403.0, 778.0), r: 0.2 * sw },
            Keep { a: (403.0, 778.0), b: (411.0, 927.0), r: 0.17 * sw },
            Keep { a: mid((623.0, 590.0), (743.0, 744.0), 0.15), b: (743.0, 744.0), r: 0.2 * sw },
            Keep { a: (743.0, 744.0), b: (861.0, 814.0), r: 0.17 * sw },
        ];
        // How much the picture is drawn out (the area a pixel of it covers after the move).
        let mut worst = f32::MAX;
        for y in (560..1000).step_by(3) {
            for x in (280..900).step_by(3) {
                let q = (x as f32, y as f32);
                let at = |dx: f32, dy: f32| {
                    let o = squeeze_off(&sq, &keep, (q.0 + dx, q.1 + dy));
                    (q.0 + dx + o.0, q.1 + dy + o.1)
                };
                let (xa, xb, ya, yb) = (at(-0.5, 0.0), at(0.5, 0.0), at(0.0, -0.5), at(0.0, 0.5));
                let det = (xb.0 - xa.0) * (yb.1 - ya.1) - (xb.1 - xa.1) * (yb.0 - ya.0);
                worst = worst.min(det);
            }
        }
        assert!(worst > 0.5, "nothing drawn out more than twice: {worst}");
        // The upper arm by the waist (31 px either side of its axis) moves as one piece: across
        // it the move is the same, so it is never drawn wider.
        let (a, b) = (keep[0].a, keep[0].b);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let n = ((b.1 - a.1) / len, -(b.0 - a.0) / len);
        let c = mid(a, b, 0.5);
        let o1 = squeeze_off(&sq, &keep, (c.0 - 31.0 * n.0, c.1 - 31.0 * n.1));
        let o2 = squeeze_off(&sq, &keep, (c.0 + 31.0 * n.0, c.1 + 31.0 * n.1));
        assert!(o1.0.abs() > 8.0, "the arm goes in with the waist: {o1:?}");
        assert!((o1.0 - o2.0).abs() < 0.3 && (o1.1 - o2.1).abs() < 0.3, "{o1:?} {o2:?}");
    }

    #[test]
    fn ai_skin_evens_out_but_never_past_the_skin_around() {
        // Even skin with a darker blotch (still skin) and a dark mole in the middle of a face.
        let mut img = RgbImage::from_fn(400, 400, |x, y| {
            let d = ((x as f32 - 200.0).powi(2) + (y as f32 - 200.0).powi(2)).sqrt();
            let b = ((x as f32 - 168.0).powi(2) + (y as f32 - 214.0).powi(2)).sqrt();
            if d < 4.0 {
                image::Rgb([60, 45, 40])
            } else if b < 8.0 {
                image::Rgb([184, 144, 126])
            } else {
                image::Rgb([200, 160, 140])
            }
        });
        let f = RawFace { x: 140.0, y: 130.0, w: 120.0, h: 140.0, score: 0.9, lm: [(170.0, 180.0), (230.0, 180.0), (200.0, 210.0), (175.0, 240.0), (225.0, 240.0)] };
        let g = FaceGeo::new(&f).unwrap();
        let before = img.clone();
        assert!(ai_skin(&mut img, &g, 2.0, &Dodge));
        // The blotch is lighter, the skin around it barely: a strong layer makes no light patch.
        let blotch = img.get_pixel(168, 214);
        assert!(blotch[0] >= 190 && blotch[0] <= 207, "blotch {blotch:?}");
        // A mole is no skin: this step leaves it as it is, for «Khử khuyết điểm» to fill (half
        // lightened it was a grey smudge, and the same went for hair and frames on the face).
        assert_eq!(img.get_pixel(200, 200), before.get_pixel(200, 200));
        let skin = img.get_pixel(200, 240);
        assert!(skin[0] as i32 - 200 <= 9 && skin[1] as i32 - 160 <= 9, "skin {skin:?}");
        // Outside the face square nothing moves.
        assert_eq!(img.get_pixel(20, 20), before.get_pixel(20, 20));
        assert_eq!(img.get_pixel(395, 395), before.get_pixel(395, 395));
    }

    #[test]
    fn each_face_gets_its_own_settings() {
        // Two faces of the same patchy skin side by side: the photo asks for strong skin work,
        // the left face (a person left alone) gets none, the right one the photo's.
        let (one, _) = patchy_face();
        let mut img = RgbImage::new(800, 400);
        image::imageops::overlay(&mut img, &one, 0, 0);
        image::imageops::overlay(&mut img, &one, 400, 0);
        let face = |dx: f32| RawFace { x: 140.0 + dx, y: 130.0, w: 120.0, h: 140.0, score: 0.9, lm: [(170.0 + dx, 180.0), (230.0 + dx, 180.0), (200.0 + dx, 210.0), (175.0 + dx, 240.0), (225.0 + dx, 240.0)] };
        let faces = [face(0.0), face(400.0)];
        let mut s = Settings { smooth: 100.0, dodge_burn: 100.0, skin_light: 60.0, ..Default::default() };
        let alike = render(&img, &faces, &[], &[], None, &s, None).rgb;
        s.per_face = Some(std::sync::Arc::new(vec![Settings::default(), s.clone()]));
        let r = render(&img, &faces, &[], &[], None, &s, None).rgb;
        let changed = |a: &RgbImage, x0: u32| (x0..x0 + 400).flat_map(|x| (0..400).map(move |y| (x, y))).filter(|&(x, y)| a.get_pixel(x, y) != img.get_pixel(x, y)).count();
        assert_eq!(changed(&r, 0), 0, "the face left alone is untouched");
        assert!(changed(&r, 400) > 5000, "the other face is retouched: {}", changed(&r, 400));
        // The right face comes out as it does when every face has the photo's settings.
        assert!((400..800).all(|x| (0..400).all(|y| r.get_pixel(x, y) == alike.get_pixel(x, y))));
        // A face past the end of the list keeps the photo's settings.
        assert!(std::ptr::eq(s.face(5), &s));
        assert!(s.any(|x| x.smooth == 0.0) && !s.any(|x| x.glow > 0.0));
    }

    #[test]
    fn push_leaves_no_tear_at_its_rim() {
        // A ramp of 1 level per pixel: a push that stopped dead at its rim would show as a jump
        // of about the push (6 levels) between two neighbours.
        let mut img = RgbImage::from_fn(200, 200, |x, _| image::Rgb([(30 + x) as u8; 3]));
        push(&mut img, (100.0, 100.0), (6.0, 0.0), 70.0);
        let mut worst = 0i32;
        for y in 0..200 {
            for x in 1..200 {
                let d = img.get_pixel(x, y)[0] as i32 - img.get_pixel(x - 1, y)[0] as i32;
                worst = worst.max(d.abs());
            }
        }
        assert!(worst <= 2, "neighbours differ by {worst}");
        // And it does move things: the middle now shows what was 6 px to its left.
        assert!((img.get_pixel(100, 100)[0] as i32 - (30 + 94)).abs() <= 1);
    }

    /// A person (a warm torso 48 px wide, soft at its edges) in front of thin vertical stripes
    /// (door frames, tiles): the background a squeeze used to bend. Returns the photo, the
    /// person mask and the moves: the waist squeezed from both sides.
    fn striped_scene() -> (RgbImage, Plane, Reshape) {
        let stripe = |x: u32| if (x / 6) % 2 == 0 { 70.0 } else { 190.0 };
        let m = |x: u32, y: u32| {
            let fx = x as f32 + 0.5;
            let across = smoothstep(274.0, 278.0, fx) * (1.0 - smoothstep(322.0, 326.0, fx));
            if (150..600).contains(&y) { across } else { 0.0 }
        };
        let mask = Plane { w: 600, h: 700, d: (0..700u32).flat_map(|y| (0..600u32).map(move |x| m(x, y))).collect() };
        let img = RgbImage::from_fn(600, 700, |x, y| {
            let a = m(x, y);
            let b = stripe(x);
            image::Rgb([200.0, 120.0, 90.0].map(|p| (p * a + b * (1.0 - a)).round() as u8))
        });
        let mut r = Reshape::default();
        r.handles.push(reshape::Handle::Squeeze(Squeeze::new((300.0, 250.0), (300.0, 450.0), 57.0, 0.42, 0.0).unwrap(), vec![]));
        r.anchors.push((300.0, 350.0));
        (img, mask, r)
    }

    /// Fills every hole with green and counts its runs.
    struct Green(std::sync::atomic::AtomicUsize);
    impl Inpainter for Green {
        fn fill(&self, rgb: &RgbImage, hole: &GrayImage) -> Option<RgbImage> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(RgbImage::from_fn(rgb.width(), rgb.height(), |x, y| if hole.get_pixel(x, y)[0] > 120 { image::Rgb([0, 255, 0]) } else { *rgb.get_pixel(x, y) }))
        }
    }

    #[test]
    fn only_the_person_moves_when_the_background_is_kept() {
        let (img, mask, moves) = striped_scene();
        let ai = Green(Default::default());
        let pl = plate(&img, &mask, &moves, &ai, &mut PlateTiles::default(), false).expect("a plate");
        let mut kept = img.clone();
        moves.apply(&mut kept, None, Some(&pl));
        let mut bent = img.clone();
        moves.apply(&mut bent, None, None);
        // Every pixel of pure background is exactly as shot; moved as a whole, the stripes bend.
        let background = |x: u32, y: u32| mask.d[(y * 600 + x) as usize] == 0.0;
        let moved = |a: &RgbImage| (0..700u32).flat_map(|y| (0..600u32).map(move |x| (x, y))).filter(|&(x, y)| background(x, y) && a.get_pixel(x, y) != img.get_pixel(x, y)).count();
        assert_eq!(moved(&kept), 0);
        assert!(moved(&bent) > 2000, "the stripes beside the waist bend: {}", moved(&bent));
        // The waist is as much thinner either way, and where it was shows the plate (green).
        let person = |a: &RgbImage| (0..600).filter(|&x| a.get_pixel(x, 350)[0] > 150 && a.get_pixel(x, 350)[1] < 150).count();
        let (was, now, other) = (person(&img), person(&kept), person(&bent));
        assert!(now + 8 < was && (now as i32 - other as i32).abs() <= 1, "{was} -> {now} (bent {other})");
        let green = (0..600).filter(|&x| kept.get_pixel(x, 350).0 == [0, 255, 0]).count();
        assert!(green >= was - now - 2 && green <= was - now + 2, "uncovered {green} of {}", was - now);
        // Away from the squeeze nothing changed at all.
        assert_eq!(kept.get_pixel(300, 620), img.get_pixel(300, 620));
        assert_eq!(kept.get_pixel(300, 170), img.get_pixel(300, 170));
    }

    #[test]
    fn the_inpainter_runs_once_per_tile_and_not_while_dragging() {
        let (img, mask, moves) = striped_scene();
        let ai = Green(Default::default());
        let runs = || ai.0.load(std::sync::atomic::Ordering::SeqCst);
        let mut tiles = PlateTiles::default();
        // While a slider is dragged, a plate not made yet is not waited for.
        assert!(plate(&img, &mask, &moves, &ai, &mut tiles, true).is_none());
        assert_eq!(runs(), 0);
        assert!(plate(&img, &mask, &moves, &ai, &mut tiles, false).is_some());
        let made = runs();
        assert!((1..=4).contains(&made), "{made} tiles");
        // Then it is there at once, for a stronger squeeze too.
        assert!(plate(&img, &mask, &moves, &ai, &mut tiles, true).is_some());
        assert_eq!(runs(), made);
        // Nothing moves sideways (only taller): no plate at all.
        let tall = Reshape { stretch: vec![(200.0, 1.05)], ..Default::default() };
        assert!(plate(&img, &mask, &tall, &ai, &mut tiles, false).is_none());
        // A face or body the person mask missed: the whole picture moves, as it did before.
        let (img2, _, mut moves2) = striped_scene();
        moves2.anchors.push((20.0, 20.0));
        let mut a = img2.clone();
        moves2.apply(&mut a, None, plate(&img2, &mask, &moves2, &ai, &mut tiles, false).as_ref());
        let mut b = img2.clone();
        moves2.apply(&mut b, None, None);
        assert!(a == b);
    }

    #[test]
    fn a_cut_out_moves_with_the_person() {
        let (img, mask, moves) = striped_scene();
        let mut rgb = img.clone();
        let mut alpha = GrayImage::from_fn(600, 700, |x, y| image::Luma([to_u8(mask.d[(y * 600 + x) as usize])]));
        moves.apply(&mut rgb, Some(&mut alpha), None);
        let opaque = (0..600).filter(|&x| alpha.get_pixel(x, 350)[0] > 128).count();
        let person = (0..600).filter(|&x| rgb.get_pixel(x, 350)[0] > 150 && rgb.get_pixel(x, 350)[1] < 150).count();
        assert!(opaque < 42 && (opaque as i32 - person as i32).abs() <= 2, "transparency {opaque}, person {person}");
    }

    #[test]
    fn moves_made_together_match_moves_made_one_after_another() {
        // A smooth picture, two overlapping squeezes and a push: sampled once, it comes out as
        // the steps one after another did (they only blurred it a little more each time).
        let img = RgbImage::from_fn(400, 400, |x, y| {
            let v = 128.0 + 60.0 * ((x as f32) / 23.0).sin() * ((y as f32) / 31.0).cos();
            image::Rgb([v as u8, (v * 0.8) as u8, 255 - v as u8])
        });
        let make = || {
            vec![
                reshape::Handle::Squeeze(Squeeze::new((200.0, 100.0), (200.0, 300.0), 90.0, 0.42, 0.0).unwrap(), vec![]),
                reshape::Handle::Squeeze(Squeeze::new((150.0, 150.0), (250.0, 250.0), 60.0, 0.6, 1.0).unwrap(), vec![]),
                reshape::Handle::Push { c: (220.0, 200.0), m: (-6.0, 3.0), rr: 70.0 },
            ]
        };
        let mut together = img.clone();
        Reshape { handles: make(), ..Default::default() }.apply(&mut together, None, None);
        let mut steps = img.clone();
        for h in make() {
            Reshape { handles: vec![h], ..Default::default() }.apply(&mut steps, None, None);
        }
        let diff: Vec<i32> = together.as_raw().iter().zip(steps.as_raw()).map(|(a, b)| (*a as i32 - *b as i32).abs()).collect();
        let mean = diff.iter().sum::<i32>() as f32 / diff.len() as f32;
        assert!(mean < 0.3 && *diff.iter().max().unwrap() <= 6, "mean {mean}, max {}", diff.iter().max().unwrap());
        assert!(together != img);
    }
}

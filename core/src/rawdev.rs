//! Real RAW development for «Chỉnh ảnh»: the sensor data itself (rawler: Canon CR2/CR3, Nikon
//! NEF, Sony ARW, Fujifilm RAF, Panasonic RW2, Olympus ORF, Pentax PEF, DNG, …) instead of the
//! camera's small embedded JPEG. The camera JPEG has already clipped what was too bright and
//! baked in the camera's white balance; the RAW still has those highlights, so lowering the
//! exposure brings back a white dress or a bright sky, and the white balance can be redone.
//!
//! Two steps, so an edit never has to read the file again:
//! - [`decode_linear`]: the sensor's own colours, demosaiced, NOT white balanced yet, as linear
//!   numbers (16 bits a channel, room up to 4× the sensor's white), upright, at the size asked
//!   for (averaged down in linear light), with what is known about the camera's colours
//!   ([`CameraColor`]: the white balance it was shot with, its colour matrix, its clip level).
//! - [`render`]: white balance (three gains on the camera's channels), the camera's colour
//!   matrix to sRGB, exposure, and a gentle film-like curve whose shoulder keeps everything up to
//!   about one stop over white instead of clipping it. «As shot» looks as it always did.
//!
//! Exposure is applied before the curve, on the linear numbers: a negative exposure brings what
//! the curve had squeezed into the top back into the open (real highlight recovery), which the
//! 8-bit picture cannot do. Culling keeps using the embedded JPEG (tens of times faster).

use crate::rawcolor::{self, CamMatrices};
use anyhow::{anyhow, Result};
use image::RgbImage;
use rayon::prelude::*;
use std::path::Path;

/// Linear sensor values are kept as 16-bit numbers: value × [`SCALE`] (up to 4× white).
pub const SCALE: f32 = 16384.0;

/// What is known about a camera's colours, for one photo.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraColor {
    /// The white balance the photo was shot with: gains on the camera's channels, green = 1.
    pub as_shot: [f32; 3],
    /// White balanced camera channels → linear sRGB (rawler's own matrix).
    pub cam_to_srgb: [[f32; 3]; 3],
    /// The camera's colour matrices, to name a light in kelvin (None for monochrome sensors,
    /// four-colour sensors and cameras without them).
    pub matrices: Option<CamMatrices>,
    /// The as-shot light in kelvin and tint, when the matrices are known.
    pub as_shot_k: Option<(f64, f64)>,
    /// Where each channel of the sensor clipped (linear, 1 ≈ white level); infinite when the
    /// photo has no clipped area in that channel.
    pub clip: [f32; 3],
}

/// The decoded sensor data at one size.
#[derive(Clone)]
pub struct Linear {
    pub w: usize,
    pub h: usize,
    /// Camera channels × [`SCALE`], row by row, upright.
    pub cam: Vec<[u16; 3]>,
    pub color: CameraColor,
    /// The whole photo's size (upright), which «100%» means.
    pub full_w: u32,
    pub full_h: u32,
}

/// White balance gains and exposure (stops) for [`render`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawLook {
    pub gains: [f32; 3],
    pub exposure: f32,
}

impl CameraColor {
    /// The look of the develop sliders on this camera: `temp` / `tint` (−100…100) move the light
    /// from the one the photo was shot under (in mired, see [`rawcolor::shifted`]); `exposure`
    /// in stops.
    pub fn look(&self, temp: f32, tint: f32, exposure: f32) -> RawLook {
        if temp == 0.0 && tint == 0.0 {
            return RawLook { gains: self.as_shot, exposure };
        }
        if let (Some(m), Some(k)) = (&self.matrices, self.as_shot_k) {
            let (t, ti) = rawcolor::shifted(k, temp as f64, tint as f64);
            let g = m.gains_for_light(t, ti);
            if g.iter().all(|v| v.is_finite() && *v > 0.0) {
                return RawLook { gains: [g[0] as f32, 1.0, g[2] as f32], exposure };
            }
        }
        // No matrices: the same channel gains the 8-bit sliders use, on top of «as shot».
        let (tk, tn) = (temp / 100.0, tint / 100.0);
        let g = [(tk * 0.30 + tn * 0.10).exp(), (-tn * 0.22).exp(), (-tk * 0.40 + tn * 0.10).exp()];
        RawLook { gains: [self.as_shot[0] * g[0] / g[1], self.as_shot[1], self.as_shot[2] * g[2] / g[1]], exposure }
    }

    /// The light (kelvin, tint) the sliders `temp` / `tint` give, when the camera's matrices are
    /// known: what Lightroom would show.
    pub fn kelvin(&self, temp: f32, tint: f32) -> Option<(f64, f64)> {
        self.as_shot_k.map(|k| rawcolor::shifted(k, temp as f64, tint as f64))
    }
}

/// A developed RAW: the picture, and the full size of the photo (upright) it was made from.
pub struct Developed {
    pub rgb: RgbImage,
    pub full_w: u32,
    pub full_h: u32,
}

/// Decode and develop a RAW file «as shot» to at most `max_long` pixels on its long side.
pub fn develop(path: &Path, max_long: u32) -> Result<Developed> {
    let lin = decode_linear(path, max_long)?;
    let look = RawLook { gains: lin.color.as_shot, exposure: 0.0 };
    Ok(Developed { rgb: render(&lin, &look), full_w: lin.full_w, full_h: lin.full_h })
}

fn mat_f64(m: &[[f32; 3]; 3]) -> rawcolor::Mat3 {
    m.map(|r| r.map(|v| v as f64))
}

fn mat_f32(m: &rawcolor::Mat3) -> [[f32; 3]; 3] {
    m.map(|r| r.map(|v| v as f32))
}

/// The camera's XYZ → camera matrix under `illu` (3×3), as rawler stores it.
fn matrix_of(raw: &rawler::RawImage, illu: rawler::imgop::xyz::Illuminant) -> Option<rawcolor::Mat3> {
    let m = raw.color_matrix.get(&illu)?;
    (m.len() == 9).then(|| [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]].map(|r| r.map(|v| v as f64)))
}

/// The camera's daylight matrix (or another light's, adapted to daylight as rawler does).
fn d65_matrix(raw: &rawler::RawImage) -> Option<rawcolor::Mat3> {
    use rawler::imgop::xyz::Illuminant as I;
    if let Some(m) = matrix_of(raw, I::D65) {
        return Some(m);
    }
    let (illu, m) = raw.color_matrix_find_first([I::A, I::B, I::C, I::D50, I::D55, I::D75, I::Daylight, I::Flash])?;
    if m.len() != 9 {
        return None;
    }
    let m3 = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]];
    Some(mat_f64(&rawler::imgop::chromatic_adaption::adapt_bradford(&illu, &I::D65, &m3)))
}

/// Read a RAW file's sensor data: demosaiced, linear, not white balanced, upright, averaged down
/// to at most `max_long` pixels on its long side.
pub fn decode_linear(path: &Path, max_long: u32) -> Result<Linear> {
    use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
    let raw = std::panic::catch_unwind(|| rawler::decode_file(path)).map_err(|_| anyhow!("bộ đọc RAW lỗi với file này"))?.map_err(|e| anyhow!("{e}"))?;
    let four = raw.cpp == 1 && matches!(&raw.photometric, rawler::rawimage::RawPhotometricInterpretation::Cfa(c) if c.cfa.unique_colors() == 4);
    // Four-colour sensors (a few old cameras) need rawler's own colour step: white balanced as
    // shot and in sRGB already, so their white balance can only be nudged like a JPEG's.
    let steps: Vec<ProcessingStep> = if four {
        vec![ProcessingStep::Rescale, ProcessingStep::Demosaic, ProcessingStep::FujiRotate, ProcessingStep::CropActiveArea, ProcessingStep::WhiteBalance, ProcessingStep::Calibrate, ProcessingStep::CropDefault]
    } else {
        vec![ProcessingStep::Rescale, ProcessingStep::Demosaic, ProcessingStep::FujiRotate, ProcessingStep::CropActiveArea, ProcessingStep::CropDefault]
    };
    let dev = RawDevelop::new_with(&steps);
    let inter = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dev.develop_intermediate(&raw))).map_err(|_| anyhow!("không giải mã được dữ liệu RAW"))?.map_err(|e| anyhow!("{e}"))?;
    let (w, h, data, calibrated) = match inter {
        Intermediate::ThreeColor(p) => (p.width, p.height, p.data, four),
        Intermediate::Monochrome(p) => {
            let (w, h) = (p.width, p.height);
            (w, h, p.data.into_iter().map(|v| [v, v, v]).collect(), true)
        }
        Intermediate::FourColor(_) => return Err(anyhow!("cảm biến 4 màu chưa hỗ trợ")),
    };
    if w == 0 || h == 0 {
        return Err(anyhow!("ảnh RAW rỗng"));
    }
    let color = if calibrated {
        CameraColor { as_shot: [1.0; 3], cam_to_srgb: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], matrices: None, as_shot_k: None, clip: clip_levels(&data) }
    } else {
        camera_color(&raw, &data)
    };
    let (small, sw, sh) = shrink(&data, w, h, max_long);
    drop(data);
    let cam: Vec<[u16; 3]> = small.par_iter().map(|c| c.map(|v| (v.max(0.0) * SCALE + 0.5).min(65535.0) as u16)).collect();
    let f = raw.orientation.to_flips();
    let (full_w, full_h) = if f.0 { (h as u32, w as u32) } else { (w as u32, h as u32) };
    let (cam, ow, oh) = orient_buf(cam, sw, sh, f);
    Ok(Linear { w: ow, h: oh, cam, color, full_w, full_h })
}

/// The colour facts of a 3-colour sensor.
fn camera_color(raw: &rawler::RawImage, data: &[[f32; 3]]) -> CameraColor {
    use rawler::imgop::xyz::Illuminant as I;
    let d65 = d65_matrix(raw);
    let a = matrix_of(raw, I::A);
    let matrices = d65.map(|d65| CamMatrices { d65, a });
    let cam_to_srgb = d65.and_then(|m| rawcolor::cam_to_srgb(&m)).map(|m| mat_f32(&m)).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let wb = raw.wb_coeffs;
    let as_shot = if wb[0].is_finite() && wb[1].is_finite() && wb[2].is_finite() && wb[0] > 0.0 && wb[1] > 0.0 && wb[2] > 0.0 {
        [wb[0] / wb[1], 1.0, wb[2] / wb[1]]
    } else if let Some(m) = &matrices {
        // No white balance in the file: daylight.
        let g = m.gains_for(rawcolor::white_xy(5500.0, 0.0));
        [g[0] as f32, 1.0, g[2] as f32]
    } else {
        [1.0; 3]
    };
    let as_shot_k = matrices.as_ref().map(|m| m.temp_tint_of_gains([as_shot[0] as f64, 1.0, as_shot[2] as f64])).filter(|(t, ti)| t.is_finite() && ti.is_finite());
    CameraColor { as_shot, cam_to_srgb, matrices, as_shot_k, clip: clip_levels(data) }
}

/// Where each channel clipped: a spike in its histogram near the top (a clipped area reads the
/// same number everywhere; demosaicing can overshoot a little past it, so the very top value
/// says nothing). Infinite for a channel without one.
fn clip_levels(d: &[[f32; 3]]) -> [f32; 3] {
    const LO: f32 = 0.3;
    const BIN: f32 = 0.002;
    const BINS: usize = 500; // 0.3 … 1.3
    let need = (d.len() / 100_000).max(100);
    let hist = d
        .par_chunks(1 << 16)
        .map(|part| {
            let mut h = vec![[0u32; 3]; BINS];
            for p in part {
                for ch in 0..3 {
                    let b = (p[ch] - LO) / BIN;
                    if b >= 0.0 && (b as usize) < BINS {
                        h[b as usize][ch] += 1;
                    }
                }
            }
            h
        })
        .reduce(
            || vec![[0u32; 3]; BINS],
            |mut a, b| {
                for (x, y) in a.iter_mut().zip(&b) {
                    for ch in 0..3 {
                        x[ch] += y[ch];
                    }
                }
                a
            },
        );
    let mut out = [f32::INFINITY; 3];
    for (ch, o) in out.iter_mut().enumerate() {
        // The fullest bin that stands far above the ten bins under it (skipping the next one,
        // where an interpolated edge of the spike can fall).
        let mut best: Option<(usize, usize)> = None;
        for b in 12..BINS {
            let n = hist[b][ch] as usize;
            if n < need || best.is_some_and(|(_, m)| m >= n) {
                continue;
            }
            let below: usize = (b - 12..b - 1).map(|k| hist[k][ch] as usize).sum::<usize>() / 11;
            if n >= 6 * below.max(1) {
                best = Some((b, n));
            }
        }
        if let Some((b, _)) = best {
            *o = LO + b as f32 * BIN;
        }
    }
    out
}

/// Average down (in linear light, so edges and highlights stay right) to `max_long`.
fn shrink(d: &[[f32; 3]], w: usize, h: usize, max_long: u32) -> (Vec<[f32; 3]>, usize, usize) {
    let long = w.max(h);
    let k = (long as f32 / max_long.max(1) as f32).max(1.0);
    if k <= 1.0 {
        return (d.to_vec(), w, h);
    }
    let (nw, nh) = (((w as f32 / k).round() as usize).max(1), ((h as f32 / k).round() as usize).max(1));
    let out: Vec<[f32; 3]> = (0..nh)
        .into_par_iter()
        .flat_map_iter(|y| {
            let y0 = (y as f32 * k) as usize;
            let y1 = (((y + 1) as f32 * k) as usize).clamp(y0 + 1, h);
            (0..nw).map(move |x| {
                let x0 = (x as f32 * k) as usize;
                let x1 = (((x + 1) as f32 * k) as usize).clamp(x0 + 1, w);
                let mut s = [0f32; 3];
                for yy in y0..y1 {
                    for p in &d[yy * w + x0..yy * w + x1] {
                        s[0] += p[0];
                        s[1] += p[1];
                        s[2] += p[2];
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as f32;
                [s[0] / n, s[1] / n, s[2] / n]
            })
        })
        .collect();
    (out, nw, nh)
}

impl Linear {
    /// The same data averaged down to at most `max_long` (the quick preview's copy).
    pub fn shrunk(&self, max_long: u32) -> Linear {
        if self.w.max(self.h) as u32 <= max_long {
            return self.clone();
        }
        let f: Vec<[f32; 3]> = self.cam.par_iter().map(|c| c.map(|v| v as f32)).collect();
        let (s, w, h) = shrink(&f, self.w, self.h, max_long);
        let cam = s.into_par_iter().map(|c| c.map(|v| (v + 0.5).min(65535.0) as u16)).collect();
        Linear { w, h, cam, color: self.color.clone(), full_w: self.full_w, full_h: self.full_h }
    }

    /// The camera data as RGBA 16-bit numbers (alpha 0), little-endian: what the page's GPU
    /// preview uploads.
    pub fn rgba16_le(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.cam.len() * 8];
        out.par_chunks_mut(8).zip(self.cam.par_iter()).for_each(|(o, c)| {
            o[0..2].copy_from_slice(&c[0].to_le_bytes());
            o[2..4].copy_from_slice(&c[1].to_le_bytes());
            o[4..6].copy_from_slice(&c[2].to_le_bytes());
        });
        out
    }
}

/// Size of [`gpu_source`]'s header (the pixels follow it).
pub const GPU_HEAD: usize = 256;

/// What the GPU preview of «Chỉnh ảnh» (app/ui/gpu.js) develops: the photo at the preview's
/// size. With `raw` of the same size, its camera data (RGBA, 16 bits a channel, value ×
/// [`SCALE`]) and what is known of its colours; otherwise `img`'s 8-bit pixels (RGBA).
/// Little-endian. Header: 0 "SVMG", 4 version 1, 8 kind (1 RAW, 0 8-bit), 12 width, 16 height;
/// RAW only: 20 SCALE, 24 as-shot gains [3], 36 clip [3] (−1 = none), 48 camera → sRGB [9],
/// 84 has matrices, 88 D65 matrix [9], 124 has A matrix, 128 A matrix [9], 164 kelvin,
/// 168 tint, 172 has kelvin (f32 / u32 each).
pub fn gpu_source(raw: Option<&Linear>, img: &RgbImage) -> Vec<u8> {
    let mut head = vec![0u8; GPU_HEAD];
    let put = |h: &mut Vec<u8>, at: usize, b: [u8; 4]| h[at..at + 4].copy_from_slice(&b);
    let f = |v: f32| v.to_le_bytes();
    head[0..4].copy_from_slice(b"SVMG");
    put(&mut head, 4, 1u32.to_le_bytes());
    let body = match raw.filter(|r| r.w == img.width() as usize && r.h == img.height() as usize) {
        Some(r) => {
            let c = &r.color;
            put(&mut head, 8, 1u32.to_le_bytes());
            put(&mut head, 12, (r.w as u32).to_le_bytes());
            put(&mut head, 16, (r.h as u32).to_le_bytes());
            put(&mut head, 20, f(SCALE));
            for i in 0..3 {
                put(&mut head, 24 + i * 4, f(c.as_shot[i]));
                put(&mut head, 36 + i * 4, f(if c.clip[i].is_finite() { c.clip[i] } else { -1.0 }));
            }
            for i in 0..9 {
                put(&mut head, 48 + i * 4, f(c.cam_to_srgb[i / 3][i % 3]));
            }
            if let Some(m) = &c.matrices {
                put(&mut head, 84, 1u32.to_le_bytes());
                for i in 0..9 {
                    put(&mut head, 88 + i * 4, f(m.d65[i / 3][i % 3] as f32));
                }
                if let Some(a) = &m.a {
                    put(&mut head, 124, 1u32.to_le_bytes());
                    for i in 0..9 {
                        put(&mut head, 128 + i * 4, f(a[i / 3][i % 3] as f32));
                    }
                }
            }
            if let Some((k, t)) = c.as_shot_k {
                put(&mut head, 164, f(k as f32));
                put(&mut head, 168, f(t as f32));
                put(&mut head, 172, 1u32.to_le_bytes());
            }
            r.rgba16_le()
        }
        None => {
            put(&mut head, 8, 0u32.to_le_bytes());
            put(&mut head, 12, img.width().to_le_bytes());
            put(&mut head, 16, img.height().to_le_bytes());
            let mut out = vec![255u8; img.width() as usize * img.height() as usize * 4];
            for (o, p) in out.chunks_exact_mut(4).zip(img.pixels()) {
                o[..3].copy_from_slice(&p.0);
            }
            out
        }
    };
    head.extend_from_slice(&body);
    head
}

/// The other way ([`gpu_source`] → the photo): for checking gpu.js against the CPU develop.
pub fn from_gpu_source(b: &[u8]) -> Option<(Option<Linear>, RgbImage)> {
    if b.len() < GPU_HEAD || &b[0..4] != b"SVMG" {
        return None;
    }
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let (kind, w, h) = (u(8), u(12) as usize, u(16) as usize);
    let body = &b[GPU_HEAD..];
    if kind == 1 {
        if body.len() < w * h * 8 {
            return None;
        }
        let m32 = |o: usize| [0, 1, 2].map(|i| [0, 1, 2].map(|j| f(o + (i * 3 + j) * 4)));
        let m64 = |o: usize| m32(o).map(|r| r.map(|v| v as f64));
        let color = CameraColor {
            as_shot: [f(24), f(28), f(32)],
            cam_to_srgb: m32(48),
            matrices: (u(84) != 0).then(|| rawcolor::CamMatrices { d65: m64(88), a: (u(124) != 0).then(|| m64(128)) }),
            as_shot_k: (u(172) != 0).then(|| (f(164) as f64, f(168) as f64)),
            clip: [36, 40, 44].map(|o| if f(o) > 0.0 { f(o) } else { f32::INFINITY }),
        };
        let cam = body.chunks_exact(8).take(w * h).map(|c| [0, 2, 4].map(|o| u16::from_le_bytes([c[o], c[o + 1]]))).collect();
        let lin = Linear { w, h, cam, color, full_w: w as u32, full_h: h as u32 };
        let img = render(&lin, &lin.color.look(0.0, 0.0, 0.0));
        Some((Some(lin), img))
    } else {
        if body.len() < w * h * 4 {
            return None;
        }
        let mut img = RgbImage::new(w as u32, h as u32);
        for (p, c) in img.pixels_mut().zip(body.chunks_exact(4)) {
            p.0 = [c[0], c[1], c[2]];
        }
        Some((None, img))
    }
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lin_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// «Camera» exposure lift: camera JPEGs sit about half a stop over the raw data.
pub const LIFT: f32 = std::f32::consts::SQRT_2;

/// One channel, linear (after the lift) → display value 0–1: a shoulder from 0.8 that lands
/// 2.2× white at ~0.995, sRGB encoding, and a gentle S around the middle.
#[inline]
pub fn tail(x: f32) -> f32 {
    let x = x.max(0.0);
    let t = if x <= 0.8 { x } else { 0.8 + 0.2 * (1.0 - (-(x - 0.8) / 0.2 * 0.55).exp()) };
    let s = lin_to_srgb(t.min(1.0));
    s + 0.18 * s * (1.0 - s) * (2.0 * s - 1.0)
}

/// [`tail`] as a table (4096 steps, finer near black), for the CPU render.
struct Tail {
    t: Vec<f32>,
}

const TAIL_MAX: f32 = 8.0;
const TAIL_N: usize = 4096;

fn tail_table() -> &'static Tail {
    static T: std::sync::OnceLock<Tail> = std::sync::OnceLock::new();
    T.get_or_init(|| Tail { t: (0..=TAIL_N).map(|i| i as f32 / TAIL_N as f32).map(|u| tail(u * u * TAIL_MAX)).collect() })
}

impl Tail {
    #[inline]
    fn at(&self, x: f32) -> f32 {
        if x >= TAIL_MAX {
            return self.t[TAIL_N];
        }
        let f = (x.max(0.0) / TAIL_MAX).sqrt() * TAIL_N as f32;
        let i = (f as usize).min(TAIL_N - 1);
        let a = f - i as f32;
        self.t[i] + (self.t[i + 1] - self.t[i]) * a
    }
}

/// One pixel, camera channels (linear, not balanced) → linear sRGB after white balance and
/// highlight rebuilding, before exposure. Shared by the CPU render and the
/// page's GPU preview (develop.wgsl does the same).
#[inline]
pub fn to_srgb(raw: [f32; 3], gains: [f32; 3], clip: [f32; 3], m: &[[f32; 3]; 3]) -> [f32; 3] {
    let mut c = [raw[0] * gains[0], raw[1] * gains[1], raw[2] * gains[2]];
    // A channel the sensor clipped reads too low, which tints highlights (pink, when green
    // clips first): raise it towards the other two, as far as it clipped. Where all clipped,
    // the colour is gone: white at the brightest channel.
    let s = [0, 1, 2].map(|i| if clip[i].is_finite() { smoothstep(clip[i] * 0.92, clip[i] * 0.995, raw[i]) } else { 0.0 });
    if s[0] > 0.0 || s[1] > 0.0 || s[2] > 0.0 {
        let sum = c[0] + c[1] + c[2];
        let mut o = c;
        for i in 0..3 {
            let others = (sum - c[i]) * 0.5;
            o[i] = c[i].max(c[i] + (others - c[i]) * s[i]);
        }
        let all = s[0].min(s[1]).min(s[2]);
        if all > 0.0 {
            let mx = o[0].max(o[1]).max(o[2]);
            for v in o.iter_mut() {
                *v += (mx - *v) * all;
            }
        }
        c = o;
    }
    let mut rgb = [
        m[0][0] * c[0] + m[0][1] * c[1] + m[0][2] * c[2],
        m[1][0] * c[0] + m[1][1] * c[1] + m[1][2] * c[2],
        m[2][0] * c[0] + m[2][1] * c[1] + m[2][2] * c[2],
    ];
    // Colours outside sRGB lose the negative part (as rawler does): a deep red stage light
    // stays bright instead of turning dark.
    for v in rgb.iter_mut() {
        *v = v.max(0.0);
    }
    rgb
}

/// Linear sRGB after exposure → display values 0–1, as rawler and this app always rendered:
/// past white, the colour is averaged with its overall brightness (rawler's step, so a bright
/// red lamp turns pink-white as on film instead of staying a flat red), then the camera lift,
/// channels far past white mixed toward the pixel's brightness, and [`tail`] per channel.
#[inline]
pub fn finish(rgb: [f32; 3], tail_at: impl Fn(f32) -> f32) -> [f32; 3] {
    let mut c = rgb;
    let m = c[0].max(c[1]).max(c[2]);
    if m > 1.0 {
        let e = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt() / 3f32.sqrt();
        for v in c.iter_mut() {
            *v = (*v / m + e) * 0.5;
        }
    }
    let mut c = c.map(|v| v * LIFT);
    let m = c[0].max(c[1]).max(c[2]);
    if m > LIFT {
        let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let k = ((m - LIFT) / LIFT).clamp(0.0, 1.0);
        for v in c.iter_mut() {
            *v += (y.max(*v) - *v) * k;
        }
    }
    c.map(tail_at)
}

/// Develop `lin` with `look` to an 8-bit sRGB picture.
pub fn render(lin: &Linear, look: &RawLook) -> RgbImage {
    let t = tail_table();
    let m = lin.color.cam_to_srgb;
    let clip = lin.color.clip;
    let gains = look.gains;
    let ev = 2f32.powf(look.exposure);
    let mut out = RgbImage::new(lin.w as u32, lin.h as u32);
    out.as_mut().par_chunks_mut(lin.w * 3).zip(lin.cam.par_chunks(lin.w)).for_each(|(row, src)| {
        for (p, c) in row.chunks_exact_mut(3).zip(src) {
            let raw = [c[0] as f32 / SCALE, c[1] as f32 / SCALE, c[2] as f32 / SCALE];
            let rgb = to_srgb(raw, gains, clip, &m).map(|v| v * ev);
            let d = finish(rgb, |x| t.at(x));
            for ch in 0..3 {
                p[ch] = (d[ch] * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

/// The AI parts of an edit (blemishes filled, the skin model's light and shade) are made on the
/// photo as shot (`img0`), as they were trained; `staged` is what they gave. This carries their
/// change onto `img`, the same photo developed with another white balance or exposure: as a
/// ratio in linear light (exposure and white balance are ratios too), as a plain difference
/// near black where a ratio would blow up noise. Untouched pixels are `img`'s exactly.
pub fn rebase(staged: &RgbImage, img0: &RgbImage, img: &RgbImage) -> RgbImage {
    if staged.dimensions() != img0.dimensions() || img0.dimensions() != img.dimensions() {
        return img.clone();
    }
    let lin: Vec<f32> = (0..256).map(|i| srgb_to_lin(i as f32 / 255.0)).collect();
    let w = img.width() as usize * 3;
    let mut out = img.clone();
    out.as_mut().par_chunks_mut(w).zip(staged.as_raw().par_chunks(w)).zip(img0.as_raw().par_chunks(w)).for_each(|((o, s), a)| {
        for ((op, sp), ap) in o.chunks_exact_mut(3).zip(s.chunks_exact(3)).zip(a.chunks_exact(3)) {
            if sp == ap {
                continue;
            }
            for ch in 0..3 {
                let (la, ls, lb) = (lin[ap[ch] as usize], lin[sp[ch] as usize], lin[op[ch] as usize]);
                let add = op[ch] as f32 + sp[ch] as f32 - ap[ch] as f32;
                let k = smoothstep(0.01, 0.04, la);
                let v = if k > 0.0 {
                    let mul = lin_to_srgb((lb * (ls / la.max(1e-6)).min(8.0)).min(1.0)) * 255.0;
                    add + (mul - add) * k
                } else {
                    add
                };
                op[ch] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

#[inline]
fn srgb_to_lin(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Apply the file's orientation to a buffer: (transpose, flip horizontally, flip vertically),
/// flips first.
fn orient_buf<T: Copy + Send + Sync>(d: Vec<T>, w: usize, h: usize, f: (bool, bool, bool)) -> (Vec<T>, usize, usize) {
    let (t, fh, fv) = f;
    if !t && !fh && !fv {
        return (d, w, h);
    }
    let at = |x: usize, y: usize| {
        let sx = if fh { w - 1 - x } else { x };
        let sy = if fv { h - 1 - y } else { y };
        d[sy * w + sx]
    };
    if t {
        // Output is h wide, w high: out(x, y) = flipped(y, x).
        let out: Vec<T> = (0..w).into_par_iter().flat_map_iter(|y| (0..h).map(move |x| (x, y))).map(|(x, y)| at(y, x)).collect();
        (out, h, w)
    } else {
        let out: Vec<T> = (0..h).into_par_iter().flat_map_iter(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
        (out, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn neutral_color() -> CameraColor {
        CameraColor { as_shot: [2.0, 1.0, 1.5], cam_to_srgb: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], matrices: None, as_shot_k: None, clip: [1.0; 3] }
    }

    fn lin_of(px: Vec<[f32; 3]>, color: CameraColor) -> Linear {
        let w = px.len();
        Linear { w, h: 1, cam: px.into_iter().map(|c| c.map(|v| (v * SCALE).round() as u16)).collect(), color, full_w: w as u32, full_h: 1 }
    }

    #[test]
    fn gpu_source_goes_both_ways() {
        let mut color = neutral_color();
        color.clip = [0.97, f32::INFINITY, 0.99];
        color.matrices = Some(CamMatrices { d65: [[0.9, -0.3, -0.1], [-0.4, 1.2, 0.2], [-0.1, 0.2, 0.7]], a: None });
        color.as_shot_k = Some((5200.0, 4.0));
        let lin = lin_of(vec![[0.1, 0.2, 0.3], [0.9, 1.0, 0.5], [0.0, 0.01, 2.0]], color);
        let img = render(&lin, &lin.color.look(0.0, 0.0, 0.0));
        let b = gpu_source(Some(&lin), &img);
        assert_eq!(b.len(), GPU_HEAD + 3 * 8);
        let (back, img2) = from_gpu_source(&b).unwrap();
        let back = back.unwrap();
        assert_eq!(back.cam, lin.cam);
        assert_eq!(back.color.clip, lin.color.clip);
        assert_eq!(back.color.as_shot_k, Some((5200.0, 4.0)));
        assert!(back.color.matrices.as_ref().unwrap().a.is_none());
        assert_eq!(img2, img);
        // Not the preview's size: the 8-bit picture goes instead.
        let small = RgbImage::from_pixel(2, 1, image::Rgb([10, 20, 30]));
        let (none, img3) = from_gpu_source(&gpu_source(Some(&lin), &small)).unwrap();
        assert!(none.is_none());
        assert_eq!(img3, small);
    }

    #[test]
    fn tail_keeps_order_and_rolls_off() {
        let mut last = -1.0;
        for i in 0..=400 {
            let v = tail(i as f32 / 100.0);
            assert!(v >= last);
            last = v;
        }
        // White (after the lift) is not clipped yet: brighter still shows.
        assert!(tail(LIFT) < 0.995 && tail(2.0 * LIFT) > tail(LIFT));
    }

    #[test]
    fn table_matches_tail() {
        let t = tail_table();
        let mut worst = 0f32;
        for i in 0..20000 {
            let x = i as f32 / 2000.0;
            worst = worst.max((t.at(x) - tail(x)).abs());
        }
        assert!(worst * 255.0 < 0.3, "{}", worst * 255.0);
    }

    #[test]
    fn grey_stays_grey_and_exposure_recovers() {
        // A neutral grey and a bright white under the as-shot light.
        let c = neutral_color();
        let lin = lin_of(vec![[0.09, 0.18, 0.12], [0.45, 0.9, 0.6]], c.clone());
        let base = render(&lin, &RawLook { gains: c.as_shot, exposure: 0.0 });
        for p in base.pixels() {
            assert!((p[0] as i32 - p[1] as i32).abs() <= 1 && (p[1] as i32 - p[2] as i32).abs() <= 1, "{p:?}");
        }
        // One stop down: the bright one leaves the shoulder (clearly darker, still above grey).
        let down = render(&lin, &RawLook { gains: c.as_shot, exposure: -1.0 });
        assert!(down.get_pixel(1, 0)[1] < base.get_pixel(1, 0)[1] - 20);
        assert!(down.get_pixel(1, 0)[1] > base.get_pixel(0, 0)[1]);
    }

    #[test]
    fn clipped_green_is_not_pink() {
        // White wall over the sensor's white: green clipped (1.0), red and blue still under.
        let c = neutral_color();
        let raw = [0.62, 1.0, 0.82];
        let rgb = to_srgb(raw, c.as_shot, c.clip, &c.cam_to_srgb);
        // Without the rebuild it would be (1.24, 1.0, 1.23): pink. Now green comes up.
        assert!(rgb[1] > 1.15 && (rgb[0] - rgb[1]).abs() < 0.1, "{rgb:?}");
        // All three clipped: plain white.
        let all = to_srgb([1.0, 1.0, 1.0], c.as_shot, c.clip, &c.cam_to_srgb);
        assert!((all[0] - all[1]).abs() < 1e-5 && (all[1] - all[2]).abs() < 1e-5, "{all:?}");
        // A red stage light (red clipped, the others low) stays red.
        let red = to_srgb([1.0, 0.1, 0.08], c.as_shot, c.clip, &c.cam_to_srgb);
        assert!(red[0] > 1.9 && red[1] < 0.2, "{red:?}");
    }

    #[test]
    fn out_of_gamut_is_cut_at_zero() {
        let m = [[1.6, -0.4, -0.2], [-0.2, 1.5, -0.3], [0.0, -0.5, 1.5]];
        let rgb = to_srgb([0.05, 0.02, 0.6], [1.0; 3], [f32::INFINITY; 3], &m);
        assert!(rgb.iter().all(|v| *v >= 0.0));
        assert!(rgb[2] > 0.8);
    }

    #[test]
    fn orient_transposes() {
        let d: Vec<u8> = (0..6).collect(); // 3 wide, 2 high: row 0 = 0 1 2, row 1 = 3 4 5
        let (o, w, h) = orient_buf(d.clone(), 3, 2, (true, false, false));
        assert_eq!((w, h), (2, 3));
        assert_eq!(o, vec![0, 3, 1, 4, 2, 5]);
        let (o, _, _) = orient_buf(d, 3, 2, (false, true, false));
        assert_eq!(o, vec![2, 1, 0, 5, 4, 3]);
    }

    #[test]
    fn finds_clipped_channels() {
        // A smooth ramp (no spike) in red; green clipped at 0.98 with a little overshoot past it.
        let n = 200_000;
        let d: Vec<[f32; 3]> = (0..n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let g = if i % 10 < 3 { 0.98 } else if i % 97 == 0 { 0.985 + (i % 7) as f32 * 0.004 } else { t * 0.9 };
                [t * 0.95, g, 0.2]
            })
            .collect();
        let c = clip_levels(&d);
        assert!(c[0].is_infinite(), "{c:?}");
        assert!((c[1] - 0.98).abs() < 0.003, "{c:?}");
        assert!(c[2].is_infinite(), "{c:?}");
    }

    #[test]
    fn rebase_carries_ai_change() {
        let img0 = RgbImage::from_fn(4, 1, |x, _| image::Rgb([100 + x as u8 * 20, 90, 80]));
        let mut staged = img0.clone();
        staged.put_pixel(1, 0, image::Rgb([150, 120, 110])); // the AI changed one pixel
        // One stop brighter in linear light.
        let img = RgbImage::from_fn(4, 1, |x, _| {
            let p = img0.get_pixel(x, 0);
            image::Rgb(p.0.map(|v| (lin_to_srgb((srgb_to_lin(v as f32 / 255.0) * 2.0).min(1.0)) * 255.0).round() as u8))
        });
        let r = rebase(&staged, &img0, &img);
        assert_eq!(r.get_pixel(0, 0), img.get_pixel(0, 0));
        assert_eq!(r.get_pixel(2, 0), img.get_pixel(2, 0));
        let want = image::Rgb([150u8, 120, 110].map(|v| (lin_to_srgb((srgb_to_lin(v as f32 / 255.0) * 2.0).min(1.0)) * 255.0).round() as u8));
        let got = r.get_pixel(1, 0);
        for ch in 0..3 {
            assert!((got[ch] as i32 - want[ch] as i32).abs() <= 1, "{got:?} {want:?}");
        }
    }

    #[test]
    fn shrunk_averages() {
        let c = neutral_color();
        let lin = Linear { w: 4, h: 2, cam: vec![[1000, 2000, 3000]; 8], color: c, full_w: 4, full_h: 2 };
        let s = lin.shrunk(2);
        assert_eq!((s.w, s.h), (2, 1));
        assert_eq!(s.cam[0], [1000, 2000, 3000]);
    }
}

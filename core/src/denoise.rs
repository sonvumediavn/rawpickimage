//! «Khử nhiễu»: noise removal in the spirit of Neat Image, on the CPU.
//!
//! The picture is split into detail layers (an "à trous" wavelet: the first layer holds
//! single-pixel grain, each next one features twice as big, up to colour blotches tens of
//! pixels across). The noise of every layer is measured where the picture is flattest, apart
//! for dark and light parts (noise is stronger in the shadows), and each layer then keeps only
//! what stands out of its own noise. Brightness and colour are done apart: colour noise can go
//! almost entirely, brightness noise only as far as its slider says, so skin, hair and fabric
//! keep a natural grain instead of turning to plastic.

use crate::retouch::Plane;
use image::RgbImage;
use rayon::prelude::*;

/// Detail layers for brightness and for colour (colour blotches are bigger).
const LAYERS_Y: usize = 5;
const LAYERS_C: usize = 6;
/// Brightness bands the noise is measured in.
const BANDS: usize = 6;
/// Side of the blocks the noise is measured on.
const BLOCK: usize = 16;
/// Share of the blocks of a band, the flattest, the noise is read from.
const FLAT: f32 = 0.12;

/// Mirror an index into 0..n (edges reflected, as the transform expects).
#[inline]
fn mirror(i: isize, n: usize) -> usize {
    let n = n as isize;
    let mut i = i;
    if i < 0 {
        i = -i;
    }
    if i >= n {
        i = 2 * n - 2 - i;
    }
    i.clamp(0, n - 1) as usize
}

/// One step of the B3-spline à trous transform: a blur with [1 4 6 4 1]/16, taps `step` apart.
fn spline_blur(p: &Plane, step: usize) -> Plane {
    const K: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
    let (w, h) = (p.w, p.h);
    let s = step as isize;
    let mut tmp = vec![0f32; w * h];
    tmp.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let src = &p.d[y * w..(y + 1) * w];
        let edge = |x: usize| {
            let xi = x as isize;
            let mut acc = 0f32;
            for (k, kv) in K.iter().enumerate() {
                acc += kv * src[mirror(xi + (k as isize - 2) * s, w)];
            }
            acc
        };
        let (lo, hi) = ((2 * step).min(w), w.saturating_sub(2 * step).max((2 * step).min(w)));
        for x in 0..lo {
            row[x] = edge(x);
        }
        // Away from the edges: no mirroring, straight reads.
        for x in lo..hi {
            row[x] = K[0] * (src[x - 2 * step] + src[x + 2 * step]) + K[1] * (src[x - step] + src[x + step]) + K[2] * src[x];
        }
        for x in hi..w {
            row[x] = edge(x);
        }
    });
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        let yi = y as isize;
        let r: [&[f32]; 5] = std::array::from_fn(|k| {
            let at = mirror(yi + (k as isize - 2) * s, h) * w;
            &tmp[at..at + w]
        });
        for x in 0..w {
            row[x] = K[0] * (r[0][x] + r[4][x]) + K[1] * (r[1][x] + r[3][x]) + K[2] * r[2][x];
        }
    });
    Plane { w, h, d: out }
}

/// Where the noise is measured: the whole picture when it is small, else a grid of regions
/// spread over it (noise is alike all over a photo; 3 MP of it is plenty, and four to eight
/// times faster on a 24 MP one). Each region is (x, y, side, margin): blocks within `margin` of
/// its edge are left out, the transform there sees mirrored pixels instead of the picture.
fn regions(w: usize, h: usize) -> Vec<(usize, usize, usize, usize)> {
    const SIDE: usize = 448;
    const MARGIN: usize = 64;
    if w * h <= 6_000_000 || w < SIDE || h < SIDE {
        return vec![(0, 0, 0, 0)];
    }
    let (gx, gy) = if w >= h { (5, 3) } else { (3, 5) };
    let mut v = vec![];
    for j in 0..gy {
        for i in 0..gx {
            let x = (w - SIDE) * (2 * i + 1) / (2 * gx);
            let y = (h - SIDE) * (2 * j + 1) / (2 * gy);
            v.push((x, y, SIDE, MARGIN));
        }
    }
    v
}

fn crop(p: &Plane, x0: usize, y0: usize, side: usize) -> Plane {
    let mut d = Vec::with_capacity(side * side);
    for y in y0..y0 + side {
        d.extend_from_slice(&p.d[y * p.w + x0..y * p.w + x0 + side]);
    }
    Plane { w: side, h: side, d }
}

/// Mean |layer| of every block (for each layer), and the brightness there: what the noise
/// profile is read from.
fn block_levels(p: &Plane, bright: &Plane, layers: usize) -> (Vec<Vec<f32>>, Vec<f32>) {
    let mut levels = vec![vec![]; layers];
    let mut lights = vec![];
    for (x0, y0, side, margin) in regions(p.w, p.h) {
        let (part, light) = if side == 0 { (p.clone(), bright.clone()) } else { (crop(p, x0, y0, side), crop(bright, x0, y0, side)) };
        let (w, h) = (part.w, part.h);
        let blocks: Vec<(usize, usize)> = (margin / BLOCK..(h - margin).div_ceil(BLOCK))
            .flat_map(|by| (margin / BLOCK..(w - margin).div_ceil(BLOCK)).map(move |bx| (bx, by)))
            .collect();
        lights.extend(blocks.iter().map(|(bx, by)| light.d[(by * BLOCK + BLOCK / 2).min(h - 1) * w + (bx * BLOCK + BLOCK / 2).min(w - 1)]));
        let mut c = part;
        for (j, lv) in levels.iter_mut().enumerate() {
            let next = spline_blur(&c, 1 << j);
            lv.par_extend(blocks.par_iter().map(|(bx, by)| {
                let (mut s, mut n) = (0f32, 0usize);
                for y in by * BLOCK..((by + 1) * BLOCK).min(h) {
                    for x in bx * BLOCK..((bx + 1) * BLOCK).min(w) {
                        let i = y * w + x;
                        s += (c.d[i] - next.d[i]).abs();
                        n += 1;
                    }
                }
                s / n.max(1) as f32
            }));
            c = next;
        }
    }
    (levels, lights)
}

/// Noise of each layer, in each brightness band.
struct Profile {
    centers: [f32; BANDS],
    sigma: Vec<[f32; BANDS]>,
}

impl Profile {
    /// From the blocks' levels and their brightness: in each band, the flattest blocks (least
    /// detail over all layers) hold noise only.
    fn measure(levels: &[Vec<f32>], bright: &[f32]) -> Option<Profile> {
        let n = bright.len();
        if n < 8 {
            return None;
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|a, b| bright[*a].partial_cmp(&bright[*b]).unwrap_or(std::cmp::Ordering::Equal));
        let mut centers = [0f32; BANDS];
        let mut sigma = vec![[0f32; BANDS]; levels.len()];
        // Mean |x| of Gaussian noise is 0.798 σ.
        let to_sigma = 1.0 / 0.798;
        for b in 0..BANDS {
            let part = &order[b * n / BANDS..((b + 1) * n / BANDS).max(b * n / BANDS + 1)];
            centers[b] = part.iter().map(|i| bright[*i]).sum::<f32>() / part.len() as f32;
            let mut by_detail: Vec<(f32, usize)> = part.iter().map(|i| (levels.iter().map(|l| l[*i]).sum::<f32>(), *i)).collect();
            by_detail.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let take = ((by_detail.len() as f32 * FLAT).ceil() as usize).clamp(1, by_detail.len());
            for (j, l) in levels.iter().enumerate() {
                let mut v: Vec<f32> = by_detail[..take].iter().map(|(_, i)| l[*i]).collect();
                v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                sigma[j][b] = v[v.len() / 2] * to_sigma;
            }
        }
        // A band with no flat part (all hair, all fabric) reads too high: no band above twice
        // the middle one.
        for s in sigma.iter_mut() {
            let mut v = s.to_vec();
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let cap = v[BANDS / 2] * 2.0;
            for x in s.iter_mut() {
                *x = x.min(cap);
            }
        }
        Some(Profile { centers, sigma })
    }

    #[inline]
    fn at(&self, layer: usize, bright: f32) -> f32 {
        let (c, s) = (&self.centers, &self.sigma[layer]);
        if bright <= c[0] {
            return s[0];
        }
        for b in 1..BANDS {
            if bright <= c[b] {
                let t = (bright - c[b - 1]) / (c[b] - c[b - 1]).max(1e-6);
                return s[b - 1] + (s[b] - s[b - 1]) * t;
            }
        }
        s[BANDS - 1]
    }
}

/// Each layer keeps what stands out of `k`× its noise (a soft, Wiener-like cut: strong detail
/// passes untouched, what is as weak as the noise mostly goes). `keep` of the finest layer's
/// removed part goes back: a trace of grain looks like a photo, none looks like plastic.
fn clean(p: &Plane, bright: &Plane, prof: &Profile, layers: usize, k: f32, keep: f32) -> Plane {
    let mut out = Plane::new(p.w, p.h, 0.0);
    let mut c = p.clone();
    for j in 0..layers {
        let next = spline_blur(&c, 1 << j);
        out.d.par_iter_mut().enumerate().for_each(|(i, o)| {
            let w = c.d[i] - next.d[i];
            let t = k * prof.at(j, bright.d[i]);
            let w2 = w * w;
            let kept = w * w2 / (w2 + t * t + 1e-12);
            *o += if j == 0 { kept + (w - kept) * keep } else { kept };
        });
        c = next;
    }
    out.d.par_iter_mut().zip(&c.d).for_each(|(o, base)| *o += base);
    out
}

/// Take the noise out of `img`: `luma` (0–100) the grain in the brightness, `chroma` (0–100) the
/// coloured speckles and blotches.
pub fn denoise(img: &mut RgbImage, luma: f32, chroma: f32) {
    let (kl, kc) = ((luma / 100.0).clamp(0.0, 1.0), (chroma / 100.0).clamp(0.0, 1.0));
    if kl <= 0.0 && kc <= 0.0 {
        return;
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w < 2 * BLOCK || h < 2 * BLOCK {
        return;
    }
    let n = w * h;
    let mut y = Plane::new(w, h, 0.0);
    let mut cb = Plane::new(w, h, 0.0);
    let mut cr = Plane::new(w, h, 0.0);
    let raw = img.as_raw();
    y.d.par_iter_mut().zip(cb.d.par_iter_mut()).zip(cr.d.par_iter_mut()).enumerate().for_each(|(i, ((yy, b), r))| {
        let (pr, pg, pb) = (raw[3 * i] as f32 / 255.0, raw[3 * i + 1] as f32 / 255.0, raw[3 * i + 2] as f32 / 255.0);
        let l = 0.299 * pr + 0.587 * pg + 0.114 * pb;
        *yy = l;
        *b = (pb - l) * 0.564;
        *r = (pr - l) * 0.713;
    });
    // Brightness around each pixel (what its noise depends on), and per block.
    let bright = spline_blur(&spline_blur(&y, 1), 2);
    let profile = |p: &Plane, layers: usize| {
        let (levels, lights) = block_levels(p, &bright, layers);
        Profile::measure(&levels, &lights)
    };
    // Each channel is replaced by its cleaned self as soon as it is done (a 24 MP photo takes
    // about 100 MB a plane).
    if kl > 0.0 {
        if let Some(p) = profile(&y, LAYERS_Y) {
            // 50 on the slider: what is as strong as the noise is mostly gone; 100: twice that.
            y = clean(&y, &bright, &p, LAYERS_Y, 1.6 * kl, 0.15 * (1.0 - kl * 0.5));
        }
    }
    if kc > 0.0 {
        for ch in [&mut cb, &mut cr] {
            if let Some(p) = profile(ch, LAYERS_C) {
                *ch = clean(ch, &bright, &p, LAYERS_C, 3.0 * kc, 0.0);
            }
        }
    }
    drop(bright);
    let (yy, bb, rr) = (&y.d, &cb.d, &cr.d);
    let to_u8 = |v: f32| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    img.par_chunks_mut(3).enumerate().take(n).for_each(|(i, px)| {
        let (l, b, r) = (yy[i], bb[i], rr[i]);
        let red = l + 1.403 * r;
        let blue = l + 1.773 * b;
        let green = (l - 0.299 * red - 0.114 * blue) / 0.587;
        px[0] = to_u8(red);
        px[1] = to_u8(green);
        px[2] = to_u8(blue);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat grey with noise comes out much flatter; a sharp edge stays sharp.
    #[test]
    fn removes_noise_keeps_edges() {
        let (w, h) = (160u32, 120u32);
        let mut seed = 12345u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let mut img = RgbImage::new(w, h);
        for (x, _, p) in img.enumerate_pixels_mut() {
            let base = if x < w / 2 { 70.0 } else { 180.0 };
            for c in 0..3 {
                // About ±8 levels of noise, a bit different in each channel (colour noise).
                let n = (rnd() + rnd() + rnd() - 1.5) * 16.0;
                p[c] = (base + n).clamp(0.0, 255.0) as u8;
            }
        }
        let sd = |img: &RgbImage, x0: u32, x1: u32| {
            let v: Vec<f32> = img.enumerate_pixels().filter(|(x, y, _)| *x >= x0 && *x < x1 && *y > 10 && *y < h - 10).map(|(_, _, p)| p[1] as f32).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|a| (a - m) * (a - m)).sum::<f32>() / v.len() as f32).sqrt()
        };
        let before = sd(&img, 10, w / 2 - 10);
        let mut out = img.clone();
        denoise(&mut out, 70.0, 70.0);
        let after = sd(&out, 10, w / 2 - 10);
        assert!(after < before * 0.6, "noise {before} → {after}");
        // The edge: a column left of it and one right of it stay apart.
        let col = |img: &RgbImage, x: u32| (20..h - 20).map(|y| img.get_pixel(x, y)[1] as f32).sum::<f32>() / (h - 40) as f32;
        assert!(col(&out, w / 2 - 2) < 100.0 && col(&out, w / 2 + 1) > 150.0);
    }
}

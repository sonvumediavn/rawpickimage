//! Crop-Delta-Blend (Phase 5, step 3): a face model works on a small square of its own (512 for
//! the skin model, 768 for the blemish finder), the photo keeps its resolution.
//!
//! 1. [`FaceCrop::around`]: the face box with a margin, made square, in photo pixels. It may run
//!    past the photo's edge: those pixels repeat the edge, so a face at the border is never shown
//!    to a model stretched (the models want a square face).
//! 2. [`FaceCrop::to_model`]: that square shrunk to the model's size with Lanczos-3.
//! 3. The model.
//! 4. [`Delta`]: what the model changed, at its own size (out − in, in 0–1 units of the photo's
//!    sRGB values).
//! 5. [`Delta::up`]: the change brought back to the photo's pixels with Catmull-Rom (16 taps),
//!    to be added there: `out = src + amount · weight · feather · delta` ([`blend`]).
//!
//! The photo's own fine detail (pores, hair, lashes) never goes through the model, so it stays
//! as shot; what the model does at its size comes back soft. Right for work of low frequency
//! (even tone, redness, light and shade); a blemish is healed 1:1 around the mark instead
//! (`ai_fill_pass`), since one smaller than about 3 model pixels keeps up to 39% of itself.

use super::*;

/// A square of the photo around a face, in photo pixels. May reach past the photo's edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceCrop {
    pub x: i64,
    pub y: i64,
    pub side: u32,
}

impl FaceCrop {
    /// The face box with `margin` of its longer side added on each side (the skin models were
    /// tuned on 0.25: 1.5 times the box). None for a face under 32 px across that way.
    pub fn around(face: &RawFace, margin: f32) -> Option<FaceCrop> {
        let side = (face.w.max(face.h) * (1.0 + 2.0 * margin)).round();
        if !(side >= 32.0) || !side.is_finite() {
            return None;
        }
        let (cx, cy) = (face.x + face.w / 2.0, face.y + face.h / 2.0);
        Some(FaceCrop { x: (cx - side / 2.0).round() as i64, y: (cy - side / 2.0).round() as i64, side: side as u32 })
    }

    /// The part of the square inside a `iw` × `ih` photo: left, top, width, height.
    pub fn inside(&self, iw: u32, ih: u32) -> Option<(u32, u32, u32, u32)> {
        let l = self.x.max(0);
        let t = self.y.max(0);
        let r = (self.x + self.side as i64).min(iw as i64);
        let b = (self.y + self.side as i64).min(ih as i64);
        (r > l && b > t).then_some((l as u32, t as u32, (r - l) as u32, (b - t) as u32))
    }

    /// The model's `n` × `n` picture of the square: the photo's edge repeated where the square
    /// runs past it, shrunk with Lanczos-3 (widened by the scale, so nothing aliases).
    pub fn to_model(&self, img: &RgbImage, n: u32) -> RgbImage {
        let (iw, ih) = img.dimensions();
        let full = RgbImage::from_fn(self.side, self.side, |x, y| {
            let px = (self.x + x as i64).clamp(0, iw as i64 - 1) as u32;
            let py = (self.y + y as i64).clamp(0, ih as i64 - 1) as u32;
            *img.get_pixel(px, py)
        });
        if self.side == n {
            return full;
        }
        use fast_image_resize as fr;
        let lanczos = || -> Option<RgbImage> {
            let src = fr::images::ImageRef::new(self.side, self.side, full.as_raw(), fr::PixelType::U8x3).ok()?;
            let mut dst = fr::images::Image::new(n, n, fr::PixelType::U8x3);
            let opt = fr::ResizeOptions::new().resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::Lanczos3));
            fr::Resizer::new().resize(&src, &mut dst, &opt).ok()?;
            RgbImage::from_raw(n, n, dst.into_vec())
        };
        lanczos().unwrap_or_else(|| image::imageops::resize(&full, n, n, image::imageops::FilterType::Lanczos3))
    }

    /// Where photo pixel (`px`, `py`) falls on the model's `n` × `n` grid: the model pixel it
    /// lies on, clamped to the grid.
    pub fn cell(&self, px: u32, py: u32, n: u32) -> usize {
        let k = n as f32 / self.side as f32;
        let gx = (((px as i64 - self.x) as f32 + 0.5) * k).floor().clamp(0.0, (n - 1) as f32) as usize;
        let gy = (((py as i64 - self.y) as f32 + 0.5) * k).floor().clamp(0.0, (n - 1) as f32) as usize;
        gy * n as usize + gx
    }

    /// 0 at the square's edge, 1 from `f` of its side inwards (ModelScope's fade: 0.04).
    pub fn feather(&self, px: u32, py: u32, f: f32) -> f32 {
        let s = self.side as f32;
        let (cx, cy) = ((px as i64 - self.x) as f32 + 0.5, (py as i64 - self.y) as f32 + 0.5);
        let e = cx.min(cy).min(s - cx).min(s - cy);
        smoothstep(0.0, f * s, e)
    }
}

/// Catmull-Rom (cubic, a = −0.5): 1 at 0, 0 at the other whole numbers, smooth between.
pub fn catmull_rom(x: f32) -> f32 {
    let x = x.abs();
    if x <= 1.0 {
        1.5 * x * x * x - 2.5 * x * x + 1.0
    } else if x < 2.0 {
        -0.5 * x * x * x + 2.5 * x * x - 4.0 * x + 2.0
    } else {
        0.0
    }
}

/// What a model changed on one face, at its own size: three planes of `n` × `n`, in 0–1 units
/// of the photo's (sRGB) values.
#[derive(Clone, Debug)]
pub struct Delta {
    pub crop: FaceCrop,
    pub n: u32,
    pub d: [Vec<f32>; 3],
}

impl Delta {
    /// The change made by a model that returns a picture: `out` − `inp`, both `n` × `n`.
    pub fn between(crop: FaceCrop, inp: &RgbImage, out: &RgbImage) -> Option<Delta> {
        let n = inp.width();
        if inp.dimensions() != (n, n) || out.dimensions() != (n, n) {
            return None;
        }
        Some(Delta::from_fn(crop, n, |c, i| (out.as_raw()[i * 3 + c] as f32 - inp.as_raw()[i * 3 + c] as f32) / 255.0))
    }

    /// The change `f(channel, pixel index)` at each model pixel.
    pub fn from_fn(crop: FaceCrop, n: u32, f: impl Fn(usize, usize) -> f32 + Sync) -> Delta {
        let len = (n * n) as usize;
        Delta { crop, n, d: [0, 1, 2].map(|c| (0..len).into_par_iter().map(|i| f(c, i)).collect()) }
    }

    /// The change over the part of the square inside a `iw` × `ih` photo (`FaceCrop::inside`),
    /// read between the model's pixels with Catmull-Rom (16 taps, the grid's edge repeated).
    pub fn up(&self, iw: u32, ih: u32) -> Option<((u32, u32, u32, u32), [Plane; 3])> {
        let (l, t, w, h) = self.crop.inside(iw, ih)?;
        let n = self.n as usize;
        let k = self.n as f32 / self.crop.side as f32;
        // The four model pixels and their weights for each photo column, and each row.
        let taps = |p: i64| -> ([usize; 4], [f32; 4]) {
            let u = (p as f32 + 0.5) * k - 0.5;
            let i0 = u.floor() as i64 - 1;
            let mut idx = [0usize; 4];
            let mut wt = [0f32; 4];
            for j in 0..4 {
                let i = i0 + j as i64;
                idx[j] = i.clamp(0, n as i64 - 1) as usize;
                wt[j] = catmull_rom(u - i as f32);
            }
            let s: f32 = wt.iter().sum();
            (idx, wt.map(|v| v / s))
        };
        let cols: Vec<_> = (0..w).map(|x| taps(l as i64 + x as i64 - self.crop.x)).collect();
        let rows: Vec<_> = (0..h).map(|y| taps(t as i64 + y as i64 - self.crop.y)).collect();
        // Model rows any photo row reads.
        let (r0, r1) = rows.iter().fold((n, 0), |(a, b), (idx, _)| (a.min(idx[0]), b.max(idx[3] + 1)));
        let planes = [0, 1, 2].map(|c| {
            let d = &self.d[c];
            // Across first, for those model rows only.
            let across: Vec<Vec<f32>> = (r0..r1).into_par_iter().map(|r| cols.iter().map(|(idx, wt)| (0..4).map(|j| wt[j] * d[r * n + idx[j]]).sum()).collect()).collect();
            let mut out = Plane::new(w as usize, h as usize, 0.0);
            out.d.par_chunks_mut(w as usize).zip(rows.par_iter()).for_each(|(row, (idx, wt))| {
                for (x, v) in row.iter_mut().enumerate() {
                    *v = (0..4).map(|j| wt[j] * across[idx[j] - r0][x]).sum();
                }
            });
            out
        });
        Some(((l, t, w, h), planes))
    }
}

/// Step 5 for a model whose change goes in as it is: `out = src + amount · weight · feather ·
/// delta` over the face's square (`weight(px, py)` 0–1, feather over 4% of its side).
pub fn blend(img: &mut RgbImage, d: &Delta, amount: f32, weight: impl Fn(u32, u32) -> f32 + Sync) {
    let Some(((l, t, w, _), up)) = d.up(img.width(), img.height()) else { return };
    let stride = img.width() as usize * 3;
    let crop = d.crop;
    img.as_mut().par_chunks_mut(stride).enumerate().skip(t as usize).take(up[0].h).for_each(|(py, row)| {
        let y = py - t as usize;
        for x in 0..w as usize {
            let px = l + x as u32;
            let k = amount * weight(px, py as u32).clamp(0.0, 1.0) * crop.feather(px, py as u32, 0.04);
            if k <= 0.0 {
                continue;
            }
            for c in 0..3 {
                let i = px as usize * 3 + c;
                row[i] = to_u8(row[i] as f32 / 255.0 + k * up[c].d[y * w as usize + x]);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(x: f32, y: f32, w: f32) -> RawFace {
        RawFace { x, y, w, h: w, score: 1.0, lm: [(0.0, 0.0); 5] }
    }

    #[test]
    fn a_face_at_the_border_is_shown_square_with_the_edge_repeated() {
        // A face cut by the left edge: the square reaches past it.
        let img = RgbImage::from_fn(300, 200, |x, _| image::Rgb([(x.min(255)) as u8, 100, 50]));
        let c = FaceCrop::around(&face(-20.0, 50.0, 100.0), 0.25).unwrap();
        assert_eq!(c.side, 150);
        assert!(c.x < 0);
        assert_eq!(c.inside(300, 200), Some((0, 25, (c.x + 150) as u32, 150)));
        let m = c.to_model(&img, 64);
        assert_eq!(m.dimensions(), (64, 64));
        // Left of the photo the edge column (0) repeats; no stretching.
        assert!(m.get_pixel(2, 30)[0] <= 2);
        let right = m.get_pixel(63, 30)[0] as i64;
        assert!((right - (c.x + 150)).abs() <= 3, "{right}");
    }

    #[test]
    fn a_smooth_change_comes_back_whole_and_fine_detail_stays() {
        // Fine checker (pores) under a model that brightens the middle smoothly.
        let n = 64u32;
        let img = RgbImage::from_fn(256, 256, |x, y| {
            let v = if (x / 2 + y / 2) % 2 == 0 { 110 } else { 130 };
            image::Rgb([v, v, v])
        });
        let crop = FaceCrop { x: 0, y: 0, side: 256 };
        let small = crop.to_model(&img, n);
        // The checker is finer than the model's pixels: it is not in the small picture.
        let spread = small.pixels().map(|p| p[0] as i32).max().unwrap() - small.pixels().map(|p| p[0] as i32).min().unwrap();
        assert!(spread <= 6, "{spread}");
        let bump = |x: f32, y: f32| 0.1 * (-((x - 0.5).powi(2) + (y - 0.5).powi(2)) / 0.05).exp();
        let d = Delta::from_fn(crop, n, |_, i| bump(((i as u32 % n) as f32 + 0.5) / n as f32, ((i as u32 / n) as f32 + 0.5) / n as f32));
        let mut out = img.clone();
        blend(&mut out, &d, 1.0, |_, _| 1.0);
        // The middle is lighter by the bump (25 of 255), the checker's step still there.
        let mid = |im: &RgbImage| im.get_pixel(128, 128)[0] as i32;
        assert!((mid(&out) - mid(&img) - 25).abs() <= 2, "{} {}", mid(&out), mid(&img));
        let step = |im: &RgbImage| (im.get_pixel(128, 128)[0] as i32 - im.get_pixel(130, 128)[0] as i32).abs();
        assert_eq!(step(&out), step(&img));
        // Near the square's edge the feather takes the change away.
        assert_eq!(out.get_pixel(0, 128), img.get_pixel(0, 128));
    }

    #[test]
    fn catmull_rom_brings_back_the_grid_exactly_at_its_pixels() {
        let n = 16u32;
        let crop = FaceCrop { x: 0, y: 0, side: n };
        let d = Delta::from_fn(crop, n, |c, i| (i as f32 * 0.01 + c as f32).sin());
        let (_, up) = d.up(n, n).unwrap();
        for c in 0..3 {
            for i in 0..(n * n) as usize {
                assert!((up[c].d[i] - d.d[c][i]).abs() < 1e-5);
            }
        }
        // And a linear ramp stays a ramp between them (twice the size).
        let crop2 = FaceCrop { x: 0, y: 0, side: 2 * n };
        let ramp = Delta::from_fn(crop2, n, |_, i| (i as u32 % n) as f32);
        let (_, up) = ramp.up(2 * n, 2 * n).unwrap();
        for x in 4..(2 * n as usize - 4) {
            let want = (x as f32 + 0.5) / 2.0 - 0.5;
            assert!((up[0].d[x] - want).abs() < 1e-4, "{x} {} {want}", up[0].d[x]);
        }
    }
}

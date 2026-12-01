//! Colour looks as 3D lookup tables (.cube): learned from pairs of photos (the original and the
//! same photo edited in another app, e.g. MagiMir or Evoto), read from and written to .cube
//! files (Lightroom, Photoshop, Resolve), applied with trilinear interpolation.
//!
//! Learning: both photos of a pair are brought to the same small size, every pixel says "this
//! colour became that colour", and the offsets are averaged into the grid (trilinear splat).
//! Grid points no photo reached are filled smoothly from their neighbours, so the look also
//! works on colours the sample photos did not have.

use image::RgbImage;
use rayon::prelude::*;

/// Grid size of learned looks (33 is what Lightroom and Resolve write).
pub const N: usize = 33;
/// Pairs are compared at this long side: enough colours, little effect of small shifts.
const FIT_LONG: u32 = 640;

#[derive(Debug, Clone, PartialEq)]
pub struct Lut {
    pub n: usize,
    /// Output colours, 0–1, red fastest (the .cube order).
    pub d: Vec<[f32; 3]>,
}

impl Lut {
    pub fn identity(n: usize) -> Self {
        let k = (n - 1) as f32;
        let mut d = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    d.push([r as f32 / k, g as f32 / k, b as f32 / k]);
                }
            }
        }
        Lut { n, d }
    }

    /// The colour `c` (0–1 each) becomes.
    pub fn at(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.n;
        let k = (n - 1) as f32;
        let mut i0 = [0usize; 3];
        let mut f = [0f32; 3];
        for a in 0..3 {
            let x = (c[a].clamp(0.0, 1.0)) * k;
            let i = (x.floor() as usize).min(n - 2);
            i0[a] = i;
            f[a] = x - i as f32;
        }
        let idx = |r: usize, g: usize, b: usize| (b * n + g) * n + r;
        let mut o = [0f32; 3];
        for (dr, wr) in [(0usize, 1.0 - f[0]), (1, f[0])] {
            for (dg, wg) in [(0usize, 1.0 - f[1]), (1, f[1])] {
                for (db, wb) in [(0usize, 1.0 - f[2]), (1, f[2])] {
                    let w = wr * wg * wb;
                    if w == 0.0 {
                        continue;
                    }
                    let v = self.d[idx(i0[0] + dr, i0[1] + dg, i0[2] + db)];
                    o[0] += v[0] * w;
                    o[1] += v[1] * w;
                    o[2] += v[2] * w;
                }
            }
        }
        o
    }

    /// Apply to a picture, `amount` 0–1 (0 leaves it, 1 is the full look).
    pub fn apply(&self, img: &mut RgbImage, amount: f32) {
        let a = amount.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        // A table for the 8-bit inputs would be 16.7 M entries: interpolate instead, in parallel.
        let w = img.width() as usize * 3;
        img.as_mut().par_chunks_mut(w).for_each(|row| {
            for p in row.chunks_exact_mut(3) {
                let c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
                let o = self.at(c);
                for ch in 0..3 {
                    let v = c[ch] + (o[ch] - c[ch]) * a;
                    p[ch] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    }

    /// As a .cube file.
    pub fn to_cube(&self, title: &str) -> String {
        let mut s = format!("TITLE \"{}\"\n# SonVu Raw Pick\nLUT_3D_SIZE {}\nDOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n", title.replace('"', "'"), self.n);
        for v in &self.d {
            s.push_str(&format!("{:.6} {:.6} {:.6}\n", v[0], v[1], v[2]));
        }
        s
    }

    /// Read a .cube file (3D tables only).
    pub fn from_cube(text: &str) -> anyhow::Result<Self> {
        let mut n = 0usize;
        let (mut lo, mut hi) = ([0f32; 3], [1f32; 3]);
        let mut d = vec![];
        for line in text.lines() {
            let l = line.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let mut it = l.split_whitespace();
            let head = it.next().unwrap_or("");
            match head {
                "LUT_3D_SIZE" => n = it.next().and_then(|x| x.parse().ok()).unwrap_or(0),
                "LUT_1D_SIZE" => anyhow::bail!("Đây là LUT 1D, app chỉ dùng LUT 3D"),
                "DOMAIN_MIN" | "DOMAIN_MAX" => {
                    let v: Vec<f32> = it.filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 3 {
                        if head == "DOMAIN_MIN" {
                            lo = [v[0], v[1], v[2]];
                        } else {
                            hi = [v[0], v[1], v[2]];
                        }
                    }
                }
                "TITLE" | "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => {}
                _ => {
                    let v: Vec<f32> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                    if v.len() == 3 {
                        d.push([v[0], v[1], v[2]]);
                    }
                }
            }
        }
        anyhow::ensure!((2..=129).contains(&n), "Không thấy LUT_3D_SIZE hợp lệ");
        anyhow::ensure!(d.len() == n * n * n, "LUT thiếu dữ liệu ({} / {} dòng)", d.len(), n * n * n);
        // Outputs are in the same range as the inputs.
        for v in d.iter_mut() {
            for c in 0..3 {
                let span = (hi[c] - lo[c]).max(1e-6);
                v[c] = ((v[c] - lo[c]) / span).clamp(0.0, 1.0);
            }
        }
        Ok(Lut { n, d })
    }
}

/// Learns a look from pairs of photos.
pub struct Fitter {
    n: usize,
    /// Weight and weighted sum of (edited − original) per grid point.
    w: Vec<f32>,
    off: Vec<[f32; 3]>,
    pub pairs: usize,
}

impl Default for Fitter {
    fn default() -> Self {
        Self::new(N)
    }
}

impl Fitter {
    pub fn new(n: usize) -> Self {
        Fitter { n, w: vec![0.0; n * n * n], off: vec![[0.0; 3]; n * n * n], pairs: 0 }
    }

    /// Add one pair (any sizes, same framing). Errs when the edited photo is cropped or turned.
    pub fn add(&mut self, src: &RgbImage, dst: &RgbImage) -> Result<(), String> {
        let ra = src.width() as f32 / src.height().max(1) as f32;
        let rb = dst.width() as f32 / dst.height().max(1) as f32;
        if (ra / rb - 1.0).abs() > 0.015 {
            return Err(format!("khác khung hình ({}×{} so với {}×{}), có thể đã cắt hoặc xoay", src.width(), src.height(), dst.width(), dst.height()));
        }
        let s = FIT_LONG as f32 / src.width().max(src.height()) as f32;
        let (w, h) = (((src.width() as f32 * s).round() as u32).max(8), ((src.height() as f32 * s).round() as u32).max(8));
        let a = crate::metrics::resize(src, w, h);
        let b = crate::metrics::resize(dst, w, h);
        // The two must be the same picture: their brightness patterns line up.
        let corr = luma_corr(&a, &b);
        if corr < 0.75 {
            return Err(format!("hai ảnh không khớp nhau (độ giống {:.2})", corr));
        }
        let (w, h) = (w as usize, h as usize);
        let luma = |img: &RgbImage, x: usize, y: usize| {
            let p = img.get_pixel(x as u32, y as u32);
            (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0
        };
        let n = self.n;
        let k = (n - 1) as f32;
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                // Edges move a little when the other app reshapes or retouches: trust flat areas.
                let gx = luma(&a, x + 1, y) - luma(&a, x - 1, y);
                let gy = luma(&a, x, y + 1) - luma(&a, x, y - 1);
                let g2 = gx * gx + gy * gy;
                let mut wt = 1.0 / (1.0 + g2 / 0.004);
                let p = a.get_pixel(x as u32, y as u32);
                let q = b.get_pixel(x as u32, y as u32);
                // Clipped colours say little about the mapping.
                if p.0.iter().chain(q.0.iter()).any(|v| *v >= 254 || *v <= 1) {
                    wt *= 0.2;
                }
                let c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
                let d = [q[0] as f32 / 255.0 - c[0], q[1] as f32 / 255.0 - c[1], q[2] as f32 / 255.0 - c[2]];
                let mut i0 = [0usize; 3];
                let mut f = [0f32; 3];
                for ax in 0..3 {
                    let v = c[ax] * k;
                    let i = (v.floor() as usize).min(n - 2);
                    i0[ax] = i;
                    f[ax] = v - i as f32;
                }
                for (dr, wr) in [(0usize, 1.0 - f[0]), (1, f[0])] {
                    for (dg, wg) in [(0usize, 1.0 - f[1]), (1, f[1])] {
                        for (db, wb) in [(0usize, 1.0 - f[2]), (1, f[2])] {
                            let ww = wr * wg * wb * wt;
                            if ww <= 0.0 {
                                continue;
                            }
                            let i = ((i0[2] + db) * n + i0[1] + dg) * n + i0[0] + dr;
                            self.w[i] += ww;
                            for ch in 0..3 {
                                self.off[i][ch] += ww * d[ch];
                            }
                        }
                    }
                }
            }
        }
        self.pairs += 1;
        Ok(())
    }

    /// The learned look: data where the photos had colours, smooth fill elsewhere.
    pub fn finish(&self) -> Lut {
        let n = self.n;
        let total: f32 = self.w.iter().sum();
        let used = self.w.iter().filter(|v| **v > 0.0).count().max(1);
        // How strongly neighbours pull: a grid point with average data keeps ~90 % of its own.
        let lambda = 0.02 * total / used as f32;
        let data: Vec<[f32; 3]> = self.w.iter().zip(&self.off).map(|(w, o)| if *w > 0.0 { [o[0] / w, o[1] / w, o[2] / w] } else { [0.0; 3] }).collect();
        let mut cur = data.clone();
        let idx = |r: usize, g: usize, b: usize| (b * n + g) * n + r;
        for _ in 0..300 {
            let next: Vec<[f32; 3]> = (0..n * n * n)
                .into_par_iter()
                .map(|i| {
                    let (r, g, b) = (i % n, (i / n) % n, i / (n * n));
                    let mut s = [0f32; 3];
                    let mut m = 0f32;
                    let mut add = |j: usize| {
                        for ch in 0..3 {
                            s[ch] += cur[j][ch];
                        }
                        m += 1.0;
                    };
                    if r > 0 { add(idx(r - 1, g, b)); }
                    if r + 1 < n { add(idx(r + 1, g, b)); }
                    if g > 0 { add(idx(r, g - 1, b)); }
                    if g + 1 < n { add(idx(r, g + 1, b)); }
                    if b > 0 { add(idx(r, g, b - 1)); }
                    if b + 1 < n { add(idx(r, g, b + 1)); }
                    let c = self.w[i];
                    let den = c + lambda * m;
                    let mut o = [0f32; 3];
                    for ch in 0..3 {
                        o[ch] = (c * data[i][ch] + lambda * s[ch]) / den.max(1e-12);
                    }
                    o
                })
                .collect();
            cur = next;
        }
        let mut lut = Lut::identity(n);
        for (v, o) in lut.d.iter_mut().zip(&cur) {
            for ch in 0..3 {
                v[ch] = (v[ch] + o[ch]).clamp(0.0, 1.0);
            }
        }
        lut
    }
}

/// Correlation of the brightness of two same-size pictures (1 = the same picture).
fn luma_corr(a: &RgbImage, b: &RgbImage) -> f32 {
    let l = |p: &image::Rgb<u8>| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
    let n = (a.width() * a.height()) as f64;
    let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f64, 0f64, 0f64, 0f64, 0f64);
    for (p, q) in a.pixels().zip(b.pixels()) {
        let (x, y) = (l(p), l(q));
        sa += x;
        sb += y;
        saa += x * x;
        sbb += y * y;
        sab += x * y;
    }
    let cov = sab / n - sa / n * sb / n;
    let va = saa / n - (sa / n).powi(2);
    let vb = sbb / n - (sb / n).powi(2);
    (cov / (va * vb).sqrt().max(1e-9)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(w: u32, h: u32) -> RgbImage {
        // Smooth gradients plus blobs: many colours, like a photo.
        RgbImage::from_fn(w, h, |x, y| {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let r = 0.5 + 0.45 * (fx * 6.0 + fy * 2.0).sin();
            let g = 0.5 + 0.45 * (fy * 5.0 - fx * 3.0).cos();
            let b = 0.5 + 0.45 * (fx * 4.0 * fy + 1.0).sin();
            image::Rgb([(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8])
        })
    }

    fn look(c: [f32; 3]) -> [f32; 3] {
        // Brighter, warmer, greens pushed: a typical wedding grade.
        let lift = |v: f32| v.powf(0.8);
        [lift(c[0]) * 0.97 + 0.03, (lift(c[1]) * 1.02).min(1.0), lift(c[2]) * 0.92]
    }

    #[test]
    fn learns_a_look_from_pairs() {
        let a = scene(800, 600);
        let mut b = a.clone();
        for p in b.pixels_mut() {
            let o = look([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]);
            *p = image::Rgb([(o[0] * 255.0).round() as u8, (o[1] * 255.0).round() as u8, (o[2] * 255.0).round() as u8]);
        }
        // The edited one was exported smaller.
        let b = crate::metrics::resize(&b, 400, 300);
        let mut f = Fitter::default();
        f.add(&a, &b).unwrap();
        let lut = f.finish();
        let mut worst = 0f32;
        for p in a.pixels().step_by(97) {
            let c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
            let (got, want) = (lut.at(c), look(c));
            for ch in 0..3 {
                worst = worst.max((got[ch] - want[ch]).abs());
            }
        }
        assert!(worst < 6.0 / 255.0, "worst {}", worst * 255.0);
        // Unseen colours stay sensible (no wild jumps).
        let o = lut.at([0.02, 0.98, 0.02]);
        assert!(o.iter().all(|v| (0.0..=1.0).contains(v)));
    }

    #[test]
    fn refuses_cropped_or_other_pictures() {
        let a = scene(800, 600);
        let mut f = Fitter::default();
        assert!(f.add(&a, &crate::metrics::resize(&a, 600, 600)).is_err());
        let other = RgbImage::from_fn(800, 600, |x, y| image::Rgb([((x * 7 + y * 3) % 256) as u8, ((x * x + y) % 256) as u8, ((y * 5) % 256) as u8]));
        assert!(f.add(&a, &other).is_err());
    }

    #[test]
    fn cube_round_trip() {
        let mut f = Fitter::new(9);
        let a = scene(200, 150);
        f.add(&a, &a).unwrap();
        let lut = f.finish();
        let back = Lut::from_cube(&lut.to_cube("thử")).unwrap();
        assert_eq!(back.n, 9);
        for (x, y) in lut.d.iter().zip(&back.d) {
            for c in 0..3 {
                assert!((x[c] - y[c]).abs() < 1e-5);
            }
        }
        // Identity stays identity.
        let o = back.at([0.3, 0.6, 0.9]);
        assert!((o[0] - 0.3).abs() < 0.01 && (o[1] - 0.6).abs() < 0.01 && (o[2] - 0.9).abs() < 0.01, "{o:?}");
    }
}

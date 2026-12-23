//! Colour looks as 3D lookup tables (.cube): learned from pairs of photos (the original and the
//! same photo edited in another app, e.g. MagiMir or Evoto), read from and written to .cube
//! files (Lightroom, Photoshop, Resolve), applied with tetrahedral interpolation (as those apps
//! apply them).
//!
//! Learning: both photos of a pair are brought to the same small size, every pixel says "this
//! colour became that colour", and the offsets are averaged into the grid (trilinear splat).
//! Grid points no photo reached are filled smoothly from their neighbours, so the look also
//! works on colours the sample photos did not have.
//!
//! Apps like MagiMir treat skin and background apart (skin brighter and pinker, a yellow-green
//! background greener), and a tan skin shadow and an olive background can be the very same
//! colour. So skin (from the face parser) gets its own table, used where the parser sees skin.

use image::{GrayImage, RgbImage};
use rayon::prelude::*;

/// Grid size of learned looks (33 is what Lightroom and Resolve write).
pub const N: usize = 33;
/// Pairs are compared at this long side: enough colours, little effect of small shifts.
const FIT_LONG: u32 = 640;
/// Side the two photos are compared at to tell they are the same picture.
const CHECK_LONG: u32 = 64;
/// How strongly the grid is smoothed: a grid point with average data keeps ~75 % of its own,
/// smooth enough that noise and small mismatches in the pairs do not make blotches.
const SMOOTH: f32 = 0.06;
/// Skin is smoothed much more: a skin look is close to one tone curve and colour balance for
/// all skin, so brows and shadowed skin follow the lit skin instead of keeping a colour cast.
const SMOOTH_SKIN: f32 = 1.5;
/// A pixel this far (0–1 RGB) from what its colour does in the rest of the photo counts half.
const AGREE: f32 = 0.05;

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

    /// The colour `c` (0–1 each) becomes: tetrahedral interpolation, as Resolve, Photoshop and
    /// Lightroom apply a .cube. A grey is mixed only from the grid's greys (the cube's diagonal),
    /// so a look that keeps greys neutral keeps them neutral between grid points too, which
    /// trilinear interpolation (all eight corners) does not.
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
        let at = |dr: usize, dg: usize, db: usize| self.d[((i0[2] + db) * n + i0[1] + dg) * n + i0[0] + dr];
        let (fr, fg, fb) = (f[0], f[1], f[2]);
        // The cell is cut into six tetrahedra along its diagonal; the order of the fractions
        // says which one holds the colour, and the weights of its four corners.
        let (c1, c2, w) = if fr > fg {
            if fg > fb {
                (at(1, 0, 0), at(1, 1, 0), [1.0 - fr, fr - fg, fg - fb, fb])
            } else if fr > fb {
                (at(1, 0, 0), at(1, 0, 1), [1.0 - fr, fr - fb, fb - fg, fg])
            } else {
                (at(0, 0, 1), at(1, 0, 1), [1.0 - fb, fb - fr, fr - fg, fg])
            }
        } else if fb > fg {
            (at(0, 0, 1), at(0, 1, 1), [1.0 - fb, fb - fg, fg - fr, fr])
        } else if fb > fr {
            (at(0, 1, 0), at(0, 1, 1), [1.0 - fg, fg - fb, fb - fr, fr])
        } else {
            (at(0, 1, 0), at(1, 1, 0), [1.0 - fg, fg - fr, fr - fb, fb])
        };
        let (c0, c3) = (at(0, 0, 0), at(1, 1, 1));
        let mut o = [0f32; 3];
        for ch in 0..3 {
            o[ch] = c0[ch] * w[0] + c1[ch] * w[1] + c2[ch] * w[2] + c3[ch] * w[3];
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

    /// Apply this look, and `skin` where `weight(x, y)` (0–1) says the pixel is skin.
    pub fn apply_mixed<F: Fn(u32, u32) -> f32 + Sync>(&self, img: &mut RgbImage, amount: f32, skin: &Lut, weight: F) {
        let a = amount.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let w = img.width() as usize * 3;
        img.as_mut().par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, p) in row.chunks_exact_mut(3).enumerate() {
                let c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
                let s = weight(x as u32, y as u32).clamp(0.0, 1.0);
                let o = if s <= 0.0 {
                    self.at(c)
                } else if s >= 1.0 {
                    skin.at(c)
                } else {
                    let (r, k) = (self.at(c), skin.at(c));
                    [r[0] + (k[0] - r[0]) * s, r[1] + (k[1] - r[1]) * s, r[2] + (k[2] - r[2]) * s]
                };
                for ch in 0..3 {
                    let v = c[ch] + (o[ch] - c[ch]) * a;
                    p[ch] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        });
    }

    /// As a .cube file.
    pub fn to_cube(&self, title: &str) -> String {
        let mut s = format!("TITLE \"{}\"\n# Son Vu Media\nLUT_3D_SIZE {}\nDOMAIN_MIN 0.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n", title.replace('"', "'"), self.n);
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

/// A learned look: one table for skin, one for everything else.
pub struct Look {
    pub rest: Lut,
    /// None when the sample photos showed too little skin (or no faces) to learn it apart.
    pub skin: Option<Lut>,
}

/// Weight and weighted sum of (edited − original) per grid point.
#[derive(Clone)]
struct Acc {
    w: Vec<f32>,
    off: Vec<[f32; 3]>,
}

impl Acc {
    fn new(n: usize) -> Self {
        Acc { w: vec![0.0; n * n * n], off: vec![[0.0; 3]; n * n * n] }
    }

    fn total(&self) -> f32 {
        self.w.iter().sum()
    }

    /// Weights summed over each grid point and its 26 neighbours.
    fn blurred(&self, n: usize) -> Vec<f32> {
        (0..n * n * n)
            .map(|i| {
                let (r, g, b) = ((i % n) as i64, ((i / n) % n) as i64, (i / (n * n)) as i64);
                let mut s = 0.0;
                for db in -1..=1i64 {
                    for dg in -1..=1i64 {
                        for dr in -1..=1i64 {
                            let (rr, gg, bb) = (r + dr, g + dg, b + db);
                            if rr >= 0 && gg >= 0 && bb >= 0 && rr < n as i64 && gg < n as i64 && bb < n as i64 {
                                s += self.w[((bb as usize * n) + gg as usize) * n + rr as usize];
                            }
                        }
                    }
                }
                s
            })
            .collect()
    }
}

/// How much of each colour was skin (0..1), from the skin and the other samples around it.
fn skin_share(skin: &Acc, rest: &Acc, n: usize) -> Vec<f32> {
    let (ws, wr) = (skin.blurred(n), rest.blurred(n));
    ws.iter().zip(&wr).map(|(s, r)| if s + r > 0.0 { s / (s + r) } else { 0.0 }).collect()
}

/// The skin samples worth learning from. The parser takes a little background for skin
/// (between an arm and the body, along the hairline), and where the background has many
/// times more pixels of a colour those few are most likely background: they would teach skin
/// the background's look (olive brows and shadows turned green). Skin of such colours follows
/// the skin colours around it instead.
fn true_skin(skin: &Acc, rest: &Acc, n: usize) -> Acc {
    let share = skin_share(skin, rest, n);
    let mut out = skin.clone();
    for (i, sh) in share.iter().enumerate() {
        let t = ((sh - 0.04) / 0.12).clamp(0.0, 1.0);
        let keep = t * t * (3.0 - 2.0 * t);
        out.w[i] *= keep;
        for ch in 0..3 {
            out.off[i][ch] *= keep;
        }
    }
    out
}

impl Acc {

    /// Trilinear splat of every sample, each counted `wt(i, sample)`.
    fn splat(&mut self, n: usize, pts: &[Sample], wt: impl Fn(usize, &Sample) -> f32) {
        let k = (n - 1) as f32;
        for (j, p) in pts.iter().enumerate() {
            let wt = wt(j, p);
            if wt <= 0.0 {
                continue;
            }
            let c = p.c;
            let d = [p.q[0] - c[0], p.q[1] - c[1], p.q[2] - c[2]];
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

    /// The table: data where the photos had colours, smooth fill elsewhere; `smooth` is how
    /// strongly each grid point is pulled toward its neighbours.
    fn solve(&self, n: usize, smooth: f32) -> Lut {
        let total = self.total();
        let used = self.w.iter().filter(|v| **v > 0.0).count().max(1);
        let lambda = smooth * total / used as f32;
        let data: Vec<[f32; 3]> = self.w.iter().zip(&self.off).map(|(w, o)| if *w > 0.0 { [o[0] / w, o[1] / w, o[2] / w] } else { [0.0; 3] }).collect();
        let mut cur = data.clone();
        // A stiffer grid settles more slowly.
        let rounds = if smooth > 0.2 { 900 } else { 300 };
        let idx = |r: usize, g: usize, b: usize| (b * n + g) * n + r;
        for _ in 0..rounds {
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

/// Learns a look from pairs of photos.
pub struct Fitter {
    n: usize,
    rest: Acc,
    skin: Acc,
    pub pairs: usize,
}

impl Default for Fitter {
    fn default() -> Self {
        Self::new(N)
    }
}

impl Fitter {
    pub fn new(n: usize) -> Self {
        Fitter { n, rest: Acc::new(n), skin: Acc::new(n), pairs: 0 }
    }

    /// Add one pair (any sizes, same framing). `skin` (any size, same framing as `src`) is 255
    /// where the original shows skin. Errs when the edited photo is cropped or turned.
    pub fn add(&mut self, src: &RgbImage, dst: &RgbImage, skin: Option<&GrayImage>) -> Result<(), String> {
        let ra = src.width() as f32 / src.height().max(1) as f32;
        let rb = dst.width() as f32 / dst.height().max(1) as f32;
        if (ra / rb - 1.0).abs() > 0.015 {
            return Err(format!("khác khung hình ({}×{} so với {}×{}), có thể đã cắt hoặc xoay", src.width(), src.height(), dst.width(), dst.height()));
        }
        let small = |img: &RgbImage, long: u32| {
            let s = long as f32 / img.width().max(img.height()) as f32;
            crate::metrics::resize(img, ((img.width() as f32 * s).round() as u32).max(8), ((img.height() as f32 * s).round() as u32).max(8))
        };
        // The two must be the same picture: their brightness patterns line up. Compared small,
        // so that a slimmer face or a moved arm in the edited one does not count against it.
        let corr = luma_corr(&small(src, CHECK_LONG), &small(dst, CHECK_LONG));
        if corr < 0.75 {
            return Err(format!("hai ảnh không khớp nhau (độ giống {:.2})", corr));
        }
        let a = small(src, FIT_LONG);
        let b = align(&a, &crate::metrics::resize(dst, a.width(), a.height()));
        let sk = skin.map(|m| image::imageops::resize(m, a.width(), a.height(), image::imageops::FilterType::Triangle));
        let pts = samples(&a, &b, sk.as_ref());
        let has_skin = pts.iter().filter(|p| p.s > 0.5).count() > 200;
        let both = |p: &Sample, rest: f32, skin: f32| (p.r * rest + p.s * skin) / (p.r + p.s).max(1e-6);
        // Some pixels do not follow the look: retouched skin, a slimmer face or arm (skin in
        // one is background in the other), text or logos laid on top. Fit this pair alone
        // coarsely, then count each pixel by how well it agrees, a few times over: the fit
        // settles on what most pixels of a colour do, not on their average.
        let mut wts: Vec<f32> = pts.iter().map(|p| p.w).collect();
        for _ in 0..4 {
            let mut r = Acc::new(17);
            r.splat(17, &pts, |i, p| wts[i] * p.r);
            let rough = r.solve(17, SMOOTH);
            let rough_skin = has_skin.then(|| {
                let mut k = Acc::new(17);
                k.splat(17, &pts, |i, p| wts[i] * p.s);
                // Judged by its own data only: a colour few skin pixels had (brows, lashes) is
                // not taken for the background's.
                true_skin(&k, &r, 17).solve(17, SMOOTH_SKIN)
            });
            let e2 = |l: &Lut, p: &Sample| {
                let m = l.at(p.c);
                (0..3).map(|ch| (p.q[ch] - m[ch]).powi(2)).sum::<f32>()
            };
            wts = pts
                .iter()
                .map(|p| {
                    let e = match &rough_skin {
                        Some(k) => both(p, e2(&rough, p), e2(k, p)),
                        None => e2(&rough, p),
                    };
                    p.w / (1.0 + e / (AGREE * AGREE))
                })
                .collect();
        }
        let n = self.n;
        self.rest.splat(n, &pts, |i, p| wts[i] * p.r);
        self.skin.splat(n, &pts, |i, p| wts[i] * p.s);
        self.pairs += 1;
        Ok(())
    }

    /// The learned look.
    pub fn finish(&self) -> Look {
        let n = self.n;
        let (tr, ts) = (self.rest.total(), self.skin.total());
        if ts < 200.0 || ts < 0.01 * (tr + ts) {
            // Too little skin to learn it apart: one table from everything.
            let mut all = self.rest.clone();
            for i in 0..all.w.len() {
                all.w[i] += self.skin.w[i];
                for ch in 0..3 {
                    all.off[i][ch] += self.skin.off[i][ch];
                }
            }
            return Look { rest: all.solve(n, SMOOTH), skin: None };
        }
        let rest = self.rest.solve(n, SMOOTH);
        // Colours few skin pixels had follow the skin around them, never the background's look
        // for that colour (which turned brows green).
        let skin = true_skin(&self.skin, &self.rest, n).solve(n, SMOOTH_SKIN);
        // Colours that were mostly skin follow the skin table in the other one too: skin the
        // parser does not reach (arms, legs, small faces) does not get the background's look.
        // Where skin and background shared a colour, skin wins: a background a little less
        // green is better than skin turned green.
        let share = skin_share(&self.skin, &self.rest, n);
        let mut mixed = rest;
        for (i, sh) in share.iter().enumerate() {
            let t = ((sh - 0.15) / 0.35).clamp(0.0, 1.0);
            let t = t * t * (3.0 - 2.0 * t);
            for ch in 0..3 {
                mixed.d[i][ch] += (skin.d[i][ch] - mixed.d[i][ch]) * t;
            }
        }
        Look { rest: mixed, skin: Some(skin) }
    }
}

/// One pixel of a pair: its colour before and after, how much it is trusted, and how much it
/// teaches the skin table (`s`) and the other one (`r`).
struct Sample {
    c: [f32; 3],
    q: [f32; 3],
    w: f32,
    s: f32,
    r: f32,
}

/// Min (`max` false) or max filter over a square of radius `r`.
fn morph(m: &GrayImage, r: u32, max: bool) -> GrayImage {
    let (w, h) = (m.width() as i64, m.height() as i64);
    let pick = |a: u8, b: u8| if max { a.max(b) } else { a.min(b) };
    let pass = |src: &GrayImage, horiz: bool| {
        GrayImage::from_fn(w as u32, h as u32, |x, y| {
            let mut v = src.get_pixel(x, y)[0];
            for d in 1..=r as i64 {
                for s in [-d, d] {
                    let (xx, yy) = if horiz { (x as i64 + s, y as i64) } else { (x as i64, y as i64 + s) };
                    if xx >= 0 && yy >= 0 && xx < w && yy < h {
                        v = pick(v, src.get_pixel(xx as u32, yy as u32)[0]);
                    }
                }
            }
            image::Luma([v])
        })
    };
    pass(&pass(m, true), false)
}

/// Box mean of a w × h plane, radius r (clamped at the borders).
fn box_mean(d: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let pass = |src: &[f32], horiz: bool| -> Vec<f32> {
        let mut out = vec![0f32; w * h];
        let (len, lines) = if horiz { (w, h) } else { (h, w) };
        for l in 0..lines {
            let at = |i: usize| if horiz { l * w + i } else { i * w + l };
            let mut acc = 0f32;
            let mut cnt = 0f32;
            for i in 0..r.min(len) {
                acc += src[at(i)];
                cnt += 1.0;
            }
            for i in 0..len {
                if i + r < len {
                    acc += src[at(i + r)];
                    cnt += 1.0;
                }
                if i > r {
                    acc -= src[at(i - r - 1)];
                    cnt -= 1.0;
                }
                out[at(i)] = acc / cnt;
            }
        }
        out
    };
    pass(&pass(d, true), false)
}

/// Brightness with its local mean taken out and its local contrast set to 1: the same for
/// both photos of a pair however differently they are graded.
fn detail(img: &RgbImage) -> Vec<f32> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let l: Vec<f32> = img.pixels().map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0).collect();
    let m = box_mean(&l, w, h, 3);
    let q = box_mean(&l.iter().map(|v| v * v).collect::<Vec<_>>(), w, h, 3);
    (0..w * h).map(|i| (l[i] - m[i]) / ((q[i] - m[i] * m[i]).max(0.0).sqrt() + 0.02)).collect()
}

fn half(img: &RgbImage) -> RgbImage {
    let (w, h) = ((img.width() / 2).max(1), (img.height() / 2).max(1));
    RgbImage::from_fn(w, h, |x, y| {
        let mut s = [0u32; 3];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = img.get_pixel((2 * x + dx).min(img.width() - 1), (2 * y + dy).min(img.height() - 1));
            for c in 0..3 {
                s[c] += p[c] as u32;
            }
        }
        image::Rgb([(s[0] / 4) as u8, (s[1] / 4) as u8, (s[2] / 4) as u8])
    })
}

/// `b` moved onto `a`: the other app may have slimmed a face, a jaw or an arm, so the same
/// spot sits at slightly different places in the two photos. Block matching on detail, coarse
/// to fine, then a smooth field of moves.
fn align(a: &RgbImage, b: &RgbImage) -> RgbImage {
    const BLOCK: usize = 8;
    const WIN: i64 = 6;
    let mut pa = vec![a.clone()];
    let mut pb = vec![b.clone()];
    while pa.last().unwrap().width().min(pa.last().unwrap().height()) >= 120 && pa.len() < 4 {
        let (na, nb) = (half(pa.last().unwrap()), half(pb.last().unwrap()));
        pa.push(na);
        pb.push(nb);
    }
    // Moves per block, at the current level's scale.
    let mut flow: Vec<[f32; 2]> = vec![];
    let (mut gw, mut gh) = (0usize, 0usize);
    for lv in (0..pa.len()).rev() {
        let (w, h) = (pa[lv].width() as usize, pa[lv].height() as usize);
        let (fa, fb) = (detail(&pa[lv]), detail(&pb[lv]));
        let (nw, nh) = (w.div_ceil(BLOCK), h.div_ceil(BLOCK));
        // Start from the coarser level's moves (twice as long here).
        let init: Vec<[f32; 2]> = (0..nw * nh)
            .map(|i| {
                if flow.is_empty() {
                    return [0.0, 0.0];
                }
                let (bx, by) = (i % nw, i / nw);
                let (cx, cy) = (((bx as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (gw - 1) as f32), ((by as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (gh - 1) as f32));
                let (x0, y0) = (cx.floor() as usize, cy.floor() as usize);
                let (x1, y1) = ((x0 + 1).min(gw - 1), (y0 + 1).min(gh - 1));
                let (tx, ty) = (cx - x0 as f32, cy - y0 as f32);
                let f = |x: usize, y: usize, k: usize| flow[y * gw + x][k];
                let mut o = [0f32; 2];
                for k in 0..2 {
                    o[k] = 2.0 * ((f(x0, y0, k) * (1.0 - tx) + f(x1, y0, k) * tx) * (1.0 - ty) + (f(x0, y1, k) * (1.0 - tx) + f(x1, y1, k) * tx) * ty);
                }
                o
            })
            .collect();
        let reach: i64 = if lv + 1 == pa.len() { 5 } else { 2 };
        let mut next: Vec<[f32; 2]> = (0..nw * nh)
            .into_par_iter()
            .map(|i| {
                let (bx, by) = (i % nw, i / nw);
                let (cx, cy) = ((bx * BLOCK + BLOCK / 2) as i64, (by * BLOCK + BLOCK / 2) as i64);
                let (ix, iy) = (init[i][0].round() as i64, init[i][1].round() as i64);
                // Flat blocks (sky, bokeh, plain skin) say nothing: they keep the coarse move.
                let mut tex = 0f32;
                let mut cnt = 0f32;
                for y in (cy - WIN).max(0)..(cy + WIN + 1).min(h as i64) {
                    for x in (cx - WIN).max(0)..(cx + WIN + 1).min(w as i64) {
                        tex += fa[y as usize * w + x as usize].abs();
                        cnt += 1.0;
                    }
                }
                let a_lum = |x: i64, y: i64| {
                    let p = pa[lv].get_pixel(x as u32, y as u32);
                    (p[0] as f32 + p[1] as f32 + p[2] as f32) / 765.0
                };
                let mut spread = (0f32, 0f32, 0f32);
                for y in (cy - WIN).max(0)..(cy + WIN + 1).min(h as i64) {
                    for x in (cx - WIN).max(0)..(cx + WIN + 1).min(w as i64) {
                        let v = a_lum(x, y);
                        spread = (spread.0 + v, spread.1 + v * v, spread.2 + 1.0);
                    }
                }
                let sd = (spread.1 / spread.2 - (spread.0 / spread.2).powi(2)).max(0.0).sqrt();
                if cnt == 0.0 || sd < 0.03 || tex / cnt < 0.3 {
                    return init[i];
                }
                let mut best = (f32::MAX, init[i]);
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let (mx, my) = (ix + dx, iy + dy);
                        let mut cost = 0f32;
                        let mut n = 0f32;
                        for y in (cy - WIN).max(0)..(cy + WIN + 1).min(h as i64) {
                            for x in (cx - WIN).max(0)..(cx + WIN + 1).min(w as i64) {
                                let (sx, sy) = (x + mx, y + my);
                                if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
                                    continue;
                                }
                                cost += (fa[y as usize * w + x as usize] - fb[sy as usize * w + sx as usize]).abs();
                                n += 1.0;
                            }
                        }
                        if n < cnt * 0.6 {
                            continue;
                        }
                        // A little pull toward the coarse move: ties go to the smooth answer.
                        let c = cost / n + 0.02 * ((dx * dx + dy * dy) as f32).sqrt();
                        if c < best.0 {
                            best = (c, [mx as f32, my as f32]);
                        }
                    }
                }
                best.1
            })
            .collect();
        // Median of each 3 × 3 neighbourhood: one wrong block does not tear the picture.
        let med: Vec<[f32; 2]> = (0..nw * nh)
            .map(|i| {
                let (bx, by) = ((i % nw) as i64, (i / nw) as i64);
                let mut o = [0f32; 2];
                for k in 0..2 {
                    let mut v: Vec<f32> = vec![];
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (x, y) = (bx + dx, by + dy);
                            if x >= 0 && y >= 0 && x < nw as i64 && y < nh as i64 {
                                v.push(next[y as usize * nw + x as usize][k]);
                            }
                        }
                    }
                    v.sort_by(|p, q| p.partial_cmp(q).unwrap());
                    o[k] = v[v.len() / 2];
                }
                o
            })
            .collect();
        next = med;
        flow = next;
        gw = nw;
        gh = nh;
    }
    // Pixel moves from the block moves, and b sampled there.
    let (w, h) = (a.width(), a.height());
    RgbImage::from_fn(w, h, |x, y| {
        let (cx, cy) = (((x as f32 + 0.5) / BLOCK as f32 - 0.5).clamp(0.0, (gw - 1) as f32), ((y as f32 + 0.5) / BLOCK as f32 - 0.5).clamp(0.0, (gh - 1) as f32));
        let (x0, y0) = (cx.floor() as usize, cy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(gw - 1), (y0 + 1).min(gh - 1));
        let (tx, ty) = (cx - x0 as f32, cy - y0 as f32);
        let f = |xx: usize, yy: usize, k: usize| flow[yy * gw + xx][k];
        let m = |k: usize| (f(x0, y0, k) * (1.0 - tx) + f(x1, y0, k) * tx) * (1.0 - ty) + (f(x0, y1, k) * (1.0 - tx) + f(x1, y1, k) * tx) * ty;
        sample_rgb(b, x as f32 + m(0), y as f32 + m(1))
    })
}

fn sample_rgb(img: &RgbImage, x: f32, y: f32) -> image::Rgb<u8> {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (x, y) = (x.clamp(0.0, w - 1.0), y.clamp(0.0, h - 1.0));
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(img.width() - 1), (y0 + 1).min(img.height() - 1));
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let (p, q, r, s) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    let mut o = [0u8; 3];
    for c in 0..3 {
        let top = p[c] as f32 * (1.0 - tx) + q[c] as f32 * tx;
        let bot = r[c] as f32 * (1.0 - tx) + s[c] as f32 * tx;
        o[c] = (top * (1.0 - ty) + bot * ty).round().clamp(0.0, 255.0) as u8;
    }
    image::Rgb(o)
}

/// How well the detail of the two photos lines up around each pixel (1 = the same, near 0 where
/// something moved or was laid on top: a slimmer arm, a logo); 1 where both are flat.
fn alignment(a: &RgbImage, b: &RgbImage) -> Vec<f32> {
    let (w, h) = (a.width() as usize, a.height() as usize);
    let l = |img: &RgbImage| -> Vec<f32> { img.pixels().map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0).collect() };
    let (la, lb) = (l(a), l(b));
    let r = 4;
    let ma = box_mean(&la, w, h, r);
    let mb = box_mean(&lb, w, h, r);
    let aa = box_mean(&la.iter().map(|v| v * v).collect::<Vec<_>>(), w, h, r);
    let bb = box_mean(&lb.iter().map(|v| v * v).collect::<Vec<_>>(), w, h, r);
    let ab = box_mean(&la.iter().zip(&lb).map(|(x, y)| x * y).collect::<Vec<_>>(), w, h, r);
    (0..w * h)
        .map(|i| {
            let va = (aa[i] - ma[i] * ma[i]).max(0.0);
            let vb = (bb[i] - mb[i] * mb[i]).max(0.0);
            // Too flat to tell (skin, sky, bokeh): trusted, the colour check decides.
            let detail = va.max(vb).sqrt();
            if detail < 0.015 {
                return 1.0;
            }
            let ncc = (ab[i] - ma[i] * mb[i]) / (va * vb).sqrt().max(1e-6);
            let t = ((ncc - 0.2) / 0.5).clamp(0.0, 1.0);
            let fit = 0.05 + 0.95 * t * t * (3.0 - 2.0 * t);
            // Little detail: only partly trust the test.
            let k = ((detail - 0.015) / 0.03).clamp(0.0, 1.0);
            1.0 + (fit - 1.0) * k
        })
        .collect()
}

fn samples(a: &RgbImage, b: &RgbImage, skin: Option<&GrayImage>) -> Vec<Sample> {
    let (w, h) = (a.width() as usize, a.height() as usize);
    let luma = |img: &RgbImage, x: usize, y: usize| {
        let p = img.get_pixel(x as u32, y as u32);
        (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0
    };
    let lined = alignment(a, b);
    // Outlines move when the other app slims a face, a jaw or an arm: near the skin's edge a
    // pixel may be skin in one photo and background in the other, so it teaches neither table.
    let band = ((w.max(h) as f32) * 0.008).round().max(1.0) as u32;
    let inner = skin.map(|m| morph(m, band, false));
    let outer = skin.map(|m| morph(m, band, true));
    let mut v = Vec::with_capacity(w * h);
    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            // Edges move a little when the other app reshapes or retouches: trust flat areas.
            let gx = luma(a, x + 1, y) - luma(a, x - 1, y);
            let gy = luma(a, x, y + 1) - luma(a, x, y - 1);
            let mut wt = lined[y * w + x] / (1.0 + (gx * gx + gy * gy) / 0.004);
            let p = a.get_pixel(x as u32, y as u32);
            let q = b.get_pixel(x as u32, y as u32);
            // Clipped colours say little about the mapping.
            if p.0.iter().chain(q.0.iter()).any(|v| *v >= 254 || *v <= 1) {
                wt *= 0.2;
            }
            let f = |c: u8| c as f32 / 255.0;
            let at = |m: &Option<GrayImage>| m.as_ref().map(|m| m.get_pixel(x as u32, y as u32)[0] as f32 / 255.0).unwrap_or(0.0);
            let (s, r) = (at(&inner), 1.0 - at(&outer));
            v.push(Sample { c: [f(p[0]), f(p[1]), f(p[2])], q: [f(q[0]), f(q[1]), f(q[2])], w: wt, s, r });
        }
    }
    v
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
        f.add(&a, &b, None).unwrap();
        let lut = f.finish().rest;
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
    fn skin_data_of_background_colours_is_left_out() {
        // Weights as in a real pair: skin dense at a few colours with a long thin tail, and a
        // few background pixels inside the skin map at olive colours the background has thirty
        // times more of, which the edit turns green.
        let n = 17;
        let idx = |r: usize, g: usize, b: usize| (b * n + g) * n + r;
        let put = |a: &mut Acc, i: usize, w: f32, d: [f32; 3]| {
            a.w[i] += w;
            for ch in 0..3 {
                a.off[i][ch] += w * d[ch];
            }
        };
        let (whiten, green) = ([0.12, 0.12, 0.2], [-0.16, -0.07, -0.1]);
        let (mut skin, mut rest) = (Acc::new(n), Acc::new(n));
        for r in 3..15 {
            for g in 3..15 {
                for b in 2..12 {
                    put(&mut skin, idx(r, g, b), 0.3, whiten);
                    if (10..13).contains(&r) && (8..11).contains(&g) && (6..9).contains(&b) {
                        put(&mut skin, idx(r, g, b), 100.0, whiten);
                    }
                    if (5..8).contains(&r) && (5..8).contains(&g) && (3..6).contains(&b) {
                        put(&mut skin, idx(r, g, b), 5.0, green);
                        put(&mut rest, idx(r, g, b), 170.0, green);
                    }
                }
            }
        }
        let c = [6.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0];
        let greener = |l: &Lut| {
            let m = l.at(c);
            (m[1] - m[0]) - (c[1] - c[0])
        };
        let plain = greener(&skin.solve(n, SMOOTH_SKIN));
        let kept = greener(&true_skin(&skin, &rest, n).solve(n, SMOOTH_SKIN));
        assert!(plain > 0.03, "the case should show the old fault: {plain}");
        assert!(kept <= 0.01, "skin of an olive colour still turns green: {kept} (was {plain})");
    }

    #[test]
    fn background_taken_for_skin_does_not_teach_skin() {
        let (w, h) = (400u32, 300u32);
        let px = |c: [f32; 3]| image::Rgb([(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8]);
        // Tan skin on the left, an olive background on the right that the edit turns green.
        let tan = |t: f32| [0.70 + t, 0.55 + t, 0.40 + t];
        let olive = |t: f32| [0.42 + t, 0.40 + t, 0.26 + t];
        let skin_look = |c: [f32; 3]| [(c[0] * 1.08 + 0.03).min(1.0), (c[1] * 1.04 + 0.03).min(1.0), (c[2] * 1.1 + 0.06).min(1.0)];
        let bg_look = |c: [f32; 3]| [c[0] * 0.9, (c[1] * 1.1).min(1.0), c[2] * 0.85];
        // Grain, as in a photo: the colours of each side spread over many grid points.
        let grain = |x: u32, y: u32, k: u32| ((x.wrapping_mul(7919) ^ y.wrapping_mul(104_729) ^ k.wrapping_mul(1_299_709)).wrapping_mul(2_654_435_761) >> 22) as f32 / 1024.0 - 0.5;
        let col = |x: u32, y: u32| {
            let t = y as f32 / h as f32 * 0.2;
            let c = if x < w / 2 { tan(t) } else { olive(t) };
            [c[0] + 0.12 * grain(x, y, 1), c[1] + 0.12 * grain(x, y, 2), c[2] + 0.12 * grain(x, y, 3)]
        };
        let a = RgbImage::from_fn(w, h, |x, y| px(col(x, y)));
        let b = RgbImage::from_fn(w, h, |x, y| px(if x < w / 2 { skin_look(col(x, y)) } else { bg_look(col(x, y)) }));
        // The parser reaches a little past the skin, into the background.
        let mask = GrayImage::from_fn(w, h, |x, _| image::Luma([if x < w / 2 + 12 { 255 } else { 0 }]));
        let mut f = Fitter::default();
        f.add(&a, &b, Some(&mask)).unwrap();
        let look = f.finish();
        let skin = look.skin.expect("a skin table");
        let o = olive(0.1);
        let k = skin.at(o);
        // Skin of that colour (an olive brow, a shadow) must not turn green.
        assert!(k[1] - k[0] <= o[1] - o[0] + 0.02, "skin table greens olive: {:?} -> {:?}", o, k);
        // The background still gets its look.
        let near = |got: [f32; 3], want: [f32; 3]| (0..3).all(|c| (got[c] - want[c]).abs() < 0.03);
        assert!(near(look.rest.at(o), bg_look(o)), "background {:?} vs {:?}", look.rest.at(o), bg_look(o));
    }

    #[test]
    fn skin_is_learned_apart_from_the_background() {
        let (w, h) = (400u32, 300u32);
        let px = |c: [f32; 3]| image::Rgb([(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8]);
        // Tan skin on the left; on the right a background of the very same tan (top) and green.
        let tan = |t: f32| [0.70 + t, 0.55 + t, 0.40 + t];
        let green = |t: f32| [0.30 + t, 0.55 + t, 0.25 + t];
        let skin_look = |c: [f32; 3]| [(c[0] * 1.08 + 0.03).min(1.0), (c[1] * 1.04 + 0.03).min(1.0), (c[2] * 1.1 + 0.06).min(1.0)];
        let bg_look = |c: [f32; 3]| [c[0] * 0.9, (c[1] * 1.1).min(1.0), c[2] * 0.85];
        let col = |x: u32, y: u32| {
            let t = y as f32 / h as f32 * 0.2;
            if x < w / 2 || y < h / 2 { tan(t) } else { green(t) }
        };
        let a = RgbImage::from_fn(w, h, |x, y| px(col(x, y)));
        let b = RgbImage::from_fn(w, h, |x, y| px(if x < w / 2 { skin_look(col(x, y)) } else { bg_look(col(x, y)) }));
        let mask = GrayImage::from_fn(w, h, |x, _| image::Luma([if x < w / 2 { 255 } else { 0 }]));
        let mut f = Fitter::default();
        f.add(&a, &b, Some(&mask)).unwrap();
        let look = f.finish();
        let skin = look.skin.expect("a skin table");
        let near = |got: [f32; 3], want: [f32; 3]| (0..3).all(|c| (got[c] - want[c]).abs() < 0.03);
        let (ta, gb) = (tan(0.1), green(0.1));
        assert!(near(skin.at(ta), skin_look(ta)), "skin {:?} vs {:?}", skin.at(ta), skin_look(ta));
        assert!(near(look.rest.at(gb), bg_look(gb)), "background {:?} vs {:?}", look.rest.at(gb), bg_look(gb));
        // A colour both had: skin wins in the other table too (skin the parser misses).
        assert!(near(look.rest.at(ta), skin_look(ta)), "shared {:?} vs {:?}", look.rest.at(ta), skin_look(ta));
        // Without a skin map: one table.
        let mut g = Fitter::default();
        g.add(&a, &b, None).unwrap();
        assert!(g.finish().skin.is_none());
    }

    #[test]
    fn refuses_cropped_or_other_pictures() {
        let a = scene(800, 600);
        let mut f = Fitter::default();
        assert!(f.add(&a, &crate::metrics::resize(&a, 600, 600), None).is_err());
        let other = RgbImage::from_fn(800, 600, |x, y| image::Rgb([((x * 7 + y * 3) % 256) as u8, ((x * x + y) % 256) as u8, ((y * 5) % 256) as u8]));
        assert!(f.add(&a, &other, None).is_err());
    }

    #[test]
    fn greys_are_mixed_from_greys_only() {
        // Pure red and cyan pulled towards grey, the greys themselves left alone: a grey stays
        // exactly what the diagonal says (trilinear lifts it to 0.5375 with the corners' help).
        let mut l = Lut::identity(2);
        l.d[1] = [1.0, 0.3, 0.3];
        l.d[6] = [0.3, 1.0, 1.0];
        let g = l.at([0.5, 0.5, 0.5]);
        assert!(g.iter().all(|v| (v - 0.5).abs() < 1e-6), "{g:?}");
        // Grid points come back exactly, and an identity table changes nothing in between.
        assert_eq!(l.at([1.0, 0.0, 0.0]), [1.0, 0.3, 0.3]);
        let id = Lut::identity(17);
        for c in [[0.13, 0.71, 0.42], [0.9, 0.2, 0.55], [0.33, 0.33, 0.8], [0.6, 0.6, 0.6]] {
            let o = id.at(c);
            assert!((0..3).all(|i| (o[i] - c[i]).abs() < 1e-5), "{c:?} -> {o:?}");
        }
        // Linear looks are reproduced (any of the six cases).
        let mut warm = Lut::identity(9);
        for v in warm.d.iter_mut() {
            *v = [v[0] * 0.8 + 0.1, v[1] * 0.9, v[2] * 0.7 + 0.05 * v[0]];
        }
        for c in [[0.1, 0.5, 0.9], [0.9, 0.5, 0.1], [0.5, 0.9, 0.1], [0.5, 0.1, 0.9], [0.1, 0.9, 0.5], [0.9, 0.1, 0.5]] {
            let o = warm.at(c);
            let want = [c[0] * 0.8 + 0.1, c[1] * 0.9, c[2] * 0.7 + 0.05 * c[0]];
            assert!((0..3).all(|i| (o[i] - want[i]).abs() < 1e-5), "{c:?} -> {o:?}");
        }
    }

    #[test]
    fn cube_round_trip() {
        let mut f = Fitter::new(9);
        let a = scene(200, 150);
        f.add(&a, &a, None).unwrap();
        let lut = f.finish().rest;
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

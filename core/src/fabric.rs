//! «Là phẳng quần áo»: creases and folds on clothes softened, in the spirit of Retouch4me
//! Fabric, on the CPU.
//!
//! A crease is mostly light and shade: the cloth is the same, it only faces the light at
//! another angle. So the work is on the brightness, as its logarithm (shading multiplies the
//! light; the logarithm makes that a sum), in two parts: the fine one (the weave, stitches, a
//! thin crease line) stays as it is; the rest, a base that an edge-keeping blur leaves with
//! sharp seams, pocket edges and print outlines, is smoothed across gentle slopes only (Gastal
//! and Oliveira's domain transform, where a steep step stops the smoothing). A fold's soft
//! shading spreads out; a seam, a lapel, a button or a print does not. The reach stays about a
//! fold wide, so the body's own volume under the cloth stays. Cloth is deeper in colour in its
//! shadows: how much, the main cloth's colour against its light tells, and a lifted shadow loses
//! that tint (no warm streak where a crease was). Colours are never averaged, so nothing carries
//! one colour onto another (the leaves of a bouquet onto a white dress), and colour change adds
//! up on the way across, so hair lying on the clothes (which the parser calls clothes) keeps its
//! light even when its edge is soft. The light is averaged as light, and the garment keeps its
//! overall brightness: ironed, not dimmed.
//!
//! Where: the clothes the face parser finds in a square nine faces wide around each of the
//! biggest faces (down to the knees of someone standing), less what the person mask calls
//! background when there is one. Sizes go by the face, so the 1600 px preview and the 24 MP
//! file come out alike: the work is done at no more than 80 px per eye distance, and only the
//! change is brought up to the picture's size.

use crate::faces::RawFace;
use crate::retouch::{guided, Parse, Plane, P_CLOTHES};
use image::RgbImage;
use rayon::prelude::*;

/// Working resolution: at most this many pixels per eye distance.
const UNIT_MAX: f32 = 80.0;
/// Brightness works as ln(brightness + LOG_EPS): the noise of deep shadows is not a fold.
const LOG_EPS: f32 = 0.02;
/// Colour works as chroma / (brightness + NC_EPS): the colour of the cloth, light or shaded.
const NC_EPS: f32 = 0.08;
/// Steepness (per pixel at 80 px per eye distance) up to which a slope of the base is a fold to
/// smooth; beyond it, an edge to keep. For the log brightness and for the colour.
const SLOPE: f32 = 0.08;
const SLOPE_C: f32 = 0.08;
/// How hard a step beyond those stops the smoothing (the domain transform's range scale).
const RANGE: f32 = 0.05;
/// Colour change per pixel (at 80 px per eye distance) that a fold's shadow may drift by, and
/// how much colour change in all, beyond that, makes a full step of the smoothing's reach.
const DRIFT_C: f32 = 0.01;
const RANGE_TOTAL_C: f32 = 0.1;
/// A cell whose colour is this far from the colour it was averaged with is ironed less, and
/// not at all from the second on.
const SAME_C0: f32 = 0.04;
const SAME_C1: f32 = 0.1;
/// Change of log brightness that a crease gets in full; of a deeper shade, only some.
const KNEE: f32 = 0.2;

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn side(f: &RawFace) -> f32 {
    f.w.max(f.h)
}

/// Soften the creases of the clothes around each face (with its clothes map from
/// `FaceParser::parse_body`), the biggest face first. `amount` 0–1. `person`, the person mask
/// at the picture's size, keeps the work off the background when given.
pub fn iron(img: &mut RgbImage, parts: &[(&RawFace, &Parse)], person: Option<&Plane>, amount: f32) {
    let k = amount.clamp(0.0, 1.0);
    if k <= 0.0 || parts.is_empty() || img.width() < 16 || img.height() < 16 {
        return;
    }
    let person = person.filter(|p| p.w == img.width() as usize && p.h == img.height() as usize);
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|a, b| side(parts[*b].0).partial_cmp(&side(parts[*a].0)).unwrap_or(std::cmp::Ordering::Equal));
    for (n, &i) in order.iter().enumerate() {
        // What a bigger face's map already covered is done.
        let done: Vec<&Parse> = order[..n].iter().map(|&j| parts[j].1).collect();
        one(img, parts[i].0, parts[i].1, &done, person, k);
    }
}

/// Four values per pixel: the channels the smoothing carries together.
struct Quad {
    w: usize,
    h: usize,
    d: Vec<[f32; 4]>,
}

impl Quad {
    fn transpose(&self) -> Quad {
        let (w, h) = (self.w, self.h);
        let mut out = vec![[0f32; 4]; w * h];
        // Blocks of 32 columns: rows are read in order, 32 output rows written in step.
        out.par_chunks_mut(h * 32).enumerate().for_each(|(bi, blk)| {
            let x0 = bi * 32;
            let nx = blk.len() / h;
            for y in 0..h {
                for (k, v) in self.d[y * w + x0..y * w + x0 + nx].iter().enumerate() {
                    blk[k * h + y] = *v;
                }
            }
        });
        Quad { w: h, h: w, d: out }
    }
}

fn transpose(p: &Plane) -> Plane {
    let (w, h) = (p.w, p.h);
    let mut out = vec![0f32; w * h];
    out.par_chunks_mut(h * 32).enumerate().for_each(|(bi, blk)| {
        let x0 = bi * 32;
        let nx = blk.len() / h;
        for y in 0..h {
            for (k, v) in p.d[y * w + x0..y * w + x0 + nx].iter().enumerate() {
                blk[k * h + y] = *v;
            }
        }
    });
    Plane { w: h, h: w, d: out }
}

/// Median along each row over 2r+1 pixels.
fn median_rows(p: &Plane, r: usize) -> Plane {
    let w = p.w;
    let mut out = vec![0f32; p.d.len()];
    out.par_chunks_mut(w).zip(p.d.par_chunks(w)).for_each(|(dst, src)| {
        let mut buf = Vec::with_capacity(2 * r + 1);
        for x in 0..w {
            buf.clear();
            buf.extend_from_slice(&src[x.saturating_sub(r)..(x + r + 1).min(w)]);
            let mid = buf.len() / 2;
            dst[x] = *buf.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1;
        }
    });
    Plane { w, h: p.h, d: out }
}

/// Median over rows, then over columns: the weave, specks and thin lines go, while a step
/// (a print's outline, a seam's side, a lapel) stays as sharp as it was.
fn median2(p: &Plane, r: usize) -> Plane {
    transpose(&median_rows(&transpose(&median_rows(p, r)), r))
}

/// One recursive pass along every row, there and back: each pixel takes after its neighbour
/// as much as exp(c·distance) says (`d`: distance to the left neighbour, 1 when flat).
fn rows(j: &mut Quad, d: &Plane, c: f32) {
    let w = j.w;
    j.d.par_chunks_mut(w).zip(d.d.par_chunks(w)).for_each(|(row, dr)| {
        let v: Vec<f32> = dr.iter().map(|x| (c * x).exp()).collect();
        for x in 1..w {
            let (a, p) = (v[x], row[x - 1]);
            let q = &mut row[x];
            for ch in 0..4 {
                q[ch] += a * (p[ch] - q[ch]);
            }
        }
        for x in (0..w.saturating_sub(1)).rev() {
            let (a, n) = (v[x + 1], row[x + 1]);
            let q = &mut row[x];
            for ch in 0..4 {
                q[ch] += a * (n[ch] - q[ch]);
            }
        }
    });
}

/// Gastal and Oliveira's recursive domain-transform filter (three rounds): a blur of `sigma`
/// pixels that the distances `dx` (to the left neighbour) and `dy_t` (to the upper one, given
/// transposed) stretch at edges.
fn domain_filter(j: Quad, dx: &Plane, dy_t: &Plane, sigma: f32) -> Quad {
    const N: i32 = 3;
    let mut j = j;
    for it in 0..N {
        let sh = sigma * 3f32.sqrt() * 2f32.powi(N - it - 1) / (4f32.powi(N) - 1.0).sqrt();
        let c = -std::f32::consts::SQRT_2 / sh;
        rows(&mut j, dx, c);
        let mut t = j.transpose();
        rows(&mut t, dy_t, c);
        j = t.transpose();
    }
    j
}

/// The picture pixels whose centres fall in working cell `g` along one axis: [start, end).
fn cells(g: usize, sc: f32, origin: f32, limit: u32) -> (u32, u32) {
    let a = ((g as f32 / sc - 0.5).ceil() + origin).max(0.0) as u32;
    let b = (((g + 1) as f32 / sc - 0.5).ceil() + origin).max(0.0) as u32;
    (a.min(limit), b.min(limit))
}

#[inline]
fn ycc(p: &[u8]) -> (f32, f32, f32) {
    let (r, g, b) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
    let y = 0.299 * r + 0.587 * g + 0.114 * b;
    (y, (b - y) * 0.564, (r - y) * 0.713)
}

/// How the main cloth's colour (per brightness) goes with its light: in a fold's shadow cloth
/// is deeper in colour (warmer, on cream or white), so a shadow that is lifted takes that much
/// of its tint off too, and a crease does not stay behind as a warm streak. Fitted (robustly,
/// twice reweighted) over the cells near the clothes' commonest colour, so a scarf, hair or a
/// print does not sway it. Returns that colour and the slopes for both channels.
fn light_colour_slope(low: &Plane, lb: &Plane, lr: &Plane, mask: &Plane) -> ([f32; 2], [f32; 2]) {
    let idx: Vec<usize> = (0..mask.d.len()).filter(|&i| mask.d[i] >= 0.5).collect();
    if idx.len() < 50 {
        return ([0.0; 2], [0.0; 2]);
    }
    let median = |c: &Plane| {
        let mut v: Vec<f32> = idx.iter().map(|&i| c.d[i]).collect();
        let mid = v.len() / 2;
        *v.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1
    };
    let med = [median(lb), median(lr)];
    let near: Vec<usize> = idx.into_iter().filter(|&i| (lb.d[i] - med[0]).abs() + (lr.d[i] - med[1]).abs() < 0.1).collect();
    let fit = |c: &Plane, prev: Option<(f64, f64)>| -> Option<(f64, f64)> {
        let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for &i in &near {
            let (x, y) = (low.d[i] as f64, c.d[i] as f64);
            let w = mask.d[i] as f64
                * match prev {
                    Some((a, b)) => {
                        let r = (y - (a + b * x)) / 0.03;
                        1.0 / (1.0 + r * r)
                    }
                    None => 1.0,
                };
            sw += w;
            sx += w * x;
            sy += w * y;
            sxx += w * x * x;
            sxy += w * x * y;
        }
        if sw < 30.0 {
            return None;
        }
        let (mx, my) = (sx / sw, sy / sw);
        let var = sxx / sw - mx * mx;
        let b = if var < 1e-4 { 0.0 } else { ((sxy / sw - mx * my) / var).clamp(-0.25, 0.25) };
        Some((my - b * mx, b))
    };
    let slope = |c: &Plane| {
        let mut f = fit(c, None);
        for _ in 0..2 {
            f = f.and_then(|p| fit(c, Some(p)));
        }
        f.map_or(0.0, |p| p.1 as f32)
    };
    (med, [slope(lb), slope(lr)])
}

/// One face's clothes.
/// How far a colour (chroma per brightness) is from another beyond what shade explains: the
/// same hue, from a little less to a little more of it.
fn unlike(own: [f32; 2], avg: [f32; 2]) -> f32 {
    let aa = avg[0] * avg[0] + avg[1] * avg[1];
    let t = if aa > 1e-6 { ((own[0] * avg[0] + own[1] * avg[1]) / aa).clamp(0.8, 1.25) } else { 1.0 };
    (own[0] - avg[0] * t).abs() + (own[1] - avg[1] * t).abs()
}

fn one(img: &mut RgbImage, f: &RawFace, parse: &Parse, done: &[&Parse], person: Option<&Plane>, k: f32) {
    // A face box is about 3.2 eye distances (turned heads too, unlike the eyes): the unit.
    let unit = side(f) / 3.2;
    if unit < 5.0 {
        return;
    }
    let (iw, ih) = (img.width(), img.height());
    let [bx0, by0, bx1, by1] = parse.bounds();
    let (rx0, ry0) = (bx0.max(0.0).floor(), by0.max(0.0).floor());
    let (rx1, ry1) = (bx1.min(iw as f32).ceil(), by1.min(ih as f32).ceil());
    if rx1 - rx0 < 16.0 || ry1 - ry0 < 16.0 {
        return;
    }
    let sc = (UNIT_MAX / unit).min(1.0);
    let u = unit * sc;
    // Stronger reaches wider (a whole fold, not only its edge) and takes steeper folds too;
    // seams, lapels and print outlines are steeper still and stay.
    let sigma = (0.3 + 0.4 * k) * u;
    let slope_k = 1.0 + k;
    let r = (0.075 * u).round().max(1.0) as usize;
    // The clothes map on the working grid over the whole square.
    let (gw, gh) = (((rx1 - rx0) * sc).ceil() as usize, ((ry1 - ry0) * sc).ceil() as usize);
    let mut m = vec![0f32; gw * gh];
    m.par_chunks_mut(gw).enumerate().for_each(|(j, row)| {
        for (i, v) in row.iter_mut().enumerate() {
            let pt = (rx0 + (i as f32 + 0.5) / sc, ry0 + (j as f32 + 0.5) / sc);
            let mut c = parse.at(pt).map(|p| smoothstep(0.3, 0.7, p[P_CLOTHES])).unwrap_or(0.0);
            if c <= 0.0 {
                continue;
            }
            for d in done {
                if let Some(p) = d.at(pt) {
                    c *= 1.0 - smoothstep(0.3, 0.7, p[P_CLOTHES]);
                }
            }
            if let Some(pm) = person {
                let (x, y) = ((pt.0 as usize).min(pm.w - 1), (pt.1 as usize).min(pm.h - 1));
                c *= smoothstep(0.2, 0.5, pm.d[y * pm.w + x]);
            }
            *v = c;
        }
    });
    // Only around the clothes found, with room for the smoothing to reach.
    let (mut i0, mut j0, mut i1, mut j1) = (gw, gh, 0usize, 0usize);
    for j in 0..gh {
        for i in 0..gw {
            if m[j * gw + i] > 0.01 {
                i0 = i0.min(i);
                i1 = i1.max(i + 1);
                j0 = j0.min(j);
                j1 = j1.max(j + 1);
            }
        }
    }
    if i1 <= i0 || j1 <= j0 {
        return;
    }
    let margin = (2.5 * sigma) as usize + r + 2;
    let (i0, j0) = (i0.saturating_sub(margin), j0.saturating_sub(margin));
    let (i1, j1) = ((i1 + margin).min(gw), (j1 + margin).min(gh));
    let (w, h) = (i1 - i0, j1 - j0);
    if w < 4 || h < 4 {
        return;
    }
    let mask = Plane { w, h, d: (0..h).flat_map(|j| m[(j0 + j) * gw + i0..(j0 + j) * gw + i1].to_vec()).collect() };
    drop(m);
    // The picture on that grid (each cell the mean of the pixels in it): log brightness and
    // the colour per brightness.
    let xr: Vec<(u32, u32)> = (i0..i1).map(|i| cells(i, sc, rx0, iw)).collect();
    let raw: &[u8] = img.as_raw();
    let stride = iw as usize * 3;
    let mut lum = Plane::new(w, h, 0.0);
    let mut ncb = Plane::new(w, h, 0.0);
    let mut ncr = Plane::new(w, h, 0.0);
    lum.d.par_chunks_mut(w).zip(ncb.d.par_chunks_mut(w)).zip(ncr.d.par_chunks_mut(w)).enumerate().for_each(|(j, ((lrow, brow), rrow))| {
        let (ya, yb) = cells(j0 + j, sc, ry0, ih);
        for (i, (xa, xb)) in xr.iter().enumerate() {
            let mut acc = [0f32; 3];
            let mut n = 0f32;
            for y in ya..yb {
                for x in *xa..*xb {
                    let o = y as usize * stride + x as usize * 3;
                    let p = &raw[o..o + 3];
                    acc[0] += p[0] as f32;
                    acc[1] += p[1] as f32;
                    acc[2] += p[2] as f32;
                    n += 1.0;
                }
            }
            let px = if n > 0.0 { [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8] } else { [0, 0, 0] };
            let (yy, cb, cr) = ycc(&px);
            lrow[i] = (yy + LOG_EPS).ln();
            brow[i] = cb / (yy + NC_EPS);
            rrow[i] = cr / (yy + NC_EPS);
        }
    });
    // Bases: weave and thin lines out, seams and print outlines kept sharp. The guide is a
    // median (no weave, steps as sharp as shot): with the picture itself as guide the weave
    // would ride along on every steep fold and be smoothed away with it; with a blur, print
    // outlines would smear, the smoothing would leak across them and leave a coloured halo.
    let rm = (0.05 * u).round().max(1.0) as usize;
    let base = |p: &Plane, eps: f32| guided(&median2(p, rm), p, r, eps);
    let low = base(&lum, 0.01);
    let lb = base(&ncb, 0.0025);
    let lr = base(&ncr, 0.0025);
    drop((lum, ncb, ncr));
    // How far apart neighbours are: 1 on a gentle slope, far beyond a steep one.
    let kd = sigma / RANGE;
    // Another material lying on the clothes (hair over a dress, a bouquet) is another colour:
    // every bit of colour change on the way to it counts, beyond the slight drift of a fold's
    // shadow, so the smoothing does not carry the cloth's colour and light into it.
    let kc = sigma / RANGE_TOTAL_C / (u / UNIT_MAX);
    let norm = u / UNIT_MAX;
    let dist = |a: usize, b: usize| -> f32 {
        let gl = (low.d[a] - low.d[b]).abs() * norm;
        let gc = ((lb.d[a] - lb.d[b]).abs() + (lr.d[a] - lr.d[b]).abs()) * norm;
        1.0 + kd * ((gl - SLOPE * slope_k).max(0.0) + (gc - SLOPE_C).max(0.0)) + kc * (gc - DRIFT_C).max(0.0)
    };
    let mut dx = Plane::new(w, h, 1.0);
    let mut dy = Plane::new(w, h, 1.0);
    dx.d.par_chunks_mut(w).zip(dy.d.par_chunks_mut(w)).enumerate().for_each(|(y, (xrow, yrow))| {
        for x in 0..w {
            let i = y * w + x;
            if x > 0 {
                xrow[x] = dist(i, i - 1);
            }
            if y > 0 {
                yrow[x] = dist(i, i - w);
            }
        }
    });
    let dy_t = transpose(&dy);
    drop(dy);
    // Smooth the bases over the clothes only (each value weighted by the clothes map, then
    // divided by the smoothed map).
    // The brightness is averaged as light (not as its logarithm, whose mean is darker).
    // The colour is averaged too, only to see what each cell was averaged with: it is never
    // laid on the picture.
    let q = Quad { w, h, d: (0..w * h).map(|i| [low.d[i].exp() * mask.d[i], lb.d[i] * mask.d[i], lr.d[i] * mask.d[i], mask.d[i]]).collect() };
    let q = domain_filter(q, &dx, &dy_t, sigma);
    drop((dx, dy_t));
    // The change per cell: to the log brightness, a factor on the colour, and a colour shift.
    let change: Vec<[f32; 4]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let mm = mask.d[i] * k;
            if mm <= 1e-3 {
                return [0.0, 1.0, 0.0, 0.0];
            }
            let s = q.d[i];
            let den = s[3].max(1e-4);
            // A cell of another colour than what it was averaged with (skin in a collar's
            // opening, the deep tinted shade under a placket, the fringe of a scarf) is not this
            // cloth's fold: it keeps its own light. A fold's shade on a coloured cloth is the
            // same hue, a little more or less of it: that is still the cloth.
            let same = 1.0 - smoothstep(SAME_C0, SAME_C1, unlike([lb.d[i], lr.d[i]], [s[1] / den, s[2] / den]));
            let dl = ((s[0] / den).max(1e-4).ln() - low.d[i]) * mm * same;
            // A crease goes; a deep shade (under an arm, cast by a scarf or a bouquet, the
            // body's own roundness) only softens: past the knee, a third of the rest.
            let dl = dl.signum() * (dl.abs().min(KNEE) + 0.3 * (dl.abs() - KNEE).max(0.0));
            [dl.clamp(-0.5, 0.6), 1.0, 0.0, 0.0]
        })
        .collect();
    // The garment keeps its overall brightness: its folds even out, it is not dimmed.
    let mut change = change;
    let (mut s0, mut s1) = (0f64, 0f64);
    for i in 0..w * h {
        let wgt = (mask.d[i] * k) as f64;
        if wgt > 1e-3 {
            let e = (low.d[i] as f64).exp();
            s0 += wgt * e;
            s1 += wgt * e * (change[i][0] as f64).exp();
        }
    }
    if s0 > 0.0 && s1 > 0.0 {
        let g = (s0 / s1).ln() as f32;
        for (i, c) in change.iter_mut().enumerate() {
            c[0] = (c[0] + g * mask.d[i] * k).clamp(-0.5, 0.6);
        }
    }
    // The colour follows the light: a lifted shadow loses the tint the shadow gave it.
    {
        let (med, sl) = light_colour_slope(&low, &lb, &lr, &mask);
        for (i, c) in change.iter_mut().enumerate() {
            let nc = [lb.d[i], lr.d[i]];
            // Only on the main cloth (another colour keeps its own), and never past taking
            // away most of the cell's own tint (no cyan in a lifted cream crease).
            let wm = 1.0 - smoothstep(0.05, 0.12, (nc[0] - med[0]).abs() + (nc[1] - med[1]).abs());
            let mut sh = [sl[0] * c[0] * wm, sl[1] * c[0] * wm];
            let (mag, cap) = ((sh[0] * sh[0] + sh[1] * sh[1]).sqrt(), 0.6 * (nc[0] * nc[0] + nc[1] * nc[1]).sqrt() + 0.005);
            if mag > cap {
                sh = [sh[0] * cap / mag, sh[1] * cap / mag];
            }
            *c = [c[0], 1.0, sh[0], sh[1]];
        }
    }
    drop((q, low, lb, lr, mask));
    // Onto the picture, the change brought up to its size.
    let (xa, xb) = (xr[0].0, xr[w - 1].1);
    let (ya, yb) = (cells(j0, sc, ry0, ih).0, cells(j1 - 1, sc, ry0, ih).1);
    let at = |cx: f32, cy: f32| -> [f32; 4] {
        let fx = cx.clamp(0.0, (w - 1) as f32);
        let fy = cy.clamp(0.0, (h - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let mut o = [0f32; 4];
        for c in 0..4 {
            let v = |x: usize, y: usize| change[y * w + x][c];
            o[c] = (v(x0, y0) * (1.0 - tx) + v(x1, y0) * tx) * (1.0 - ty) + (v(x0, y1) * (1.0 - tx) + v(x1, y1) * tx) * ty;
        }
        o
    };
    let buf: &mut [u8] = img;
    buf.par_chunks_mut(stride).enumerate().for_each(|(y, row)| {
        if (y as u32) < ya || (y as u32) >= yb {
            return;
        }
        let cy = (y as f32 - ry0 + 0.5) * sc - 0.5 - j0 as f32;
        for x in xa..xb {
            let cx = (x as f32 - rx0 + 0.5) * sc - 0.5 - i0 as f32;
            let [dl, a, eb, er] = at(cx, cy);
            if dl.abs() < 1e-4 && (a - 1.0).abs() < 1e-4 && eb.abs() < 1e-5 && er.abs() < 1e-5 {
                continue;
            }
            let o = x as usize * 3;
            let (yy, cb, cr) = ycc(&row[o..o + 3]);
            let y2 = ((yy + LOG_EPS) * dl.exp() - LOG_EPS).clamp(0.0, 1.0);
            let (nb, nr) = (cb / (yy + NC_EPS) * a + eb, cr / (yy + NC_EPS) * a + er);
            let (cb2, cr2) = (nb * (y2 + NC_EPS), nr * (y2 + NC_EPS));
            let rr = y2 + 1.403 * cr2;
            let bb = y2 + 1.773 * cb2;
            let gg = (y2 - 0.299 * rr - 0.114 * bb) / 0.587;
            for (c, v) in [rr, gg, bb].into_iter().enumerate() {
                row[o + c] = (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::retouch::P_SIDE;

    const W: u32 = 400;
    const H: u32 = 400;
    /// Where the clothes start.
    const TOP: u32 = 140;

    /// A grey "jacket" under a light wall: folds (soft stripes of light and shade, 40 px
    /// apart), a weave (one-pixel checker) and a dark printed square with sharp edges.
    fn jacket() -> RgbImage {
        RgbImage::from_fn(W, H, |x, y| {
            if y < TOP {
                return image::Rgb([200, 180, 160]);
            }
            let fold = 1.0 + 0.25 * ((x as f32 + 0.6 * y as f32) / 6.5).sin();
            let weave = if (x + y) % 2 == 0 { 1.06 } else { 0.94 };
            let print = (x >= 220 && x < 280 && y >= 230 && y < 290) as u8 as f32;
            let v = (130.0 * (1.0 - 0.6 * print) * fold * weave).clamp(0.0, 255.0) as u8;
            image::Rgb([v, v, v])
        })
    }

    fn lum(im: &RgbImage, x: u32, y: u32) -> f32 {
        let p = im.get_pixel(x, y);
        0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
    }

    /// A face 160 px tall (50 px per eye distance) and its clothes map: clothes below TOP.
    fn clothes_below_top() -> (RawFace, Parse) {
        let face = RawFace { x: 120.0, y: 0.0, w: 160.0, h: 160.0, score: 0.9, lm: [(175.0, 70.0), (225.0, 70.0), (200.0, 95.0), (180.0, 120.0), (220.0, 120.0)] };
        let k = 440.0 / P_SIDE as f32;
        let grid = (0..P_SIDE * P_SIDE)
            .map(|i| {
                let y = -20.0 + ((i / P_SIDE) as f32 + 0.5) * k;
                let mut p = [0f32; 6];
                p[if y > TOP as f32 + 3.0 { P_CLOTHES } else { 0 }] = 1.0;
                p
            })
            .collect();
        (face, Parse::new(-20.0, -20.0, k, grid).unwrap())
    }

    fn ironed(amount: f32) -> (RgbImage, RgbImage) {
        let img = jacket();
        let (face, parse) = clothes_below_top();
        let mut out = img.clone();
        iron(&mut out, &[(&face, &parse)], None, amount);
        (img, out)
    }

    #[test]
    fn folds_go_weave_and_print_stay() {
        let (img, out) = ironed(1.0);
        // The folds: the spread of 2×2 means (no weave in them) along a row.
        let spread = |im: &RgbImage| {
            let v: Vec<f32> = (20..200).step_by(2).map(|x| (lum(im, x, 330) + lum(im, x + 1, 330) + lum(im, x, 331) + lum(im, x + 1, 331)) / 4.0).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|a| (a - m) * (a - m)).sum::<f32>() / v.len() as f32).sqrt()
        };
        let (before, after) = (spread(&img), spread(&out));
        assert!(after < before * 0.4, "folds {before} → {after}");
        // The weave: one-pixel contrast stays.
        let weave = |im: &RgbImage| (20..200).map(|x| (lum(im, x, 340) - lum(im, x + 1, 340)).abs()).sum::<f32>();
        assert!(weave(&out) > weave(&img) * 0.8, "weave {} → {}", weave(&img), weave(&out));
        // The print stays as dark against the cloth (folds are on both, so over whole areas)...
        let mean = |im: &RgbImage, x0: u32, x1: u32| {
            let mut s = 0.0;
            for y in 240..280 {
                for x in x0..x1 {
                    s += lum(im, x, y);
                }
            }
            s / (40 * (x1 - x0)) as f32
        };
        let contrast = |im: &RgbImage| (mean(im, 150, 200) / mean(im, 230, 270)).ln();
        assert!(contrast(&out) > contrast(&img) * 0.93, "print {} → {}", contrast(&img), contrast(&out));
        // ...with its edge as sharp: the steepest step across it, row by row.
        let edge = |im: &RgbImage| (240..280).map(|y| (214..226).map(|x| (lum(im, x, y) - lum(im, x + 2, y)).abs()).fold(0f32, f32::max)).sum::<f32>() / 40.0;
        assert!(edge(&out) > edge(&img) * 0.85, "print edge {} → {}", edge(&img), edge(&out));
        // Above the clothes: untouched.
        for y in 0..TOP - 4 {
            for x in 0..W {
                assert_eq!(img.get_pixel(x, y), out.get_pixel(x, y));
            }
        }
    }

    /// The jacket with a braid of orange hair lying across it (strands with the cloth showing
    /// between them, soft at its sides), as the face parser calls it clothes; and how much of
    /// the braid each pixel is.
    fn braid_on_jacket() -> (RgbImage, Vec<f32>) {
        let mut img = jacket();
        let mut alpha = vec![0f32; (W * H) as usize];
        for y in TOP..H {
            for x in 0..W {
                // Distance across the braid, which runs down from (90, TOP) leaning right.
                let c = 90.0 + 0.3 * (y - TOP) as f32;
                let d = (x as f32 - c).abs();
                let body = 1.0 - smoothstep(9.0, 15.0, d);
                if body <= 0.0 {
                    continue;
                }
                let strand = 0.75 + 0.25 * ((x as f32 - c + 0.5 * y as f32) * 1.6).sin();
                let a = body * strand;
                alpha[(y * W + x) as usize] = body;
                let p = img.get_pixel_mut(x, y);
                let hair = [190.0 * strand, 105.0 * strand, 40.0 * strand];
                for c in 0..3 {
                    p[c] = (p[c] as f32 * (1.0 - a) + hair[c] * a).round() as u8;
                }
            }
        }
        (img, alpha)
    }

    #[test]
    fn hair_lying_on_the_clothes_keeps_its_colour_and_the_cloth_its_brightness() {
        let (img, alpha) = braid_on_jacket();
        let (face, parse) = clothes_below_top();
        let mut out = img.clone();
        iron(&mut out, &[(&face, &parse)], None, 1.0);
        let chroma = |p: &image::Rgb<u8>| {
            let (_, cb, cr) = ycc(&p.0);
            (cb * cb + cr * cr).sqrt()
        };
        let (mut c0, mut c1, mut l0, mut l1, mut n) = (0f32, 0f32, 0f32, 0f32, 0f32);
        for y in TOP + 20..H - 10 {
            for x in 0..W {
                if alpha[(y * W + x) as usize] > 0.9 {
                    c0 += chroma(img.get_pixel(x, y));
                    c1 += chroma(out.get_pixel(x, y));
                    l0 += lum(&img, x, y);
                    l1 += lum(&out, x, y);
                    n += 1.0;
                }
            }
        }
        assert!(n > 1000.0);
        // The braid is not washed toward the cloth's grey, nor lightened.
        assert!(c1 > c0 * 0.82, "braid colour {} → {}", c0 / n, c1 / n);
        assert!((l1 / l0 - 1.0).abs() < 0.07, "braid brightness {} → {}", l0 / n, l1 / n);
        // The cloth (away from the braid) as bright as before: folds even out, nothing dims.
        let (mut b0, mut b1) = (0f32, 0f32);
        for y in TOP + 20..H - 10 {
            for x in 160..W - 10 {
                b0 += lum(&img, x, y);
                b1 += lum(&out, x, y);
            }
        }
        assert!((b1 / b0 - 1.0).abs() < 0.02, "cloth brightness {b0} → {b1}");
    }

    #[test]
    fn a_lifted_shadow_loses_its_warm_tint() {
        // Cream cloth whose fold shadows are warmer, as on a real shirt.
        let img = RgbImage::from_fn(W, H, |x, y| {
            if y < TOP {
                return image::Rgb([90, 110, 130]);
            }
            let s = 0.8 + 0.2 * ((x as f32 + 0.6 * y as f32) / 6.5).sin();
            image::Rgb([(240.0 * s) as u8, (232.0 * s.powf(1.15)) as u8, (220.0 * s.powf(1.4)) as u8])
        });
        let (face, parse) = clothes_below_top();
        let mut out = img.clone();
        iron(&mut out, &[(&face, &parse)], None, 1.0);
        // Warmth: red over blue, per brightness, along a row.
        let warm = |im: &RgbImage| -> Vec<f32> {
            (20..380)
                .map(|x| {
                    let p = im.get_pixel(x, 300);
                    (p[0] as f32 - p[2] as f32) / (lum(im, x, 300) + 1.0)
                })
                .collect()
        };
        let stats = |v: Vec<f32>| {
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (m, (v.iter().map(|a| (a - m) * (a - m)).sum::<f32>() / v.len() as f32).sqrt())
        };
        let ((m0, s0), (m1, s1)) = (stats(warm(&img)), stats(warm(&out)));
        // The folds' warm streaks fade...
        assert!(s1 < s0 * 0.6, "warmth spread {s0} → {s1}");
        // ...toward the lit cloth's cream, never past it to a cold white.
        assert!(m1 < m0 && m1 > 0.06, "warmth {m0} → {m1}");
    }

    #[test]
    fn skin_showing_in_the_clothes_keeps_its_own_light() {
        // A cream shirt with creases, open over brown skin (which the parser calls clothes);
        // the edges soft, as the shirt's edge curls into the opening.
        let skin = |x: f32| smoothstep(160.0, 166.0, x) * (1.0 - smoothstep(234.0, 240.0, x));
        let img = RgbImage::from_fn(W, H, |x, y| {
            if y < TOP {
                return image::Rgb([90, 110, 130]);
            }
            let a = skin(x as f32);
            let s = (0.85 + 0.15 * ((x as f32 + 0.6 * y as f32) / 6.5).sin()) * (1.0 - 0.25 * a);
            let shirt = [228.0 * s, 232.0 * s, 236.0 * s];
            let t = 1.0 + 0.04 * ((x * 7 + y * 3) % 5) as f32 / 4.0;
            let sk = [150.0 * t, 100.0 * t, 78.0 * t];
            image::Rgb([0, 1, 2].map(|c| (shirt[c] * (1.0 - a) + sk[c] * a) as u8))
        });
        let (face, parse) = clothes_below_top();
        let mut out = img.clone();
        iron(&mut out, &[(&face, &parse)], None, 1.0);
        // Over the skin and its soft rim, column by column: no glow, no warmer rim.
        let mut worst = (0f32, 0f32);
        for x in 160..240 {
            if skin(x as f32) < 0.5 {
                continue;
            }
            let (mut l0, mut l1, mut r0, mut r1) = (0f32, 0f32, 0f32, 0f32);
            for y in TOP + 10..H - 10 {
                l0 += lum(&img, x, y);
                l1 += lum(&out, x, y);
                r0 += img.get_pixel(x, y)[0] as f32 - img.get_pixel(x, y)[2] as f32;
                r1 += out.get_pixel(x, y)[0] as f32 - out.get_pixel(x, y)[2] as f32;
            }
            worst = (worst.0.max((l1 / l0 - 1.0).abs()), worst.1.max((r1 / r0 - 1.0).abs()));
        }
        assert!(worst.0 < 0.08, "skin brightness changed by up to {}", worst.0);
        assert!(worst.1 < 0.08, "skin warmth changed by up to {}", worst.1);
    }

    #[test]
    fn a_crease_goes_and_a_deep_shade_only_softens() {
        // Grey cloth with a narrow shallow crease and a wide deep shade (as a scarf or an arm
        // casts on it), both soft.
        let bump = |x: f32, c: f32, w: f32| (-((x - c) / w).powi(2)).exp();
        let prof = |x: f32| 1.0 - 0.15 * bump(x, 90.0, 10.0) - 0.55 * bump(x, 280.0, 35.0);
        let img = RgbImage::from_fn(W, H, |x, y| {
            if y < TOP {
                return image::Rgb([200, 180, 160]);
            }
            let v = (200.0 * prof(x as f32)) as u8;
            image::Rgb([v, v, v])
        });
        let (face, parse) = clothes_below_top();
        let mut out = img.clone();
        iron(&mut out, &[(&face, &parse)], None, 1.0);
        let col = |im: &RgbImage, x: u32| (250..330).map(|y| lum(im, x, y)).sum::<f32>() / 80.0;
        let lit = |im: &RgbImage| (col(im, 170) + col(im, 190)) / 2.0;
        let (c0, c1) = (col(&img, 90) / lit(&img), col(&out, 90) / lit(&out));
        let (d0, d1) = (col(&img, 280) / lit(&img), col(&out, 280) / lit(&out));
        assert!(c1 > 0.95, "crease {c0} → {c1}");
        assert!(d1 > d0 + 0.03 && d1 < 0.64, "deep shade {d0} → {d1}");
    }

    #[test]
    fn a_folds_shade_is_the_same_cloth_and_skin_beside_a_shirt_is_not() {
        // How much of its ironing a cell keeps.
        let kept = |own: [f32; 2], avg: [f32; 2]| 1.0 - smoothstep(SAME_C0, SAME_C1, unlike(own, avg));
        let red = [-0.12f32, 0.2];
        // A fold's shade on red cloth: a little less of the same hue, a little redder.
        assert_eq!(kept([red[0] * 0.8, red[1] * 0.8 + 0.01], red), 1.0);
        // A cell half skin, half bluish-white shirt, among the shirt: another material.
        let (skin, shirt) = ([-0.146f32, 0.202], [0.012f32, -0.008]);
        let half = [(skin[0] + shirt[0]) / 2.0, (skin[1] + shirt[1]) / 2.0];
        let mostly_shirt = [0.8 * shirt[0] + 0.2 * skin[0], 0.8 * shirt[1] + 0.2 * skin[1]];
        assert!(kept(half, mostly_shirt) < 0.05, "{}", kept(half, mostly_shirt));
        assert_eq!(kept(skin, shirt), 0.0);
    }

    #[test]
    fn amount_zero_changes_nothing() {
        let (img, out) = ironed(0.0);
        assert!(img.as_raw() == out.as_raw());
    }
}

//! «Là phẳng quần áo»: creases and folds on clothes smoothed away, in the spirit of Retouch4me
//! Fabric, on the CPU.
//!
//! A crease is mostly light and shade: the cloth is the same, it only faces the light at
//! another angle. So the work is on the brightness, as its logarithm (shading multiplies the
//! light; the logarithm makes that a sum), in two parts, as a retoucher's frequency separation:
//!
//! - The base, a median that leaves out the weave and anything narrower than about a sixth of
//!   an eye distance and keeps seams, pocket edges and print outlines as sharp as shot. It is
//!   evened across gentle slopes only (Gastal and Oliveira's domain transform, where a steep
//!   step or another colour stops it) toward the light of the lit cloth around: a fold's shade
//!   comes up, a white shirt stays white. Its reach is about a fold wide, and near the
//!   clothes' outline it works less, so the body's own volume under the cloth stays.
//! - The fine part: a crease's line, narrower than the base's reach, goes back to the cloth
//!   beside it at the picture's own resolution, down to a faint trace, so no thin line and no
//!   light rim stays where the folds around it were evened out. What is sharp over a run of
//!   cells (a stitch line, a seam, a button, lace, a print), very deep (a cast shadow, a
//!   strap), another colour or skin keeps its own; so do the weave and anything fainter than
//!   the trace (a seam's raised band).
//!
//! Cloth is deeper in colour in its shades (light bouncing inside a fold): a shade lifted
//! takes the colour of the lit cloth around it as far as its light goes, and a crease's line
//! its colour back with its light, so no warm streak stays where a crease was. A cell of
//! another colour than what it was averaged with (beyond the deeper tint of a shade), or that
//! the face parser calls skin, keeps its own light: skin in a collar's opening, hair lying on
//! the clothes, a bouquet. The garment is never dimmed.
//!
//! Where: the clothes the face parser finds in a square nine faces wide around each of the
//! biggest faces (down to the knees of someone standing), less what the person mask calls
//! background when there is one. Sizes go by the face, so the 1600 px preview and the 24 MP
//! file come out alike: the work is done at no more than 80 px per eye distance, and only the
//! change is brought up to the picture's size (a crease's line, at that size).

use crate::faces::RawFace;
use crate::retouch::{box_blur, max_filter, Parse, Plane, P_BODY, P_CLOTHES, P_FACE};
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
const RANGE_TOTAL_C: f32 = 0.03;
/// A cell whose colour is this far from the colour it was averaged with (beyond the deeper tint
/// a fold's shade may have) is not this cloth: ironed less, and not at all from the sum of both.
const SAME_C0: f32 = 0.04;
const SAME_C1: f32 = 0.06;
/// How much more tint (L1, colour per brightness) a shade may have per unit of its depth (log
/// brightness): cloth is deeper in colour in a fold, light bouncing inside it.
const SHADE_TINT: f32 = 0.2;
/// The same for a crease's line, measured against the cloth right beside it: the narrow core of
/// a fold on a cream shirt is warm (log depth 0.3, tint 0.18), skin in a collar's opening far more.
const LINE_TINT: f32 = 0.5;
/// A crease's line deeper (log brightness) than this is a cast shadow, a dark print or a strap:
/// kept, from the second on.
const LINE_DEEP0: f32 = 0.35;
const LINE_DEEP1: f32 = 0.6;
/// A crease's line goes down to about this much (log brightness): a seam's raised band, a
/// pocket's padding, the weave are fainter and stay as they are.
const LINE_TRACE: f32 = 0.03;
/// Sharp, not a crease: what a cell's 3×3 mean leaves of the fine part, for its size (from
/// this ratio on, where cells are about pixels); or the brightness spread inside a cell beyond
/// what the slope around it explains (this many times over).
const SHARP_ROUGH: f32 = 0.4;
const SHARP_SPREAD: f32 = 1.6;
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
    let each: Vec<(&RawFace, &Parse, f32)> = parts.iter().map(|(f, p)| (*f, *p, amount)).collect();
    iron_each(img, &each, person);
}

/// [`iron`] with an amount for each person's clothes (the people marked in an album get their
/// own). Clothes a bigger face's map covers are that person's, ironed as much as theirs say.
pub fn iron_each(img: &mut RgbImage, parts: &[(&RawFace, &Parse, f32)], person: Option<&Plane>) {
    if !parts.iter().any(|p| p.2 > 0.0) || img.width() < 16 || img.height() < 16 {
        return;
    }
    let person = person.filter(|p| p.w == img.width() as usize && p.h == img.height() as usize);
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|a, b| side(parts[*b].0).partial_cmp(&side(parts[*a].0)).unwrap_or(std::cmp::Ordering::Equal));
    for (n, &i) in order.iter().enumerate() {
        let k = parts[i].2.clamp(0.0, 1.0);
        if k <= 0.0 {
            continue;
        }
        // What a bigger face's map already covered is done.
        let done: Vec<&Parse> = order[..n].iter().map(|&j| parts[j].1).collect();
        one(img, parts[i].0, parts[i].1, &done, person, k);
    }
}

/// The channels the smoothing carries together, per pixel.
const NQ: usize = 5;
struct Quad {
    w: usize,
    h: usize,
    d: Vec<[f32; NQ]>,
}

impl Quad {
    fn transpose(&self) -> Quad {
        let (w, h) = (self.w, self.h);
        let mut out = vec![[0f32; NQ]; w * h];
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
            for ch in 0..NQ {
                q[ch] += a * (p[ch] - q[ch]);
            }
        }
        for x in (0..w.saturating_sub(1)).rev() {
            let (a, n) = (v[x + 1], row[x + 1]);
            let q = &mut row[x];
            for ch in 0..NQ {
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

/// How far a colour (chroma per brightness) is from another beyond what shade explains: the
/// same hue, from a little less to a little more of it (up to `more` times more again, for a
/// deeper shade).
fn unlike(own: [f32; 2], avg: [f32; 2], more: f32) -> f32 {
    let aa = avg[0] * avg[0] + avg[1] * avg[1];
    let t = if aa > 1e-6 { ((own[0] * avg[0] + own[1] * avg[1]) / aa).clamp(0.8, 1.25 + more) } else { 1.0 };
    (own[0] - avg[0] * t).abs() + (own[1] - avg[1] * t).abs()
}

/// How much of a cell is still this cloth, from its colour `own` against `avg`, for a shade of
/// log depth `depth`: the tolerance grows with the depth by `tint` per unit.
fn same_cloth(own: [f32; 2], avg: [f32; 2], depth: f32, tint: f32) -> f32 {
    let t0 = SAME_C0 + tint * depth;
    1.0 - smoothstep(t0, t0 + SAME_C1, unlike(own, avg, 1.5 * depth))
}

/// Mean over each 3×3 block (at the edges, over the cells that exist).
fn box3(p: &Plane) -> Plane {
    box_blur(p, 1)
}

/// Median of `p` over the cells where `mask` is at least a half.
fn median_over(p: &Plane, mask: &Plane) -> f32 {
    let mut v: Vec<f32> = p.d.iter().zip(&mask.d).filter(|(_, m)| **m >= 0.5).map(|(a, _)| *a).collect();
    if v.is_empty() {
        return 0.0;
    }
    let mid = v.len() / 2;
    *v.select_nth_unstable_by(mid, |a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)).1
}

/// One face's clothes.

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
    // The base's reach: a crease narrower than about this (a sixth of an eye distance) is a
    // crease's line, wider is a fold's shade.
    let rm = (0.08 * u).round().max(1.0) as usize;
    // The clothes map on the working grid over the whole square.
    let (gw, gh) = (((rx1 - rx0) * sc).ceil() as usize, ((ry1 - ry0) * sc).ceil() as usize);
    let mut m = vec![0f32; gw * gh];
    // And how much of it the parser calls skin (a collar's opening, a bare shoulder in a wide
    // neckline): that keeps its own light, whatever the clothes map says.
    let mut sk = vec![0f32; gw * gh];
    m.par_chunks_mut(gw).zip(sk.par_chunks_mut(gw)).enumerate().for_each(|(j, (row, srow))| {
        for (i, (v, sv)) in row.iter_mut().zip(srow.iter_mut()).enumerate() {
            let pt = (rx0 + (i as f32 + 0.5) / sc, ry0 + (j as f32 + 0.5) / sc);
            let Some(p) = parse.at(pt) else { continue };
            let mut c = smoothstep(0.3, 0.7, p[P_CLOTHES]);
            if c <= 0.0 {
                continue;
            }
            *sv = smoothstep(0.25, 0.5, p[P_BODY] + p[P_FACE]);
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
    let margin = (2.5 * sigma) as usize + rm + 2;
    let (i0, j0) = (i0.saturating_sub(margin), j0.saturating_sub(margin));
    let (i1, j1) = ((i1 + margin).min(gw), (j1 + margin).min(gh));
    let (w, h) = (i1 - i0, j1 - j0);
    if w < 4 || h < 4 {
        return;
    }
    let crop = |g: &[f32]| Plane { w, h, d: (0..h).flat_map(|j| g[(j0 + j) * gw + i0..(j0 + j) * gw + i1].to_vec()).collect() };
    let mask = crop(&m);
    let skin = crop(&sk);
    drop((m, sk));
    // The picture on that grid (each cell the mean of the pixels in it): log brightness and
    // the colour per brightness.
    let xr: Vec<(u32, u32)> = (i0..i1).map(|i| cells(i, sc, rx0, iw)).collect();
    let raw: &[u8] = img.as_raw();
    let stride = iw as usize * 3;
    let mut lum = Plane::new(w, h, 0.0);
    let mut ncb = Plane::new(w, h, 0.0);
    let mut ncr = Plane::new(w, h, 0.0);
    // And how much the brightness spreads inside each cell, for its brightness: a stitch, a
    // seam's edge, lace, a button or a print's outline is sharp within a cell; a crease is soft.
    let mut spread = Plane::new(w, h, 0.0);
    lum.d.par_chunks_mut(w).zip(ncb.d.par_chunks_mut(w)).zip(ncr.d.par_chunks_mut(w)).zip(spread.d.par_chunks_mut(w)).enumerate().for_each(|(j, (((lrow, brow), rrow), srow))| {
        let (ya, yb) = cells(j0 + j, sc, ry0, ih);
        for (i, (xa, xb)) in xr.iter().enumerate() {
            let mut acc = [0f32; 3];
            let (mut sy, mut syy) = (0f32, 0f32);
            let mut n = 0f32;
            for y in ya..yb {
                for x in *xa..*xb {
                    let o = y as usize * stride + x as usize * 3;
                    let p = &raw[o..o + 3];
                    acc[0] += p[0] as f32;
                    acc[1] += p[1] as f32;
                    acc[2] += p[2] as f32;
                    let l = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
                    sy += l;
                    syy += l * l;
                    n += 1.0;
                }
            }
            let px = if n > 0.0 { [(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8] } else { [0, 0, 0] };
            let (yy, cb, cr) = ycc(&px);
            lrow[i] = (yy + LOG_EPS).ln();
            brow[i] = cb / (yy + NC_EPS);
            rrow[i] = cr / (yy + NC_EPS);
            if n > 1.0 {
                let mean = sy / n;
                srow[i] = (syy / n - mean * mean).max(0.0).sqrt() / (mean + 255.0 * LOG_EPS);
            }
        }
    });
    // Bases: weave and thin lines out, seams and print outlines kept sharp: a median (steps as
    // sharp as shot; with a blur, print outlines would smear, the smoothing would leak across
    // them and leave a coloured halo). Nothing of a narrow crease is in it, not even spread
    // thin around it (as a blur, or a filter guided by the median, leaves it), so lifting
    // the base never lights up the cloth beside a crease.
    let low = median2(&lum, rm);
    let lb = median2(&ncb, rm);
    let lr = median2(&ncr, rm);
    // A crease's line: what is left finer than the base (a crease narrower than its reach);
    // colour likewise. It goes back to the cloth beside it, as a retoucher heals it on the fine
    // layer of a frequency separation: else, with the folds around it evened out, the line
    // stands out the more (on a cream shirt, warm and sharp). Here, on the grid, only where it
    // may go; it goes at the picture's own size, at the end.
    let fine = |a: &Plane, b: &Plane| box3(&Plane { w, h, d: a.d.iter().zip(&b.d).map(|(x, y)| x - y).collect() });
    let det = Plane { w, h, d: lum.d.iter().zip(&low.d).map(|(a, b)| a - b).collect() };
    let sdet = box3(&det);
    let (sdb, sdr) = (fine(&ncb, &lb), fine(&ncr, &lr));
    // Sharp at the grid's own scale (what the 3×3 mean leaves of it) or inside the cells, well
    // beyond the weave and noise that are everywhere: a stitch, a seam, a button, lace, a print.
    // The cloth right beside it keeps its light too (a seam's own little shadow, a placket's).
    let rough = Plane { w, h, d: det.d.iter().zip(&sdet.d).map(|(a, b)| (a - b) * (a - b)).collect() };
    let rough = Plane { w, h, d: box3(&rough).d.into_iter().map(|v| v.sqrt()).collect() };
    let (rough_usual, spread_usual) = (median_over(&rough, &mask).max(1e-3), median_over(&spread, &mask).max(1e-3));
    // Against how much fine detail there is right there: a crease's line, however deep, is
    // smooth across the cells; a stitch or an edge is rough for its size.
    let mag = Plane { w, h, d: box3(&Plane { w, h, d: det.d.iter().map(|v| v * v).collect() }).d.into_iter().map(|v| v.sqrt()).collect() };
    // Inside a cell, a smooth slope (a crease's side) spreads the brightness as much as its
    // steepness across the grid says; a stitch, an edge or a print, far more.
    // The steepest around each cell: at a crease's sharp bottom the slope turns over inside
    // the cell, steep on both sides of it.
    let slope = max_filter(
        &Plane {
            w,
            h,
            d: (0..w * h)
                .map(|i| {
                    let (x, y) = (i % w, i / w);
                    let gx = (lum.d[y * w + (x + 1).min(w - 1)] - lum.d[y * w + x.saturating_sub(1)]) / 2.0;
                    let gy = (lum.d[(y + 1).min(h - 1) * w + x] - lum.d[y.saturating_sub(1) * w + x]) / 2.0;
                    (gx * gx + gy * gy).sqrt()
                })
                .collect(),
        },
        1,
    );
    let slope_at = |i: usize| slope.d[i];
    // At the grid's own scale only where the cells are about the pixels (else the cells say it
    // better): a crease's bottom can be as steep there as a stitch.
    let grid_fine = smoothstep(0.6, 0.9, sc);
    let sharp = Plane {
        w,
        h,
        d: (0..w * h)
            .map(|i| {
                let a = smoothstep(SHARP_ROUGH, SHARP_ROUGH + 0.3, rough.d[i] / (mag.d[i] + 2.0 * rough_usual)) * smoothstep(2.0, 3.5, rough.d[i] / rough_usual) * grid_fine;
                let b = smoothstep(SHARP_SPREAD, SHARP_SPREAD + 0.8, spread.d[i] / (0.3 * slope_at(i) + 1.5 * spread_usual)) * smoothstep(2.0, 3.5, spread.d[i] / spread_usual);
                a.max(b)
            })
            .collect(),
    };
    // A seam, a stitch line, lace or a print is sharp over a run of cells; a lone sharp cell
    // is a crease's steepest spot or a fleck of lint, and the crease goes all the same.
    let runs = Plane { w, h, d: box_blur(&sharp, 2).d.into_iter().map(|v| smoothstep(0.05, 0.1, v)).collect() };
    let keep_line = box3(&max_filter(&runs, (0.025 * u).round().max(1.0) as usize));
    drop((ncb, ncr, rough, spread, sharp, slope));
    let line: Vec<f32> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let depth = sdet.d[i].abs();
            let own = [lb.d[i] + sdb.d[i], lr.d[i] + sdr.d[i]];
            mask.d[i] * (1.0 - keep_line.d[i]) * (1.0 - skin.d[i]) * (1.0 - smoothstep(LINE_DEEP0, LINE_DEEP1, depth)) * same_cloth(own, [lb.d[i], lr.d[i]], depth, LINE_TINT)
        })
        .collect();
    drop((keep_line, sdet, sdb, sdr, lum));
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
    // divided by the smoothed map). The brightness is averaged as light (not as its logarithm,
    // whose mean is darker), and weighed by its light too; the colour weighed by the square of
    // it: what a lifted shade comes up to is the lit cloth around it.
    let q = Quad {
        w,
        h,
        d: (0..w * h)
            .map(|i| {
                let e = low.d[i].exp();
                let e2 = e * e * mask.d[i];
                [e * mask.d[i], lb.d[i] * e2, lr.d[i] * e2, e2, mask.d[i]]
            })
            .collect(),
    };
    let q = domain_filter(q, &dx, &dy_t, sigma);
    drop((dx, dy_t));
    // Near the clothes' outline a shade is mostly the body's roundness under them and the
    // garment's make (a collar's inside, a sleeve turning away): it softens less there.
    let form = box_blur(&mask, (0.2 * u).round().max(1.0) as usize);
    // Per cell: the base's change (the folds' light evened, the colour following it), and how
    // much of a crease's line goes there.
    let change: Vec<[f32; 4]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let mm = mask.d[i] * k * (0.4 + 0.6 * smoothstep(0.6, 0.92, form.d[i]));
            if mm <= 1e-3 {
                return [0.0; 4];
            }
            let s = q.d[i];
            let lit = s[3].max(1e-6);
            // Toward the light around as the lit cloth has it (each weighed by its light): a
            // shade comes up most of the way, a lit part comes down only a little, and a white
            // shirt stays white, not a flat grey.
            let lift = (s[3] / s[0].max(1e-6)).max(1e-4).ln() - low.d[i];
            // The colour around, the lit cloth leading (weighed by the square of its light: in a
            // fold's shade the cloth is deeper in colour).
            let avg = [s[1] / lit, s[2] / lit];
            let own = [lb.d[i], lr.d[i]];
            // A cell of another colour than what it was averaged with (skin in a collar's
            // opening, the fringe of a scarf) is not this cloth's fold: it keeps its own light.
            // A fold's shade is the same cloth: the same hue, deeper in a deeper shade.
            let same = same_cloth(own, avg, lift.abs(), SHADE_TINT) * (1.0 - skin.d[i]);
            let dl = lift * mm * same;
            // A crease goes; a deep shade (under an arm, cast by a scarf or a bouquet, the
            // body's own roundness) only softens: past the knee, a third of the rest.
            let dl = dl.signum() * (dl.abs().min(KNEE) + 0.3 * (dl.abs() - KNEE).max(0.0));
            // The colour follows the light: as much of the way to the colour around as the
            // light goes (a lifted shade loses its tint, no warm streak where a crease was).
            // A lit part darkened toward the folds' light keeps its colour: the cloth's own.
            let frac = if lift > 1e-3 { (dl / lift).clamp(0.0, 1.0) } else { 0.0 };
            [dl.clamp(-0.5, 0.6), (avg[0] - own[0]) * frac, (avg[1] - own[1]) * frac, line[i] * k]
        })
        .collect();
    drop((line, skin, q, form));
    // The garment is never dimmed by it (a crease's line counted as the grid sees it); lifted
    // shades may leave it a little brighter, as ironed cloth is.
    let mut change = change;
    let (mut s0, mut s1) = (0f64, 0f64);
    for i in 0..w * h {
        let wgt = (mask.d[i] * k) as f64;
        if wgt > 1e-3 {
            let e = ((low.d[i] + det.d[i]) as f64).exp();
            s0 += wgt * e;
            s1 += wgt * e * ((change[i][0] - det.d[i] * change[i][3]) as f64).exp();
        }
    }
    if s0 > 0.0 && s1 > 0.0 && s1 < s0 {
        let g = (s0 / s1).ln() as f32;
        for (i, c) in change.iter_mut().enumerate() {
            c[0] = (c[0] + g * mask.d[i] * k).clamp(-0.5, 0.6);
        }
    }
    drop((det, mask));
    // Onto the picture at its own size. The base's change comes up from the grid as it is; a
    // crease's line goes at the picture's own resolution: its brightness and colour against the
    // base, a touch blurred (so the weave, finer still, stays), so a sharp-bottomed crease goes
    // without a thin line or a light rim left where the grid could not follow it.
    let grid: Vec<[f32; 7]> = (0..w * h).map(|i| { let c = change[i]; [c[0], c[1], c[2], c[3], low.d[i], lb.d[i], lr.d[i]] }).collect();
    drop((change, low, lb, lr));
    let (xa, xb) = (xr[0].0, xr[w - 1].1);
    let (ya, yb) = (cells(j0, sc, ry0, ih).0, cells(j1 - 1, sc, ry0, ih).1);
    if xb <= xa || yb <= ya {
        return;
    }
    let at = |x: u32, y: u32| -> [f32; 7] {
        let cx = ((x as f32 - rx0 + 0.5) * sc - 0.5 - i0 as f32).clamp(0.0, (w - 1) as f32);
        let cy = ((y as f32 - ry0 + 0.5) * sc - 0.5 - j0 as f32).clamp(0.0, (h - 1) as f32);
        let (x0, y0) = (cx as usize, cy as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (tx, ty) = (cx - x0 as f32, cy - y0 as f32);
        let mut o = [0f32; 7];
        for (c, v) in o.iter_mut().enumerate() {
            let g = |x: usize, y: usize| grid[y * w + x][c];
            *v = (g(x0, y0) * (1.0 - tx) + g(x1, y0) * tx) * (1.0 - ty) + (g(x0, y1) * (1.0 - tx) + g(x1, y1) * tx) * ty;
        }
        o
    };
    // The blur under a crease's line: binomial passes, about a pixel and a half on a picture
    // with 400 px per eye distance, never under one.
    let sig = (0.004 * unit).max(1.0);
    let passes = (2.0 * sig * sig).round().max(1.0) as usize;
    let pw = (xb - xa) as usize;
    // The region as shot (strips below read rows the strip above has already written).
    let src: Vec<u8> = (ya..yb).flat_map(|y| img.as_raw()[y as usize * stride + xa as usize * 3..y as usize * stride + xb as usize * 3].to_vec()).collect();
    let ph = (yb - ya) as usize;
    let px = |y: usize, x: usize| -> (f32, f32, f32) { ycc(&src[(y * pw + x) * 3..(y * pw + x) * 3 + 3]) };
    const STRIP: usize = 256;
    let mut s_top = 0usize;
    while s_top < ph {
        let s_bot = (s_top + STRIP).min(ph);
        let (e_top, e_bot) = (s_top.saturating_sub(passes), (s_bot + passes).min(ph));
        let eh = e_bot - e_top;
        // The fine part against the base, for light and colour, over the strip and its margin.
        let mut fine3: Vec<Vec<f32>> = vec![vec![0f32; pw * eh]; 3];
        {
            let [fl, fb, fr] = &mut fine3[..] else { unreachable!() };
            fl.par_chunks_mut(pw).zip(fb.par_chunks_mut(pw)).zip(fr.par_chunks_mut(pw)).enumerate().for_each(|(r, ((lrow, brow), rrow))| {
                let y = e_top + r;
                for x in 0..pw {
                    let g = at(xa + x as u32, ya + y as u32);
                    if g[3] <= 1e-4 {
                        continue;
                    }
                    let (yy, cb, cr) = px(y, x);
                    lrow[x] = (yy + LOG_EPS).ln() - g[4];
                    brow[x] = cb / (yy + NC_EPS) - g[5];
                    rrow[x] = cr / (yy + NC_EPS) - g[6];
                }
            });
        }
        for f in fine3.iter_mut() {
            binomial(f, pw, eh, passes);
        }
        let buf: &mut [u8] = img;
        buf.par_chunks_mut(stride).enumerate().skip(ya as usize + s_top).take(s_bot - s_top).for_each(|(y, row)| {
            let r = y - ya as usize - e_top;
            for x in 0..pw {
                let [dl, eb, er, gone, ..] = at(xa + x as u32, y as u32);
                if dl.abs() < 1e-4 && eb.abs() < 1e-5 && er.abs() < 1e-5 && gone <= 1e-4 {
                    continue;
                }
                let i = r * pw + x;
                // Of the line's light, what stands out beyond a faint trace: a seam's raised
                // band, a pocket's padding and the weave are fainter than that and stay.
                let d = fine3[0][i];
                let d = d - LINE_TRACE * (d / LINE_TRACE).tanh();
                let (dl, eb, er) = (dl - d * gone, eb - fine3[1][i] * gone, er - fine3[2][i] * gone);
                let o = (xa as usize + x) * 3;
                let (yy, cb, cr) = px(y - ya as usize, x);
                let y2 = ((yy + LOG_EPS) * dl.clamp(-0.6, 0.7).exp() - LOG_EPS).clamp(0.0, 1.0);
                let (nb, nr) = (cb / (yy + NC_EPS) + eb, cr / (yy + NC_EPS) + er);
                let (cb2, cr2) = (nb * (y2 + NC_EPS), nr * (y2 + NC_EPS));
                let rr = y2 + 1.403 * cr2;
                let bb = y2 + 1.773 * cb2;
                let gg = (y2 - 0.299 * rr - 0.114 * bb) / 0.587;
                for (c, v) in [rr, gg, bb].into_iter().enumerate() {
                    row[o + c] = (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        });
        s_top = s_bot;
    }
}

/// `passes` rounds of a [1 2 1]/4 blur along rows and columns (edges repeated), in place.
fn binomial(p: &mut [f32], w: usize, h: usize, passes: usize) {
    if w < 2 || h < 2 {
        return;
    }
    for _ in 0..passes {
        p.par_chunks_mut(w).for_each(|row| {
            let mut prev = row[0];
            for x in 0..w {
                let cur = row[x];
                let next = row[(x + 1).min(w - 1)];
                row[x] = 0.25 * prev + 0.5 * cur + 0.25 * next;
                prev = cur;
            }
        });
        let src = p.to_vec();
        p.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let (a, c) = (y.saturating_sub(1), (y + 1).min(h - 1));
            for x in 0..w {
                row[x] = 0.25 * src[a * w + x] + 0.5 * src[y * w + x] + 0.25 * src[c * w + x];
            }
        });
    }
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
        let red = [-0.12f32, 0.2];
        // A fold's shade on red cloth: a little less of the same hue, a little redder.
        assert_eq!(same_cloth([red[0] * 0.8, red[1] * 0.8 + 0.01], red, 0.1, SHADE_TINT), 1.0);
        // The shade of a fold on a cream shirt, a quarter darker: warmer than the lit cloth
        // around it (light bouncing in the fold), the same cloth all the same.
        let (shade, lit) = ([-0.036f32, 0.039], [0.009f32, -0.008]);
        assert!(same_cloth(shade, lit, 0.23, SHADE_TINT) > 0.9, "{}", same_cloth(shade, lit, 0.23, SHADE_TINT));
        // Skin beside a bluish-white shirt, as much darker as it is, or beside a shirt whose
        // average already took some of it: another material.
        let (skin, shirt) = ([-0.146f32, 0.202], [0.012f32, -0.008]);
        let mostly_shirt = [0.8 * shirt[0] + 0.2 * skin[0], 0.8 * shirt[1] + 0.2 * skin[1]];
        assert_eq!(same_cloth(skin, shirt, 0.66, SHADE_TINT), 0.0);
        assert_eq!(same_cloth(skin, mostly_shirt, 0.3, SHADE_TINT), 0.0);
    }

    /// Cream cloth (lit like a shirt) with a narrow crease down it at `x = 300`: steep, a
    /// quarter darker at its bottom, and warmer, as a real one is; and a seam at `x = 150`: a
    /// raised band a touch brighter, with a stitch line along each side. 900 px square, with a
    /// face 400 px tall above (125 px per eye distance: the work is done on a coarser grid).
    fn crease_and_seam() -> (RgbImage, RawFace, Parse) {
        let (w, h) = (900u32, 900u32);
        let top = 420u32;
        let img = RgbImage::from_fn(w, h, |x, y| {
            if y < top {
                return image::Rgb([90, 110, 130]);
            }
            let xf = x as f32;
            // The crease: 12 px across, its bottom rounded only a little.
            let d = (xf - 300.0).abs();
            let depth = 0.28 * (1.0 - (d / 6.0).powi(2)).max(0.0).powi(2);
            // The seam: a band 10 px wide 4 % brighter; stitches every 4 px on its sides.
            let band = if (145.0..155.0).contains(&xf) { 0.04 } else { 0.0 };
            let stitch = if (x == 144 || x == 155) && y % 4 < 2 { -0.25 } else { 0.0 };
            let l = (band + stitch - depth).exp();
            // Warmer as it gets darker: less blue, a little less green.
            let t = depth * 1.5;
            image::Rgb([(232.0 * l).min(255.0) as u8, (228.0 * l * (1.0 - 0.15 * t)) as u8, (218.0 * l * (1.0 - 0.45 * t)) as u8])
        });
        let face = RawFace { x: 250.0, y: 0.0, w: 400.0, h: 400.0, score: 0.9, lm: [(380.0, 170.0), (520.0, 170.0), (450.0, 240.0), (390.0, 300.0), (510.0, 300.0)] };
        let k = 1400.0 / P_SIDE as f32;
        let grid = (0..P_SIDE * P_SIDE)
            .map(|i| {
                let y = -250.0 + ((i / P_SIDE) as f32 + 0.5) * k;
                let mut p = [0f32; 6];
                p[if y > top as f32 + 3.0 { P_CLOTHES } else { 0 }] = 1.0;
                p
            })
            .collect();
        (img, face, Parse::new(-250.0, -250.0, k, grid).unwrap())
    }

    #[test]
    fn a_narrow_crease_goes_with_its_warmth_and_leaves_no_line_or_rim() {
        let (img, face, parse) = crease_and_seam();
        let mut out = img.clone();
        iron(&mut out, &[(&face, &parse)], None, 1.0);
        // Down a column, averaged over rows: brightness, and warmth (red over blue) per light.
        let col = |im: &RgbImage, x: u32| {
            let (mut l, mut wm) = (0f32, 0f32);
            for y in 560..860 {
                let p = im.get_pixel(x, y);
                l += lum(im, x, y);
                wm += (p[0] as f32 - p[2] as f32) / (lum(im, x, y) + 1.0);
            }
            (l / 300.0, wm / 300.0)
        };
        let lit = |im: &RgbImage| (col(im, 380).0 + col(im, 420).0) / 2.0;
        let warm_lit = |im: &RgbImage| (col(im, 380).1 + col(im, 420).1) / 2.0;
        let (c0, c1) = (col(&img, 300).0 / lit(&img), col(&out, 300).0 / lit(&out));
        assert!(1.0 - c1 < 0.25 * (1.0 - c0), "crease bottom {c0} → {c1}");
        let (w0, w1) = (col(&img, 300).1 - warm_lit(&img), col(&out, 300).1 - warm_lit(&out));
        assert!(w1 < 0.3 * w0, "crease warmth {w0} → {w1}");
        // No light rim beside it, and of the line no more than a faint trace.
        for x in 285..316 {
            let r = col(&out, x).0 / lit(&out);
            assert!((0.94..1.03).contains(&r), "at {x}: {r}");
        }
    }

    #[test]
    fn a_seams_stitches_and_raised_band_stay() {
        let (img, face, parse) = crease_and_seam();
        let mut out = img.clone();
        iron(&mut out, &[(&face, &parse)], None, 1.0);
        let col = |im: &RgbImage, x: u32| (560..860).map(|y| lum(im, x, y)).sum::<f32>() / 300.0;
        // The stitches: one-pixel dark dots against the band beside them.
        let stitch = |im: &RgbImage| {
            let mut s = 0.0;
            for y in (560..860).step_by(4) {
                s += lum(im, 146, y) - lum(im, 144, y);
            }
            s
        };
        assert!(stitch(&out) > 0.8 * stitch(&img), "stitches {} → {}", stitch(&img), stitch(&out));
        // The band: still a touch brighter than the cloth beside it.
        let band = |im: &RgbImage| col(im, 150) / ((col(im, 130) + col(im, 170)) / 2.0) - 1.0;
        assert!(band(&out) > 0.7 * band(&img), "band {} → {}", band(&img), band(&out));
    }

    #[test]
    fn amount_zero_changes_nothing() {
        let (img, out) = ironed(0.0);
        assert!(img.as_raw() == out.as_raw());
    }
}

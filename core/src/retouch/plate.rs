//! The background behind the person, for reshaping that keeps the background as shot (Phase 5,
//! step 2; see `reshape`).
//!
//! The inpainter (MI-GAN) is shown the photo with the person painted over, on tiles of its 512
//! window along the person's outline where something moves, and fills in a band along the
//! outline. Only part of that band is ever seen: where a slimmer waist, arm or jaw uncovers
//! background. The tiles are kept for the photo, so moving a slider does not run the model
//! again, and are made at most `PLATE_LONG` on the long side (a bigger photo gets them blown up,
//! with its own grain added back).

use super::reshape::{sample_f, sample_gray, Reshape};
use super::*;

/// Longest side the inpainter works at: about the size of the scenes it learnt from (Places2 at
/// 512). Bigger, its 512 window sees a blown-up piece of the scene and smears what it makes up
/// (a dark streak for a column behind an arm, 2026-12-16 test photos); it is also 3 times faster
/// (4 tiles, not 11, at 1600 px).
const PLATE_LONG: u32 = 800;
/// Tiles start every `STEP` pixels: neighbours overlap by a quarter and blend over `FEATHER`.
const STEP: u32 = 384;
const FEATHER: f32 = 64.0;
/// Tiles kept per photo (0.75 MB each).
const KEEP_TILES: usize = 40;
/// The person mask from where it counts as person for the hole, and how far the hole is grown
/// past it (so hair and the soft edge are all made up, never half the old person).
const HOLE_FROM: f32 = 0.03;
const HOLE_GROW: usize = 3;

/// The background behind the person over the part of the photo that moves.
#[derive(Clone)]
pub struct Plate {
    /// Its top-left corner in the photo.
    pub x0: u32,
    pub y0: u32,
    /// The person (255) and the background (0) there.
    pub mask: GrayImage,
    /// The background: made up by the inpainter behind the person, the photo itself elsewhere.
    pub fill: RgbImage,
    /// How much of `fill` is made up: 255 behind the person and its soft edge (wherever the
    /// mask is not 0), 0 elsewhere.
    pub hole: GrayImage,
}

impl Plate {
    fn local(&self, q: (f32, f32)) -> Option<(f32, f32)> {
        let (x, y) = (q.0 - 0.5 - self.x0 as f32, q.1 - 0.5 - self.y0 as f32);
        let (w, h) = (self.mask.width() as f32, self.mask.height() as f32);
        (x >= -0.5 && y >= -0.5 && x <= w - 0.5 && y <= h - 0.5).then_some((x, y))
    }

    /// How much the photo at point `q` (pixel centres at .5) is the person, 0–1. Outside the
    /// plate: 1, so the picture moves there as it always did.
    pub(super) fn mask_at(&self, q: (f32, f32)) -> f32 {
        self.person_at(q).unwrap_or(1.0)
    }

    /// The same, None outside the plate.
    pub(super) fn person_at(&self, q: (f32, f32)) -> Option<f32> {
        self.local(q).map(|(x, y)| sample_gray(&self.mask, x, y) / 255.0)
    }

    /// The background at `q` and how much of it is made up (0: the photo shows it there).
    pub(super) fn fill_at(&self, q: (f32, f32)) -> ([f32; 3], f32) {
        let Some((x, y)) = self.local(q) else { return ([0.0; 3], 0.0) };
        let h = sample_gray(&self.hole, x, y) / 255.0;
        if h <= 0.0 {
            return ([0.0; 3], 0.0);
        }
        (sample_f(&self.fill, x, y), h)
    }

    /// The same plate on the photo scaled by `f` to `iw` × `ih` (the quick preview while a
    /// slider is dragged).
    pub fn scaled(&self, f: f32, iw: u32, ih: u32) -> Plate {
        let (w, h) = self.mask.dimensions();
        let (x0, y0) = (((self.x0 as f32 * f).round() as u32).min(iw.saturating_sub(1)), ((self.y0 as f32 * f).round() as u32).min(ih.saturating_sub(1)));
        let nw = ((w as f32 * f).round() as u32).clamp(1, iw - x0);
        let nh = ((h as f32 * f).round() as u32).clamp(1, ih - y0);
        let gray = |g: &GrayImage| image::imageops::resize(g, nw, nh, image::imageops::FilterType::Triangle);
        Plate { x0, y0, mask: gray(&self.mask), fill: crate::metrics::resize(&self.fill, nw, nh), hole: gray(&self.hole) }
    }

    /// A RAW photo developed again (`img`, from `img0` as shot): the made-up background carried
    /// over as the AI parts are (`rawdev::rebase`).
    pub fn rebased(&self, img0: &RgbImage, img: &RgbImage) -> Plate {
        let (w, h) = self.fill.dimensions();
        if img0.dimensions() != img.dimensions() || self.x0 + w > img.width() || self.y0 + h > img.height() {
            return self.clone();
        }
        let a = image::imageops::crop_imm(img0, self.x0, self.y0, w, h).to_image();
        let b = image::imageops::crop_imm(img, self.x0, self.y0, w, h).to_image();
        Plate { fill: crate::rawdev::rebase(&self.fill, &a, &b), ..self.clone() }
    }
}

/// What the inpainter made for one photo at one size, tile by tile.
#[derive(Default)]
pub struct PlateTiles {
    size: (u32, u32),
    /// The photo at the plate's size with the person painted over by the background around them
    /// (smooth, `pull_push`): what the inpainter is shown beyond its band, so it never sees the
    /// person (it would carry their colours out) nor a hole the size of a person (it makes up
    /// whole objects in one, a box or a door that was never there).
    known: Option<RgbImage>,
    /// The band each width asks for (1 inside): the person within that width of the
    /// background, and the soft edge just outside.
    bands: Vec<(u32, Plane)>,
    /// (left, top, band width) → the inpainter's 512 × 512 fill.
    tiles: Vec<((u32, u32, u32), RgbImage)>,
}

/// Band widths at the plate's size: a slider moved a little keeps its width, and its tiles.
const BANDS: [u32; 10] = [6, 9, 13, 19, 28, 41, 60, 88, 128, 186];
/// The narrowest band made (at 800 px: a move of 21 px, 42 px on a 1600 px preview). A wider
/// band costs nothing more (the same tiles) and is not worse to look at.
const BAND_MIN: u32 = 28;

/// Where tiles of `side` start along `n` pixels.
fn origins(n: u32, side: u32) -> Vec<u32> {
    if n <= side {
        return vec![0];
    }
    let mut v: Vec<u32> = (0..).map(|i| i * STEP).take_while(|x| x + side < n).collect();
    v.push(n - side);
    v.dedup();
    v
}

/// `known` (0–1 a pixel) filled in where it is short of 1: averaged down level by level until
/// every pixel has some, then brought back up, each level taking what it lacks from the one
/// above read between its pixels (pull-push). Smooth: no blocks, whose edges the inpainter
/// would carry on as edges of something. `v` holds 4 values a pixel, the last the weight, the
/// others times it.
fn pull_push4(w: usize, h: usize, v: Vec<[f32; 4]>) -> Vec<[f32; 4]> {
    let mut levels: Vec<(usize, usize, Vec<[f32; 4]>)> = vec![(w, h, v)];
    while {
        let (lw, lh, _) = &levels[levels.len() - 1];
        *lw > 1 || *lh > 1
    } {
        let (lw, lh, d) = &levels[levels.len() - 1];
        let (nw, nh) = ((lw + 1) / 2, (lh + 1) / 2);
        let mut nd = vec![[0f32; 4]; nw * nh];
        for y in 0..*lh {
            for x in 0..*lw {
                let (a, b) = (&mut nd[(y / 2) * nw + x / 2], d[y * lw + x]);
                for c in 0..4 {
                    a[c] += b[c];
                }
            }
        }
        // Wholly known once there is a pixel's worth: the mean of what is under it.
        for v in nd.iter_mut().filter(|v| v[3] > 1.0) {
            let s = 1.0 / v[3];
            v.iter_mut().for_each(|c| *c *= s);
        }
        levels.push((nw, nh, nd));
    }
    for v in levels.last_mut().unwrap().2.iter_mut().filter(|v| v[3] > 0.0) {
        let s = 1.0 / v[3];
        v.iter_mut().for_each(|c| *c *= s);
    }
    for l in (0..levels.len() - 1).rev() {
        let (uw, uh, up) = {
            let u = &mut levels[l + 1];
            (u.0, u.1, std::mem::take(&mut u.2))
        };
        let (lw, _, d) = &mut levels[l];
        let lw = *lw;
        d.par_chunks_mut(lw).enumerate().for_each(|(y, row)| {
            let fy = ((y as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (uh - 1) as f32);
            let (y0, ty) = (fy as usize, fy.fract());
            let y1 = (y0 + 1).min(uh - 1);
            for (x, v) in row.iter_mut().enumerate() {
                if v[3] >= 1.0 {
                    continue;
                }
                let fx = ((x as f32 + 0.5) / 2.0 - 0.5).clamp(0.0, (uw - 1) as f32);
                let (x0, tx) = (fx as usize, fx.fract());
                let x1 = (x0 + 1).min(uw - 1);
                let mut u = [0f32; 4];
                for (q, k) in [(up[y0 * uw + x0], (1.0 - tx) * (1.0 - ty)), (up[y0 * uw + x1], tx * (1.0 - ty)), (up[y1 * uw + x0], (1.0 - tx) * ty), (up[y1 * uw + x1], tx * ty)] {
                    for c in 0..4 {
                        u[c] += k * q[c];
                    }
                }
                if u[3] > 0.0 {
                    let t = 1.0 - v[3];
                    for c in 0..3 {
                        v[c] += t * u[c] / u[3];
                    }
                    v[3] = 1.0;
                }
            }
        });
    }
    levels.swap_remove(0).2
}

/// `img` where `known` is 0 filled in from where it is 1 (`pull_push4`): the colours around.
fn pull_push(img: &RgbImage, known: &[f32]) -> RgbImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let p = img.as_raw();
    let d = pull_push4(w, h, (0..w * h).map(|i| {
        let k = known[i];
        [p[i * 3] as f32 * k, p[i * 3 + 1] as f32 * k, p[i * 3 + 2] as f32 * k, k]
    }).collect());
    RgbImage::from_fn(w as u32, h as u32, |x, y| {
        let v = d[y as usize * w + x as usize];
        let n = v[3].max(1e-6);
        image::Rgb([0, 1, 2].map(|c| (v[c] / n + 0.5).clamp(0.0, 255.0) as u8))
    })
}

/// The plate for `moves` on `img` (`person`: the person mask at its size). None when nothing
/// moves sideways or no tile could be filled, or with `quick` when a tile it needs is not made
/// yet (the caller then moves the picture as a whole, and asks again without `quick`).
pub fn plate(img: &RgbImage, person: &Plane, moves: &Reshape, ai: &dyn Inpainter, tiles: &mut PlateTiles, quick: bool) -> Option<Plate> {
    let (w, h) = img.dimensions();
    if person.w != w as usize || person.h != h as usize || w < 8 || h < 8 {
        return None;
    }
    let b = moves.bounds()?;
    let reach = moves.reach();
    // The part that moves, and as far around as anything is fetched from.
    let pad = reach.ceil() + 2.0;
    let cut = |v: f32, n: u32| (v.max(0.0) as u32).min(n);
    // Its anchors too (each reshaped face and body is checked against the mask).
    let b = moves.anchors.iter().fold([b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad], |b, a| [b[0].min(a.0 - 2.0), b[1].min(a.1 - 2.0), b[2].max(a.0 + 2.0), b[3].max(a.1 + 2.0)]);
    let (x0, y0) = (cut(b[0].floor(), w), cut(b[1].floor(), h));
    let (x1, y1) = (cut(b[2].ceil() + 1.0, w), cut(b[3].ceil() + 1.0, h));
    if x1 <= x0 + 1 || y1 <= y0 + 1 {
        return None;
    }
    // The plate's own size.
    let k = (PLATE_LONG as f32 / w.max(h) as f32).min(1.0);
    let (sw, sh) = if k < 1.0 { (((w as f32 * k).round() as u32).max(8), ((h as f32 * k).round() as u32).max(8)) } else { (w, h) };
    let (kx, ky) = (sw as f32 / w as f32, sh as f32 / h as f32);
    let small;
    let small_p;
    let (si, sp): (&RgbImage, &Plane) = if (sw, sh) != (w, h) {
        small = crate::metrics::resize(img, sw, sh);
        small_p = person.resize(sw as usize, sh as usize);
        (&small, &small_p)
    } else {
        (img, person)
    };
    if tiles.size != (sw, sh) {
        *tiles = PlateTiles { size: (sw, sh), ..Default::default() };
    }
    // How wide a band the moves can uncover: the farthest anything moves, with some room, and
    // never under BAND_MIN (a slider moved a little further needs no new tiles).
    let need_w = (moves.max_shift() * kx.max(ky) * 1.2 + 3.0).max(BAND_MIN as f32);
    let min_bw = BANDS.iter().copied().find(|v| *v as f32 >= need_w).unwrap_or(BANDS[BANDS.len() - 1]);
    if tiles.known.is_none() {
        let open: Vec<f32> = sp.d.iter().map(|v| if *v <= HOLE_FROM { 1.0 } else { 0.0 }).collect();
        tiles.known = Some(pull_push(si, &open));
    }
    // The part that moves at the plate's size.
    let (sx0, sy0) = ((x0 as f32 * kx).floor() as u32, (y0 as f32 * ky).floor() as u32);
    let (sx1, sy1) = (((x1 as f32 * kx).ceil() as u32).min(sw), ((y1 as f32 * ky).ceil() as u32).min(sh));
    if sx1 <= sx0 || sy1 <= sy0 {
        return None;
    }
    let side = INPAINT_SIDE.min(sw).min(sh);
    // The tiles a band needs: over the part that moves, with some of the band in them.
    let needed = |hole: &Plane, bw: u32| {
        let mut need = vec![];
        for &ty in &origins(sh, side) {
            for &tx in &origins(sw, side) {
                let (ax, ay) = (tx.max(sx0), ty.max(sy0));
                let (bx, by) = ((tx + side).min(sx1), (ty + side).min(sy1));
                if ax < bx && ay < by && (ay..by).any(|y| (ax..bx).any(|x| hole.d[y as usize * sw as usize + x as usize] > 0.0)) {
                    need.push((tx, ty, bw));
                }
            }
        }
        need
    };
    // A wider band whose tiles are all made covers as well (a slider moved back).
    let reuse = {
        let mut have: Vec<&(u32, Plane)> = tiles.bands.iter().filter(|(v, _)| *v > min_bw).collect();
        have.sort_by_key(|(v, _)| *v);
        have.into_iter().find(|(v, b)| {
            let n = needed(b, *v);
            !n.is_empty() && n.iter().all(|t| tiles.tiles.iter().any(|(k, _)| k == t))
        }).map(|(v, _)| *v)
    };
    let bw = reuse.unwrap_or(min_bw);
    if !tiles.bands.iter().any(|(v, _)| *v == bw) {
        // The person within `bw` of the background, then grown past their soft edge.
        let open = Plane { w: sp.w, h: sp.h, d: sp.d.iter().map(|v| if *v <= HOLE_FROM { 1.0 } else { 0.0 }).collect() };
        let near = box_blur(&open, bw as usize);
        let band = Plane { w: sp.w, h: sp.h, d: sp.d.iter().zip(&near.d).map(|(m, n)| if *m > HOLE_FROM && *n > 1e-4 { 1.0 } else { 0.0 }).collect() };
        let grown = box_blur(&band, HOLE_GROW);
        tiles.bands.push((bw, Plane { w: grown.w, h: grown.h, d: grown.d.iter().map(|v| if *v > 1e-4 { 1.0 } else { 0.0 }).collect() }));
    }
    let known = tiles.known.as_ref().unwrap();
    let hole = &tiles.bands.iter().find(|(v, _)| *v == bw).unwrap().1;
    // What the inpainter is shown: the background as shot, the person painted over (smooth).
    let shown = |x: u32, y: u32| {
        let i = y as usize * sw as usize + x as usize;
        if sp.d[i] > HOLE_FROM { *known.get_pixel(x, y) } else { *si.get_pixel(x, y) }
    };
    let in_hole = |x: u32, y: u32| hole.d[y as usize * sw as usize + x as usize] > 0.0;
    let need = needed(hole, bw);
    if need.is_empty() {
        return None;
    }
    let missing: Vec<(u32, u32, u32)> = need.iter().copied().filter(|t| !tiles.tiles.iter().any(|(k, _)| k == t)).collect();
    if quick && !missing.is_empty() {
        return None;
    }
    let t0 = std::time::Instant::now();
    let made: Vec<((u32, u32, u32), Option<RgbImage>)> = missing
        .par_iter()
        .map(|&(tx, ty, bw)| {
            let crop = RgbImage::from_fn(side, side, |x, y| shown(tx + x, ty + y));
            let hm = GrayImage::from_fn(side, side, |x, y| image::Luma([if in_hole(tx + x, ty + y) { 255 } else { 0 }]));
            let fill = if side == INPAINT_SIDE {
                ai.fill(&crop, &hm)
            } else {
                let c = crate::metrics::resize(&crop, INPAINT_SIDE, INPAINT_SIDE);
                let m = image::imageops::resize(&hm, INPAINT_SIDE, INPAINT_SIDE, image::imageops::FilterType::Nearest);
                ai.fill(&c, &m).map(|f| crate::metrics::resize(&f, side, side))
            };
            ((tx, ty, bw), fill)
        })
        .collect();
    if std::env::var("RT_DEBUG").is_ok() {
        eprintln!("plate: band {bw} px at {sw}x{sh}, {} tiles needed, {} made in {} ms", need.len(), made.len(), t0.elapsed().as_millis());
    }
    for (t, f) in made {
        if let Some(f) = f {
            tiles.tiles.push((t, f));
        }
    }
    let over = tiles.tiles.len().saturating_sub(KEEP_TILES);
    if over > 0 {
        // The oldest go, never one this plate needs.
        let mut gone = 0;
        tiles.tiles.retain(|(t, _)| {
            let drop = gone < over && !need.contains(t);
            gone += drop as usize;
            !drop
        });
    }
    // The tiles blended where they overlap (each fading out over FEATHER from its inner edges).
    let (qw, qh) = (sx1 - sx0, sy1 - sy0);
    let mut acc = vec![[0f32; 3]; (qw * qh) as usize];
    let mut wsum = vec![0f32; (qw * qh) as usize];
    let mut any = false;
    for (t, fill) in tiles.tiles.iter().filter(|(t, _)| need.contains(t)) {
        any = true;
        let (tx, ty, _) = *t;
        for y in ty.max(sy0)..(ty + side).min(sy1) {
            for x in tx.max(sx0)..(tx + side).min(sx1) {
                let edge = |d: u32, at_border: bool| if at_border { FEATHER } else { d as f32 + 0.5 };
                let d = edge(x - tx, tx == 0).min(edge(tx + side - 1 - x, tx + side == sw)).min(edge(y - ty, ty == 0)).min(edge(ty + side - 1 - y, ty + side == sh));
                let wt = (d / FEATHER).clamp(0.02, 1.0);
                let i = ((y - sy0) * qw + (x - sx0)) as usize;
                let p = fill.get_pixel(x - tx, y - ty);
                for c in 0..3 {
                    acc[i][c] += wt * p[c] as f32;
                }
                wsum[i] += wt;
            }
        }
    }
    if !any {
        return None;
    }
    let fill_s = RgbImage::from_fn(qw, qh, |x, y| {
        let i = (y * qw + x) as usize;
        if wsum[i] > 0.0 && in_hole(sx0 + x, sy0 + y) {
            image::Rgb(acc[i].map(|v| (v / wsum[i] + 0.5).clamp(0.0, 255.0) as u8))
        } else {
            *si.get_pixel(sx0 + x, sy0 + y)
        }
    });
    let hole_s = GrayImage::from_fn(qw, qh, |x, y| {
        let i = (y * qw + x) as usize;
        image::Luma([if wsum[i] > 0.0 && in_hole(sx0 + x, sy0 + y) { 255 } else { 0 }])
    });
    // At the photo's size (blown up when the plate was made smaller).
    let (rw, rh) = (x1 - x0, y1 - y0);
    let mask = GrayImage::from_fn(rw, rh, |x, y| image::Luma([to_u8(person.d[(y0 + y) as usize * person.w + (x0 + x) as usize])]));
    let (fill, hole) = if (sw, sh) == (w, h) {
        let fill = image::imageops::crop_imm(&fill_s, x0 - sx0, y0 - sy0, rw, rh).to_image();
        let hole = image::imageops::crop_imm(&hole_s, x0 - sx0, y0 - sy0, rw, rh).to_image();
        (fill, hole)
    } else {
        let at_x = |x: u32| ((x0 + x) as f32 + 0.5) * kx - 0.5 - sx0 as f32;
        let at_y = |y: u32| ((y0 + y) as f32 + 0.5) * ky - 0.5 - sy0 as f32;
        let mut fill = RgbImage::new(rw, rh);
        let mut hole = GrayImage::new(rw, rh);
        let stride = rw as usize * 3;
        fill.as_mut().par_chunks_mut(stride).zip(hole.as_mut().par_chunks_mut(rw as usize)).enumerate().for_each(|(y, (row, hrow))| {
            let y = y as u32;
            for x in 0..rw {
                let hv = sample_gray(&hole_s, at_x(x), at_y(y));
                hrow[x as usize] = (hv + 0.5) as u8;
                let v = if hv > 0.0 { sample_f(&fill_s, at_x(x), at_y(y)) } else { img.get_pixel(x0 + x, y0 + y).0.map(|c| c as f32) };
                for c in 0..3 {
                    row[x as usize * 3 + c] = (v[c] + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        });
        (fill, hole)
    };
    // Made up only where the person is (their soft edge too): just past it the photo shows the
    // background itself, which stays exactly as shot.
    let mut hole = hole;
    for (hv, mv) in hole.pixels_mut().zip(mask.pixels()) {
        hv[0] = hv[0].min((smoothstep(0.0, 0.05, mv[0] as f32 / 255.0) * 255.0 + 0.5) as u8);
    }
    let mut fill = fill;
    if k < 0.75 {
        add_grain(&mut fill, &hole, img, &mask, x0, y0);
    }
    Some(Plate { x0, y0, mask, fill, hole })
}

/// The photo's grain over the made-up part of `fill` (blown up from the plate's size, smooth
/// where the background around has grain), as strong as in the background in the plate: the
/// median difference of its pixels from the mean of their 3 × 3, each colour.
fn add_grain(fill: &mut RgbImage, hole: &GrayImage, img: &RgbImage, mask: &GrayImage, x0: u32, y0: u32) {
    let (w, h) = fill.dimensions();
    if w < 3 || h < 3 {
        return;
    }
    let mut diffs: [Vec<u16>; 3] = Default::default();
    for y in (1..h - 1).step_by(2) {
        for x in (1..w - 1).step_by(2) {
            if mask.get_pixel(x, y)[0] > 2 {
                continue;
            }
            for c in 0..3 {
                let mut sum = 0u32;
                for dy in 0..3 {
                    for dx in 0..3 {
                        sum += img.get_pixel(x0 + x + dx - 1, y0 + y + dy - 1)[c] as u32;
                    }
                }
                let v = img.get_pixel(x0 + x, y0 + y)[c] as i32 * 9;
                diffs[c].push(((v - sum as i32).unsigned_abs() * 16 / 9) as u16);
            }
        }
    }
    if diffs[0].len() < 100 {
        return;
    }
    // Median absolute difference → the spread of the grain (× 1.48 for a normal spread, and the
    // 3 × 3 mean takes about a ninth of it away).
    let sigma = diffs.map(|mut d| {
        let mid = d.len() / 2;
        let m = *d.select_nth_unstable(mid).1 as f32 / 16.0;
        m * 1.48 * 1.06
    });
    if sigma.iter().all(|s| *s < 0.3) {
        return;
    }
    // A fixed pattern (the same plate always gets the same grain), mostly shared by the three
    // colours as camera grain is after demosaicing.
    let noise = |x: u32, y: u32, c: u32| {
        let mut v = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (c as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
        v ^= v >> 29;
        v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        v ^= v >> 32;
        // Sum of two uniforms: −1..1, near-normal, spread ≈ 0.41 → scaled to 1.
        let a = (v & 0xFFFF) as f32 / 65535.0;
        let b = ((v >> 16) & 0xFFFF) as f32 / 65535.0;
        (a + b - 1.0) * 2.45
    };
    let stride = w as usize * 3;
    fill.as_mut().par_chunks_mut(stride).enumerate().for_each(|(y, row)| {
        let y = y as u32;
        for x in 0..w {
            let k = hole.get_pixel(x, y)[0] as f32 / 255.0;
            if k <= 0.0 {
                continue;
            }
            let shared = noise(x0 + x, y0 + y, 3);
            for c in 0..3 {
                let n = 0.8 * shared + 0.6 * noise(x0 + x, y0 + y, c as u32);
                let i = x as usize * 3 + c;
                row[i] = (row[i] as f32 + k * sigma[c] * n).round().clamp(0.0, 255.0) as u8;
            }
        }
    });
}

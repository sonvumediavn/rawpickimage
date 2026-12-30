//! Khử lóa kính (Phase 5, step 5): the light a pair of glasses reflects, taken off the face seen
//! through the lenses. No model of its own: the face parser, run close up on the eyes
//! (`FaceParser::parse_eyes`), shows the frame; the face mesh shows the eyes and brows; the
//! blemish inpainter fills what the glare hides.
//!
//! - The lenses: on rays from each iris, the frame's inner edge (where the close-up parse turns
//!   to "accessory"), or, where the glass itself looks hazy to the parser, a rim's width inside
//!   the frame's outer edge. One closed, smooth outline is drawn through the rays (dynamic
//!   programming), so hair over the rim or a gap in a thin frame is bridged; it always holds the
//!   whole eye. With the frame on fewer than two fifths of the rays there are no glasses: the
//!   face is left as it is.
//! - Bright spots (the flash, a window, a lamp): inside a lens, near white and far brighter than
//!   the skin behind the glass, never on the eye itself or the brows. Filled by the AI as a
//!   blemish is, at the picture's resolution, with the skin's own grain laid back on.
//! - A coloured or whitish sheen (anti-reflection coatings, the sky): whatever the skin behind
//!   the glass shows that this face's skin never has (G/R or B/R above the face's own 97th
//!   percentile, its shine included; 85th at the slider's top) is explained first by neutral
//!   light (raising G and B alike), then by a tint in G or B alone, and that light is taken off,
//!   smoothly, so the skin's grain stays. Skin within the face's own colours is left alone: a
//!   clean pair of glasses does not change. The sheen is read on the cheek and temple behind the
//!   glass, never on the eyes, their lids or the brows (eyeshadow, liner and dark circles are
//!   colours the cheek lacks too, and are no sheen), and carried over them from there.
//! - Over the eye opening nothing is filled (a guess there shows); the sheen taken off there is
//!   the one found on the skin around it.

use super::*;

/// Rays round each iris.
const RAYS: usize = 96;
/// The radii tried along each ray: from `R0` eye distances, `R_N` steps of `R_STEP`.
const R0: f32 = 0.08;
const R_STEP: f32 = 0.01;
const R_N: usize = 88;
/// The close-up parse's class for accessories (glasses frames, hats, jewellery).
const P_OTHER: usize = 5;

/// The outline of the lens round the eye at `c` (eye distance `ed`; `ux` along the eyes from the
/// subject's right eye to the left one, `uy` up the face), from the close-up parse `p`. `out` is
/// −1 for the subject's right eye, +1 for the left one (the side the temple is on, along `ux`);
/// `bridge` is the top of the nose, which a lens never reaches; `eye` the eye's outline, which a
/// lens always holds. None when no frame goes round the eye.
#[allow(clippy::too_many_arguments)]
fn outline(p: &Parse, c: (f32, f32), ed: f32, ux: (f32, f32), uy: (f32, f32), out: f32, bridge: (f32, f32), eye: &[(f32, f32)]) -> Option<Vec<(f32, f32)>> {
    let nose = (-out * ux.0, -out * ux.1);
    let dirs: Vec<(f32, f32)> = (0..RAYS)
        .map(|a| {
            let t = std::f32::consts::TAU * a as f32 / RAYS as f32;
            let (co, si) = (t.cos(), t.sin());
            (co * ux.0 - si * uy.0, co * ux.1 - si * uy.1)
        })
        .collect();
    let radius = |j: usize| (R0 + R_STEP * j as f32) * ed;
    // A lens holds the whole eye: on each ray, at least a little past the eye's outline (each
    // outline point counts for the rays near its own, the points being far fewer than the rays).
    let mut min_r = vec![0f32; RAYS];
    for q in eye {
        let v = (q.0 - c.0, q.1 - c.1);
        let t = (-(v.0 * uy.0 + v.1 * uy.1)).atan2(v.0 * ux.0 + v.1 * ux.1);
        let a = ((t / std::f32::consts::TAU * RAYS as f32).round() as i64).rem_euclid(RAYS as i64);
        let r = (v.0 * v.0 + v.1 * v.1).sqrt() + 0.03 * ed;
        for da in -3i64..=3 {
            let k = (a + da).rem_euclid(RAYS as i64) as usize;
            min_r[k] = min_r[k].max(r);
        }
    }
    // How surely each point is frame, and where a lens may reach: inside the close-up square,
    // short of the nose line, within a lens-sized ellipse (a little outward and down).
    let mut pf = vec![0f32; RAYS * R_N];
    let mut ok = vec![false; RAYS * R_N];
    for (a, d) in dirs.iter().enumerate() {
        for j in 0..R_N {
            let r = radius(j);
            let pt = (c.0 + d.0 * r, c.1 + d.1 * r);
            let Some(cl) = p.at(pt) else { continue };
            pf[a * R_N + j] = cl[P_OTHER];
            let past_nose = (pt.0 - bridge.0) * nose.0 + (pt.1 - bridge.1) * nose.1 >= -0.02 * ed;
            let (u, v) = (((pt.0 - c.0) * ux.0 + (pt.1 - c.1) * ux.1) / ed, ((pt.0 - c.0) * uy.0 + (pt.1 - c.1) * uy.1) / ed);
            let e = ((u - 0.08 * out) / 0.85).powi(2) + ((v + 0.1) / 0.72).powi(2);
            ok[a * R_N + j] = !past_nose && e < 1.0 && r >= min_r[a];
        }
    }
    let at = |a: usize, j: i64| pf[a * R_N + j.clamp(0, R_N as i64 - 1) as usize];
    // The rim's width (in steps): runs of frame with a clean inside edge, on the clear rays.
    let mut widths = vec![];
    for a in 0..RAYS {
        let mut j = 0;
        while j < R_N {
            if at(a, j as i64) >= 0.5 && (j == 0 || at(a, j as i64 - 1) < 0.5) {
                let mut j2 = j;
                while j2 < R_N && at(a, j2 as i64) >= 0.5 {
                    j2 += 1;
                }
                if j2 < R_N && (2..=12).contains(&(j2 - j)) {
                    widths.push(j2 - j);
                }
                j = j2;
            }
            j += 1;
        }
    }
    let tw = if widths.is_empty() {
        4
    } else {
        let mid = widths.len() / 2;
        *widths.select_nth_unstable(mid).1
    } as i64;
    // Evidence that the lens ends at step j: the frame begins just past it (inner edge), or it
    // ends a rim's width further out (outer edge, where the glass looks hazy to the parser).
    let ev = |a: usize, j: i64| {
        let inner = at(a, j + 1) * (1.0 - at(a, j - 1).max(at(a, j - 2)));
        let o = j + tw;
        let outer = at(a, o - 1 - tw) * at(a, o - 1) * (1.0 - at(a, o + 1).max(at(a, o + 2)));
        inner.max(0.8 * outer)
    };
    let mut s = vec![0f32; RAYS * R_N];
    for a in 0..RAYS {
        for j in 0..R_N {
            s[a * R_N + j] = ev(a, j as i64);
        }
    }
    // The closed path of least cost (1 − evidence), at most two steps in or out from one ray to
    // the next, a little cost per step: twice round, the second turn read back.
    const STEP_COST: f32 = 0.04;
    let mut cost = vec![0f32; R_N];
    let mut back = vec![0u8; 2 * RAYS * R_N];
    for t in 0..2 * RAYS {
        let a = t % RAYS;
        let mut next = vec![f32::INFINITY; R_N];
        for j in 0..R_N {
            let mut best = (f32::INFINITY, 2u8);
            for dj in -2i64..=2 {
                let from = j as i64 - dj;
                if from < 0 || from >= R_N as i64 {
                    continue;
                }
                let v = cost[from as usize] + STEP_COST * dj.unsigned_abs() as f32;
                if v < best.0 {
                    best = (v, (dj + 2) as u8);
                }
            }
            let here = if ok[a * R_N + j] { 1.0 - s[a * R_N + j] } else { 1e3 };
            next[j] = best.0 + here;
            back[t * R_N + j] = best.1;
        }
        cost = next;
    }
    let mut j = (0..R_N).min_by(|x, y| cost[*x].total_cmp(&cost[*y]))?;
    let mut path = vec![0usize; 2 * RAYS];
    for t in (0..2 * RAYS).rev() {
        path[t] = j;
        let dj = back[t * R_N + j] as i64 - 2;
        j = (j as i64 - dj).clamp(0, R_N as i64 - 1) as usize;
    }
    let path = &path[RAYS..];
    // Glasses: the frame seen along two fifths of the outline at least (hair over a lens hides
    // up to half its rim; a face without glasses shows none at all), and a lens bigger than an
    // eye.
    let seen = (0..RAYS).filter(|&a| s[a * R_N + path[a]] > 0.3).count();
    let mut r: Vec<f32> = path.iter().map(|&j| radius(j)).collect();
    let mid = r.len() / 2;
    let median = *r.select_nth_unstable_by(mid, |x, y| x.total_cmp(y)).1;
    let fits = path.iter().enumerate().all(|(a, &j)| ok[a * R_N + j]);
    if seen * 5 < RAYS * 2 || median < 0.18 * ed || !fits {
        if std::env::var("RT_DEBUG").is_ok() {
            eprintln!("glare: no lens round {c:?}: frame on {seen} of {RAYS} rays, median radius {:.2} ed, path fits {fits}", median / ed);
        }
        return None;
    }
    Some(dirs.iter().zip(path).map(|(d, &j)| (c.0 + d.0 * radius(j), c.1 + d.1 * radius(j))).collect())
}

/// Both lenses of the glasses on `g` (subject's right eye first): None where no frame goes round
/// that eye, or the lens does not hold the eye.
fn lenses(g: &FaceGeo, m: &MeshGeo, p: &Parse) -> [Option<Poly>; 2] {
    let (r, l) = (m.iris[0].0, m.iris[1].0);
    let ed = ((l.0 - r.0).powi(2) + (l.1 - r.1).powi(2)).sqrt();
    if ed < 8.0 {
        return [None, None];
    }
    let ux = ((l.0 - r.0) / ed, (l.1 - r.1) / ed);
    let mut uy = (ux.1, -ux.0);
    if uy.0 * g.uy.0 + uy.1 * g.uy.1 < 0.0 {
        uy = (-uy.0, -uy.1);
    }
    let one = |e: usize| {
        let pts = outline(p, m.iris[e].0, ed, ux, uy, if e == 0 { -1.0 } else { 1.0 }, m.bridge, &m.eyes[e].pts)?;
        let poly = Poly::from_pts(pts);
        // The eye has to be inside its lens (most of its outline).
        let inside = m.eyes[e].pts.iter().filter(|q| poly.sd(**q) < 0.0).count();
        if inside * 5 < m.eyes[e].pts.len() * 4 && std::env::var("RT_DEBUG").is_ok() {
            eprintln!("glare: the lens round eye {e} misses the eye ({inside} of {} points inside)", m.eyes[e].pts.len());
        }
        (inside * 5 >= m.eyes[e].pts.len() * 4).then_some(poly)
    };
    [one(0), one(1)]
}

#[inline]
fn lin_of(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn srgb_of(v: f32) -> f32 {
    let v = v.max(0.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn percentile(v: &mut [f32], q: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((v.len() - 1) as f32 * q).round() as usize;
    *v.select_nth_unstable_by(i, |a, b| a.total_cmp(b)).1
}

/// The smallest value over the (2r+1)² box round each pixel.
fn min_box(p: &Plane, r: usize) -> Plane {
    let (w, h) = (p.w, p.h);
    let mut tmp = Plane::new(w, h, 0.0);
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
            tmp.d[y * w + x] = p.d[y * w + a..=y * w + b].iter().cloned().fold(f32::MAX, f32::min);
        }
    }
    let mut out = Plane::new(w, h, 0.0);
    for y in 0..h {
        let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
        for x in 0..w {
            out.d[y * w + x] = (a..=b).map(|yy| tmp.d[yy * w + x]).fold(f32::MAX, f32::min);
        }
    }
    out
}

/// Takes the glasses' reflections off the face `g` (see the module notes); `k` 0–1 (the
/// slider). `ai` fills the bright spots; without it only the sheen goes. True when it found
/// glasses on the face.
pub(super) fn glare(img: &mut RgbImage, g: &FaceGeo, k: f32, ai: Option<&dyn Inpainter>) -> bool {
    let (Some(m), Some(p)) = (&g.mesh, g.glasses.as_deref()) else {
        if std::env::var("RT_DEBUG").is_ok() {
            eprintln!("glare: no mesh ({}) or close look at the eyes ({})", g.mesh.is_some(), g.glasses.is_some());
        }
        return false;
    };
    let k = k.clamp(0.0, 1.0);
    if k <= 0.0 {
        return false;
    }
    let ls = lenses(g, m, p);
    let polys: Vec<&Poly> = ls.iter().flatten().collect();
    if polys.is_empty() {
        if std::env::var("RT_DEBUG").is_ok() {
            eprintln!("glare: no glasses on the face at {:?}", g.eyes);
        }
        return false;
    }
    if std::env::var("RT_DEBUG").is_ok() {
        let bb = |l: &Option<Poly>| l.as_ref().map(|q| q.bb.map(|v| v as i32));
        eprintln!("glare: lenses {:?} {:?}", bb(&ls[0]), bb(&ls[1]));
    }
    let ed = g.ed;
    // The lenses and the skin round them.
    let mut bb = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for q in &polys {
        bb = [bb[0].min(q.bb[0]), bb[1].min(q.bb[1]), bb[2].max(q.bb[2]), bb[3].max(q.bb[3])];
    }
    let grow = 0.7 * ed;
    let (iw, ih) = (img.width(), img.height());
    let x0 = (bb[0] - grow).max(0.0) as u32;
    let y0 = (bb[1] - grow).max(0.0) as u32;
    let x1 = ((bb[2] + grow).ceil() as u32).min(iw);
    let y1 = ((bb[3] + grow).ceil() as u32).min(ih);
    if x1 <= x0 + 8 || y1 <= y0 + 8 {
        return false;
    }
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let n = w * h;
    // Round each eye, its lids: the upper lid up to the crease and the skin under the eye. Make-up
    // (eyeshadow, liner) and dark circles live there, colours the cheek never has, so the sheen
    // is never read there, only carried in from the skin round it.
    let lids: Vec<((f32, f32), f32)> = m
        .eyes
        .iter()
        .map(|e| {
            let n = e.pts.len().max(1) as f32;
            let ce = (e.pts.iter().map(|q| q.0).sum::<f32>() / n, e.pts.iter().map(|q| q.1).sum::<f32>() / n);
            let hw = e.pts.iter().map(|q| ((q.0 - ce.0) * g.ux.0 + (q.1 - ce.1) * g.ux.1).abs()).fold(0.0, f32::max);
            (ce, hw)
        })
        .collect();
    let in_lid = |pt: (f32, f32)| {
        lids.iter().any(|&(ce, hw)| {
            let (dx, dy) = (pt.0 - ce.0, pt.1 - ce.1);
            let (u, v) = (dx * g.ux.0 + dy * g.ux.1, dx * g.uy.0 + dy * g.uy.1);
            (u / (hw + 0.08 * ed)).powi(2) + ((v - 0.06 * ed) / (0.24 * ed)).powi(2) < 1.0
        })
    };
    // What each pixel is: inside a lens (signed distance, eye distances, negative inside), near
    // the eye, brow or lips, on a lid, and what the close-up parse calls it.
    struct Px {
        lens: f32,
        eye: f32,
        brow: f32,
        lips: bool,
        lid: bool,
        face: f32,
        hair: f32,
        other: f32,
    }
    let info: Vec<Px> = (0..n)
        .into_par_iter()
        .map(|i| {
            let pt = ((x0 as usize + i % w) as f32 + 0.5, (y0 as usize + i / w) as f32 + 0.5);
            let lens = polys.iter().map(|q| q.sd(pt)).fold(f32::MAX, f32::min) / ed;
            let eye = m.eyes[0].sd(pt).min(m.eyes[1].sd(pt)) / ed;
            let brow = m.brows[0].sd(pt).min(m.brows[1].sd(pt)) / ed;
            let lips = m.lips_out.sd(pt) < 0.0;
            let cl = p.at(pt).unwrap_or([0.0; 6]);
            Px { lens, eye, brow, lips, lid: in_lid(pt), face: cl[P_FACE], hair: cl[P_HAIR], other: cl[P_OTHER] }
        })
        .collect();
    // The glass, clear of the rim (the outline can sit a pixel or two into it).
    let lw: Vec<f32> = info.iter().map(|q| smoothstep(0.02, 0.04, -q.lens)).collect();
    let lut: Vec<f32> = (0..256).map(|v| lin_of(v as f32 / 255.0)).collect();
    let read = |img: &RgbImage| -> [Plane; 3] {
        let mut out = [Plane::new(w, h, 0.0), Plane::new(w, h, 0.0), Plane::new(w, h, 0.0)];
        for y in 0..h {
            for x in 0..w {
                let px = img.get_pixel(x0 + x as u32, y0 + y as u32);
                for c in 0..3 {
                    out[c].d[y * w + x] = lut[px[c] as usize];
                }
            }
        }
        out
    };
    let lin = read(img);
    let luma = |c: &[Plane; 3], i: usize| 0.2126 * c[0].d[i] + 0.7152 * c[1].d[i] + 0.0722 * c[2].d[i];
    // This face's skin colours: face skin near the glasses, outside them, away from the eyes,
    // brows, lips and hair, not in shadow. Its highlights count: a shine on the skin behind the
    // glass is as white as the shine beside it, and is left alone.
    let mut refs: Vec<usize> = (0..n)
        .filter(|&i| {
            let q = &info[i];
            q.face > 0.6 && q.lens > 0.05 && q.lens < 0.6 && q.eye > 0.08 && q.brow > 0.05 && !q.lips && q.hair < 0.2 && q.other < 0.2 && lin[0].d[i] > 0.01
        })
        .collect();
    let debug = std::env::var("RT_DEBUG").is_ok();
    if refs.len() < 200 {
        if debug {
            eprintln!("glare: only {} px of skin round the glasses to compare with; left alone", refs.len());
        }
        return true;
    }
    let mut ys: Vec<f32> = refs.iter().map(|&i| luma(&lin, i)).collect();
    let (y_lo, y_hi) = (percentile(&mut ys, 0.1), percentile(&mut ys, 0.995));
    refs.retain(|&i| (y_lo..=y_hi).contains(&luma(&lin, i)));
    let mut gr: Vec<f32> = refs.iter().map(|&i| lin[1].d[i] / lin[0].d[i]).collect();
    let mut br: Vec<f32> = refs.iter().map(|&i| lin[2].d[i] / lin[0].d[i]).collect();
    // How far into the skin's own colours the sheen is followed: the slider's top end goes past
    // the face's rarest shine (its 85th percentile), lower down only past its 97th.
    let q = 0.97 - 0.12 * k;
    let (gh, bh) = (percentile(&mut gr, q), percentile(&mut br, q));
    let skin_y = percentile(&mut ys, 0.5);
    // Sunglasses: dark glass, no skin seen through it. Read on the skin part of the lens (not the
    // eye, brow or hair, which are dark behind clear glass too, more so with make-up), at its
    // brighter end: under clear glass the cheek shows as bright as the skin beside it.
    let mut lens_y: Vec<f32> = (0..n)
        .filter(|&i| lw[i] > 0.5 && info[i].eye > 0.03 && info[i].brow > 0.03 && info[i].hair < 0.5)
        .map(|i| luma(&lin, i))
        .collect();
    let lens_hi = percentile(&mut lens_y, 0.75);
    let dark = lens_y.len() >= 50 && lens_hi < 0.35 * skin_y;
    if debug {
        eprintln!("glare: lens skin Y {lens_hi:.3} vs skin {skin_y:.3}{}", if dark { " (sunglasses)" } else { "" });
    }
    let face_w = 2.4 * ed;
    // Bright spots: near white, far brighter than the skin behind the glass.
    if let Some(ai) = ai {
        let mut ls: Vec<f32> = (0..n)
            .filter(|&i| {
                let q = &info[i];
                lw[i] > 0.5 && q.eye > 0.03 && q.brow > 0.03 && q.face > 0.3 && q.hair < 0.4
            })
            .map(|i| luma(&lin, i))
            .collect();
        let lens_skin = if !dark && ls.len() >= 50 {
            percentile(&mut ls, 0.5)
        } else if !lens_y.is_empty() {
            percentile(&mut lens_y, 0.5)
        } else {
            skin_y
        };
        let keep_off = |q: &Px| q.hair >= 0.5 || (!dark && (q.eye < 0.02 || q.brow < 0.01));
        let bright = Plane {
            w,
            h,
            d: (0..n)
                .map(|i| {
                    let q = &info[i];
                    if lw[i] < 0.3 || keep_off(q) {
                        return 0.0;
                    }
                    let (r, gg, b) = (lin[0].d[i], lin[1].d[i], lin[2].d[i]);
                    // Glare is near white in every channel and whiter than this face's skin
                    // ever is; a skin highlight, however bright, stays skin coloured.
                    let white = r.min(gg).min(b) >= lin_of(0.8) && gg >= (gh + 0.05) * r && b >= (bh + 0.05) * r;
                    if white && luma(&lin, i) >= 1.25 * lens_skin {
                        1.0
                    } else {
                        0.0
                    }
                })
                .collect(),
        };
        // Single bright pixels (noise, a glint on a lash) are no glare: 3×3 majority.
        let core = box_blur(&bright, 1);
        let core = Plane { w, h, d: core.d.iter().map(|v| if *v > 0.4 { 1.0 } else { 0.0 }).collect() };
        let area = core.d.iter().filter(|v| **v > 0.0).count();
        let lens_area = lw.iter().filter(|v| **v > 0.5).count().max(1);
        // A face burnt out all over is no glare: then nothing is filled.
        if area > 0 && area * 5 < lens_area * 2 {
            let grown = box_blur(&core, (0.012 * ed).round().max(2.0) as usize);
            // Clear of the rim (the inpainter would carry the frame's edge into the hole).
            let hole = Plane { w, h, d: (0..n).map(|i| if grown.d[i] > 0.01 && lw[i] >= 0.5 && !keep_off(&info[i]) { 1.0 } else { 0.0 }).collect() };
            let blend = soft_blur(&hole, 1);
            let strength: Vec<f32> = blend.d.iter().map(|b| b * (0.6 + 0.4 * k)).collect();
            // The grain laid back on comes from skin behind the same glass.
            let skin = Plane { w, h, d: (0..n).map(|i| {
                let q = &info[i];
                if lw[i] > 0.5 && hole.d[i] == 0.0 && q.face > 0.3 && q.hair < 0.4 && q.eye > 0.03 { 1.0 } else { 0.0 }
            }).collect() };
            if debug {
                eprintln!("glare: spots {area} px of {lens_area} px of lens, hole {} px", hole.d.iter().filter(|v| **v > 0.0).count());
            }
            fill_ai(img, (x0, y0, w as u32, h as u32), &hole, &blend, &strength, &skin, face_w, ai);
        }
    }
    if dark {
        return true;
    }
    // The sheen: the skin behind the glass, low-passed (eyes, lids and brows left out, carried
    // over them from the skin around), against this face's own skin colours.
    let lin = read(img);
    let wl = Plane {
        w,
        h,
        d: (0..n)
            .map(|i| {
                let q = &info[i];
                if q.eye <= 0.03 || q.brow <= 0.03 || q.lid {
                    0.0
                } else {
                    lw[i] * smoothstep(0.3, 0.6, q.face) * (1.0 - q.hair)
                }
            })
            .collect(),
    };
    // Three reaches: close by, a little further, and across the whole lens (an eye with its
    // lids is a third of a lens wide). Where none of them finds skin, nothing is known about
    // the sheen and nothing is taken off: a pixel's own colour (an eye white) is never read as
    // the glass's.
    let r_i = (0.025 * ed / 0.8).round().max(1.0) as usize;
    let r_w = (0.3 * ed / 0.8).round().max(1.0) as usize;
    let reach = [r_i, 3 * r_i, r_w];
    let weights: Vec<Plane> = reach.iter().map(|&r| soft_blur(&wl, r)).collect();
    let known: Vec<bool> = (0..n).map(|i| weights[2].d[i] > 1e-3).collect();
    let low: Vec<Plane> = (0..3)
        .map(|c| {
            let pw = lin[c].map2(&wl, |a, b| a * b);
            let sums: Vec<Plane> = reach.iter().map(|&r| soft_blur(&pw, r)).collect();
            Plane {
                w,
                h,
                d: (0..n)
                    .map(|i| {
                        // From the widest reach in: each closer one takes over where it has
                        // enough skin under it.
                        let mut v = 0.0;
                        for lv in (0..3).rev() {
                            let wt = weights[lv].d[i];
                            if wt > 1e-4 {
                                let f = if lv == 2 { 1.0 } else { (wt / 0.3).clamp(0.0, 1.0) };
                                v = f * sums[lv].d[i] / wt + (1.0 - f) * v;
                            }
                        }
                        v
                    })
                    .collect(),
            }
        })
        .collect();
    let r_cap = (0.015 * ed).round().max(1.0) as usize;
    let caps: Vec<Plane> = (0..3).map(|c| min_box(&lin[c], r_cap)).collect();
    let mut changed = 0usize;
    for i in 0..n {
        let t = lw[i] * (1.0 - info[i].hair) * k;
        if t <= 0.0 || !known[i] {
            continue;
        }
        let (r, gg, b) = (low[0].d[i], low[1].d[i], low[2].d[i]);
        let wn = ((gg - gh * r) / (1.0 - gh).max(0.05)).min((b - bh * r) / (1.0 - bh).max(0.05)).clamp(0.0, 0.8 * r.min(gg).min(b).max(0.0));
        let tg = ((gg - wn) - gh * (r - wn)).max(0.0);
        let tb = ((b - wn) - bh * (r - wn)).max(0.0);
        let l = [wn, wn + tg, wn + tb];
        if l.iter().all(|v| *v <= 0.0) {
            continue;
        }
        let (x, y) = (x0 + (i % w) as u32, y0 + (i / w) as u32);
        let mut px = *img.get_pixel(x, y);
        for c in 0..3 {
            // Never more than most of the darkest value close by: an iris or a lash line keeps
            // its depth even where the sheen was overestimated.
            let take = (l[c] * t).min(0.8 * caps[c].d[i]).max(0.0);
            px[c] = to_u8(srgb_of(lin[c].d[i] - take));
        }
        img.put_pixel(x, y, px);
        changed += 1;
    }
    if debug {
        eprintln!("glare: skin G/R ≤ {gh:.3}, B/R ≤ {bh:.3}; sheen taken off {changed} px");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A close-up parse with a frame (class 5) drawn as a ring round `c`: half-axes `a` × `b`
    /// picture pixels, `t` thick; face skin everywhere else.
    fn ring_parse(c: (f32, f32), a: f32, b: f32, t: f32, gap: Option<(f32, f32)>) -> Parse {
        let (x0, y0, k) = (c.0 - 128.0, c.1 - 128.0, 1.0);
        let p: Vec<[f32; 6]> = (0..P_SIDE * P_SIDE)
            .map(|i| {
                let (x, y) = ((i % P_SIDE) as f32 + 0.5 + x0, (i / P_SIDE) as f32 + 0.5 + y0);
                let (dx, dy) = (x - c.0, y - c.1);
                let e = ((dx / a).powi(2) + (dy / b).powi(2)).sqrt();
                let on = e >= 1.0 && e <= 1.0 + t / a.min(b);
                let ang = dy.atan2(dx);
                let hole = gap.is_some_and(|(g0, g1)| ang > g0 && ang < g1);
                let mut o = [0f32; 6];
                if on && !hole {
                    o[P_OTHER] = 0.95;
                    o[P_FACE] = 0.05;
                } else {
                    o[P_FACE] = 1.0;
                }
                o
            })
            .collect();
        Parse::new(x0, y0, k, p).unwrap()
    }

    #[test]
    fn a_frame_round_the_eye_gives_its_lens_and_none_gives_nothing() {
        // The subject's left eye at (128, 128), eye distance 100 px, upright face; the frame an
        // ellipse 42 × 32 px round a point a little outward and down, 4 px thick.
        let (c, ed) = ((128.0, 128.0), 100.0);
        let (ux, uy) = ((1.0, 0.0), (0.0, -1.0));
        let bridge = (78.0, 125.0);
        let lc = (133.0, 134.0);
        let p = ring_parse(lc, 42.0, 32.0, 4.0, None);
        let pts = outline(&p, c, ed, ux, uy, 1.0, bridge, &[]).expect("a lens");
        // Every point of the outline on the frame's inner edge, within a couple of pixels.
        for q in &pts {
            let e = (((q.0 - lc.0) / 42.0).powi(2) + ((q.1 - lc.1) / 32.0).powi(2)).sqrt();
            let off = (e - 1.0) * 37.0;
            assert!(off.abs() < 2.5, "{q:?} is {off:.1} px off the rim");
        }
        // Hair over a quarter of the rim: bridged, the outline still goes round.
        let p = ring_parse(lc, 42.0, 32.0, 4.0, Some((-2.4, -1.0)));
        let pts = outline(&p, c, ed, ux, uy, 1.0, bridge, &[]).expect("a lens through the gap");
        let poly = Poly::from_pts(pts);
        assert!(poly.sd(c) < -20.0, "the eye is inside, well clear of the outline");
        // Across the gap the path keeps its distance from the eye, so it may run a little past
        // where the frame would be (the eye sits above a lens's middle), never far.
        assert!(poly.sd((lc.0, lc.1 - 44.0)) > 0.0, "nothing far past where the rim would be");
        // No frame at all: no lens.
        let bare = Parse::new(c.0 - 128.0, c.1 - 128.0, 1.0, vec![[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]; P_SIDE * P_SIDE]).unwrap();
        assert!(outline(&bare, c, ed, ux, uy, 1.0, bridge, &[]).is_none());
    }

    #[test]
    fn a_lens_always_holds_the_whole_eye() {
        // The parse sees an inner ring that cuts across the eye's inner corner (a reflection's
        // edge, say) and the real rim further out on the other rays: the outline goes round the
        // whole eye, never through it.
        let (c, ed) = ((128.0, 128.0), 100.0);
        let (ux, uy) = ((1.0, 0.0), (0.0, -1.0));
        let bridge = (60.0, 125.0);
        let p = ring_parse((140.0, 134.0), 30.0, 30.0, 4.0, None);
        // An eye 44 px wide round the iris, its inner corner (towards the nose, −x) at 106,
        // 34 px from the ring's middle.
        let eye: Vec<(f32, f32)> = (0..16)
            .map(|i| {
                let t = std::f32::consts::TAU * i as f32 / 16.0;
                (c.0 + 22.0 * t.cos(), c.1 + 8.0 * t.sin())
            })
            .collect();
        let without = outline(&p, c, ed, ux, uy, 1.0, bridge, &[]).expect("a lens");
        let poly = Poly::from_pts(without);
        assert!(eye.iter().any(|q| poly.sd(*q) > 0.0), "the test's ring does cut the eye");
        let with = outline(&p, c, ed, ux, uy, 1.0, bridge, &eye).expect("a lens round the eye");
        let poly = Poly::from_pts(with);
        for q in &eye {
            assert!(poly.sd(*q) < -1.0, "{q:?} left outside the lens");
        }
    }

    #[test]
    fn a_lens_never_reaches_past_the_nose() {
        // A frame round both eyes as one wide ring (the parse merged them): the outline of the
        // left eye's lens stays on its side of the nose.
        let (c, ed) = ((128.0, 128.0), 100.0);
        let p = ring_parse((80.0, 128.0), 90.0, 30.0, 4.0, None);
        let bridge = (78.0, 125.0);
        if let Some(pts) = outline(&p, c, ed, (1.0, 0.0), (0.0, -1.0), 1.0, bridge, &[]) {
            assert!(pts.iter().all(|q| q.0 > bridge.0), "{pts:?}");
        }
    }

    #[test]
    fn colour_helpers_round_trip() {
        for v in [0.0, 0.02, 0.2, 0.5, 0.9, 1.0] {
            assert!((srgb_of(lin_of(v)) - v).abs() < 1e-4);
        }
        let p = Plane { w: 4, h: 3, d: vec![5.0, 4.0, 3.0, 2.0, 9.0, 1.0, 7.0, 8.0, 6.0, 6.0, 6.0, 0.5] };
        let m = min_box(&p, 1);
        assert_eq!(m.d[0], 1.0);
        assert_eq!(m.d[3], 2.0);
        assert_eq!(m.d[8], 1.0);
        assert_eq!(m.d[11], 0.5);
    }
}

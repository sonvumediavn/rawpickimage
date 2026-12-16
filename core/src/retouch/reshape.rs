//! Reshaping that keeps the background as shot (Phase 5, step 2).
//!
//! The face and body moves (pushes and squeezes, the same maths and amounts as before) are kept
//! as a recipe instead of applied one after another: they make one backward map, last move
//! undone first, and the picture is sampled once (each squeeze used to resample it again). With
//! the person mask and a background plate (the photo with the person's area filled in by the
//! inpainter, see `plate`), only the person moves:
//!
//! ```text
//! q      = where the picture at p comes from (all moves)
//! out(p) = S(q) + (1 − M(q)) · (B(p) − B(q))
//! ```
//!
//! Where M(q) = 1 that is the person, moved. Where the photo at q is background, S(q) = B(q) and
//! out(p) = B(p): the background exactly as shot however near the arm or jaw, so door frames,
//! tiles and the horizon stay straight, and where a slimmer waist uncovers what was behind it the
//! plate shows it. At soft edges (hair) the edge is taken off the background where it was and
//! laid over the background where it now is.

use super::plate::Plate;
use super::*;

/// One move.
pub(super) enum Handle {
    /// What was at `c` moves by `m`, fading smoothly to nothing at radius `rr` (see `push`).
    Push { c: (f32, f32), m: (f32, f32), rr: f32 },
    /// A squeeze carrying the limbs in its list whole (see `squeeze_off`).
    Squeeze(Squeeze, Vec<Keep>),
}

impl Handle {
    /// Where the picture at `q` comes from, as an offset from `q`.
    fn off(&self, q: (f32, f32)) -> (f32, f32) {
        match self {
            Handle::Push { c, m, rr } => {
                let (dx, dy) = (q.0 - c.0, q.1 - c.1);
                let (d2, r2) = (dx * dx + dy * dy, rr * rr);
                if d2 >= r2 {
                    return (0.0, 0.0);
                }
                let f = (1.0 - d2 / r2).powi(2);
                (-f * m.0, -f * m.1)
            }
            Handle::Squeeze(sq, keep) => squeeze_off(sq, keep, q),
        }
    }

    /// The box it can move: [x0, y0, x1, y1], picture pixels.
    fn bounds(&self) -> [f32; 4] {
        match self {
            Handle::Push { c, rr, .. } => [c.0 - rr, c.1 - rr, c.0 + rr, c.1 + rr],
            Handle::Squeeze(sq, keep) => {
                let mut bx = sq.bounds();
                for kp in keep {
                    // A kept limb moves with the squeeze wherever it is, inside the box or not.
                    let pad = kp.r + kp.band(sq.reach()) + 2.0;
                    bx = [bx[0].min(kp.a.0.min(kp.b.0) - pad), bx[1].min(kp.a.1.min(kp.b.1) - pad), bx[2].max(kp.a.0.max(kp.b.0) + pad), bx[3].max(kp.a.1.max(kp.b.1) + pad)];
                }
                bx
            }
        }
    }

    /// The most it moves anything, in pixels.
    fn reach(&self) -> f32 {
        match self {
            Handle::Push { m, .. } => m.0.hypot(m.1),
            Handle::Squeeze(sq, _) => sq.reach(),
        }
    }
}

/// All the moves of one photo, then the stretches below a line (taller, longer legs).
#[derive(Default)]
pub struct Reshape {
    pub(super) handles: Vec<Handle>,
    /// (top, factor): everything below `top` taller by `factor`, after the moves.
    pub(super) stretch: Vec<(f32, f32)>,
    /// Points that must be on the person for the background to be kept: each reshaped face's
    /// nose, the body's chest and hips. Where the person mask missed one, the whole picture moves,
    /// as it always did (otherwise that face or body would not move at all).
    pub(super) anchors: Vec<(f32, f32)>,
}

impl Reshape {
    pub fn is_empty(&self) -> bool {
        self.handles.is_empty() && self.stretch.is_empty()
    }

    /// Whether anything moves sideways (the stretches aside): only then is there background to keep.
    pub fn moves(&self) -> bool {
        !self.handles.is_empty()
    }

    /// Where anything moves (the stretches aside): [x0, y0, x1, y1], picture pixels.
    pub fn bounds(&self) -> Option<[f32; 4]> {
        self.handles.iter().map(Handle::bounds).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
    }

    /// How far any point can travel, all moves together (at most the sum of each one's reach).
    pub fn reach(&self) -> f32 {
        self.handles.iter().map(Handle::reach).sum()
    }

    /// The farthest anything really moves (the field sampled over where the moves act): the
    /// width of background the person can uncover.
    pub fn max_shift(&self) -> f32 {
        let Some(b) = self.bounds() else { return 0.0 };
        let boxes: Vec<[f32; 4]> = self.handles.iter().map(Handle::bounds).collect();
        let step = ((b[2] - b[0]).max(b[3] - b[1]) / 128.0).max(1.0);
        let (nx, ny) = (((b[2] - b[0]) / step) as usize + 1, ((b[3] - b[1]) / step) as usize + 1);
        (0..ny)
            .into_par_iter()
            .map(|j| {
                let y = b[1] + j as f32 * step;
                (0..nx).map(|i| {
                    let p = (b[0] + i as f32 * step, y);
                    let q = self.source(p, &boxes);
                    (q.0 - p.0).hypot(q.1 - p.1)
                })
                .fold(0f32, f32::max)
            })
            .reduce(|| 0.0, f32::max)
    }

    pub(super) fn push(&mut self, c: (f32, f32), m: (f32, f32), rr: f32) {
        if m.0 * m.0 + m.1 * m.1 >= 1e-4 && rr >= 2.0 {
            self.handles.push(Handle::Push { c, m, rr });
        }
    }

    /// Where the picture at `p` comes from: the last move is undone first. `boxes` are the
    /// handles' bounds (outside its box a handle moves nothing).
    fn source(&self, p: (f32, f32), boxes: &[[f32; 4]]) -> (f32, f32) {
        let mut q = p;
        for (h, b) in self.handles.iter().zip(boxes).rev() {
            if q.0 < b[0] || q.1 < b[1] || q.0 > b[2] || q.1 > b[3] {
                continue;
            }
            let o = h.off(q);
            q = (q.0 + o.0, q.1 + o.1);
        }
        q
    }

    /// Whether the person mask of `plate` covers every reshaped face and body.
    fn anchored(&self, plate: &Plate) -> bool {
        self.anchors.iter().all(|a| plate.person_at(*a).is_some_and(|m| m >= 0.5))
    }

    /// Move the picture, and `alpha` (a cut-out's transparency) with it. With `keep` (a plate
    /// whose person mask covers everyone reshaped) only the person moves and the background
    /// stays as shot; without, the whole picture moves, as before.
    pub fn apply(&self, img: &mut RgbImage, mut alpha: Option<&mut GrayImage>, keep: Option<&Plate>) {
        let keep = keep.filter(|p| self.anchored(p));
        if !self.handles.is_empty() {
            self.warp(img, alpha.as_deref_mut(), keep);
        }
        for &(top, f) in &self.stretch {
            stretch_down(img, top, f);
            if let Some(a) = alpha.as_deref_mut() {
                stretch_gray(a, top, f);
            }
        }
    }

    fn warp(&self, img: &mut RgbImage, alpha: Option<&mut GrayImage>, keep: Option<&Plate>) {
        let (w, h) = (img.width(), img.height());
        let Some(b) = self.bounds() else { return };
        let cut = |v: f32, n: u32| (v.max(0.0) as u32).min(n);
        let (ox0, oy0) = (cut(b[0].floor(), w), cut(b[1].floor(), h));
        let (ox1, oy1) = (cut(b[2].ceil() + 1.0, w), cut(b[3].ceil() + 1.0, h));
        if ox1 <= ox0 || oy1 <= oy0 {
            return;
        }
        // The picture as it was, as far around as anything can be fetched from.
        let pad = self.reach().ceil() + 2.0;
        let (sx0, sy0) = (cut((b[0] - pad).floor(), w), cut((b[1] - pad).floor(), h));
        let (sx1, sy1) = (cut(b[2].ceil() + pad + 1.0, w), cut(b[3].ceil() + pad + 1.0, h));
        let src = image::imageops::crop_imm(img, sx0, sy0, sx1 - sx0, sy1 - sy0).to_image();
        let asrc = alpha.as_ref().map(|a| image::imageops::crop_imm(&**a, sx0, sy0, sx1 - sx0, sy1 - sy0).to_image());
        let boxes: Vec<[f32; 4]> = self.handles.iter().map(Handle::bounds).collect();
        let (fx0, fy0) = (sx0 as f32 + 0.5, sy0 as f32 + 0.5);
        let row_of = |y: u32, row: &mut [u8], mut arow: Option<&mut [u8]>| {
            for x in ox0..ox1 {
                let p = (x as f32 + 0.5, y as f32 + 0.5);
                let q = self.source(p, &boxes);
                if (q.0 - p.0).abs() < 1e-3 && (q.1 - p.1).abs() < 1e-3 {
                    continue;
                }
                let sq = sample_f(&src, q.0 - fx0, q.1 - fy0);
                let v = match keep {
                    None => sq,
                    Some(pl) => {
                        let m = pl.mask_at(q);
                        if m >= 0.999 {
                            sq
                        } else {
                            // B(p) − B(q), with B the photo where it shows the background and the
                            // plate where the person hid it.
                            let sp = src.get_pixel(x - sx0, y - sy0).0.map(|c| c as f32);
                            let (fp, hp) = pl.fill_at(p);
                            let (fq, hq) = pl.fill_at(q);
                            let mut o = [0f32; 3];
                            for c in 0..3 {
                                let bp = sp[c] + hp * (fp[c] - sp[c]);
                                let bq = sq[c] + hq * (fq[c] - sq[c]);
                                o[c] = sq[c] + (1.0 - m) * (bp - bq);
                            }
                            o
                        }
                    }
                };
                let i = x as usize * 3;
                for c in 0..3 {
                    row[i + c] = (v[c] + 0.5).clamp(0.0, 255.0) as u8;
                }
                if let (Some(ar), Some(a)) = (arow.as_deref_mut(), asrc.as_ref()) {
                    ar[x as usize] = (sample_gray(a, q.0 - fx0, q.1 - fy0) + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        };
        let stride = w as usize * 3;
        let rows = oy0 as usize..oy1 as usize;
        let buf: &mut [u8] = img;
        match alpha {
            Some(a) => {
                let abuf: &mut [u8] = a;
                buf.par_chunks_mut(stride).zip(abuf.par_chunks_mut(w as usize)).enumerate().filter(|(y, _)| rows.contains(y)).for_each(|(y, (row, arow))| row_of(y as u32, row, Some(arow)));
            }
            None => buf.par_chunks_mut(stride).enumerate().filter(|(y, _)| rows.contains(y)).for_each(|(y, row)| row_of(y as u32, row, None)),
        }
    }
}

/// Bilinear sample at index coordinates (x, y), edges held, as floats.
pub(super) fn sample_f(img: &RgbImage, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = (img.width(), img.height());
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    let mut o = [0f32; 3];
    for k in 0..3 {
        let top = a[k] as f32 + (b[k] as f32 - a[k] as f32) * tx;
        let bot = c[k] as f32 + (d[k] as f32 - c[k] as f32) * tx;
        o[k] = top + (bot - top) * ty;
    }
    o
}

/// The same for one channel.
pub(super) fn sample_gray(img: &GrayImage, x: f32, y: f32) -> f32 {
    let (w, h) = (img.width(), img.height());
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let v = |x: u32, y: u32| img.get_pixel(x, y)[0] as f32;
    let top = v(x0, y0) + (v(x1, y0) - v(x0, y0)) * tx;
    let bot = v(x0, y1) + (v(x1, y1) - v(x0, y1)) * tx;
    top + (bot - top) * ty
}

/// `stretch_down` for a cut-out's transparency.
fn stretch_gray(img: &mut GrayImage, top: f32, f: f32) {
    if f <= 1.0 {
        return;
    }
    let cur = img.clone();
    let t0 = top.max(0.0) as u32;
    for y in t0..img.height() {
        let sy = top + (y as f32 + 0.5 - top) / f - 0.5;
        for x in 0..img.width() {
            img.put_pixel(x, y, image::Luma([(sample_gray(&cur, x as f32, sy) + 0.5).clamp(0.0, 255.0) as u8]));
        }
    }
}

/// Face shape: thinner jaw, fuller temples, narrower cheekbones and chin, smoother jaw line.
/// Left / right are as seen in the picture.
pub(super) fn face_moves(r: &mut Reshape, g: &FaceGeo, s: &Settings) {
    let before = r.handles.len();
    let mm = g.mouth_mid();
    let a = |v: f32| (v / 100.0).clamp(0.0, 1.0);
    // side −1 is toward eyes[0]; which side of the picture that is depends on the pose.
    let e0_left = g.eyes[0].0 <= g.eyes[1].0;
    let pick = |l: f32, r: f32, side: f32| if (side < 0.0) == e0_left { a(l) } else { a(r) };
    let ed = g.ed;
    for side in [-1.0f32, 1.0] {
        let eye = if side < 0.0 { g.eyes[0] } else { g.eyes[1] };
        let inward = (-g.ux.0 * side, -g.ux.1 * side);
        // A face turned away shows less of one side: push that side less.
        let seen = (((eye.0 - g.nose.0).powi(2) + (eye.1 - g.nose.1).powi(2)).sqrt() / (0.55 * ed)).clamp(0.3, 1.0);
        let mv = |k: f32, push_ed: f32| (inward.0 * push_ed * ed * k * seen, inward.1 * push_ed * ed * k * seen);
        // «Tự nắn dáng» gives a little of the slimming and the smoother jaw line by itself.
        let auto = a(s.body_auto);
        let slim = pick(s.slim_left, s.slim_right, side).max(0.85 * auto);
        if slim > 0.0 {
            r.push(g.at(mm, side * 0.98, -0.05), mv(slim, 0.09), 0.8 * ed);
            r.push(g.at(mm, side * 0.72, -0.62), mv(slim, 0.07), 0.62 * ed);
        }
        let tp = pick(s.temples_left, s.temples_right, side);
        if tp > 0.0 {
            r.push(g.at(eye, side * 0.55, 0.55), mv(tp, -0.045), 0.5 * ed);
        }
        let ck = pick(s.cheek_left, s.cheek_right, side);
        if ck > 0.0 {
            r.push(g.at(eye, side * 0.62, -0.38), mv(ck, 0.05), 0.5 * ed);
        }
        let cn = pick(s.chin_left, s.chin_right, side);
        if cn > 0.0 {
            r.push(g.at(mm, side * 0.32, -0.78), mv(cn, 0.05), 0.45 * ed);
        }
        let fs = a(s.face_smooth).max(0.65 * auto);
        if fs > 0.0 {
            r.push(g.at(mm, side * 0.9, -0.35), mv(fs, 0.05), 0.55 * ed);
            r.push(g.at(mm, side * 0.55, -0.75), mv(fs, 0.05), 0.5 * ed);
        }
    }
    if r.handles.len() > before {
        r.anchors.push(g.nose);
    }
}

/// Body shape from the pose landmarks: neck, arms, waist, legs thinner; taller, longer legs.
/// `w` × `h`: the picture's size.
pub(super) fn body_moves(r: &mut Reshape, sk: &crate::pose::Skeleton, s: &Settings, w: f32, h: f32) {
    use crate::pose::*;
    let p = |i: usize| sk.pts.get(i).copied().filter(|q| q.vis > 0.5 && q.x >= 0.0 && q.y >= 0.0 && q.x < w && q.y < h).map(|q| (q.x, q.y));
    let a = |v: f32| (v / 100.0).clamp(0.0, 1.0);
    let auto = a(s.body_auto);
    let amt = |v: f32, share: f32| (a(v) + auto * share).min(1.0);
    let (Some(ls), Some(rs)) = (p(L_SHOULDER), p(R_SHOULDER)) else { return };
    let sw = ((ls.0 - rs.0).powi(2) + (ls.1 - rs.1).powi(2)).sqrt();
    if sw < 20.0 {
        return;
    }
    let before = r.handles.len();
    let mid = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let sm = mid(ls, rs, 0.5);
    let hips = (p(L_HIP), p(R_HIP));
    let hm = match hips {
        (Some(lh), Some(rh)) => Some(mid(lh, rh, 0.5)),
        _ => None,
    };
    // The arms as the pose has them: shoulder, elbow, wrist (each as far as it is seen).
    let mut arms: Vec<[Option<(f32, f32)>; 3]> = [(L_SHOULDER, L_ELBOW, L_WRIST), (R_SHOULDER, R_ELBOW, R_WRIST)].iter().map(|&(a1, b1, c1)| [p(a1), p(b1), p(c1)]).collect();
    // An arm kept whole: upper arm and forearm, as thick as an arm is for these shoulders.
    let kept = |arms: &Vec<[Option<(f32, f32)>; 3]>| -> Vec<Keep> {
        let mut v = vec![];
        for arm in arms {
            if let (Some(a1), Some(b1)) = (arm[0], arm[1]) {
                v.push(Keep { a: mid(a1, b1, 0.15), b: b1, r: 0.2 * sw });
                if let Some(c1) = arm[2] {
                    v.push(Keep { a: b1, b: c1, r: 0.17 * sw });
                }
            }
        }
        v
    };
    // At 100 an arm or the waist comes out about a fifth thinner at its edge, the neck and
    // legs a little less; «Tự nắn dáng» at 100 gives that everywhere at once, from the legs to
    // the face (the face in `face_moves`). The background beside the body bends smoothly, or,
    // with the background kept, stays as it was.
    let k = amt(s.slim_neck, 0.75);
    if k > 0.0 {
        if let Some(nose) = p(NOSE) {
            if let Some(sq) = Squeeze::new(mid(sm, nose, 0.05), mid(sm, nose, 0.6), 0.36 * sw, 0.42 * k, 0.0) {
                r.handles.push(Handle::Squeeze(sq, vec![]));
            }
        }
    }
    // The waist first, both sides, with the arms carried along whole: a squeeze stretches what
    // lies just beyond the contour it pulls in, and an arm hanging there came out wider (the
    // waist slimmer, the arm «forgotten»).
    let k = amt(s.slim_waist, 1.0);
    if let (true, (Some(lh), Some(rh)), Some(hm)) = (k > 0.0, hips, hm) {
        let hw = ((lh.0 - rh.0).powi(2) + (lh.1 - rh.1).powi(2)).sqrt();
        if let Some(sq) = Squeeze::new(mid(sm, hm, 0.35), mid(sm, hm, 1.05), 0.95 * sw.max(hw), 0.42 * k, 0.0) {
            // The arms are where the squeeze carries them.
            let moved: Vec<_> = arms.iter().map(|arm| arm.map(|q| q.map(|q| {
                let o = sq.off(q);
                (q.0 - o.0, q.1 - o.1)
            }))).collect();
            r.handles.push(Handle::Squeeze(sq, kept(&arms)));
            arms = moved;
        }
    }
    // Then each arm from its outer side (the side away from the body), upper arm and forearm.
    let k = amt(s.slim_arms, 1.0);
    if k > 0.0 {
        for arm in &arms {
            if let (Some(a1), Some(b1)) = (arm[0], arm[1]) {
                let (ua, ub) = (mid(a1, b1, 0.1), b1);
                if let Some(sq) = Squeeze::new(ua, ub, 0.36 * sw, 0.62 * k, Squeeze::away_from(ua, ub, hm.map_or(sm, |h| mid(sm, h, 0.5)))) {
                    r.handles.push(Handle::Squeeze(sq, vec![]));
                }
                if let Some(c1) = arm[2] {
                    let (fa, fb) = (b1, mid(b1, c1, 0.85));
                    if let Some(sq) = Squeeze::new(fa, fb, 0.28 * sw, 0.5 * k, Squeeze::away_from(fa, fb, hm.map_or(sm, |h| mid(sm, h, 0.5)))) {
                        r.handles.push(Handle::Squeeze(sq, vec![]));
                    }
                }
            }
        }
    }
    // The legs from their outer side too (the other leg is not pushed out), the arms and hands
    // beside them kept whole.
    let k = amt(s.slim_legs, 1.0);
    if let (true, Some(hm)) = (k > 0.0, hm) {
        let keep = kept(&arms);
        for (hp, kn, an) in [(L_HIP, L_KNEE, L_ANKLE), (R_HIP, R_KNEE, R_ANKLE)] {
            if let (Some(a1), Some(b1)) = (p(hp), p(kn)) {
                if let Some(sq) = Squeeze::new(a1, b1, 0.4 * sw, 0.5 * k, Squeeze::away_from(a1, b1, hm)) {
                    r.handles.push(Handle::Squeeze(sq, keep.clone()));
                }
                if let Some(c1) = p(an) {
                    if let Some(sq) = Squeeze::new(b1, c1, 0.3 * sw, 0.4 * k, Squeeze::away_from(b1, c1, hm)) {
                        r.handles.push(Handle::Squeeze(sq, keep.clone()));
                    }
                }
            }
        }
    }
    if r.handles.len() > before {
        r.anchors.push(sm);
        r.anchors.extend(hm);
    }
    // Taller and longer legs stretch the picture below a line, so its bottom goes out of the
    // frame. With the feet in the picture, never so far that they leave it; «Tự nắn dáng» only
    // stretches when they are (on a half-length shot it would only make a longer body).
    let feet = [L_ANKLE, R_ANKLE, L_FOOT, R_FOOT].iter().filter_map(|&i| p(i)).map(|q| q.1).reduce(f32::max);
    let feet = feet.map(|y| y + 0.015 * h);
    let share = |v: f32, sh: f32| (a(v) + if feet.is_some() { auto * sh } else { 0.0 }).min(1.0);
    let room = |top: f32, feet: Option<f32>| feet.map_or(f32::MAX, |fy| ((h - 2.0 - top) / (fy - top).max(1.0)).max(1.0));
    let mut feet = feet;
    let mut f1 = 1.0;
    let k = share(s.height, 0.5);
    if k > 0.0 {
        f1 = (1.0 + 0.08 * k).min(room(sm.1, feet));
        r.stretch.push((sm.1, f1));
        feet = feet.map(|y| sm.1 + (y - sm.1) * f1);
    }
    let k = share(s.long_legs, 0.6);
    if let (true, (Some(lh), Some(rh))) = (k > 0.0, hips) {
        // The hips came down with the stretch above.
        let top = sm.1 + ((lh.1 + rh.1) / 2.0 - sm.1) * f1;
        r.stretch.push((top, (1.0 + 0.12 * k).min(room(top, feet))));
    }
}

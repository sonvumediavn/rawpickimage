//! Make-up and the whites of the eyes (Phase 5, step 4), drawn along the 478-point face mesh:
//! no model of their own, nothing to download. A face the mesh did not find is left as it is.
//!
//! - Lipstick: the lips take the swatch's colour as it would look on this face (scaled by the
//!   light on its skin), each pixel keeping its own light and shade, the shine on top. Teeth and
//!   the dark inside of an open mouth are left alone.
//! - Blush and eyeshadow: pigment over skin, multiplied in like a see-through layer that keeps
//!   part of the light it takes away; soft-edged, where the mesh puts the cheeks and lids, never
//!   on the eyes, brows, lips or hair.
//! - Brows: the skin between the hairs filled toward the colour of the hairs around it, where
//!   hairs grow thick enough, so the hairs and the brow's own shape stay (the mesh's outline of
//!   a brow is rough, and painting it shows).
//! - Red veins: in the white of the eye (inside the lids, outside the iris, away from the pink
//!   inner corner), what is redder than the white around it is pulled to that white.

use super::*;

/// The colours the panel starts with (#rrggbb).
pub const MAKEUP_LIPSTICK: &str = "#b4344d";
pub const MAKEUP_BLUSH: &str = "#e6877e";
pub const MAKEUP_EYESHADOW: &str = "#8a5a44";

/// The skin brightness (Y, 0–1) a swatch is meant for: a well-lit face.
const SKIN_Y: f32 = 0.66;
/// The lips' usual brightness, when the skin could not be measured.
const LIP_Y: f32 = 0.5;

/// `s` as "#rrggbb" (lower case), when it is a colour.
pub fn hex_colour(s: &str) -> Option<String> {
    rgb_hex(s).map(|c| format!("#{:02x}{:02x}{:02x}", to_u8(c[0]), to_u8(c[1]), to_u8(c[2])))
}

fn rgb_hex(s: &str) -> Option<[f32; 3]> {
    let h = s.trim();
    let h = h.strip_prefix('#').unwrap_or(h);
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let c = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
    Some([c(0)?, c(2)?, c(4)?])
}

/// A colour setting as 0–1 sRGB; `start` (one of the constants above) when it is not a colour.
fn colour(s: &str, start: &str) -> [f32; 3] {
    rgb_hex(s).or_else(|| rgb_hex(start)).unwrap_or([0.5; 3])
}

#[inline]
fn px(img: &RgbImage, x: u32, y: u32) -> [f32; 3] {
    let p = img.get_pixel(x, y);
    [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]
}

#[inline]
fn put(img: &mut RgbImage, x: u32, y: u32, v: [f32; 3]) {
    img.put_pixel(x, y, image::Rgb([to_u8(v[0]), to_u8(v[1]), to_u8(v[2])]));
}

#[inline]
fn luma(p: [f32; 3]) -> f32 {
    ycc(p[0], p[1], p[2]).0
}

#[inline]
fn centre(pt: (u32, u32)) -> (f32, f32) {
    (pt.0 as f32 + 0.5, pt.1 as f32 + 0.5)
}

#[inline]
fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// The pixels of the box `bb` ([x0, y0, x1, y1]) grown by `m`, clipped to the picture.
fn area(img: &RgbImage, bb: [f32; 4], m: f32) -> Option<(u32, u32, u32, u32)> {
    let x0 = (bb[0] - m).floor().max(0.0) as u32;
    let y0 = (bb[1] - m).floor().max(0.0) as u32;
    let x1 = ((bb[2] + m).ceil().max(0.0) as u32).min(img.width());
    let y1 = ((bb[3] + m).ceil().max(0.0) as u32).min(img.height());
    (x1 > x0 + 1 && y1 > y0 + 1).then_some((x0, y0, x1, y1))
}

/// How much the point is hair (bangs over a lid or a cheek), from the face's parse.
fn hair(g: &FaceGeo, pt: (f32, f32)) -> f32 {
    g.parse.as_ref().and_then(|p| p.at(pt)).map_or(0.0, |c| c[P_HAIR])
}

/// The way out of the face from side `i` (0: the subject's right, as `FaceGeo::eyes`).
fn outward(g: &FaceGeo, i: usize) -> (f32, f32) {
    if i == 0 { (-g.ux.0, -g.ux.1) } else { g.ux }
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// Pigment `c` over `p` at opacity `a`: multiplied in, then `keep` (0–1) of the light it took
/// given back, its colour kept as it is relative to the light.
fn pigment(p: [f32; 3], c: [f32; 3], a: f32, keep: f32) -> [f32; 3] {
    let m = [p[0] * (1.0 - a + a * c[0]), p[1] * (1.0 - a + a * c[1]), p[2] * (1.0 - a + a * c[2])];
    let y0 = luma(p);
    let (ym, cb, cr) = ycc(m[0], m[1], m[2]);
    let y2 = ym + (y0 - ym) * keep;
    let f = if ym > 1e-3 { y2 / ym } else { 1.0 };
    let (r, g, b) = rgb_of(y2, cb * f, cr * f);
    [r, g, b]
}

/// Lipstick, blush, eyeshadow and brows of one face, as `s` asks.
pub(super) fn makeup(img: &mut RgbImage, g: &FaceGeo, s: &Settings) {
    let Some(mg) = &g.mesh else { return };
    let k = |v: f32| (v / 100.0).clamp(0.0, 1.0);
    // The light on the skin, before any colour goes on it.
    let skin_y = skin_tone(img, g).map(|t| t.y_mean);
    if s.brow_fill > 0.0 {
        brows(img, g, mg, k(s.brow_fill));
    }
    if s.eyeshadow > 0.0 {
        eyeshadow(img, g, mg, k(s.eyeshadow), colour(&s.eyeshadow_color, MAKEUP_EYESHADOW));
    }
    if s.blush > 0.0 {
        blush(img, g, mg, k(s.blush), colour(&s.blush_color, MAKEUP_BLUSH));
    }
    if s.lipstick > 0.0 {
        lipstick(img, g, mg, k(s.lipstick), colour(&s.lipstick_color, MAKEUP_LIPSTICK), skin_y);
    }
}

fn lipstick(img: &mut RgbImage, g: &FaceGeo, mg: &MeshGeo, k: f32, col: [f32; 3], skin_y: Option<f32>) {
    let ed = g.ed;
    let (lo, li) = (&mg.lips_out, &mg.lips_in);
    let Some((x0, y0, x1, y1)) = area(img, lo.bb, 0.03 * ed) else { return };
    let fe = (0.012 * ed).max(0.7);
    // The lips' own brightness and redness, away from their edges.
    let (mut ys, mut crs) = (vec![], vec![]);
    for y in y0..y1 {
        for x in x0..x1 {
            let pt = centre((x, y));
            if lo.sd(pt) < -fe && li.sd(pt) > fe {
                let p = px(img, x, y);
                let (yy, _, cr) = ycc(p[0], p[1], p[2]);
                ys.push(yy);
                crs.push(cr);
            }
        }
    }
    if ys.len() < 12 {
        return;
    }
    let ym = median(&mut ys).max(0.04);
    let crm = median(&mut crs).max(0.02);
    // The swatch is how the lips look on a well-lit face; on a face in dim light, darker.
    let light = skin_y.map_or(ym / LIP_Y, |y| y / SKIN_Y).clamp(0.45, 1.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let pt = centre((x, y));
            let place = lo.mask(pt, 0.0, fe) * (1.0 - li.mask(pt, 0.0, fe));
            if place <= 0.0 {
                continue;
            }
            let p = px(img, x, y);
            let (yy, _, cr) = ycc(p[0], p[1], p[2]);
            // The dark inside of an open mouth, and teeth where the inner outline is a little off.
            let dark = smoothstep(0.25 * ym, 0.55 * ym, yy);
            let teeth = li.mask(pt, 0.04 * ed, 0.02 * ed) * smoothstep(ym + 0.05, ym + 0.16, yy) * (1.0 - smoothstep(0.3 * crm, 0.75 * crm, cr));
            let t = 0.9 * k * place * dark * (1.0 - teeth);
            if t <= 0.0 {
                continue;
            }
            // The swatch in this pixel's light (its shade on the lips, a little evened: lipstick
            // covers more evenly than bare lips), and the shine on top.
            let base = (yy / ym).powf(0.8).min(1.12) * light;
            let shine = (yy - ym * 1.2).max(0.0);
            let q = [col[0] * base + shine, col[1] * base + shine, col[2] * base + shine];
            put(img, x, y, [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, p[2] + (q[2] - p[2]) * t]);
        }
    }
}

/// Where the blush of side `i` goes: the middle of the cheek's apple, and the way its long axis
/// runs (out and up, toward the temple).
fn cheek(g: &FaceGeo, mg: &MeshGeo, i: usize) -> ((f32, f32), (f32, f32)) {
    let o = outward(g, i);
    let c = mg.cheeks[i];
    let (dx, dy) = (o.0 * 0.9 + g.uy.0 * 0.42, o.1 * 0.9 + g.uy.1 * 0.42);
    let l = (dx * dx + dy * dy).sqrt();
    (c, (dx / l, dy / l))
}

fn blush(img: &mut RgbImage, g: &FaceGeo, mg: &MeshGeo, k: f32, col: [f32; 3]) {
    let ed = g.ed;
    for i in 0..2 {
        let (c, d) = cheek(g, mg, i);
        let n = (-d.1, d.0);
        let (a, b) = (0.32 * ed, 0.19 * ed);
        let Some((x0, y0, x1, y1)) = area(img, [c.0, c.1, c.0, c.1], 2.0 * a) else { continue };
        for y in y0..y1 {
            for x in x0..x1 {
                let pt = centre((x, y));
                let (vx, vy) = (pt.0 - c.0, pt.1 - c.1);
                let (u, v) = ((vx * d.0 + vy * d.1) / a, (vx * n.0 + vy * n.1) / b);
                let e = u * u + v * v;
                if e >= 4.0 {
                    continue;
                }
                let mut w = (-2.0 * e).exp();
                w *= mg.oval.mask(pt, -0.03 * ed, 0.04 * ed);
                if w <= 0.002 {
                    continue;
                }
                w *= 1.0 - mg.eyes[i].mask(pt, 0.07 * ed, 0.04 * ed);
                w *= 1.0 - mg.lips_out.mask(pt, 0.03 * ed, 0.03 * ed);
                w *= 1.0 - hair(g, pt);
                let op = 0.4 * k * w;
                if op <= 0.002 {
                    continue;
                }
                let p = px(img, x, y);
                put(img, x, y, pigment(p, col, op, 0.5));
            }
        }
    }
}

fn eyeshadow(img: &mut RgbImage, g: &FaceGeo, mg: &MeshGeo, k: f32, col: [f32; 3]) {
    let ed = g.ed;
    let reach = 0.15 * ed;
    for i in 0..2 {
        let (eye, brow) = (&mg.eyes[i], &mg.brows[i]);
        let (ce, _) = mg.iris[i];
        let o = outward(g, i);
        let Some((x0, y0, x1, y1)) = area(img, eye.bb, reach + 0.05 * ed) else { continue };
        for y in y0..y1 {
            for x in x0..x1 {
                let pt = centre((x, y));
                let sd = eye.sd(pt);
                if sd <= -0.01 * ed || sd >= reach {
                    continue;
                }
                let (vx, vy) = (pt.0 - ce.0, pt.1 - ce.1);
                let up = vx * g.uy.0 + vy * g.uy.1;
                let along = vx * o.0 + vy * o.1;
                // The lid above the eye, and past the outer corner a little wing.
                let upper = smoothstep(-0.03 * ed, 0.03 * ed, up + 0.25 * along.max(0.0));
                let mut w = (1.0 - smoothstep(0.015 * ed, reach, sd)) * upper;
                if w <= 0.0 {
                    continue;
                }
                w *= 1.0 - eye.mask(pt, 0.0, 0.006 * ed);
                w *= 1.0 - brow.mask(pt, 0.01 * ed, 0.02 * ed);
                w *= 1.0 - hair(g, pt);
                // Deeper toward the outer corner.
                w *= 0.8 + 0.3 * smoothstep(-0.2 * ed, 0.2 * ed, along);
                let op = 0.7 * k * w.min(1.0);
                if op <= 0.002 {
                    continue;
                }
                let p = px(img, x, y);
                put(img, x, y, pigment(p, col, op, 0.3));
            }
        }
    }
}

fn brows(img: &mut RgbImage, g: &FaceGeo, mg: &MeshGeo, k: f32) {
    let ed = g.ed;
    // The mesh's brow outline is rough: room around it, the hairs themselves say where the brow is.
    let (grow, fe) = (0.03 * ed, (0.02 * ed).max(1.0));
    for b in &mg.brows {
        let Some((x0, y0, x1, y1)) = area(img, b.bb, grow + fe + 2.0) else { continue };
        let (w, h) = (x1 - x0, y1 - y0);
        let ch = planes_of(img, x0, y0, w, h);
        let n = (w * h) as usize;
        let lum: Vec<f32> = (0..n).map(|i| ycc(ch[0].d[i], ch[1].d[i], ch[2].d[i]).0).collect();
        // Inside the outline: the hairs are the darkest fifth, the skin between them lighter.
        let mut v: Vec<f32> = vec![];
        for y in 0..h {
            for x in 0..w {
                if b.sd(centre((x0 + x, y0 + y))) < 0.0 {
                    v.push(lum[(y * w + x) as usize]);
                }
            }
        }
        if v.len() < 12 {
            continue;
        }
        v.sort_by(|a, b| a.total_cmp(b));
        let (y_hair, y_gap) = (v[v.len() / 10], v[v.len() * 7 / 10]);
        // A full brow has nothing to fill.
        if y_gap - y_hair < 0.03 {
            continue;
        }
        // How much each pixel is a hair, and how much hair is around it.
        let hairy = Plane { w: w as usize, h: h as usize, d: lum.iter().map(|&l| smoothstep(y_gap, y_hair, l)).collect() };
        let r = (0.03 * ed).round().max(1.0) as usize;
        let dens = soft_blur(&hairy, r);
        // The hairs' own colour nearby, to fill the gaps with.
        let tint: Vec<Plane> = (0..3).map(|c| soft_blur(&Plane { w: w as usize, h: h as usize, d: ch[c].d.iter().zip(&hairy.d).map(|(v, m)| v * m).collect() }, r)).collect();
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let place = b.mask(centre((x0 + x, y0 + y)), grow, fe);
                if place <= 0.0 || dens.d[i] < 1e-3 {
                    continue;
                }
                // Where hairs grow thick enough around, not on the skin past the brow's end.
                let body = smoothstep(0.15, 0.5, dens.d[i]) * place;
                let p = [ch[0].d[i], ch[1].d[i], ch[2].d[i]];
                let fill = [0, 1, 2].map(|c| tint[c].d[i] / dens.d[i]);
                // The skin between the hairs toward their colour, the hairs a touch darker.
                let t = 0.6 * k * body * (1.0 - hairy.d[i]);
                let dk = 1.0 - 0.15 * k * body * hairy.d[i];
                put(img, x0 + x, y0 + y, [0, 1, 2].map(|c| (p[c] + (fill[c] - p[c]) * t) * dk));
            }
        }
    }
}

/// The weighted mean colour around each pixel (radius `r`), and how much weight was there.
fn around(ch: &[Plane; 3], wt: &Plane, r: usize) -> ([Plane; 3], Plane) {
    let wb = soft_blur(wt, r);
    let mean = [0, 1, 2].map(|c| {
        let m = soft_blur(&ch[c].map2(wt, |v, m| v * m), r);
        Plane { w: m.w, h: m.h, d: m.d.iter().zip(&wb.d).map(|(v, w)| if *w > 1e-5 { v / w } else { 0.0 }).collect() }
    });
    (mean, wb)
}

/// Red veins out of the whites of both eyes: what is redder than the white right around it
/// (thin red lines) is pulled to that white. A broad pink tint, as by the corners, stays: it
/// belongs to a living eye ("Làm đẹp ánh mắt" lowers it a little).
pub(super) fn red_veins(img: &mut RgbImage, g: &FaceGeo, amount: f32) {
    let Some(mg) = &g.mesh else { return };
    let k = (amount / 100.0).clamp(0.0, 1.0);
    let ed = g.ed;
    for e in 0..2 {
        let eye = &mg.eyes[e];
        let (ic, ir) = mg.iris[e];
        let Some((x0, y0, x1, y1)) = area(img, eye.bb, 2.0) else { continue };
        let (w, h) = (x1 - x0, y1 - y0);
        // An eye this small shows no veins.
        if w < 12 || h < 5 {
            continue;
        }
        let ch = planes_of(img, x0, y0, w, h);
        let n = (w * h) as usize;
        let mut white = vec![0f32; n];
        let mut yc = vec![(0f32, 0f32, 0f32); n];
        let mut ys = vec![];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                let pt = centre((x0 + x, y0 + y));
                yc[i] = ycc(ch[0].d[i], ch[1].d[i], ch[2].d[i]);
                // Inside the lids and off their edges (lashes, lid skin).
                let lid = eye.mask(pt, -0.012 * ed, 0.006 * ed);
                if lid <= 0.0 {
                    continue;
                }
                let iris = 1.0 - smoothstep(ir * 1.08, ir * 1.3, dist(pt, ic));
                // The pink inner corner (caruncle) is meant to be pink.
                let corner = 1.0 - smoothstep(0.035 * ed, 0.07 * ed, dist(pt, mg.inner[e]));
                white[i] = lid * (1.0 - iris) * (1.0 - corner);
                if white[i] > 0.5 {
                    ys.push(yc[i].0);
                }
            }
        }
        if ys.len() < 12 {
            continue;
        }
        // How bright the white is; lashes and the lids' shadow are darker.
        ys.sort_by(|a, b| a.total_cmp(b));
        let y_hi = ys[ys.len() * 3 / 4].max(0.05);
        let mut wt = Plane::new(w as usize, h as usize, 0.0);
        for i in 0..n {
            if white[i] > 0.0 {
                wt.d[i] = white[i] * smoothstep(0.45 * y_hi, 0.7 * y_hi, yc[i].0);
            }
        }
        // The white right around each pixel, twice: the second time without what the first
        // found red, so a vein does not tint its own reference.
        let r = (0.03 * ed).round().max(2.0) as usize;
        let (first, _) = around(&ch, &wt, r);
        for i in 0..n {
            if wt.d[i] > 0.0 {
                let cr = ycc(first[0].d[i], first[1].d[i], first[2].d[i]).2;
                wt.d[i] *= 1.0 - smoothstep(0.01, 0.03, yc[i].2 - cr);
            }
        }
        let (rc, wb) = around(&ch, &wt, r);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                // No clean white near enough to say what this pixel should be.
                if white[i] <= 0.0 || wb.d[i] < 0.02 {
                    continue;
                }
                let (yr, cbr, crr) = ycc(rc[0].d[i], rc[1].d[i], rc[2].d[i]);
                let (yy, cb, cr) = yc[i];
                // Redder than its white, and not dark like a lash.
                let vein = smoothstep(0.012, 0.04, cr - crr) * smoothstep(0.35 * yr, 0.6 * yr, yy) * smoothstep(0.02, 0.1, wb.d[i]);
                let t = (0.95 * k * white[i] * vein).min(1.0);
                if t <= 0.0 {
                    continue;
                }
                let y2 = yy + (yr - yy).max(0.0) * 0.6 * t;
                let (r2, g2, b2) = rgb_of(y2, cb + (cbr - cb) * t, cr + (crr - cr) * t);
                put(img, x0 + x, y0 + y, [r2, g2, b2]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_and_written_as_hex() {
        assert_eq!(hex_colour("#B4344D").as_deref(), Some("#b4344d"));
        assert_eq!(hex_colour(" e6877e ").as_deref(), Some("#e6877e"));
        for bad in ["", "#12345", "#1234567", "#gg0000", "đỏđ", "#ééé"] {
            assert_eq!(hex_colour(bad), None, "{bad}");
        }
        assert_eq!(colour("nope", MAKEUP_BLUSH), colour(MAKEUP_BLUSH, MAKEUP_BLUSH));
    }

    /// A drawn eye: skin, a white of 40 × 14 px half-axes round (100, 60), a brown iris of
    /// radius 12 in its middle, and the mesh points that outline them (the other eye off to the
    /// side, too small to work on).
    fn drawn_eye(vein: bool) -> (RgbImage, FaceGeo) {
        let (c, ax, ay, ir) = ((100.0f32, 60.0f32), 40.0f32, 14.0f32, 12.0f32);
        let mut img = RgbImage::from_pixel(200, 120, image::Rgb([200, 160, 140]));
        for (x, y, p) in img.enumerate_pixels_mut() {
            let (dx, dy) = (x as f32 + 0.5 - c.0, y as f32 + 0.5 - c.1);
            if (dx / ax).powi(2) + (dy / ay).powi(2) < 1.0 {
                *p = if dx.hypot(dy) < ir { image::Rgb([90, 60, 40]) } else { image::Rgb([236, 232, 228]) };
            }
        }
        if vein {
            // A thin red vein in the white, toward the outer corner.
            for x in 66..84 {
                let y = 58 + (x - 66) / 6;
                img.put_pixel(x, y, image::Rgb([205, 105, 105]));
            }
        }
        let mut m = vec![(10.0f32, 10.0f32); 478];
        for (k, &i) in EYE_R.iter().enumerate() {
            // 33 (outer corner) at the left end, 133 (inner corner) at the right end.
            let a = std::f32::consts::PI * (1.0 + k as f32 / 8.0);
            m[i] = (c.0 + ax * a.cos(), c.1 - ay * a.sin());
        }
        m[468] = c;
        for (k, d) in [(1, (ir, 0.0)), (2, (0.0, ir)), (3, (-ir, 0.0)), (4, (0.0, -ir))] {
            m[468 + k] = (c.0 + d.0, c.1 + d.1);
        }
        let lm = [c, (180.0, 60.0), (140.0, 90.0), (110.0, 110.0), (170.0, 110.0)];
        let face = RawFace { x: 50.0, y: 20.0, w: 140.0, h: 100.0, score: 1.0, lm };
        let mut g = FaceGeo::new(&face).unwrap();
        g.ed = 100.0;
        g.mesh = MeshGeo::new(&m);
        let inner = g.mesh.as_ref().unwrap().inner[0];
        assert!(dist(inner, (c.0 + ax, c.1)) < 1e-3, "{inner:?}");
        (img, g)
    }

    fn redness(img: &RgbImage, pts: &[(u32, u32)]) -> f32 {
        pts.iter().map(|&(x, y)| { let p = px(img, x, y); ycc(p[0], p[1], p[2]).2 }).sum::<f32>() / pts.len() as f32
    }

    #[test]
    fn red_veins_go_and_the_rest_of_the_eye_stays() {
        let vein: Vec<(u32, u32)> = (66..84).map(|x| (x, 58 + (x - 66) / 6)).collect();
        let (clean, _) = drawn_eye(false);
        let (mut img, g) = drawn_eye(true);
        let before = img.clone();
        red_veins(&mut img, &g, 100.0);
        let white = redness(&clean, &vein);
        let (was, now) = (redness(&before, &vein) - white, redness(&img, &vein) - white);
        assert!(was > 0.05 && now < was * 0.35, "red above the white: {was:.3} -> {now:.3}");
        // The iris, the skin and the white away from the vein are as they were.
        let far_from_vein = |x: u32, y: u32| vein.iter().all(|&(vx, vy)| (vx as i32 - x as i32).abs() > 3 || (vy as i32 - y as i32).abs() > 3);
        for (x, y, p) in img.enumerate_pixels() {
            if far_from_vein(x, y) {
                assert_eq!(p, before.get_pixel(x, y), "({x}, {y})");
            }
        }
        // A clean eye is left alone.
        let (mut img, g) = drawn_eye(false);
        red_veins(&mut img, &g, 100.0);
        assert_eq!(img, clean);
    }

    #[test]
    fn pigment_tints_and_keeps_part_of_the_light() {
        let skin = [0.85, 0.68, 0.6];
        let pink = colour(MAKEUP_BLUSH, MAKEUP_BLUSH);
        // Nothing at no opacity.
        let same = pigment(skin, pink, 0.0, 0.5);
        for c in 0..3 {
            assert!((same[c] - skin[c]).abs() < 1e-4);
        }
        let plain = pigment(skin, pink, 0.4, 0.0);
        let kept = pigment(skin, pink, 0.4, 0.5);
        // Redder than the skin, darker than it, but less dark when light is given back.
        let red = |p: [f32; 3]| ycc(p[0], p[1], p[2]).2 / luma(p);
        assert!(red(kept) > red(skin) + 0.02, "{kept:?}");
        assert!(luma(plain) < luma(kept) && luma(kept) < luma(skin), "{plain:?} {kept:?}");
    }
}

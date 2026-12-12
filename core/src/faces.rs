//! People in the frame: face detection (YuNet, ~0.3 MB ONNX, runs on CPU through tract) and the
//! checks culling cares about: closed eyes, blurred / dark / turned / cut-off faces.

use crate::metrics::Gray;
use image::RgbImage;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RawFace {
    /// Box in the coordinates of the image given to `detect`.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub score: f32,
    /// YuNet order: right eye, left eye, nose tip, right mouth corner, left mouth corner.
    pub lm: [(f32, f32); 5],
}

impl RawFace {
    /// The same face on the picture scaled by `f`.
    pub fn scaled(&self, f: f32) -> RawFace {
        RawFace { x: self.x * f, y: self.y * f, w: self.w * f, h: self.h * f, score: self.score, lm: self.lm.map(|(x, y)| (x * f, y * f)) }
    }
}

fn iou(a: &RawFace, b: &RawFace) -> f32 {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w).min(b.x + b.w);
    let y2 = (a.y + a.h).min(b.y + b.h);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    inter / (a.w * a.h + b.w * b.h - inter).max(1e-6)
}

pub fn nms(mut v: Vec<RawFace>, thr: f32) -> Vec<RawFace> {
    v.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());
    let mut keep: Vec<RawFace> = vec![];
    for f in v {
        if keep.iter().all(|k| iou(k, &f) < thr) {
            keep.push(f);
        }
    }
    keep
}

/// One YuNet output tensor: its element count per anchor (1, 4 or 10) and data.
pub struct Head<'a> {
    pub per_anchor: usize,
    pub data: &'a [f32],
}

/// Decode YuNet (2023) heads: for each stride 8/16/32 there is cls (1), obj (1), bbox (4) and kps (10).
/// `size` is the square input side. Order between cls and obj does not matter (score = sqrt(cls*obj)).
pub fn decode_yunet(heads: &[Head], size: usize, thr: f32) -> Vec<RawFace> {
    let mut out = vec![];
    for stride in [8usize, 16, 32] {
        let cols = size / stride;
        let n = cols * cols;
        let pick = |k: usize| heads.iter().filter(move |h| h.per_anchor == k && h.data.len() == n * k);
        let ones: Vec<&Head> = pick(1).collect();
        let (Some(bbox), Some(kps)) = (pick(4).next(), pick(10).next()) else { continue };
        if ones.len() < 2 {
            continue;
        }
        let (cls, obj) = (ones[0].data, ones[1].data);
        for idx in 0..n {
            let s = (cls[idx].clamp(0.0, 1.0) * obj[idx].clamp(0.0, 1.0)).sqrt();
            if s < thr {
                continue;
            }
            let (r, c) = ((idx / cols) as f32, (idx % cols) as f32);
            let st = stride as f32;
            let b = &bbox.data[idx * 4..idx * 4 + 4];
            let cx = (c + b[0]) * st;
            let cy = (r + b[1]) * st;
            let w = b[2].exp() * st;
            let h = b[3].exp() * st;
            let k = &kps.data[idx * 10..idx * 10 + 10];
            let mut lm = [(0f32, 0f32); 5];
            for j in 0..5 {
                lm[j] = ((k[2 * j] + c) * st, (k[2 * j + 1] + r) * st);
            }
            out.push(RawFace { x: cx - w / 2.0, y: cy - h / 2.0, w, h, score: s, lm });
        }
    }
    nms(out, 0.3)
}

#[cfg(feature = "faces")]
pub struct FaceDetector {
    model: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>,
    size: usize,
}

#[cfg(feature = "faces")]
impl FaceDetector {
    pub const INPUT: usize = 640;

    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        use tract_onnx::prelude::*;
        let s = Self::INPUT;
        let model = tract_onnx::onnx()
            .model_for_path(path)?
            .with_input_fact(0, f32::fact([1, 3, s, s]).into())?
            .into_optimized()?
            .into_runnable()?;
        Ok(Self { model, size: s })
    }

    /// Detect faces; coordinates are returned in `img` pixels.
    pub fn detect(&self, img: &RgbImage, thr: f32) -> anyhow::Result<Vec<RawFace>> {
        use tract_onnx::prelude::*;
        let s = self.size;
        let (w, h) = img.dimensions();
        let f = s as f32 / w.max(h) as f32;
        let small = crate::metrics::resize(img, ((w as f32 * f) as u32).max(1), ((h as f32 * f) as u32).max(1));
        let (sw, sh) = (small.width() as usize, small.height() as usize);
        // BGR, 0–255, letterboxed at the top-left.
        let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, 3, s, s), |(_, c, y, x)| {
            if x < sw && y < sh {
                small.get_pixel(x as u32, y as u32)[2 - c] as f32
            } else {
                0.0
            }
        })
        .into();
        let outs = self.model.run(tvec!(input.into()))?;
        let views: Vec<(usize, Vec<f32>)> = outs
            .iter()
            .filter_map(|t| {
                let v = t.to_plain_array_view::<f32>().ok()?;
                let last = *v.shape().last()?;
                Some((last, v.iter().copied().collect()))
            })
            .collect();
        let heads: Vec<Head> = views.iter().map(|(k, d)| Head { per_anchor: *k, data: d }).collect();
        let faces = decode_yunet(&heads, s, thr)
            .into_iter()
            .map(|r| RawFace { x: r.x / f, y: r.y / f, w: r.w / f, h: r.h / f, score: r.score, lm: r.lm.map(|(a, b)| (a / f, b / f)) })
            .filter(|r| r.x + r.w > 0.0 && r.y + r.h > 0.0 && r.x < w as f32 && r.y < h as f32)
            .collect();
        Ok(faces)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FaceInfo {
    /// x, y, w, h as fractions of the image.
    pub bbox: [f32; 4],
    pub eyes: [(f32, f32); 2],
    pub eye_open: f32,
    pub closed: bool,
    pub sharp: f32,
    pub lum: f32,
    pub yaw: f32,
    pub edge: bool,
    pub small: bool,
    pub main: bool,
    pub score: f32,
    pub issues: Vec<String>,
    /// Height of the dark gap between the lips relative to mouth width: 0 closed,
    /// above ~0.25 the mouth is clearly open (speaking, shouting, laughing).
    #[serde(default)]
    pub mouth_open: f32,
    /// Eye-state network: probability the eyes are closed (both eyes averaged).
    #[serde(default)]
    pub eye_p: Option<f32>,
    /// Pixel openness of the more closed eye.
    #[serde(default)]
    pub eye_min: f32,
    /// Whether the eyes could be judged at all.
    #[serde(default)]
    pub eye_seen: bool,
    /// Combined probability of closed eyes (after Sơn's corrections).
    #[serde(default)]
    pub p_closed: f32,
    /// Sơn said himself whether these eyes are open.
    #[serde(default)]
    pub by_hand: bool,
    /// Face score before the eye check.
    #[serde(default)]
    pub base: f32,
    /// Head tilt up/down from the landmarks: about 0 facing the camera, positive = looking
    /// down (nose drops towards the mouth), negative = chin up.
    #[serde(default)]
    pub pitch: f32,
    /// Unflattering mouth, face turned away, looking down: judged from the measures with Sơn's
    /// corrections ([`crate::eyes::Mark`]).
    #[serde(default)]
    pub mouth_bad: bool,
    #[serde(default)]
    pub turned: bool,
    #[serde(default)]
    pub down: bool,
    /// Marks Sơn set himself on this face.
    #[serde(default)]
    pub hand_marks: Vec<crate::eyes::Mark>,
    /// Who this is: face fingerprint ([`crate::faceid`]), only for the main faces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub id: Vec<i8>,
    /// Expression: 7 probabilities (0–255) in [`crate::faceid::EXPRESSIONS`] order; empty when
    /// the face was too small or the model is missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expr: Vec<u8>,
    /// Main by size alone, as measured (`main` also counts a key person, however small).
    #[serde(default)]
    pub main_size: bool,
    /// A key person Sơn marked ([`crate::keypeople`]): always judged, even far away in a crowd.
    #[serde(default)]
    pub key: bool,
    /// How this person stands and moves ([`crate::pose`]); only for the largest main faces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<crate::pose::Body>,
    /// The face mesh's 52 expression measures (0–255, [`crate::mesh`]); empty when the face
    /// was too small or the model is missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shape: Vec<u8>,
    /// Gap between the inner lips over the mouth width, from the face mesh (0 when not measured).
    #[serde(default)]
    pub lips: f32,
    /// Sharpness on the sharper eye, same 0–10 scale as [`FaceInfo::sharp`]; 0 when the eyes are
    /// too small to measure (or the photo was analysed before this existed). Lightroom and
    /// Narrative check focus here: a face can look crisp (hair, ears, glasses frame) while the
    /// lens focused behind or in front of the eyes.
    #[serde(default)]
    pub eye_sharp: f32,
}

impl FaceInfo {
    /// One of the face mesh's expression measures, 0–1 (`i` = [`crate::mesh`] index).
    pub fn blend(&self, i: usize) -> Option<f32> {
        self.shape.get(i).map(|&v| v as f32 / 255.0)
    }

    /// The face is crisp but the eyes are not: focus fell on the hair, ears, microphone or the
    /// person behind. Only judged when the eyes were big enough to measure.
    pub fn soft_eyes(&self) -> bool {
        self.eye_sharp > 0.0 && self.sharp >= 5.0 && self.eye_sharp < EYE_SOFT && self.eye_sharp + EYE_GAP < self.sharp
    }

    fn blend2(&self, i: [usize; 2]) -> Option<f32> {
        Some((self.blend(i[0])? + self.blend(i[1])?) / 2.0)
    }

    /// Caught mid-word: lips clearly apart without a smile (a smile shows teeth too, but lifts
    /// the corners). Measured on Sơn's photos: closed ≈ 0.02, mid-word ≈ 0.09, a broad smile
    /// ≈ 0.17 at 0.9. A smiling face talking is fine: Sơn kept those on the sofa interviews.
    pub fn talking(&self) -> bool {
        self.blend2(crate::mesh::MOUTH_SMILE).is_some_and(|smile| self.lips >= 0.08 && smile < 0.5)
    }

    /// The mouth pulled to one side, or smiling with one side only.
    pub fn lopsided(&self) -> bool {
        use crate::mesh::{MOUTH_LEFT, MOUTH_RIGHT, MOUTH_SMILE};
        let (Some(l), Some(r), Some(sl), Some(sr)) = (self.blend(MOUTH_LEFT), self.blend(MOUTH_RIGHT), self.blend(MOUTH_SMILE[0]), self.blend(MOUTH_SMILE[1])) else {
            return false;
        };
        l.max(r) >= 0.35 || (sl - sr).abs() >= 0.3
    }

    /// The face mesh sees the eyes looking down with the lids lowered (reading notes).
    fn mesh_looks_down(&self) -> bool {
        use crate::mesh::{EYE_BLINK, EYE_LOOK_DOWN};
        self.blend2(EYE_LOOK_DOWN).is_some_and(|d| d >= 0.45) && self.blend2(EYE_BLINK).is_some_and(|b| b >= 0.35)
    }

    /// Probability (0–1) of expression `k` ([`crate::faceid::EXPRESSIONS`]), None when unknown.
    pub fn expression(&self, k: usize) -> Option<f32> {
        (self.expr.len() == crate::faceid::EXPRESSIONS.len()).then(|| self.expr[k] as f32 / 255.0)
    }

    /// Smiling (0–1).
    pub fn happy(&self) -> Option<f32> {
        self.expression(crate::faceid::HAPPY)
    }

    /// Eyelids lowered without the eyes shut: reading notes, looking at a phone or the floor.
    /// The head may stay upright, so the head angle misses it; the eye model, half sure the eyes
    /// are closed, does not. Only eyes seen well enough, and not where Sơn said they are open.
    pub fn eyes_down(&self) -> bool {
        if !self.eye_seen || self.closed || self.by_hand {
            return false;
        }
        // The mesh, when it read the face, sees the lids better than the eye patch does.
        if self.mesh_eyes_open() {
            return self.mesh_looks_down();
        }
        self.p_closed >= 0.2 || self.eye_p.is_some_and(|p| p >= 0.3) || self.mesh_looks_down()
    }

    /// The face mesh read this face and sees the eyes clearly open. The eye network looks at a
    /// small patch around one landmark; on a medium face (guests walking in, a row of people
    /// a few metres away) that landmark can sit on the brow or the lash line, and the patch then
    /// reads as a closed eye. The mesh fits 478 points to the whole face and is not fooled.
    pub fn mesh_eyes_open(&self) -> bool {
        self.blend2(crate::mesh::EYE_BLINK).is_some_and(|b| b < MESH_OPEN)
    }

    /// The face mesh sees the lids shut.
    pub fn mesh_eyes_shut(&self) -> bool {
        self.blend2(crate::mesh::EYE_BLINK).is_some_and(|b| b >= 0.5)
    }

    /// Angry, disgusted, afraid or sad (0–1): the faces nobody wants in an event photo.
    pub fn negative(&self) -> Option<f32> {
        (self.expr.len() == crate::faceid::EXPRESSIONS.len()).then(|| crate::faceid::NEGATIVE.iter().map(|&k| self.expr[k] as f32).sum::<f32>() / 255.0)
    }

    /// The most likely expression, in words.
    pub fn expression_label(&self) -> Option<&'static str> {
        (self.expr.len() == crate::faceid::EXPRESSIONS.len()).then(|| crate::faceid::EXPRESSIONS[(0..7).max_by_key(|&k| self.expr[k]).unwrap()])
    }

    pub fn eye_features(&self) -> [f32; crate::eyes::N] {
        crate::eyes::features(self.eye_p, self.eye_open, self.eye_min)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct People {
    /// None when there are no faces: the criterion then does not count.
    pub score: Option<f32>,
    pub faces: Vec<FaceInfo>,
    pub closed_eyes: bool,
    pub blurred_face: bool,
    pub notes: Vec<String>,
    /// Centre of the main faces' eyes (0–1), used as the composition subject.
    pub eye_center: Option<(f32, f32)>,
    /// Two people's hands meet (handshake, award or gift handed over), from [`crate::pose`].
    #[serde(default)]
    pub hands_meet: bool,
}

/// MediaPipe eyeBlink (both eyes averaged) below which the eyes are open: open eyes read about
/// 0.05–0.3, a squint or lids lowered on notes 0.4–0.55, shut eyes 0.6 and more.
const MESH_OPEN: f32 = 0.35;
/// Inner-lip gap over mouth width (from the mesh) below which the mouth is not open: closed
/// about 0.02, a word 0.09, a broad smile 0.17.
const MESH_LIPS_APART: f32 = 0.1;
/// Face width (share of the photo's width) under which the eye patch alone cannot reject a photo.
const FAR_EYES: f32 = 0.035;
/// Face width (share of the photo's width) under which the mesh may overrule the eye network.
/// Guests walking in measure 0.02–0.05; a portrait 0.15 and more.
const MESH_OVER_NET: f32 = 0.08;

/// Fraction of a short vertical band through the eye that is iris/pupil-dark. Landmark models
/// happily place an eye on a closed lid; the pixels do not lie: an open eye shows a tall dark iris,
/// a closed one only a thin lash line.
fn eye_open_ratio(g: &Gray, ex: f32, ey: f32, ew: f32) -> Option<f32> {
    if ew < 8.0 || ex - ew < 0.0 || ey - ew < 0.0 || ex + ew >= g.w as f32 || ey + ew >= g.h as f32 {
        return None;
    }
    let (mut ck, mut cn) = (0f32, 0f32);
    let mut y = (ey + ew * 0.55) as usize;
    while (y as f32) < ey + ew * 0.85 && y < g.h {
        let mut x = (ex - ew * 0.3) as usize;
        while (x as f32) < ex + ew * 0.3 && x < g.w {
            ck += g.at(x, y);
            cn += 1.0;
            x += 1;
        }
        y += 1;
    }
    let thr = if cn > 0.0 { ck / cn } else { 128.0 } * 0.6;
    let hh = ew * 0.35;
    let mut cols = vec![];
    let mut x = (ex - ew * 0.2).round() as i64;
    while x as f32 <= ex + ew * 0.2 {
        let mut d = 0;
        let mut tot = 0;
        let mut y = (ey - hh).round() as i64;
        while y as f32 <= ey + hh {
            if x >= 0 && y >= 0 && (x as usize) < g.w && (y as usize) < g.h {
                tot += 1;
                if g.at(x as usize, y as usize) < thr {
                    d += 1;
                }
            }
            y += 1;
        }
        if tot > 0 {
            cols.push(d as f32 / tot as f32);
        }
        x += 1;
    }
    if cols.is_empty() {
        return None;
    }
    cols.sort_by(|a, b| a.partial_cmp(b).unwrap());
    Some(cols[cols.len() / 2])
}

/// How open the mouth is, from pixels: the tallest run of dark pixels (mouth cavity) in the
/// columns around the mouth centre, relative to mouth width. Median over columns.
fn mouth_open_ratio(g: &Gray, mc: (f32, f32), mw: f32, skin: f32) -> Option<f32> {
    if mw < 10.0 {
        return None;
    }
    let (x0, x1) = (mc.0 - mw * 0.22, mc.0 + mw * 0.22);
    let (y0, y1) = (mc.1 - mw * 0.35, mc.1 + mw * 0.55);
    if x0 < 0.0 || y0 < 0.0 || x1 >= g.w as f32 || y1 >= g.h as f32 {
        return None;
    }
    let dark = (skin * 0.5).max(18.0);
    let mut runs = vec![];
    let mut x = x0 as usize;
    while (x as f32) <= x1 {
        let (mut best, mut cur) = (0usize, 0usize);
        let mut y = y0 as usize;
        while (y as f32) <= y1 {
            if g.at(x, y) < dark {
                cur += 1;
                best = best.max(cur);
            } else {
                cur = 0;
            }
            y += 1;
        }
        runs.push(best as f32 / mw);
        x += 1;
    }
    runs.sort_by(f32::total_cmp);
    runs.get(runs.len() / 2).copied()
}

/// Eyes below this sharpness (0–10) are soft, when the face itself is crisp.
pub const EYE_SOFT: f32 = 4.5;
/// ...and this much softer than the face as a whole.
pub const EYE_GAP: f32 = 2.0;
/// Eyes closer together than this (pixels on the analysed image) are not measured.
pub const EYE_MIN_IOD: f32 = 24.0;

/// Sharpness of the sharper eye: a square of 0.7 × the eye distance around each eye, scored like
/// the whole face so the two compare. 0 when the eyes are too small.
fn eye_sharpness(g: &Gray, eyes: [(f32, f32); 2], iod: f32, face_w: f32) -> f32 {
    if iod < EYE_MIN_IOD {
        return 0.0;
    }
    let r = iod * 0.35;
    eyes.iter()
        .map(|&(ex, ey)| {
            let (x0, y0) = ((ex - r).max(0.0) as usize, (ey - r).max(0.0) as usize);
            let (x1, y1) = (((ex + r) as usize).min(g.w.saturating_sub(1)), ((ey + r) as usize).min(g.h.saturating_sub(1)));
            if x1 <= x0 + 4 || y1 <= y0 + 4 {
                return 0.0;
            }
            face_sharpness(g, x0, y0, x1, y1, face_w).0
        })
        .fold(0.0, f32::max)
}

fn face_sharpness(g: &Gray, x0: usize, y0: usize, x1: usize, y1: usize, face_w: f32) -> (f32, f32) {
    let (mut ls, mut lq, mut lm, mut n) = (0f64, 0f64, 0f64, 0f64);
    for y in y0.max(1)..y1.min(g.h - 1) {
        for x in x0.max(1)..x1.min(g.w - 1) {
            let i = y * g.w + x;
            let p = &g.px;
            let l = (p[i - g.w] + p[i + g.w] + p[i - 1] + p[i + 1] - 4.0 * p[i]) as f64;
            ls += l;
            lq += l * l;
            lm += p[i] as f64;
            n += 1.0;
        }
    }
    if n < 1.0 {
        return (0.0, 0.0);
    }
    let sd = (lq / n - (ls / n).powi(2)).max(0.0).sqrt() as f32;
    let fix = (face_w / 160.0).max(1.0).sqrt();
    let s = (10.0 / (1.0 + (-((sd * fix).max(0.01).ln() - 5f32.ln()) * 2.4).exp())).clamp(0.0, 10.0);
    (s, (lm / n) as f32)
}

/// Optional eye-state network, only in builds with the face models.
#[cfg(feature = "faces")]
pub type EyeNet = crate::eyes::EyeModel;
#[cfg(not(feature = "faces"))]
pub struct EyeNet;

#[cfg(feature = "faces")]
fn eye_net_p(net: Option<&EyeNet>, img: &RgbImage, e: (f32, f32), side: f32) -> Option<f32> {
    net?.p_closed(img, e.0, e.1, side)
}
/// Optional face-recognition network, only in builds with the face models.
#[cfg(feature = "faces")]
pub type IdNet = crate::faceid::FaceId;
#[cfg(not(feature = "faces"))]
pub struct IdNet;

#[cfg(feature = "faces")]
fn face_id(net: Option<&IdNet>, img: &RgbImage, lm: &[(f32, f32); 5]) -> (Vec<i8>, Vec<u8>) {
    net.map(|n| n.read(img, lm)).map(|(id, e)| (id.unwrap_or_default(), e)).unwrap_or_default()
}
#[cfg(not(feature = "faces"))]
fn face_id(_: Option<&IdNet>, _: &RgbImage, _: &[(f32, f32); 5]) -> (Vec<i8>, Vec<u8>) {
    (vec![], vec![])
}

#[cfg(not(feature = "faces"))]
fn eye_net_p(_: Option<&EyeNet>, _: &RgbImage, _: (f32, f32), _: f32) -> Option<f32> {
    None
}

/// Measure every detected face on the high-resolution image `img`/`g`, then judge it with the
/// starting eye rule.
pub fn assess(img: &RgbImage, g: &Gray, raw: &[RawFace]) -> People {
    assess_with(img, g, raw, None, None)
}

pub fn assess_with(img: &RgbImage, g: &Gray, raw: &[RawFace], net: Option<&EyeNet>, ids: Option<&IdNet>) -> People {
    let (w, h) = (img.width() as f32, img.height() as f32);
    if raw.is_empty() {
        return People { notes: vec!["Không thấy khuôn mặt nào, tiêu chí này không tính vào điểm".into()], ..Default::default() };
    }
    let max_area = raw.iter().map(|f| f.w * f.h).fold(0f32, f32::max);
    let dist = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    // Fingerprint the largest main faces only (cost grows with each face).
    // Every face big enough to recognise, not only the main ones: a speaker far behind the front
    // row is smaller than the audience, yet he is the one Sơn marks as a key person.
    let mut big: Vec<usize> = (0..raw.len()).filter(|&i| raw[i].w >= crate::faceid::MIN_SIDE).collect();
    big.sort_by(|&a, &b| (raw[b].w * raw[b].h).partial_cmp(&(raw[a].w * raw[a].h)).unwrap());
    big.truncate(crate::faceid::MAX_FACES);
    let mut faces: Vec<FaceInfo> = raw
        .iter()
        .enumerate()
        .map(|(_, f)| {
            let (re, le, nose) = (f.lm[0], f.lm[1], f.lm[2]);
            let iod = dist(re, le).max(1.0);
            let ew = iod * 0.47;
            let small = f.w < 36.0;
            let ratios: Vec<f32> = [re, le].iter().filter_map(|e| eye_open_ratio(g, e.0, e.1, ew)).collect();
            let avg = if ratios.is_empty() { 1.0 } else { ratios.iter().sum::<f32>() / ratios.len() as f32 };
            let min = ratios.iter().cloned().fold(1.0f32, f32::min);
            let side = f.w.max(f.h) * crate::eyes::PATCH;
            let nets: Vec<f32> = if small { vec![] } else { [re, le].iter().filter_map(|&e| eye_net_p(net, img, e, side)).collect() };
            let eye_p = (!nets.is_empty()).then(|| nets.iter().sum::<f32>() / nets.len() as f32);
            let (x0, y0) = (f.x.max(0.0) as usize, f.y.max(0.0) as usize);
            let (x1, y1) = ((f.x + f.w).min(w - 1.0) as usize, (f.y + f.h).min(h - 1.0) as usize);
            let (sharp, lum) = face_sharpness(g, x0, y0, x1, y1, f.w);
            let eye_sharp = if small { 0.0 } else { eye_sharpness(g, [re, le], iod, f.w) };
            let mid = ((re.0 + le.0) / 2.0, (re.1 + le.1) / 2.0);
            let yaw = (nose.0 - mid.0) / iod;
            let pitch = head_pitch(re, le, nose, f.lm[3], f.lm[4]);
            let edge = f.x < w * 0.01 || f.y < h * 0.01 || f.x + f.w > w * 0.99 || f.y + f.h > h * 0.99;
            let mut issues = vec![];
            let mut s = 10.0f32;
            if sharp < 4.0 {
                s -= 4.0;
                issues.push("mặt mờ".into());
            } else if sharp < 6.5 {
                s -= 1.5;
                issues.push("mặt hơi mềm".into());
            }
            if sharp >= 5.0 && eye_sharp > 0.0 && eye_sharp < EYE_SOFT && eye_sharp + EYE_GAP < sharp {
                s -= 2.0;
                issues.push("mắt không nét (nét rơi vào tóc, tai hoặc phía sau)".into());
            }
            if lum < 65.0 {
                s -= 2.0;
                issues.push("mặt thiếu sáng".into());
            } else if lum > 215.0 {
                s -= 2.0;
                issues.push("mặt bị cháy sáng".into());
            }
            let mouth_open = if small {
                0.0
            } else {
                let (rm, lm) = (f.lm[3], f.lm[4]);
                mouth_open_ratio(g, ((rm.0 + lm.0) / 2.0, (rm.1 + lm.1) / 2.0), dist(rm, lm), lum).unwrap_or(0.0)
            };
            if edge {
                s -= 2.0;
                issues.push("mặt bị cắt mép khung".into());
            }
            FaceInfo {
                bbox: [f.x / w, f.y / h, f.w / w, f.h / h],
                eyes: [(re.0 / w, re.1 / h), (le.0 / w, le.1 / h)],
                eye_open: avg,
                closed: false,
                sharp,
                lum,
                yaw,
                edge,
                small,
                main: f.w * f.h >= max_area * 0.25,
                main_size: f.w * f.h >= max_area * 0.25,
                key: false,
                score: s.clamp(0.0, 10.0),
                issues,
                mouth_open,
                eye_p,
                eye_min: min,
                eye_seen: !small && (eye_p.is_some() || !ratios.is_empty()),
                p_closed: 0.0,
                by_hand: false,
                base: s,
                pitch,
                mouth_bad: false,
                turned: false,
                down: false,
                hand_marks: vec![],
                id: vec![],
                expr: vec![],
                body: None,
                shape: vec![],
                lips: 0.0,
                eye_sharp,
            }
        })
        .collect();
    // Who it is and how they look, for the faces big enough to tell.
    for &i in &big {
        let (id, expr) = face_id(ids, img, &raw[i].lm);
        faces[i].id = id;
        faces[i].expr = expr;
    }
    faces.sort_by(|a, b| a.bbox[0].partial_cmp(&b.bbox[0]).unwrap());
    judge(faces, &crate::eyes::EyeBook::default(), None)
}

/// Decide the eyes, mouth, face angle and head of every face (with Sơn's corrections in `book`,
/// and his word on single faces of `photo`), then score the people in the photo. Cheap: no pixels
/// involved, so it runs again whenever he corrects a face.
pub fn judge(mut faces: Vec<FaceInfo>, book: &crate::eyes::EyeBook, photo: Option<&str>) -> People {
    use crate::eyes::{mark_features, Mark};
    let forced = |i: usize| photo.and_then(|p| book.forced(p, i));
    if faces.is_empty() {
        return People { notes: vec!["Không thấy khuôn mặt nào, tiêu chí này không tính vào điểm".into()], ..Default::default() };
    }
    let few = faces.iter().filter(|f| f.main && !f.small).count() <= 2;
    for (i, f) in faces.iter_mut().enumerate() {
        f.issues.retain(|x| !matches!(x.as_str(), "nhắm mắt" | "mắt lim dim" | "mắt nhìn xuống" | "đang nói dở" | "miệng méo" | "khẩu hình chưa đẹp" | "đang há miệng" | "mặt nghiêng" | "cúi đầu" | "nét mặt khó chịu" | "nét mặt hơi căng" | "nét mặt đờ" | "tay che mặt"));
        let mut s = f.base;
        f.hand_marks.clear();
        let mut marks = [false; 3];
        for (k, m) in Mark::ALL.into_iter().enumerate() {
            let hand = photo.and_then(|p| book.forced_mark(m, p, i));
            if hand.is_some() {
                f.hand_marks.push(m);
            }
            marks[k] = match hand {
                Some(v) => v,
                // Too small to see the mouth or head reliably.
                None if f.small => false,
                // The pixel guess of an open mouth (a dark gap between the lips) also fires on a
                // shadow under the lip of a face a few metres away: when the mesh measured the
                // lips, they must really be apart.
                None if m == Mark::Mouth && !f.shape.is_empty() && f.lips < MESH_LIPS_APART => false,
                None => book.p_mark(m, &mark_features(m, f.mouth_open, f.yaw, f.pitch)) >= 0.5,
            };
        }
        // Mid-word or a lopsided mouth, read on the face mesh, unless Sơn said otherwise. Only
        // in a photo of one or two people: in a meeting or a crowd people talk, it is the moment.
        let mouth_hand = f.hand_marks.contains(&Mark::Mouth);
        let (talking, lopsided) = if mouth_hand || f.small || !few { (false, false) } else { (f.talking(), f.lopsided()) };
        marks[0] = marks[0] || talking || lopsided;
        [f.mouth_bad, f.turned, f.down] = marks;
        if f.mouth_bad {
            s -= 0.8;
            f.issues.push(if talking { "đang nói dở" } else if lopsided { "miệng méo" } else { "khẩu hình chưa đẹp" }.into());
        }
        if f.turned {
            // A turned face can be the best frame: no penalty, Sơn's own choices decide.
            f.issues.push("mặt nghiêng".into());
        }
        if f.down {
            // Fine in a candid moment; whether it matters is for the rules of the shot (a
            // speaker) and Sơn's own choices.
            f.issues.push("cúi đầu".into());
        }
        // Expression: a real smile is what people want to see; a blank face costs a little, a
        // sour one (angry, disgusted, afraid, sad) clearly. Only faces big enough to read.
        if !f.small {
            if let (Some(neg), Some(happy)) = (f.negative(), f.happy()) {
                if neg >= 0.5 {
                    s -= 1.5;
                    f.issues.push("nét mặt khó chịu".into());
                } else if neg >= 0.3 {
                    s -= 0.7;
                    f.issues.push("nét mặt hơi căng".into());
                }
                let lively = happy + f.expression(crate::faceid::SURPRISED).unwrap_or(0.0) * 0.5;
                s -= 0.5 * (1.0 - lively).clamp(0.0, 1.0);
            }
        }
        if f.body.as_ref().is_some_and(|b| b.hand_face) {
            s -= 1.5;
            f.issues.push("tay che mặt".into());
        }
        let hand = forced(i);
        f.by_hand = hand.is_some();
        f.p_closed = match hand {
            Some(c) => c as u8 as f32,
            None if f.eye_seen => book.p_closed(&f.eye_features()),
            None => 0.0,
        };
        if hand.is_none() {
            // Only where the eye patch is small: on a close face the network reads the lids well,
            // and the mesh misses eyes shut in a broad smile (the cheeks push its points up).
            if f.p_closed >= 0.2 && f.bbox[2] < MESH_OVER_NET && f.mesh_eyes_open() {
                f.p_closed = 0.15;
            } else if f.eye_p.is_some_and(|p| (0.4..=0.6).contains(&p)) && f.eye_open < 0.02 {
                // The network cannot tell (a coin toss) and the pixel measure found no iris at
                // all, as on a face in bright sun or half turned: nothing says the eyes are shut.
                f.p_closed = f.p_closed.min(0.29);
            }
            // A face a few metres away (guests walking in, a row on stage): the eye patch is a
            // couple of dozen pixels and wrong too often to throw the photo away on it. Only the
            // mesh seeing the lids shut, or Sơn, says it is a blink; otherwise it costs points.
            if f.p_closed >= 0.5 && f.bbox[2] < FAR_EYES && !f.mesh_eyes_shut() {
                f.p_closed = 0.45;
            }
        }
        f.closed = f.p_closed >= 0.5;
        if f.closed {
            s -= 6.0;
            f.issues.insert(0, "nhắm mắt".to_string());
        } else if hand.is_none() && f.p_closed >= 0.3 {
            s -= 2.0;
            f.issues.insert(0, "mắt lim dim".to_string());
        } else if f.eyes_down() {
            s -= 0.5;
            f.issues.insert(0, "mắt nhìn xuống".to_string());
        }
        f.score = s.clamp(0.0, 10.0);
    }
    let main: Vec<&FaceInfo> = faces.iter().filter(|f| f.main).collect();
    let mn = main.iter().map(|f| f.score).fold(10.0f32, f32::min);
    let avg = main.iter().map(|f| f.score).sum::<f32>() / main.len() as f32;
    let mut notes = vec![format!(
        "{} khuôn mặt{}",
        faces.len(),
        if faces.len() > main.len() { format!(" ({} mặt chính, còn lại ở xa)", main.len()) } else { String::new() }
    )];
    for (i, f) in main.iter().enumerate() {
        let lbl = if main.len() > 1 { format!("Người {}: ", i + 1) } else { String::new() };
        let mut body = if f.issues.is_empty() { "mắt mở, mặt nét, đủ sáng".to_string() } else { f.issues.join(", ") };
        if !f.small && f.happy().is_some_and(|h| h >= 0.6) {
            body.push_str(", cười tươi");
        }
        if let Some(b) = &f.body {
            if b.gesture >= 0.6 {
                body.push_str(", tay đang diễn tả");
            }
            if b.arms_crossed {
                body.push_str(", khoanh tay");
            }
            if !b.cut.is_empty() {
                body.push_str(&format!(", khung cắt ngang {}", b.cut.join(", ")));
            }
        }
        let tail = if f.small {
            " (mặt nhỏ, chưa kiểm tra mắt)"
        } else if f.by_hand {
            " (mắt: theo bạn sửa)"
        } else {
            ""
        };
        notes.push(format!("{lbl}{body}{tail}"));
    }
    let ec = {
        let (mut x, mut y) = (0f32, 0f32);
        for f in &main {
            x += (f.eyes[0].0 + f.eyes[1].0) / 2.0;
            y += (f.eyes[0].1 + f.eyes[1].1) / 2.0;
        }
        (x / main.len() as f32, y / main.len() as f32)
    };
    // Audience and crowd shots: someone always blinks. Only the two biggest faces (the ones a
    // viewer looks at) decide, and the score leans on the average rather than the worst face.
    let crowd = main.len() >= 5;
    let lead: Vec<&FaceInfo> = if crowd {
        let mut by_size = main.clone();
        by_size.sort_by(|a, b| (b.bbox[2] * b.bbox[3]).total_cmp(&(a.bbox[2] * a.bbox[3])));
        by_size.truncate(2);
        // A key person is always judged, wherever they stand.
        for f in &main {
            if f.key && !by_size.iter().any(|g| std::ptr::eq(*g, *f)) {
                by_size.push(f);
            }
        }
        by_size
    } else {
        main.clone()
    };
    if crowd {
        let blinks = main.iter().filter(|f| f.closed).count();
        if blinks > 0 && !lead.iter().any(|f| f.closed) {
            notes.push(format!("Ảnh đông người: {blinks} người ở xa nhắm mắt, không tính"));
        }
    }
    let score = if crowd { 0.3 * mn + 0.7 * avg } else { 0.6 * mn + 0.4 * avg };
    let bodies: Vec<(&crate::pose::Body, f32)> = faces.iter().filter_map(|f| f.body.as_ref().map(|b| (b, f.bbox[2]))).collect();
    let hands_meet = crate::pose::hands_meet(&bodies);
    if hands_meet {
        notes.push("Tay hai người chạm nhau: bắt tay, trao quà hoặc trao bằng".into());
    }
    People {
        hands_meet,
        score: Some(score.clamp(0.0, 10.0)),
        closed_eyes: lead.iter().any(|f| f.closed),
        blurred_face: lead.iter().any(|f| f.sharp < 4.0 || f.soft_eyes()),
        notes,
        eye_center: Some(ec),
        faces,
    }
}

/// Above this [`FaceInfo::pitch`] the head is clearly bowed (reading notes, looking at the floor).
pub const HEAD_DOWN: f32 = 0.2;

/// How far the head is bowed, from the eyes, nose tip and mouth corners. Measured along the
/// face's own up-down axis (so a tilted head does not count): facing the camera the nose tip
/// sits about 0.6 of the way from the eye line to the mouth; bowing pushes it towards the mouth,
/// raising the chin pulls it up towards the eyes.
pub fn head_pitch(re: (f32, f32), le: (f32, f32), nose: (f32, f32), rm: (f32, f32), lm: (f32, f32)) -> f32 {
    let (ux, uy) = (le.0 - re.0, le.1 - re.1);
    let iod = (ux * ux + uy * uy).sqrt().max(1.0);
    let (nx, ny) = (-uy / iod, ux / iod);
    let em = ((re.0 + le.0) / 2.0, (re.1 + le.1) / 2.0);
    let mm = ((rm.0 + lm.0) / 2.0, (rm.1 + lm.1) / 2.0);
    let dn = (nose.0 - em.0) * nx + (nose.1 - em.1) * ny;
    let dm = (mm.0 - em.0) * nx + (mm.1 - em.1) * ny;
    if dm < iod * 0.2 {
        // Landmarks folded together (extreme angle or a bad detection): no opinion.
        return 0.0;
    }
    (dn / dm - 0.6).clamp(-0.6, 0.6)
}

impl People {
    /// Share of the main faces whose eyes were judged open (1 when none could be judged).
    pub fn open_share(&self) -> f32 {
        let seen: Vec<&FaceInfo> = self.faces.iter().filter(|f| f.main && f.eye_seen).collect();
        if seen.is_empty() {
            return 1.0;
        }
        seen.iter().filter(|f| !f.closed).count() as f32 / seen.len() as f32
    }

    /// Share of the main faces looking at the camera (not turned away).
    pub fn facing_share(&self) -> f32 {
        let m: Vec<&FaceInfo> = self.faces.iter().filter(|f| f.main && !f.small).collect();
        if m.is_empty() {
            return 1.0;
        }
        m.iter().filter(|f| !f.turned).count() as f32 / m.len() as f32
    }

    /// Share of the main faces looking up (not bowed).
    pub fn up_share(&self) -> f32 {
        let m: Vec<&FaceInfo> = self.faces.iter().filter(|f| f.main && !f.small).collect();
        if m.is_empty() {
            return 1.0;
        }
        m.iter().filter(|f| !f.down).count() as f32 / m.len() as f32
    }

    /// The one person the photo is about (a speaker at the lectern, a portrait), if there is one.
    pub fn solo(&self) -> Option<&FaceInfo> {
        let mut m = self.faces.iter().filter(|f| f.main);
        match (m.next(), m.next()) {
            (Some(f), None) if !f.small => Some(f),
            _ => None,
        }
    }
}

/// Faces a viewer looks at in this photo (the ones whose closed eyes count), by face number.
pub fn lead_faces(p: &People) -> Vec<usize> {
    let main: Vec<usize> = (0..p.faces.len()).filter(|&i| p.faces[i].main).collect();
    if main.len() >= 5 {
        let mut m = main;
        m.sort_by(|&a, &b| {
            let (fa, fb) = (&p.faces[a], &p.faces[b]);
            (fb.bbox[2] * fb.bbox[3]).total_cmp(&(fa.bbox[2] * fa.bbox[3]))
        });
        m.truncate(2);
        m
    } else {
        main
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_one_anchor_and_suppresses_overlaps() {
        let size = 64;
        // stride 8 -> 8x8 = 64 anchors; strides 16/32 -> 16 and 4 anchors.
        let mk = |n: usize, k: usize| vec![0f32; n * k];
        let (mut cls8, mut obj8, mut box8, kps8) = (mk(64, 1), mk(64, 1), mk(64, 4), mk(64, 10));
        // anchor at row 2, col 3
        let idx = 2 * 8 + 3;
        cls8[idx] = 0.9;
        obj8[idx] = 0.9;
        box8[idx * 4..idx * 4 + 4].copy_from_slice(&[0.5, 0.5, (2.0f32).ln(), (2.0f32).ln()]);
        // a duplicate next to it with a lower score
        cls8[idx + 1] = 0.7;
        obj8[idx + 1] = 0.7;
        box8[(idx + 1) * 4..(idx + 1) * 4 + 4].copy_from_slice(&[-0.4, 0.5, (2.0f32).ln(), (2.0f32).ln()]);
        let (c16, o16, b16, k16) = (mk(16, 1), mk(16, 1), mk(16, 4), mk(16, 10));
        let (c32, o32, b32, k32) = (mk(4, 1), mk(4, 1), mk(4, 4), mk(4, 10));
        let heads = vec![
            Head { per_anchor: 1, data: &cls8 },
            Head { per_anchor: 1, data: &c16 },
            Head { per_anchor: 1, data: &c32 },
            Head { per_anchor: 1, data: &obj8 },
            Head { per_anchor: 1, data: &o16 },
            Head { per_anchor: 1, data: &o32 },
            Head { per_anchor: 4, data: &box8 },
            Head { per_anchor: 4, data: &b16 },
            Head { per_anchor: 4, data: &b32 },
            Head { per_anchor: 10, data: &kps8 },
            Head { per_anchor: 10, data: &k16 },
            Head { per_anchor: 10, data: &k32 },
        ];
        let f = decode_yunet(&heads, size, 0.5);
        assert_eq!(f.len(), 1);
        let f = f[0];
        assert!((f.x - 20.0).abs() < 1e-3 && (f.y - 12.0).abs() < 1e-3 && (f.w - 16.0).abs() < 1e-3, "{f:?}");
        assert!((f.score - 0.9).abs() < 1e-3);
    }

    /// Paint a face-like patch: skin, two eyes either open (dark iris disc) or closed (thin lash line).
    fn face_img(open: bool) -> RgbImage {
        let mut img = RgbImage::from_pixel(400, 400, image::Rgb([200, 160, 140]));
        for (ex, ey) in [(170.0f32, 180.0f32), (230.0, 180.0)] {
            for y in 160..200 {
                for x in (ex as i32 - 20)..(ex as i32 + 20) {
                    let (dx, dy) = (x as f32 - ex, y as f32 - ey);
                    let dark = if open { dx * dx + dy * dy < 7.0 * 7.0 } else { dy.abs() < 1.5 && dx.abs() < 13.0 };
                    if dark {
                        img.put_pixel(x as u32, y as u32, image::Rgb([40, 30, 30]));
                    }
                }
            }
        }
        img
    }

    #[test]
    fn soft_eyes_in_a_crisp_face_are_caught() {
        let mut f = FaceInfo { sharp: 7.6, eye_sharp: 0.7, ..Default::default() };
        assert!(f.soft_eyes());
        f.eye_sharp = 9.2;
        assert!(!f.soft_eyes());
        // Not measured (small face, older analysis), or the whole face soft: no opinion here.
        f.eye_sharp = 0.0;
        assert!(!f.soft_eyes());
        f.sharp = 3.1;
        f.eye_sharp = 2.0;
        assert!(!f.soft_eyes());
    }

    #[test]
    fn closed_eyes_are_caught_from_pixels() {
        let lm = [(170.0, 180.0), (230.0, 180.0), (200.0, 215.0), (180.0, 240.0), (220.0, 240.0)];
        let face = RawFace { x: 130.0, y: 120.0, w: 140.0, h: 170.0, score: 0.9, lm };
        for open in [true, false] {
            let img = face_img(open);
            let p = assess(&img, &Gray::from_rgb(&img), &[face]);
            assert_eq!(p.closed_eyes, !open, "open={open} ratio={}", p.faces[0].eye_open);
        }
    }

    #[test]
    fn the_mesh_overrules_the_eye_patch_on_guests_walking_in() {
        // Three guests at the door, faces 3 % of the frame: the eye network is sure two of them
        // blink (its patch sat on the brow). The mesh sees one with open eyes, one really blinking.
        let mk = |x: f32, blink: u8, lips: f32| {
            let mut shape = vec![0u8; 52];
            shape[crate::mesh::EYE_BLINK[0]] = blink;
            shape[crate::mesh::EYE_BLINK[1]] = blink;
            FaceInfo { bbox: [x, 0.3, 0.03, 0.05], main: true, eye_seen: true, eye_p: Some(0.99), eye_open: 0.1, eye_min: 0.05, mouth_open: 0.6, shape, lips, base: 9.0, ..Default::default() }
        };
        let book = crate::eyes::EyeBook::default();
        let p = judge(vec![mk(0.2, 40, 0.03), mk(0.5, 50, 0.04), mk(0.8, 50, 0.02)], &book, None);
        assert!(!p.closed_eyes, "{:?}", p.notes);
        assert!(p.faces.iter().all(|f| !f.closed && !f.eyes_down() && !f.mouth_bad), "{:?}", p.notes);
        let p = judge(vec![mk(0.2, 40, 0.03), mk(0.5, 190, 0.03)], &book, None);
        assert!(p.closed_eyes && p.faces[1].closed && !p.faces[0].closed);
        // A close face with the eyes shut in a broad smile: the mesh reads them open, the eye
        // network is right (tests/data/chan-dung-nham-mat.jpg: blink 0.19, network 0.99998).
        let mut near = mk(0.2, 49, 0.17);
        near.bbox[2] = 0.18;
        assert!(judge(vec![near], &book, None).closed_eyes);
        // No mesh reading on a face a few metres away: a lowered score, not a rejected photo.
        let mut f = mk(0.2, 0, 0.0);
        f.shape.clear();
        let p = judge(vec![f.clone()], &book, None);
        assert!(!p.closed_eyes && p.faces[0].issues.contains(&"mắt lim dim".to_string()), "{:?}", p.notes);
        // A closer face: the eye network still decides on its own.
        f.bbox[2] = 0.06;
        assert!(judge(vec![f.clone()], &book, None).closed_eyes);
        // ...unless it cannot tell and the pixels found no iris at all (HANU9130).
        f.eye_p = Some(0.5);
        f.eye_open = 0.0;
        f.eye_min = 0.0;
        assert!(!judge(vec![f], &book, None).closed_eyes);
    }
}

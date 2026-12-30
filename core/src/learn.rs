//! On-device learning from Sơn's own choices.
//!
//! Each event type ("cưới", "hội nghị", "sân khấu"…) has its own profile: a small logistic
//! regression over the measured scores. It trains in milliseconds on CPU and never leaves the
//! machine. Until a profile has seen enough decisions it stays silent and the rule-based score
//! is used unchanged.

use crate::analyze::Analysis;
use crate::visual;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Measured features stored with each sample.
pub const N_FEAT: usize = 38;
/// Features from the pictures themselves: how close a photo looks to the ones Sơn kept, and
/// to the ones he dropped (computed from the stored image vectors, not stored), once with the
/// MobileNet vectors and once with CLIP's ([`crate::clip`]).
pub const N_VIS: usize = 4;
/// Inputs of the model.
pub const N_ALL: usize = N_FEAT + N_VIS;
/// Photos with an image vector kept for comparison, shared fairly between shows.
const BANK_MAX: usize = 3000;
/// Samples whose picture-features are worked out during training (spread over all shows; the
/// rest count as neutral).
const VIS_TRAIN_MAX: usize = 2500;
/// Closest photos averaged for a picture-feature.
const TOP_K: usize = 5;
/// Decisions needed (with both kept and dropped photos) before the profile influences scores.
pub const MIN_SAMPLES: usize = 20;
/// Kept/dropped pairs of frames from the same shot before [`Profile::rank`] is used.
pub const MIN_PAIRS: usize = 15;
/// Pairs taken from one series at most (a long burst must not drown the others).
const RANK_PER_SERIES: usize = 12;
/// Measured features plus the learned look, for [`Profile::rank`].
pub const N_RANK: usize = N_FEAT + 1;
/// Series are split into this many folds by name: the look learned on the others is tried on one.
const RANK_FOLDS: usize = 5;
/// Held-out pairs needed before their share right is trusted over the training share.
const MIN_TEST_PAIRS: usize = 8;
/// Each class needs at least this many examples.
const MIN_CLASS: usize = 5;
/// A photo Sơn decided by hand teaches more than one he let the AI decide.
const MANUAL_WEIGHT: f32 = 3.0;
/// Stored decisions per event type. Beyond it, the biggest shows give up their oldest dropped
/// photos first, so ten old shows all keep teaching.
const MAX_SAMPLES: usize = 20000;
/// Published photos kept to compare looks with.
pub const MAX_REFS: usize = 4000;

/// Indices of `items` to keep so that at most `max` remain, shared fairly between groups: each
/// group keeps up to the same quota, and within a group `rank` decides (lower stays first).
fn fair_pick<T>(items: &[T], max: usize, group: impl Fn(&T) -> u32, rank: impl Fn(usize, &T) -> (u8, std::cmp::Reverse<usize>)) -> Vec<usize> {
    if items.len() <= max {
        return (0..items.len()).collect();
    }
    let mut by: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (i, it) in items.iter().enumerate() {
        by.entry(group(it)).or_default().push(i);
    }
    // Largest quota q with sum(min(size, q)) <= max.
    let sizes: Vec<usize> = by.values().map(Vec::len).collect();
    let (mut lo, mut hi) = (0usize, max);
    while lo < hi {
        let q = (lo + hi).div_ceil(2);
        if sizes.iter().map(|&n| n.min(q)).sum::<usize>() <= max {
            lo = q;
        } else {
            hi = q - 1;
        }
    }
    let mut keep = vec![];
    for (_, mut idx) in by {
        idx.sort_by_key(|&i| rank(i, &items[i]));
        idx.truncate(lo);
        keep.extend(idx);
    }
    keep.sort_unstable();
    keep
}

pub const FEATURE_NAMES: [&str; N_ALL] = [
    "Phơi sáng", "Độ nét", "Bố cục", "Màu sắc", "Nhiễu", "Người", "Có người", "Mắt nhắm", "Nghiêng (độ)", "Cháy sáng (%)", "Số khuôn mặt",
    "Miệng mở (khẩu hình)", "Mặt nghiêng", "Cỡ nhân vật chính", "Chủ thể ở điểm mạnh", "Chủ thể sát mép", "Độ sáng tổng",
    "Cúi đầu", "Người phát biểu cúi đầu", "Tỉ lệ người mở mắt",
    "Mọi người cúi đầu (trung bình)", "Người cúi đầu nhiều nhất", "Mọi người quay mặt đi (trung bình)", "Người quay mặt đi nhiều nhất",
    "Mọi người cười (trung bình)", "Người có nét mặt khó chịu nhất", "Nhân vật chính cười",
    "Đẹp tổng thể (mô hình thẩm mỹ)", "Khung cắt ngang khớp tay chân", "Tay che mặt", "Tay đang diễn tả, cử chỉ sống động",
    "Khoanh tay", "Người chính xoay người khỏi máy", "Tay hai người chạm nhau (bắt tay, trao quà)", "Nhân vật chính ngạc nhiên, đang nói",
    "Nét ở mắt nhân vật chính", "Đẹp tổng thể (CLIP, LAION)", "Trông như ảnh sự kiện chuyên nghiệp (CLIP)",
    "Nhìn giống ảnh bạn hay chọn", "Nhìn giống ảnh bạn hay bỏ", "CLIP: giống ảnh bạn hay chọn", "CLIP: giống ảnh bạn hay bỏ",
];

/// Values for features a sample saved by an older version doesn't have.
/// Features added after 27 are unknown (NaN) for older samples: training counts them as average.
const NEUTRAL: [f32; N_FEAT] = [
    5.0, 5.0, 5.0, 5.0, 5.0, 5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.46, 0.0, 0.0, 9.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
    f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN,
];

pub fn features(a: &Analysis) -> [f32; N_FEAT] {
    let s = &a.scores;
    // The person a viewer looks at: the biggest face.
    let lead = a.people.faces.iter().max_by(|x, y| (x.bbox[2] * x.bbox[3]).total_cmp(&(y.bbox[2] * y.bbox[3])));
    let has_people = s.people.is_some();
    // Everyone who matters in the frame (a group handed awards, a panel): who bows, who looks away.
    let main: Vec<&crate::faces::FaceInfo> = a.people.faces.iter().filter(|f| f.main && !f.small).collect();
    let mean = |v: &dyn Fn(&crate::faces::FaceInfo) -> f32| if main.is_empty() { 0.0 } else { main.iter().map(|f| v(f)).sum::<f32>() / main.len() as f32 };
    let worst = |v: &dyn Fn(&crate::faces::FaceInfo) -> f32| main.iter().map(|f| v(f)).fold(0.0f32, f32::max);
    let down = |f: &crate::faces::FaceInfo| f.pitch.max(0.0) * 10.0;
    let away = |f: &crate::faces::FaceInfo| f.yaw.abs().min(1.0) * 10.0;
    // Expression is only known for faces big enough to read; the others say nothing.
    let read: Vec<&crate::faces::FaceInfo> = main.iter().copied().filter(|f| f.happy().is_some()).collect();
    let smiles = if read.is_empty() { 0.0 } else { read.iter().filter_map(|f| f.happy()).sum::<f32>() / read.len() as f32 * 10.0 };
    let sour = read.iter().filter_map(|f| f.negative()).fold(0.0f32, f32::max) * 10.0;
    // Body language of the main people ([`crate::pose`]); without the pose model all zero.
    let bodies: Vec<&crate::pose::Body> = main.iter().filter_map(|f| f.body.as_ref()).collect();
    let cuts = bodies.iter().map(|b| b.cut.len()).sum::<usize>().min(4) as f32;
    let hand_face = bodies.iter().any(|b| b.hand_face) as u8 as f32;
    let gesture = bodies.iter().map(|b| b.gesture).fold(0.0f32, f32::max) * 10.0;
    let crossed = bodies.iter().any(|b| b.arms_crossed) as u8 as f32;
    let turned = lead.and_then(|f| f.body.as_ref()).map(|b| b.turned * 10.0).unwrap_or(f32::NAN);
    [
        s.exposure,
        s.sharp,
        s.comp,
        s.color,
        s.noise,
        s.people.unwrap_or(5.0),
        has_people as u8 as f32,
        a.people.closed_eyes as u8 as f32,
        if a.comp.horizon_found { a.comp.tilt_deg.abs().min(15.0) } else { 0.0 },
        (a.exposure.clip_hi * 100.0).min(30.0),
        (a.people.faces.len() as f32).min(12.0),
        lead.map(|f| f.mouth_open.min(0.6) * 10.0).unwrap_or(0.0),
        lead.map(|f| f.yaw.abs().min(1.0) * 10.0).unwrap_or(0.0),
        lead.map(|f| (f.bbox[2] * f.bbox[3]).sqrt() * 10.0).unwrap_or(0.0),
        a.comp.pos * 10.0,
        a.comp.border_pen.min(5.0),
        a.exposure.mean / 255.0,
        // Bowed head: whether it matters depends on the shot, so also alone in the frame
        // (a speaker at the lectern) versus with others (a candid moment).
        lead.map(|f| f.pitch.max(0.0) * 10.0).unwrap_or(0.0),
        a.people.solo().map(|f| f.pitch.max(0.0) * 10.0).unwrap_or(0.0),
        a.people.open_share() * 10.0,
        mean(&down),
        worst(&down),
        mean(&away),
        worst(&away),
        smiles,
        sour,
        lead.and_then(|f| f.happy()).unwrap_or(0.0) * 10.0,
        a.aesthetic.unwrap_or(f32::NAN),
        cuts,
        hand_face,
        gesture,
        crossed,
        turned,
        a.people.hands_meet as u8 as f32,
        lead.and_then(|f| f.expression(crate::faceid::SURPRISED)).unwrap_or(0.0) * 10.0,
        // Unknown (average) when the eyes were too small to measure.
        lead.map(|f| f.eye_sharp).filter(|&v| v > 0.0).unwrap_or(f32::NAN),
        crate::clip::aesthetic(&a.clip).unwrap_or(f32::NAN),
        crate::clip::pro_look(&a.clip).map(|v| v * 10.0).unwrap_or(f32::NAN),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sample {
    pub name: String,
    #[serde(with = "nan_vec")]
    pub f: Vec<f32>,
    pub keep: bool,
    /// What the app had decided before Sơn's choice (for the agreement rate).
    pub ai_keep: bool,
    /// Decided by hand (Chọn / Loại) rather than left to the AI.
    #[serde(default)]
    pub manual: bool,
    /// How the photo looks ([`visual`]); empty for samples from before image learning.
    #[serde(default, with = "crate::visual::hex", skip_serializing_if = "Vec::is_empty")]
    pub e: Vec<i8>,
    /// How the photo looks to CLIP ([`crate::clip`]); empty for samples from before CLIP.
    #[serde(default, with = "crate::visual::hex", skip_serializing_if = "Vec::is_empty")]
    pub c: Vec<i8>,
    /// Computer that made this choice (another machine's id when shared through Google Drive);
    /// `None` = this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// Picture-features worked out at the last full training (so a single click does not
    /// compare thousands of photos again).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "nan_vis")]
    pub v: Option<[f32; N_VIS]>,
    /// Frames of one shot share this tag (a burst, the same group shot again): which one Sơn
    /// kept among them teaches [`Profile::rank`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series: Option<String>,
    /// A photo published by the client (website, Facebook album): only used to compare looks
    /// ("photos like this get published"), never as a keep/drop decision of Sơn's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reference: bool,
    /// Sơn kept it for the moment (a feeling, a story), not because it is a good photo: never
    /// teaches what a good photo is, only what his moments look like ([`Profile::moment_like`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moment: bool,
}

impl Sample {
    pub fn new(name: String, a: &Analysis, keep: bool, ai_keep: bool, manual: bool) -> Self {
        Self { name, f: features(a).to_vec(), keep, ai_keep, manual, e: a.embed.clone(), c: a.clip.clone(), origin: None, v: None, series: None, reference: false, moment: false }
    }

    /// A published photo ([`Sample::reference`]).
    pub fn published(name: String, a: &Analysis) -> Self {
        Self { reference: true, ..Self::new(name, a, true, true, false) }
    }

    /// The show (folder) the photo came from: similar frames of the same show must not vouch
    /// for each other while training.
    fn show(&self) -> u32 {
        let p = Path::new(&self.name);
        crc32fast::hash(p.parent().unwrap_or(p).to_string_lossy().as_bytes())
    }
}

/// A photo to compare with.
#[derive(Debug, Clone)]
struct BankEntry {
    e: Vec<i8>,
    c: Vec<i8>,
    keep: bool,
    show: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub samples: Vec<Sample>,
    #[serde(with = "nan_vec")]
    pub w: Vec<f32>,
    #[serde(with = "nan_one")]
    pub b: f32,
    #[serde(with = "nan_vec")]
    pub mean: Vec<f32>,
    #[serde(with = "nan_vec")]
    pub std: Vec<f32>,
    pub trained_on: usize,
    /// Share of training decisions the model reproduces.
    #[serde(with = "nan_one")]
    pub accuracy: f32,
    /// Which samples the weights were trained on (to notice choices merged from another computer).
    #[serde(default)]
    pub fp: u64,
    /// Number of samples when picture-features were last all worked out again.
    #[serde(default)]
    pub vis_at: usize,
    /// Which frame of a series Sơn keeps: weights over the measured features (divided by
    /// `rscale`), learned from kept/dropped frames of the same shot.
    #[serde(default, with = "nan_vec")]
    pub rw: Vec<f32>,
    #[serde(default, with = "nan_vec")]
    pub rscale: Vec<f32>,
    /// Kept/dropped pairs it learned from, and the share it orders right.
    #[serde(default)]
    pub rank_pairs: usize,
    #[serde(default, with = "nan_one")]
    pub rank_acc: f32,
    /// Pairs held out to measure [`Profile::rank_acc`] (0: measured on the pairs it learned).
    #[serde(default)]
    pub rank_test: usize,
    /// Direction in CLIP space from the frames Sơn drops to those he keeps in a series (empty
    /// when the look does not help); weighted by the last entry of `rw`.
    #[serde(default, with = "nan_vec", skip_serializing_if = "Vec::is_empty")]
    pub rc: Vec<f32>,
    /// Settings the AI found by checking itself on the shows Sơn taught ([`crate::selftune`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tuned: Option<crate::selftune::Tuned>,
    /// This computer locked the taste: the other computers sharing it use it but do not teach it.
    #[serde(default)]
    pub locked: bool,
    /// Another computer locked this taste (its name): here it is used, never taught.
    #[serde(skip)]
    pub locked_by: Option<String>,
    #[serde(skip)]
    bank: Vec<BankEntry>,
}

impl Profile {
    pub fn new(name: &str) -> Self {
        Self { name: name.to_string(), ..Default::default() }
    }

    /// Bring samples saved by an older version up to the current feature set and retrain.
    pub fn upgrade(&mut self) {
        let mut changed = false;
        for s in &mut self.samples {
            if s.f.len() < N_FEAT {
                let k = s.f.len();
                s.f.extend_from_slice(&NEUTRAL[k..]);
                changed = true;
            }
            s.f.truncate(N_FEAT);
        }
        if changed || (self.w.len() != N_ALL && !self.samples.is_empty()) || (self.fp != self.fingerprint() && !self.samples.is_empty()) {
            self.w.clear();
            self.trained_on = 0;
            self.train();
        } else {
            self.build_bank();
            // Learned before the look could help choose within a series.
            if self.rank_pairs > 0 && self.rw.len() == N_FEAT {
                self.train_rank();
            }
        }
    }

    /// Cheap summary of the sample set.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = self.samples.len() as u64;
        for s in &self.samples {
            let x = crc32fast::hash(s.name.as_bytes()) as u64 ^ ((s.keep as u64) << 40) ^ ((!s.e.is_empty() as u64) << 41) ^ ((!s.c.is_empty() as u64) << 43) ^ ((s.series.is_some() as u64) << 42);
            h = h.wrapping_mul(0x100_0000_01b3).wrapping_add(x);
        }
        h
    }

    fn build_bank(&mut self) {
        let with: Vec<&Sample> = self.samples.iter().filter(|s| !s.moment && (visual::usable(&s.e) || crate::clip::usable(&s.c))).collect();
        // Every show keeps its share; inside a show, kept photos first, then the newest.
        let pick = fair_pick(&with, BANK_MAX, |s| s.show(), |i, s| (!s.keep as u8, std::cmp::Reverse(i)));
        self.bank = pick.into_iter().map(|i| with[i]).map(|s| BankEntry { e: s.e.clone(), c: s.c.clone(), keep: s.keep, show: s.show() }).collect();
    }

    /// [similarity to kept photos, similarity to dropped photos]; NaN where unknown.
    fn vis(&self, e: &[i8], c: &[i8], skip_show: Option<u32>) -> [f32; N_VIS] {
        let (ue, uc) = (visual::usable(e), crate::clip::usable(c));
        if !ue && !uc {
            return [f32::NAN; N_VIS];
        }
        let (mut kept, mut dropped, mut ckept, mut cdropped) = (vec![], vec![], vec![], vec![]);
        for b in &self.bank {
            if Some(b.show) == skip_show {
                continue;
            }
            if ue && visual::usable(&b.e) {
                let v = visual::similarity(e, &b.e);
                if b.keep {
                    kept.push(v);
                } else {
                    dropped.push(v);
                }
            }
            if uc && crate::clip::usable(&b.c) {
                let v = crate::clip::similarity(c, &b.c);
                if b.keep {
                    ckept.push(v);
                } else {
                    cdropped.push(v);
                }
            }
        }
        let top = |mut v: Vec<f32>| {
            if v.is_empty() {
                return f32::NAN;
            }
            v.sort_by(|a, b| b.total_cmp(a));
            let k = v.len().min(TOP_K);
            v[..k].iter().sum::<f32>() / k as f32
        };
        [top(kept), top(dropped), top(ckept), top(cdropped)]
    }

    /// Model inputs for a photo: measured features plus picture-features.
    fn inputs(&self, f: &[f32], e: &[i8], c: &[i8], skip_show: Option<u32>) -> [f32; N_ALL] {
        let mut x = [0f32; N_ALL];
        x[..N_FEAT].copy_from_slice(&f[..N_FEAT]);
        let v = self.vis(e, c, skip_show);
        x[N_FEAT..].copy_from_slice(&v);
        x
    }

    pub fn add(&mut self, mut s: Vec<Sample>) {
        // Locked on another computer: this one uses the taste without changing it.
        if self.locked_by.is_some() {
            return;
        }
        // What Sơn decided himself (by hand, or in a show he culled) is never replaced by what
        // the AI decided for the same photo later, e.g. when the learned show is opened again.
        let his: std::collections::HashSet<String> = self.samples.iter().filter(|x| x.manual).map(|x| x.name.clone()).collect();
        s.retain(|x| x.manual || !his.contains(&x.name));
        // A photo decided again replaces its earlier sample.
        let names: std::collections::HashSet<_> = s.iter().map(|x| x.name.clone()).collect();
        self.samples.retain(|x| !names.contains(&x.name));
        self.samples.append(&mut s);
        // Published photos: the newest ones, a bounded number.
        let refs = self.samples.iter().filter(|x| x.reference).count();
        if refs > MAX_REFS {
            let mut drop = refs - MAX_REFS;
            self.samples.retain(|x| {
                if x.reference && drop > 0 {
                    drop -= 1;
                    return false;
                }
                true
            });
        }
        if self.samples.len() > MAX_SAMPLES {
            // Hand choices and kept photos stay longest; the biggest shows shrink first.
            let keep = fair_pick(&self.samples, MAX_SAMPLES, |s| s.show(), |i, s| ((!s.keep as u8) + (!s.manual as u8), std::cmp::Reverse(i)));
            let mut it = keep.into_iter().peekable();
            let mut i = 0usize;
            self.samples.retain(|_| {
                let k = it.peek() == Some(&i);
                if k {
                    it.next();
                }
                i += 1;
                k
            });
        }
    }

    /// How often the app's own decision matched Sơn's, over the stored samples.
    pub fn agreement(&self) -> Option<f32> {
        if self.samples.is_empty() {
            return None;
        }
        let his: Vec<&Sample> = self.samples.iter().filter(|s| !s.reference).collect();
        if his.is_empty() {
            return None;
        }
        Some(his.iter().filter(|s| s.keep == s.ai_keep).count() as f32 / his.len() as f32)
    }

    pub fn ready(&self) -> bool {
        self.trained_on >= MIN_SAMPLES && self.w.len() == N_ALL
    }

    /// Published photos learned to compare looks with.
    pub fn reference_count(&self) -> usize {
        self.samples.iter().filter(|s| s.reference).count()
    }

    /// Full-batch gradient descent with L2; tiny data, so this is instant. Published photos go
    /// into the photos compared with, not into the decisions learned.
    pub fn train(&mut self) -> bool {
        self.build_bank();
        let refs: Vec<Sample> = {
            let all = std::mem::take(&mut self.samples);
            let (refs, his): (Vec<Sample>, Vec<Sample>) = all.into_iter().partition(|s| s.reference);
            self.samples = his;
            refs
        };
        // Moments he kept for their feeling would teach that a soft or dark photo is good.
        let moments: Vec<Sample> = {
            let all = std::mem::take(&mut self.samples);
            let (m, his): (Vec<Sample>, Vec<Sample>) = all.into_iter().partition(|s| s.moment);
            self.samples = his;
            m
        };
        let ok = self.train_decisions();
        self.samples.extend(moments);
        self.samples.extend(refs);
        if ok {
            self.fp = self.fingerprint();
        }
        ok
    }

    fn train_decisions(&mut self) -> bool {
        self.train_rank();
        let n = self.samples.len();
        let pos = self.samples.iter().filter(|s| s.keep).count();
        if n < MIN_SAMPLES || pos < MIN_CLASS || n - pos < MIN_CLASS {
            return false;
        }
        // Picture-features of each sample, compared only with other shows; with many samples, a
        // fair share of every show.
        let vis_set: std::collections::HashSet<usize> =
            fair_pick(&self.samples, VIS_TRAIN_MAX, |s| s.show(), |i, s| (!(visual::usable(&s.e) || crate::clip::usable(&s.c)) as u8, std::cmp::Reverse(i))).into_iter().collect();
        // Work everything out again when the photos to compare with changed a lot (a show was
        // learned, another computer's choices arrived); otherwise reuse and only add new ones.
        let full = self.vis_at == 0 || n > self.vis_at + self.vis_at / 10 + 50 || n + n / 10 + 50 < self.vis_at;
        if full {
            self.vis_at = n;
        }
        let vis: Vec<Option<[f32; N_VIS]>> = self
            .samples
            .par_iter()
            .enumerate()
            .map(|(i, s)| {
                if !vis_set.contains(&i) {
                    return None;
                }
                match (full, s.v) {
                    (false, Some(v)) => Some(v),
                    _ => Some(self.vis(&s.e, &s.c, Some(s.show()))),
                }
            })
            .collect();
        for (s, v) in self.samples.iter_mut().zip(&vis) {
            s.v = *v;
        }
        let raw: Vec<[f32; N_ALL]> = self
            .samples
            .iter()
            .map(|s| {
                let mut x = [0f32; N_ALL];
                x[..N_FEAT].copy_from_slice(&s.f[..N_FEAT]);
                x[N_FEAT..].copy_from_slice(&s.v.unwrap_or([f32::NAN; N_VIS]));
                x
            })
            .collect();
        // Unknown values (old samples, nothing to compare with) count as average.
        let mut mean = vec![0f32; N_ALL];
        let mut cnt = [0usize; N_ALL];
        for r in &raw {
            for k in 0..N_ALL {
                if r[k].is_finite() {
                    mean[k] += r[k];
                    cnt[k] += 1;
                }
            }
        }
        for k in 0..N_ALL {
            mean[k] = if cnt[k] > 0 { mean[k] / cnt[k] as f32 } else { 0.0 };
        }
        let raw: Vec<[f32; N_ALL]> = raw.into_iter().map(|mut r| {
            for k in 0..N_ALL {
                if !r[k].is_finite() {
                    r[k] = mean[k];
                }
            }
            r
        }).collect();
        let mut std = vec![0f32; N_ALL];
        for r in &raw {
            for k in 0..N_ALL {
                std[k] += (r[k] - mean[k]).powi(2) / n as f32;
            }
        }
        for v in &mut std {
            *v = v.sqrt().max(1e-3);
        }
        let x: Vec<Vec<f32>> = raw.iter().map(|r| (0..N_ALL).map(|k| (r[k] - mean[k]) / std[k]).collect()).collect();
        let y: Vec<f32> = self.samples.iter().map(|s| s.keep as u8 as f32).collect();
        // Balance classes so a shoot with 90 % rejects does not teach "reject everything".
        let sw: Vec<f32> = self.samples.iter().map(|s| if s.manual { MANUAL_WEIGHT } else { 1.0 }).collect();
        let tot: f32 = sw.iter().sum();
        let tp: f32 = self.samples.iter().zip(&sw).filter(|(s, _)| s.keep).map(|(_, w)| w).sum();
        let wp = tot / (2.0 * tp);
        let wn = tot / (2.0 * (tot - tp));
        // A single new choice: start from the current weights, a few steps are enough.
        let warm = !full && self.w.len() == N_ALL;
        let (mut w, mut b) = if warm { (self.w.clone(), self.b) } else { (vec![0f32; N_ALL], 0f32) };
        let (lr, l2) = (0.3f32, 0.01f32);
        for _ in 0..if warm { 120 } else { 600 } {
            let (gw, gb) = x
                .par_iter()
                .zip(&y)
                .zip(&sw)
                .with_min_len(512)
                .fold(
                    || ([0f32; N_ALL], 0f32),
                    |(mut gw, mut gb), ((xi, &yi), &si)| {
                        let z = b + xi.iter().zip(&w).map(|(a, c)| a * c).sum::<f32>();
                        let p = 1.0 / (1.0 + (-z).exp());
                        let e = (p - yi) * si * if yi > 0.5 { wp } else { wn };
                        for k in 0..N_ALL {
                            gw[k] += e * xi[k];
                        }
                        gb += e;
                        (gw, gb)
                    },
                )
                .reduce(
                    || ([0f32; N_ALL], 0f32),
                    |(mut a, ab), (c, cb)| {
                        for k in 0..N_ALL {
                            a[k] += c[k];
                        }
                        (a, ab + cb)
                    },
                );
            for k in 0..N_ALL {
                w[k] -= lr * (gw[k] / tot + l2 * w[k]);
            }
            b -= lr * gb / tot;
        }
        let correct = x
            .iter()
            .zip(&y)
            .filter(|(xi, &yi)| {
                let z = b + xi.iter().zip(&w).map(|(a, c)| a * c).sum::<f32>();
                (z > 0.0) == (yi > 0.5)
            })
            .count();
        self.w = w;
        self.b = b;
        self.mean = mean;
        self.std = std;
        self.trained_on = n;
        self.accuracy = correct as f32 / n as f32;
        self.fp = self.fingerprint();
        true
    }

    /// Learn which frame of a series Sơn keeps. Every kept frame is compared with the dropped
    /// frames of the same shot (at least one of the two decided by him): what differs between
    /// them (head up or bowed, eyes, looking at the camera, mouth…) is what he chooses on.
    ///
    /// Besides the measured numbers, how the two frames look to CLIP is compared too: the
    /// direction from dropped to kept frames in CLIP space carries what no rule measures (a
    /// gesture, a pose, an expression he likes). That direction is learned on the other series
    /// only (cross-fitted), and it is used only when it orders series it has never seen better
    /// than the measured numbers alone; [`Profile::rank_acc`] is that held-out share.
    fn train_rank(&mut self) {
        let mut by: HashMap<&str, Vec<&Sample>> = HashMap::new();
        for s in &self.samples {
            if let Some(t) = &s.series {
                by.entry(t.as_str()).or_default().push(s);
            }
        }
        let mut tags: Vec<&str> = by.keys().copied().collect();
        tags.sort_unstable();
        let mut pairs: Vec<RankPair> = vec![];
        for t in tags {
            let g = &by[t];
            let fold = (crc32fast::hash(t.as_bytes()) % RANK_FOLDS as u32) as usize;
            let mut n = 0;
            for k in g.iter().filter(|s| s.keep) {
                for d in g.iter().filter(|s| !s.keep && (s.manual || k.manual)) {
                    if n >= RANK_PER_SERIES {
                        break;
                    }
                    let mut x = [0f32; N_FEAT];
                    for i in 0..N_FEAT {
                        x[i] = k.f.get(i).copied().unwrap_or(NEUTRAL[i]) - d.f.get(i).copied().unwrap_or(NEUTRAL[i]);
                        if !x[i].is_finite() {
                            x[i] = 0.0;
                        }
                    }
                    let c = (crate::clip::usable(&k.c) && crate::clip::usable(&d.c)).then(|| {
                        let mut c = [0f32; crate::clip::DIM];
                        for (j, v) in c.iter_mut().enumerate() {
                            *v = (k.c[j] as f32 - d.c[j] as f32) / 127.0;
                        }
                        c
                    });
                    pairs.push(RankPair { x, c, fold });
                    n += 1;
                }
            }
        }
        self.rank_pairs = pairs.len();
        if pairs.len() < MIN_PAIRS {
            self.rw.clear();
            self.rscale.clear();
            self.rc.clear();
            self.rank_acc = 0.0;
            return;
        }
        // CLIP direction for each fold, learned without that fold's series.
        let clip_pairs = pairs.iter().filter(|p| p.c.is_some()).count();
        let use_clip = clip_pairs >= MIN_PAIRS;
        let dirs: Vec<Option<Vec<f32>>> = (0..RANK_FOLDS).map(|f| if use_clip { clip_direction(pairs.iter().filter(|p| p.fold != f)) } else { None }).collect();
        let crossed: Vec<f32> = pairs.iter().map(|p| match (&p.c, &dirs[p.fold]) {
            (Some(c), Some(d)) => dot(c, d),
            _ => 0.0,
        }).collect();
        let rows = |clip: bool, keep: &dyn Fn(usize) -> bool| -> Vec<[f32; N_RANK]> {
            pairs
                .iter()
                .enumerate()
                .filter(|(i, _)| keep(*i))
                .map(|(i, p)| {
                    let mut r = [0f32; N_RANK];
                    r[..N_FEAT].copy_from_slice(&p.x);
                    if clip {
                        r[N_FEAT] = crossed[i];
                    }
                    r
                })
                .collect()
        };
        // Held out: series of fold 0 are never seen while training.
        let test_n = pairs.iter().filter(|p| p.fold == 0).count();
        let held = |clip: bool| -> Option<f32> {
            if test_n < MIN_TEST_PAIRS || pairs.len() - test_n < MIN_PAIRS {
                return None;
            }
            let train = rows(clip, &|i| pairs[i].fold != 0);
            let test = rows(clip, &|i| pairs[i].fold == 0);
            let (w, scale) = fit_rank(&train);
            Some(test.iter().filter(|x| score(x, &w, &scale) > 0.0).count() as f32 / test.len() as f32)
        };
        let plain = held(false);
        let with_clip = if use_clip { held(true) } else { None };
        let clip = match (plain, with_clip) {
            (Some(a), Some(b)) => b > a,
            _ => false,
        };
        let all = rows(clip, &|_| true);
        let (w, scale) = fit_rank(&all);
        let trained = all.iter().filter(|x| score(x, &w, &scale) > 0.0).count() as f32 / all.len() as f32;
        // The share it orders right on series it never saw, when there are enough to tell.
        self.rank_acc = (if clip { with_clip } else { plain }).unwrap_or(trained);
        self.rank_test = test_n;
        self.rw = w.to_vec();
        self.rscale = scale.to_vec();
        self.rc = if clip { clip_direction(pairs.iter()).unwrap_or_default() } else { vec![] };
    }

    /// How much Sơn would prefer this frame within its series, in log-odds: only differences
    /// between frames of one shot mean anything. None until enough series are learned. `c` is
    /// the frame's CLIP vector (empty if unknown).
    pub fn rank(&self, f: &[f32; N_FEAT], c: &[i8]) -> Option<f32> {
        let n = self.rw.len();
        if !(n == N_FEAT || n == N_RANK) || self.rscale.len() != n {
            return None;
        }
        let mut r: f32 = (0..N_FEAT).filter(|&k| f[k].is_finite()).map(|k| f[k] / self.rscale[k] * self.rw[k]).sum();
        if n == N_RANK && self.rc.len() == crate::clip::DIM && crate::clip::usable(c) {
            let look: f32 = self.rc.iter().zip(c).map(|(w, &v)| w * v as f32 / 127.0).sum();
            r += look / self.rscale[N_FEAT] * self.rw[N_FEAT];
        }
        Some(r)
    }

    /// The learned look (CLIP) helps decide which frame of a series Sơn keeps.
    pub fn rank_uses_look(&self) -> bool {
        self.rw.len() == N_RANK && !self.rc.is_empty() && self.rw[N_FEAT] != 0.0
    }

    /// Photos Sơn kept for the moment.
    pub fn moment_count(&self) -> usize {
        self.samples.iter().filter(|s| s.moment).count()
    }

    /// How much this photo looks like the moments Sơn kept (CLIP, −1…1: the mean of the two
    /// closest). None without a CLIP vector or before two moments are learned.
    pub fn moment_like(&self, c: &[i8]) -> Option<f32> {
        if !crate::clip::usable(c) {
            return None;
        }
        let mut sims: Vec<f32> = self.samples.iter().filter(|s| s.moment && crate::clip::usable(&s.c)).map(|s| crate::clip::similarity(c, &s.c)).collect();
        if sims.len() < 2 {
            return None;
        }
        sims.sort_by(|a, b| b.total_cmp(a));
        Some((sims[0] + sims[1]) / 2.0)
    }

    /// Choices Sơn made by hand.
    pub fn manual_count(&self) -> usize {
        self.samples.iter().filter(|s| s.manual).count()
    }

    /// How much the learned taste weighs against the fixed rules. Sơn's own taste is meant to
    /// lead (his words, 2026-11-03): it starts at half the score once 20 choices are in and grows
    /// with his hand-made choices and with how well the model reproduces them, up to 95 %.
    pub fn trust(&self, base: f32) -> f32 {
        if !self.ready() {
            return 0.0;
        }
        let grow = (self.manual_count() as f32 / 80.0).min(1.0) * 0.45;
        ((base.max(0.5) + grow) * (0.6 + 0.4 * self.accuracy)).clamp(0.0, 0.95)
    }

    /// Probability that Sơn keeps this photo, once the profile is trained. `e` is the photo's
    /// image vector (empty if unknown).
    pub fn predict(&self, f: &[f32; N_FEAT], e: &[i8]) -> Option<f32> {
        self.predict_with(f, e, &[])
    }

    /// [`Profile::predict`] with the photo's CLIP vector too (empty if unknown).
    pub fn predict_with(&self, f: &[f32; N_FEAT], e: &[i8], c: &[i8]) -> Option<f32> {
        if !self.ready() {
            return None;
        }
        let x = self.inputs(f, e, c, None);
        let z = self.b + (0..N_ALL).map(|k| if x[k].is_finite() { (x[k] - self.mean[k]) / self.std[k] * self.w[k] } else { 0.0 }).sum::<f32>();
        Some(1.0 / (1.0 + (-z).exp()))
    }

    /// Photos with an image vector, i.e. what the AI can compare by look.
    pub fn seen_count(&self) -> usize {
        self.samples.iter().filter(|s| visual::usable(&s.e)).count()
    }

    /// Plain-language summary of what the profile has learned, strongest first.
    pub fn explain(&self) -> Vec<String> {
        if !self.ready() {
            return vec![format!("Cần ít nhất {MIN_SAMPLES} lựa chọn (ít nhất {MIN_CLASS} giữ và {MIN_CLASS} bỏ) để bắt đầu học, hiện có {}", self.samples.len())];
        }
        let mut idx: Vec<usize> = (0..N_ALL).collect();
        idx.sort_by(|&a, &b| self.w[b].abs().total_cmp(&self.w[a].abs()));
        let mut out: Vec<String> = idx
            .into_iter()
            .take(4)
            .map(|k| format!("{}: {}", FEATURE_NAMES[k], if self.w[k] > 0.0 { "càng cao càng hay được giữ" } else { "càng cao càng hay bị bỏ" }))
            .collect();
        if self.rw.len() >= N_FEAT {
            let mut r: Vec<usize> = (0..N_FEAT).collect();
            r.sort_by(|&a, &b| self.rw[b].abs().total_cmp(&self.rw[a].abs()));
            let top: Vec<String> = r
                .into_iter()
                .take(3)
                .map(|k| format!("{} {}", FEATURE_NAMES[k].to_lowercase(), if self.rw[k] > 0.0 { "cao hơn" } else { "thấp hơn" }))
                .collect();
            let look = if self.rank_uses_look() { ", và dáng, cử chỉ, nét mặt giống những tấm bạn đã giữ" } else { "" };
            let how = if self.rank_test > 0 { format!("đoán đúng {:.0}% ở những loạt nó chưa học", self.rank_acc * 100.0) } else { format!("đoán đúng {:.0}%", self.rank_acc * 100.0) };
            out.push(format!("Trong một loạt ảnh cùng cảnh ({} cặp giữ/bỏ, {how}), bạn hay chọn tấm có: {}{look}", self.rank_pairs, top.join(", ")));
        }
        let refs = self.reference_count();
        if refs > 0 {
            out.push(format!("Đã xem {refs} ảnh khách đã đăng (website, Facebook): ảnh giống kiểu được đăng thì được cộng điểm"));
        }
        if let Some(t) = &self.tuned {
            out.extend(t.summary());
        }
        out
    }
}

/// Kept minus dropped frame of one series.
struct RankPair {
    x: [f32; N_FEAT],
    c: Option<[f32; crate::clip::DIM]>,
    fold: usize,
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Mean difference kept − dropped in CLIP space, each dimension divided by how much it varies
/// (a diagonal discriminant: cheap enough to learn again on every click), unit length.
fn clip_direction<'a>(pairs: impl Iterator<Item = &'a RankPair>) -> Option<Vec<f32>> {
    let mut sum = vec![0f64; crate::clip::DIM];
    let mut sq = vec![0f64; crate::clip::DIM];
    let mut n = 0usize;
    for c in pairs.filter_map(|p| p.c.as_ref()) {
        for j in 0..crate::clip::DIM {
            sum[j] += c[j] as f64;
            sq[j] += (c[j] as f64) * (c[j] as f64);
        }
        n += 1;
    }
    if n < 5 {
        return None;
    }
    let m = n as f64;
    let mut d: Vec<f32> = (0..crate::clip::DIM).map(|j| (sum[j] / m / (sq[j] / m + 1e-4)) as f32).collect();
    let len = dot(&d, &d).sqrt();
    if !(len > 1e-6) {
        return None;
    }
    for v in &mut d {
        *v /= len;
    }
    Some(d)
}

/// Logistic on differences without a bias: P(kept frame beats dropped) = σ(w·Δ/scale).
fn fit_rank(x: &[[f32; N_RANK]]) -> ([f32; N_RANK], [f32; N_RANK]) {
    let m = x.len().max(1) as f32;
    let scale: [f32; N_RANK] = std::array::from_fn(|i| (x.iter().map(|d| d[i] * d[i]).sum::<f32>() / m).sqrt().max(1e-3));
    let xs: Vec<[f32; N_RANK]> = x.iter().map(|d| std::array::from_fn(|i| d[i] / scale[i])).collect();
    let mut w = [0f32; N_RANK];
    let (lr, l2) = (0.5f32, 0.02f32);
    for _ in 0..500 {
        let mut g = [0f32; N_RANK];
        for xi in &xs {
            let z: f32 = xi.iter().zip(&w).map(|(a, b)| a * b).sum();
            let e = 1.0 / (1.0 + (-z).exp()) - 1.0;
            for k in 0..N_RANK {
                g[k] += e * xi[k];
            }
        }
        for k in 0..N_RANK {
            w[k] -= lr * (g[k] / m + l2 * w[k]);
        }
    }
    (w, scale)
}

fn score(x: &[f32; N_RANK], w: &[f32; N_RANK], scale: &[f32; N_RANK]) -> f32 {
    (0..N_RANK).map(|k| x[k] / scale[k] * w[k]).sum()
}

/// One computer's own choices for one profile, in the shared Google Drive folder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedFile {
    pub profile: String,
    pub machine: String,
    /// Computer name, for people.
    pub label: String,
    pub samples: Vec<Sample>,
    /// The owner locked this taste ([`Profile::locked`]).
    pub locked: bool,
}

/// A folder (on Google Drive) where several computers share what they learned. Each computer
/// writes only its own file, so the Drive app never has two edits of one file to reconcile.
#[derive(Debug, Clone)]
pub struct Shared {
    pub dir: PathBuf,
    pub machine: String,
    pub label: String,
}

/// Shared files already read, by path: (modified time, content).
static SHARED_CACHE: Mutex<Option<HashMap<PathBuf, (std::time::SystemTime, SharedFile)>>> = Mutex::new(None);

impl Shared {
    fn folder(&self, profile: &str) -> PathBuf {
        self.dir.join(slug(profile))
    }

    fn own_file(&self, profile: &str) -> PathBuf {
        let label: String = self.label.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(24).collect();
        self.folder(profile).join(format!("{label}-{}.json", &self.machine[..self.machine.len().min(8)]))
    }

    /// Other computers' files for a profile.
    fn others(&self, profile: &str) -> Vec<SharedFile> {
        let Ok(rd) = std::fs::read_dir(self.folder(profile)) else { return vec![] };
        let mut cache = SHARED_CACHE.lock().unwrap();
        let cache = cache.get_or_insert_with(HashMap::new);
        let mut out = vec![];
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "json") {
                continue;
            }
            let Ok(t) = e.metadata().and_then(|m| m.modified()) else { continue };
            let f = match cache.get(&p) {
                Some((ct, f)) if *ct == t => f.clone(),
                _ => {
                    let Some(f) = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice::<SharedFile>(&b).ok()) else { continue };
                    cache.insert(p.clone(), (t, f.clone()));
                    f
                }
            };
            if f.machine != self.machine && !f.machine.is_empty() {
                out.push(f);
            }
        }
        out
    }

    fn profiles(&self) -> Vec<String> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return vec![] };
        rd.flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|d| {
                let f = std::fs::read_dir(d.path()).ok()?.flatten().find(|e| e.path().extension().is_some_and(|x| x == "json"))?;
                let sf: SharedFile = serde_json::from_slice(&std::fs::read(f.path()).ok()?).ok()?;
                Some(sf.profile)
            })
            .collect()
    }

    fn write(&self, p: &Profile) -> std::io::Result<()> {
        let mine: Vec<Sample> = p.samples.iter().filter(|s| s.origin.as_deref().is_none_or(|o| o == self.machine)).cloned().collect();
        let f = SharedFile { profile: p.name.clone(), machine: self.machine.clone(), label: self.label.clone(), samples: mine, locked: p.locked };
        let path = self.own_file(&p.name);
        std::fs::create_dir_all(path.parent().unwrap())?;
        let body = serde_json::to_vec(&f)?;
        // Unchanged: don't touch the file, so Drive has nothing to upload.
        if std::fs::read(&path).ok().as_deref() == Some(&body[..]) {
            return Ok(());
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, body)?;
        std::fs::rename(tmp, path)
    }
}

fn slug(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect()
}

/// Profiles live as JSON files in the app's data folder, optionally shared with other
/// computers through [`Shared`].
pub struct Store {
    pub dir: PathBuf,
    pub shared: Option<Shared>,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), shared: None }
    }

    pub fn with_shared(mut self, shared: Option<Shared>) -> Self {
        self.shared = shared;
        self
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(format!("profile-{}.json", slug(name)))
    }

    /// This computer's profile with the other computers' choices merged in, trained.
    pub fn load(&self, name: &str) -> Profile {
        let path = self.file(name);
        let mut p: Profile = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| {
                // Never let the next save overwrite what could not be read: keep a copy aside.
                let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                let _ = std::fs::copy(&path, path.with_extension(format!("unreadable-{secs}.json")));
                Profile::new(name)
            }),
            Err(_) => Profile::new(name),
        };
        if let Some(sh) = &self.shared {
            for f in sh.others(name) {
                if f.locked && !p.locked {
                    p.locked_by = Some(if f.label.is_empty() { "máy khác".into() } else { f.label.clone() });
                }
                p.samples.retain(|s| s.origin.as_deref() != Some(f.machine.as_str()));
                let mut theirs = f.samples;
                for s in &mut theirs {
                    s.origin = Some(f.machine.clone());
                }
                // The same photo decided on both computers: the shared copy wins.
                let names: std::collections::HashSet<_> = theirs.iter().map(|x| x.name.clone()).collect();
                p.samples.retain(|s| !names.contains(&s.name) || s.origin.is_some());
                p.samples.extend(theirs);
            }
        }
        let fp = p.fp;
        p.upgrade();
        if p.fp != fp {
            let _ = self.save_local(&p);
        }
        p
    }

    fn save_local(&self, p: &Profile) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.file(&p.name).with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(p)?)?;
        std::fs::rename(tmp, self.file(&p.name))
    }

    pub fn save(&self, p: &Profile) -> std::io::Result<()> {
        self.save_local(p)?;
        if let Some(sh) = &self.shared {
            // Drive may be offline or not mounted: the local copy is what counts.
            let _ = sh.write(p);
        }
        Ok(())
    }

    /// Save after a single click: the shared file (several MB once old shows are learned)
    /// is rewritten at most every two minutes, so Drive is not uploading on every click.
    /// Returns false when the shared copy was left for later ([`Store::save`] it then).
    pub fn save_quick(&self, p: &Profile) -> std::io::Result<bool> {
        self.save_local(p)?;
        let Some(sh) = &self.shared else { return Ok(true) };
        let fresh = std::fs::metadata(sh.own_file(&p.name))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < std::time::Duration::from_secs(120));
        if fresh {
            return Ok(false);
        }
        let _ = sh.write(p);
        Ok(true)
    }

    pub fn list(&self) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(&self.dir)
            .map(|rd| {
                rd.filter_map(|e| {
                    let p = e.ok()?.path();
                    let b = std::fs::read(&p).ok()?;
                    let prof: Profile = serde_json::from_slice(&b).ok()?;
                    Some(prof.name)
                })
                .collect()
            })
            .unwrap_or_default();
        if let Some(sh) = &self.shared {
            for n in sh.profiles() {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
        }
        out
    }
}

pub fn default_dir(base: &Path) -> PathBuf {
    base.join("ai-profiles")
}

#[cfg(test)]
mod tests {

    /// Frames of a series that measure the same: only how they look (a pose, a gesture) tells
    /// the kept one from the dropped ones. The look must be learned, checked on series it never
    /// saw, and order new frames.
    #[test]
    fn learns_the_look_he_keeps_within_a_series() {
        let dim = crate::clip::DIM;
        // A random-looking CLIP vector per frame, plus a hidden "gesture" direction he likes.
        let noise = |seed: u32, j: usize| -> f32 { ((crc32fast::hash(&[seed.to_le_bytes(), (j as u32).to_le_bytes()].concat()) % 2001) as f32 / 1000.0 - 1.0) * 0.5 };
        let liked = |j: usize| if j % 7 == 0 { 0.6 } else { 0.0 };
        let vec_of = |seed: u32, like: bool| -> Vec<i8> {
            let v: Vec<f32> = (0..dim).map(|j| noise(seed, j) + if like { liked(j) } else { 0.0 }).collect();
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            v.iter().map(|x| (x / n * 127.0 * 8.0).clamp(-127.0, 127.0) as i8).collect()
        };
        let mut p = Profile::new("x");
        let mut samples = vec![];
        for n in 0..40u32 {
            for k in 0..3u32 {
                let keep = k == n % 3;
                let c = vec_of(n * 10 + k, keep);
                samples.push(Sample { name: format!("/show{}/s{n}-{k}.jpg", n % 4), f: NEUTRAL.to_vec(), keep, ai_keep: false, manual: true, e: vec![], c, origin: None, v: None, series: Some(format!("/show{}/s{n}-0.jpg", n % 4)), reference: false, moment: false });
            }
        }
        p.add(samples);
        p.train();
        assert!(p.rank_pairs >= 60, "{}", p.rank_pairs);
        assert!(p.rank_uses_look(), "the look decides here");
        assert!(p.rank_test >= MIN_TEST_PAIRS && p.rank_acc > 0.8, "held out {} pairs, {}", p.rank_test, p.rank_acc);
        // New frames of one shot: the one with the gesture he likes ranks first.
        let r: Vec<f32> = (0..3).map(|k| p.rank(&NEUTRAL, &vec_of(9000 + k, k == 1)).unwrap()).collect();
        assert!(r[1] > r[0] && r[1] > r[2], "{r:?}");
        // Without CLIP the measured numbers still rank (nothing to tell apart here).
        assert!(p.rank(&NEUTRAL, &[]).is_some());
        // Looks that mean nothing are not used.
        let mut q = Profile::new("y");
        let mut s2 = vec![];
        for n in 0..40u32 {
            for k in 0..3u32 {
                let keep = k == n % 3;
                let mut f = NEUTRAL.to_vec();
                f[0] = if keep { 8.0 } else { 6.0 } + (n % 5) as f32 * 0.1;
                s2.push(Sample { name: format!("/show{}/t{n}-{k}.jpg", n % 4), f, keep, ai_keep: false, manual: true, e: vec![], c: vec_of(n * 10 + k, false), origin: None, v: None, series: Some(format!("/show{}/t{n}-0.jpg", n % 4)), reference: false, moment: false });
            }
        }
        q.add(s2);
        q.train();
        assert!(q.rank_acc > 0.9, "{}", q.rank_acc);
    }
    #[test]
    fn a_profile_with_unknown_values_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        let mut p = Profile::new("Sự kiện chung");
        let mut f = vec![5.0; N_FEAT];
        f[3] = f32::NAN;
        p.samples.push(Sample { name: "/a/1.jpg".into(), f, keep: true, ai_keep: true, manual: true, e: vec![], c: vec![], origin: None, v: Some([0.8, f32::NAN, f32::NAN, f32::NAN]), series: Some("/a/1.jpg".into()), reference: false, moment: false });
        p.b = f32::NAN;
        store.save(&p).unwrap();
        let q = store.load("Sự kiện chung");
        assert_eq!(q.samples.len(), 1);
        assert!(q.samples[0].f[3].is_nan() && q.samples[0].v.unwrap()[1].is_nan() && q.samples[0].v.unwrap()[0] == 0.8);
        // A file that can't be read is kept aside, not overwritten.
        std::fs::write(store.file("x"), b"{broken").unwrap();
        assert!(store.load("x").samples.is_empty());
        assert!(std::fs::read_dir(dir.path()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("unreadable")));
    }

    use super::*;

    #[test]
    fn learns_a_preference_for_sharp_photos() {
        let mut p = Profile::new("thử");
        let mut s = vec![];
        for i in 0..120 {
            let sharp = (i % 10) as f32;
            let mut f = vec![6.0; N_FEAT];
            f[1] = sharp;
            f[3] = ((i * 7) % 10) as f32; // irrelevant
            s.push(Sample { name: format!("a{i}"), f, keep: sharp >= 6.0, ai_keep: true, manual: false, e: vec![], c: vec![], origin: None, v: None, series: None, reference: false, moment: false });
        }
        p.add(s);
        assert!(p.train());
        assert!(p.accuracy > 0.9, "{}", p.accuracy);
        let mut hi = [6.0; N_FEAT];
        hi[1] = 9.0;
        let mut lo = hi;
        lo[1] = 2.0;
        assert!(p.predict(&hi, &[]).unwrap() > 0.8 && p.predict(&lo, &[]).unwrap() < 0.2);
        assert!(p.explain()[0].starts_with("Độ nét"));
    }

    #[test]
    fn stays_silent_without_enough_data() {
        let mut p = Profile::new("ít");
        p.add(vec![Sample { name: "x".into(), f: vec![5.0; N_FEAT], keep: true, ai_keep: false, manual: false, e: vec![], c: vec![], origin: None, v: None, series: None, reference: false, moment: false }]);
        assert!(!p.train());
        assert!(p.predict(&[5.0; N_FEAT], &[]).is_none());
        assert_eq!(p.agreement(), Some(0.0));
    }

    #[test]
    fn learns_from_twenty_hand_choices_and_upgrades_old_samples() {
        // Sơn keeps speakers with a closed mouth, drops the ones caught mid-word.
        let mut p = Profile::new("hội nghị");
        let mut s = vec![];
        for i in 0..24 {
            let mut f = NEUTRAL.to_vec();
            let open = i % 2 == 0;
            f[11] = if open { 4.0 } else { 0.5 };
            s.push(Sample { name: format!("m{i}"), f, keep: !open, ai_keep: true, manual: true, e: vec![], c: vec![], origin: None, v: None, series: None, reference: false, moment: false });
        }
        // Plus one sample saved by the old 11-feature version.
        s.push(Sample { name: "old".into(), f: vec![5.0; 11], keep: true, ai_keep: true, manual: false, e: vec![], c: vec![], origin: None, v: None, series: None, reference: false, moment: false });
        p.add(s);
        p.upgrade();
        assert!(p.ready() && p.samples.iter().all(|x| x.f.len() == N_FEAT));
        let mut talk = NEUTRAL;
        talk[11] = 4.0;
        let mut calm = NEUTRAL;
        calm[11] = 0.5;
        assert!(p.predict(&talk, &[]).unwrap() < 0.3 && p.predict(&calm, &[]).unwrap() > 0.7);
        assert!(p.trust(0.35) > 0.5 && p.trust(0.35) <= 0.95);
    }

    /// A full-length (v4) vector from a whole-frame one, for timing.
    fn full(mut e: Vec<i8>) -> Vec<i8> {
        let extra: Vec<i8> = e.iter().cycle().take(visual::FULL - visual::DIM).copied().collect();
        e.extend(extra);
        e
    }

    fn vec_like(seed: u32, noise: u32) -> Vec<i8> {
        let base: Vec<f32> = (0..1280u32).map(|i| ((i.wrapping_mul(2654435761).wrapping_add(seed * 977)) % 1000) as f32 / 100.0).collect();
        let f: Vec<f32> = base.iter().enumerate().map(|(i, v)| v + ((i as u32 * 31 + noise * 7) % 13) as f32 / 40.0).collect();
        visual::compress(&f)
    }

    #[test]
    fn learns_the_look_of_kept_photos() {
        // Two looks, same measurements: Sơn keeps look A, drops look B, over several shows.
        let mut p = Profile::new("nhìn");
        let mut s = vec![];
        for i in 0..60u32 {
            let keep = i % 2 == 0;
            let e = vec_like(if keep { 1 } else { 2 }, i);
            s.push(Sample { name: format!("/show{}/p{i}.jpg", i % 6), f: NEUTRAL.to_vec(), keep, ai_keep: true, manual: true, e, c: vec![], origin: None, v: None, series: None, reference: false, moment: false });
        }
        p.add(s);
        assert!(p.train());
        let a = p.predict(&NEUTRAL, &vec_like(1, 99)).unwrap();
        let b = p.predict(&NEUTRAL, &vec_like(2, 99)).unwrap();
        assert!(a > 0.7 && b < 0.3, "{a} {b}");
        assert!(p.explain().iter().any(|x| x.starts_with("Nhìn giống")));
    }

    #[test]
    fn ten_old_shows_all_keep_teaching() {
        let mut p = Profile::new("nhiều show");
        let mut s = vec![];
        for show in 0..10u32 {
            for i in 0..1200u32 {
                let keep = i % 6 == 0;
                s.push(Sample { name: format!("/show{show}/p{i}.jpg"), f: NEUTRAL.to_vec(), keep, ai_keep: true, manual: true, e: full(vec_like(if keep { 1 } else { 2 }, i)), c: vec![], origin: None, v: None, series: None, reference: false, moment: false });
            }
        }
        p.add(s);
        assert!(p.samples.len() <= MAX_SAMPLES);
        let shows: std::collections::HashSet<u32> = p.samples.iter().map(|x| x.show()).collect();
        assert_eq!(shows.len(), 10);
        // Every kept photo survives the trim.
        assert_eq!(p.samples.iter().filter(|x| x.keep).count(), 2000);
        let t = std::time::Instant::now();
        assert!(p.train());
        eprintln!("train {} samples: {:?}", p.samples.len(), t.elapsed());
        // One more click: only the new photo is compared.
        p.add(vec![Sample { name: "/show0/new.jpg".into(), f: NEUTRAL.to_vec(), keep: true, ai_keep: false, manual: true, e: full(vec_like(1, 5)), c: vec![], origin: None, v: None, series: None, reference: false, moment: false }]);
        let t = std::time::Instant::now();
        assert!(p.train());
        eprintln!("one more click: {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let e = full(vec_like(2, 77));
        for _ in 0..200 {
            std::hint::black_box(p.predict(&NEUTRAL, &e));
        }
        eprintln!("200 predictions: {:?}", t.elapsed());
        assert!(p.samples.iter().filter(|x| x.v.is_some()).count() >= VIS_TRAIN_MAX.min(p.samples.len()) - 1);
        let bank_shows: std::collections::HashSet<u32> = p.bank.iter().map(|b| b.show).collect();
        assert_eq!(bank_shows.len(), 10);
        assert!(p.bank.len() <= BANK_MAX);
    }

    #[test]
    fn computers_share_choices_through_a_folder() {
        let d = tempfile::tempdir().unwrap();
        let drive = d.path().join("drive");
        let sh = |m: &str| Some(Shared { dir: drive.clone(), machine: m.to_string(), label: m.to_string() });
        let win = Store::new(d.path().join("win")).with_shared(sh("win00001"));
        let mac = Store::new(d.path().join("mac")).with_shared(sh("mac00001"));
        let mk = |n: &str, keep: bool| Sample { name: n.into(), f: NEUTRAL.to_vec(), keep, ai_keep: keep, manual: true, e: vec![], c: vec![], origin: None, v: None, series: None, reference: false, moment: false };
        let mut p = win.load("cưới");
        p.add((0..12).map(|i| mk(&format!("w{i}"), i % 2 == 0)).collect());
        win.save(&p).unwrap();
        let mut q = mac.load("cưới");
        assert_eq!(q.samples.len(), 12);
        q.add((0..12).map(|i| mk(&format!("m{i}"), i % 3 == 0)).collect());
        mac.save(&q).unwrap();
        // The Mac's file holds only its own 12 choices; Windows now sees all 24.
        let p2 = win.load("cưới");
        assert_eq!(p2.samples.len(), 24);
        assert!(p2.ready());
        assert!(mac.list().contains(&"cưới".to_string()));
        let mac_file: SharedFile = serde_json::from_slice(&std::fs::read(mac.shared.as_ref().unwrap().own_file("cưới")).unwrap()).unwrap();
        assert_eq!(mac_file.samples.len(), 12);
        // Windows locks its taste: the Mac uses it but its choices no longer teach it.
        let mut p3 = win.load("cưới");
        p3.locked = true;
        win.save(&p3).unwrap();
        let mut q2 = mac.load("cưới");
        assert_eq!(q2.locked_by.as_deref(), Some("win00001"));
        q2.add(vec![mk("m99", true)]);
        assert_eq!(q2.samples.len(), 24, "locked elsewhere: not taught here");
        assert!(win.load("cưới").locked_by.is_none(), "the owner keeps teaching it");
        p3.locked = false;
        win.save(&p3).unwrap();
        assert!(mac.load("cưới").locked_by.is_none());
    }
}

// JSON has no NaN: serde_json writes it as `null` and then refuses to read `null` back as a
// number, which once made a whole learned profile unreadable (Sơn saw «0 lựa chọn»). Unknown
// values are NaN in memory and `null` on disk, both ways.
mod nan_one {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
        if v.is_finite() { s.serialize_f32(*v) } else { s.serialize_none() }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
        Ok(Option::<f32>::deserialize(d)?.unwrap_or(f32::NAN))
    }
}

mod nan_vec {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &[f32], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(v.iter().map(|x| x.is_finite().then_some(*x)))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f32>, D::Error> {
        Ok(Vec::<Option<f32>>::deserialize(d)?.into_iter().map(|x| x.unwrap_or(f32::NAN)).collect())
    }
}

mod nan_vis {
    use super::N_VIS;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &Option<[f32; N_VIS]>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(v) => super::nan_vec::serialize(v, s),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f32; N_VIS]>, D::Error> {
        let v = Option::<Vec<Option<f32>>>::deserialize(d)?;
        Ok(v.filter(|v| v.len() == N_VIS).map(|v| std::array::from_fn(|i| v[i].unwrap_or(f32::NAN))))
    }
}

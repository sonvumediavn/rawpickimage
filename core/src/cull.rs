//! From measurements to decisions: weighted score, hard rejects, bursts, moments, limits.

use crate::analyze::{Analysis, CRITERIA};
use crate::learn::{self, Profile};
use crate::metrics;
use crate::options::{Options, ShootMode, StarMode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    ClosedEyes,
    Blurry,
    Overexposed,
    Underexposed,
    Tilted,
    Composition,
    Noise,
    Duplicate,
    Broken,
    LowScore,
    /// Not starred on the camera while only starred photos count.
    NotStarred,
    /// Good, but enough photos of this speaker / group / person are picked already.
    Enough,
}

impl Reason {
    pub const ALL: [Reason; 12] = [
        Reason::ClosedEyes,
        Reason::Blurry,
        Reason::Overexposed,
        Reason::Underexposed,
        Reason::Tilted,
        Reason::Composition,
        Reason::Noise,
        Reason::Duplicate,
        Reason::Broken,
        Reason::LowScore,
        Reason::NotStarred,
        Reason::Enough,
    ];

    /// Sub-folder inside `3_Bi-loai` (ASCII so it survives any file system / zip tool).
    pub fn folder(self) -> &'static str {
        match self {
            Reason::ClosedEyes => "Nham-mat",
            Reason::Blurry => "Mo-net",
            Reason::Overexposed => "Chay-sang",
            Reason::Underexposed => "Thieu-sang",
            Reason::Tilted => "Nghieng",
            Reason::Composition => "Bo-cuc",
            Reason::Noise => "Nhieu",
            Reason::Duplicate => "Trung-lap",
            Reason::Broken => "Mat-loi",
            Reason::LowScore => "Diem-thap",
            Reason::NotStarred => "Khong-gan-sao",
            Reason::Enough => "Du-anh",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Reason::ClosedEyes => "Nhắm mắt",
            Reason::Blurry => "Mờ, rung, trượt nét",
            Reason::Overexposed => "Cháy sáng / thừa sáng",
            Reason::Underexposed => "Thiếu sáng",
            Reason::Tilted => "Nghiêng",
            Reason::Composition => "Sai bố cục",
            Reason::Noise => "Nhiễu hạt nặng",
            Reason::Duplicate => "Trùng lặp",
            Reason::Broken => "File hỏng / không đọc được",
            Reason::LowScore => "Điểm thấp",
            Reason::NotStarred => "Không gắn sao trên máy",
            Reason::Enough => "Đã đủ ảnh chủ thể này",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "reason", rename_all = "kebab-case")]
pub enum Decision {
    Selected,
    Review,
    Rejected(Reason),
}

impl Decision {
    pub fn folder(self) -> String {
        match self {
            Decision::Selected => "1_Da-chon".into(),
            Decision::Review => "2_Can-xem-lai".into(),
            Decision::Rejected(r) => format!("3_Bi-loai/{}", r.folder()),
        }
    }

    pub fn label(self) -> String {
        match self {
            Decision::Selected => "Đã chọn".into(),
            Decision::Review => "Cần xem lại".into(),
            Decision::Rejected(r) => format!("Bị loại: {}", r.label()),
        }
    }

    pub fn keep(self) -> bool {
        matches!(self, Decision::Selected)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    Balanced,
    Event,
    Landscape,
    Portrait,
}

impl Preset {
    /// Weights in `CRITERIA` order: exposure, sharp, comp, color, noise, people.
    pub fn weights(self) -> [f32; 6] {
        match self {
            Preset::Balanced => [20.0, 25.0, 15.0, 10.0, 10.0, 20.0],
            Preset::Event => [20.0, 25.0, 10.0, 10.0, 5.0, 30.0],
            Preset::Landscape => [25.0, 15.0, 30.0, 20.0, 10.0, 5.0],
            Preset::Portrait => [20.0, 20.0, 10.0, 10.0, 5.0, 35.0],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub weights: [f32; 6],
    /// Final score needed for "Đã chọn".
    pub threshold: f32,
    /// Scores within this margin below the threshold go to "Cần xem lại".
    pub review_margin: f32,
    /// Similar photos taken within this many seconds count as one series.
    pub dedupe_seconds: f64,
    /// How many photos to keep from each series.
    pub keep_per_series: usize,
    /// A pause longer than this starts a new moment.
    pub moment_gap_seconds: f64,
    pub max_selected: Option<usize>,
    /// Seconds to add to each camera's clock (`Analysis::camera`) when merging cameras.
    pub camera_offsets: HashMap<String, f64>,
    /// Share of the final score taken from the learned profile once it is ready (0–1).
    pub learned_weight: f32,
    /// Photos of one subject (Sơn's rule, see [`Options::per_subject`]): at most this many of a
    /// speaker, of a group or a person, and filled up to `subject_fill` when usable.
    pub speaker_max: usize,
    pub subject_max: usize,
    pub subject_fill: usize,
    /// How strongly his learned way of choosing inside a series counts (1 = as measured).
    pub rank_gain: f32,
    pub options: Options,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            weights: Preset::Event.weights(),
            threshold: 7.5,
            review_margin: 1.0,
            dedupe_seconds: 8.0,
            keep_per_series: 1,
            moment_gap_seconds: 90.0,
            max_selected: None,
            camera_offsets: HashMap::new(),
            learned_weight: 0.35,
            speaker_max: 5,
            subject_max: 3,
            subject_fill: 3,
            rank_gain: 1.0,
            options: Options::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Verdict {
    pub idx: usize,
    /// Final score out of 10 (one decimal).
    pub score: f32,
    /// Score from the rules alone, before the learned profile.
    pub rule_score: f32,
    /// Probability that Sơn keeps it, from the learned profile.
    pub learned: Option<f32>,
    pub decision: Decision,
    /// What the app decided before any manual override.
    pub ai_decision: Decision,
    pub overridden: bool,
    pub notes: Vec<String>,
    /// Suggested fixes (only with "Sửa thay vì loại").
    pub fixes: Vec<String>,
    /// Series of near-identical shots this photo belongs to (index of the series' best photo).
    pub series: Option<usize>,
    pub moment: usize,
    /// Timeline position in seconds (camera offsets applied).
    pub time: Option<f64>,
    /// Kind of event photo (overview, speaker, detail…), a suggestion.
    #[serde(default)]
    pub scene: crate::scene::Scene,
    /// Key people Sơn marked who are in this photo.
    #[serde(default)]
    pub key_people: Vec<u32>,
    /// Best frame of its series, but the next one is about as good: worth a look by Sơn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsure: bool,
    /// Rejected for a fault, yet maybe a moment (laughter, a handshake, a hug, or it looks like
    /// the moments Sơn kept): shown to him instead of hidden.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub maybe_moment: bool,
}

fn r1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

/// Below these a photo counts as blurred or as too dark to save. Fixed by default; with
/// [`crate::options::Options::show_relative`] a show where most frames measure soft or dark (a
/// dark hall, a stage at night) lowers them, so only the frames clearly worse than the rest of
/// that show go out (Pelli Instant judges against the shoot the same way).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShowNorm {
    pub sharp: f32,
    pub dark: f32,
}

impl Default for ShowNorm {
    fn default() -> Self {
        Self { sharp: BLUR_FLOOR, dark: DARK_FLOOR }
    }
}

/// Fixed floors (0–10 scores) for blur and for under-exposure.
pub const BLUR_FLOOR: f32 = 2.5;
pub const DARK_FLOOR: f32 = 2.5;
/// Lowest the show can bring them.
const SHOW_FLOOR_MIN: f32 = 1.2;
/// A frame this far under the show's median is clearly worse than the rest.
const SHOW_GAP: f32 = 3.0;
/// Shows smaller than this keep the fixed floors (too few frames to know what is normal).
const SHOW_MIN_FRAMES: usize = 20;

impl ShowNorm {
    pub fn of(items: &[Option<&Analysis>]) -> Self {
        let med = |v: &mut Vec<f32>| {
            v.sort_by(f32::total_cmp);
            v[v.len() / 2]
        };
        let ok: Vec<&Analysis> = items.iter().flatten().copied().collect();
        if ok.len() < SHOW_MIN_FRAMES {
            return Self::default();
        }
        let floor = |m: f32, fixed: f32| (m - SHOW_GAP).clamp(SHOW_FLOOR_MIN, fixed);
        let sharp = med(&mut ok.iter().map(|a| a.scores.sharp).collect());
        // Only frames that are dark (not blown) say how dark the room is.
        let dark = med(&mut ok.iter().map(|a| if a.exposure.mean > 118.0 { 10.0 } else { a.scores.exposure }).collect());
        Self { sharp: floor(sharp, BLUR_FLOOR), dark: floor(dark, DARK_FLOOR) }
    }

    fn relaxed(&self) -> bool {
        *self != Self::default()
    }
}

/// Weighted average of the available criteria plus caps for faults no average should hide.
pub fn rule_score(a: &Analysis, w: &[f32; 6], fix_tilt: bool) -> (f32, Vec<String>) {
    rule_score_in(a, w, fix_tilt, &ShowNorm::default())
}

/// [`rule_score`] with the show's own floors for blur and darkness.
pub fn rule_score_in(a: &Analysis, w: &[f32; 6], fix_tilt: bool, norm: &ShowNorm) -> (f32, Vec<String>) {
    let mut scores = a.scores;
    if fix_tilt && a.comp.horizon_found {
        // Straightening is a one-click fix, so judge the frame as if it were level.
        scores.comp = (scores.comp + (a.comp.tilt_deg.abs() * 0.9).min(4.0)).min(10.0);
    }
    let (mut sum, mut wsum) = (0f32, 0f32);
    for (k, name) in CRITERIA.iter().enumerate() {
        if let Some(v) = scores.get(name) {
            if w[k] > 0.0 {
                sum += v * w[k];
                wsum += w[k];
            }
        }
    }
    let mut s = if wsum > 0.0 { sum / wsum } else { 0.0 };
    // The picture as a whole (light, balance, the subject standing out), as people in general
    // see it: a light touch, Sơn's own taste weighs it properly once learned.
    // NIMA and, with CLIP, LAION's rating: two opinions averaged.
    let beauty = match (a.aesthetic, crate::clip::aesthetic(&a.clip)) {
        (Some(x), Some(y)) => Some((x + y) / 2.0),
        (x, y) => x.or(y),
    };
    if let Some(b) = beauty {
        // Centred on an ordinary photo (5), so the threshold keeps its meaning.
        s = (s + (0.12 * (b - 5.0)).clamp(-0.3, 0.4)).clamp(0.0, 10.0);
    }
    let mut notes = vec![];
    let mut cap = |limit: f32, why: &str, s: &mut f32| {
        if *s > limit {
            *s = limit;
            notes.push(format!("Điểm bị giới hạn {limit}: {why}"));
        }
    };
    if a.scores.sharp < norm.sharp + 0.5 {
        cap(4.5, "ảnh mờ", &mut s);
    }
    let bright = a.exposure.mean > 118.0 || a.exposure.clip_hi > 0.08;
    if a.scores.exposure < if bright { DARK_FLOOR } else { norm.dark } {
        cap(5.0, "phơi sáng hỏng", &mut s);
    }
    if a.scores.noise < 2.5 {
        cap(6.5, "nhiễu nặng", &mut s);
    }
    if a.people.closed_eyes {
        cap(5.5, "có người nhắm mắt", &mut s);
    }
    (r1(s), notes)
}

/// Decide every photo. `items[i]` is `None` when the file could not be read.
/// What the learned profile says of each photo; it does not depend on the settings, so trying
/// many settings (the AI checking itself on old shows) works it out once.
pub struct Learned {
    /// Probability Sơn keeps it.
    pub keep: Vec<Option<f32>>,
    /// How he would rank it within a series.
    pub rank: Vec<Option<f32>>,
    /// How much it looks like the moments he kept ([`Profile::moment_like`]).
    pub moment: Vec<Option<f32>>,
}

impl Learned {
    pub fn new(items: &[Option<&Analysis>], profile: Option<&Profile>) -> Self {
        use rayon::prelude::*;
        let profile = profile.filter(|p| p.ready() || p.rank_pairs > 0);
        // Comparing every photo with the learned ones is the slow part: all cores at once.
        let pairs: Vec<(Option<f32>, Option<f32>)> = items
            .par_iter()
            .map(|a| match (a, profile) {
                (Some(a), Some(p)) => {
                    let f = learn::features(a);
                    (p.predict_with(&f, &a.embed, &a.clip), p.rank(&f, &a.clip))
                }
                _ => (None, None),
            })
            .collect();
        let (keep, rank) = pairs.into_iter().unzip();
        Self { keep, rank, moment: vec![] }
    }

    /// With how much each photo looks like Sơn's moments (learned from a few, so no need for a
    /// ready profile).
    pub fn with_moments(mut self, items: &[Option<&Analysis>], profile: Option<&Profile>) -> Self {
        self.moment = match profile.filter(|p| p.moment_count() >= 2) {
            Some(p) => items.iter().map(|a| a.and_then(|a| p.moment_like(&a.clip))).collect(),
            None => vec![],
        };
        self
    }
}

pub fn cull(items: &[Option<&Analysis>], s: &Settings, profile: Option<&Profile>) -> Vec<Verdict> {
    let on = profile.filter(|p| s.options.use_learned && (p.ready() || p.rank_pairs > 0));
    cull_with(items, s, profile, &Learned::new(items, on).with_moments(items, profile.filter(|_| s.options.use_learned)))
}

/// A photo this alike (CLIP) to the moments Sơn kept counts as maybe one.
const MOMENT_LIKE: f32 = 0.86;
/// A main face smiling this much.
const MOMENT_SMILE: f32 = 0.7;

/// Why a photo rejected for a fault may still be a moment worth Sơn's eye, if it may: the fault
/// is one a moment survives (eyes shut in laughter, blur of movement, odd light or framing) and
/// something in it carries feeling.
fn maybe_moment(a: &Analysis, r: Reason, like: Option<f32>) -> Option<&'static str> {
    if !matches!(r, Reason::ClosedEyes | Reason::Blurry | Reason::Overexposed | Reason::Underexposed | Reason::Tilted | Reason::Composition | Reason::Noise) {
        return None;
    }
    if like.is_some_and(|l| l >= MOMENT_LIKE) {
        return Some("giống những khoảnh khắc bạn đã giữ");
    }
    if a.people.hands_meet {
        return Some("bắt tay, trao quà");
    }
    match crate::scene::classify(a) {
        crate::scene::Scene::Moment => return Some("cười, reo hò, xúc động"),
        crate::scene::Scene::Interaction => return Some("mọi người đang hướng về nhau"),
        _ => {}
    }
    if a.people.faces.iter().any(|f| f.main && f.happy().is_some_and(|h| h >= MOMENT_SMILE)) {
        return Some("nhân vật chính đang cười");
    }
    None
}

/// Studio portrait: a frame this soft (best region) is rejected, under [`STUDIO_SOFT`] reviewed.
pub const STUDIO_BLUR: f32 = 3.5;
pub const STUDIO_SOFT: f32 = 5.0;
/// Product: rejected under [`PRODUCT_BLUR`], reviewed under [`PRODUCT_SOFT`], and rejected when
/// this much softer than the sharpest frame of the same angle (a slight shake).
pub const PRODUCT_BLUR: f32 = 5.5;
pub const PRODUCT_SOFT: f32 = 6.5;
pub const PRODUCT_SHAKE_GAP: f32 = 1.5;

impl Settings {
    /// The settings as the kind of shoot needs them (the user's own switches stay for events).
    pub fn for_mode(&self) -> Settings {
        let mut s = self.clone();
        let o = &mut s.options;
        match o.mode {
            ShootMode::Event => {}
            ShootMode::Studio => {
                // Pose and expression variants are the point: keep several of each series.
                s.keep_per_series = s.keep_per_series.max(3);
                o.reject_closed_eyes = false;
                o.review_open_mouth = false;
                o.mouth_mid_word = false;
                o.speaker_head_up = false;
                o.centre_facing = false;
                o.for_post = false;
                o.per_subject = false;
                o.story = false;
                o.moments = false;
                o.cover_everyone = false;
                // Studio light is controlled: no excuse for soft frames.
                o.show_relative = false;
            }
            ShootMode::Product => {
                s.weights = [20.0, 40.0, 20.0, 10.0, 10.0, 0.0];
                // Same angle shot again minutes later is still the same angle.
                s.dedupe_seconds = s.dedupe_seconds.max(300.0);
                s.keep_per_series = s.keep_per_series.max(2);
                o.reject_closed_eyes = false;
                o.review_open_mouth = false;
                o.mouth_mid_word = false;
                o.speaker_head_up = false;
                o.centre_facing = false;
                o.for_post = false;
                o.per_subject = false;
                o.story = false;
                o.moments = false;
                o.key_people = false;
                o.cover_everyone = false;
                o.show_relative = false;
            }
        }
        s
    }
}

/// What the rules see of a photo in the given mode.
fn mode_view(a: &Analysis, mode: ShootMode) -> Analysis {
    let mut a = a.clone();
    match mode {
        ShootMode::Event => {}
        // Closed eyes are only warned about afterwards (no cap, no reject).
        ShootMode::Studio => a.people.closed_eyes = false,
        // No faces at all: nothing about people counts.
        ShootMode::Product => {
            a.people = Default::default();
            a.key_faces.clear();
        }
    }
    a
}

/// The mode's own rules, after the common ones.
fn mode_after(items: &[Option<&Analysis>], out: &mut [Verdict], mode: ShootMode) {
    let demote = |v: &mut Verdict, note: String| {
        if v.decision == Decision::Selected {
            v.decision = Decision::Review;
        }
        v.notes.push(note);
    };
    match mode {
        ShootMode::Event => {}
        ShootMode::Studio => {
            for v in out.iter_mut() {
                let Some(a) = items[v.idx] else { continue };
                if a.people.closed_eyes {
                    v.notes.push("Có người nhắm mắt: chế độ Studio chỉ cảnh báo, không tự loại (có thể cố ý theo concept)".into());
                }
                if !v.decision.keep() {
                    continue;
                }
                let sharp = a.scores.sharp;
                if sharp < STUDIO_BLUR {
                    v.decision = Decision::Rejected(Reason::Blurry);
                    v.notes.push("Studio cần nét: ảnh mềm, chi tiết tóc và trang phục không rõ".into());
                } else if a.people.faces.iter().any(|f| f.main && f.soft_eyes()) {
                    demote(v, "Mắt chưa nét (nét rơi vào tóc, tai hoặc phía sau): Studio cần nét ở mắt, để bạn xem lại".into());
                } else if sharp < STUDIO_SOFT {
                    demote(v, "Độ nét chưa đủ cho ảnh studio (tóc, chất liệu trang phục): để bạn xem lại".into());
                }
            }
        }
        ShootMode::Product => {
            // The sharpest frame of each angle sets the bar for the others.
            let mut best: HashMap<usize, f32> = HashMap::new();
            for v in out.iter() {
                if let (Some(sr), Some(a)) = (v.series, items[v.idx]) {
                    let e = best.entry(sr).or_insert(0.0);
                    *e = e.max(a.scores.sharp);
                }
            }
            for v in out.iter_mut() {
                let Some(a) = items[v.idx] else { continue };
                if v.decision == Decision::Rejected(Reason::Broken) {
                    continue;
                }
                let sharp = a.scores.sharp;
                let top = v.series.and_then(|sr| best.get(&sr)).copied().unwrap_or(sharp);
                if sharp < PRODUCT_BLUR {
                    v.decision = Decision::Rejected(Reason::Blurry);
                    v.notes.push("Sản phẩm cần nét toàn bề mặt: ảnh rung hoặc lệch nét".into());
                } else if sharp + PRODUCT_SHAKE_GAP < top {
                    v.decision = Decision::Rejected(Reason::Blurry);
                    v.notes.push(format!("Kém nét hơn hẳn tấm cùng góc ({sharp:.1} so với {top:.1}): có thể rung nhẹ"));
                } else if sharp < PRODUCT_SOFT && v.decision.keep() {
                    demote(v, "Độ nét chưa đạt chuẩn ảnh sản phẩm: để bạn xem lại".into());
                }
            }
        }
    }
}

/// [`cull`] with the profile's opinions worked out beforehand.
pub fn cull_with(items: &[Option<&Analysis>], s: &Settings, profile: Option<&Profile>, learned: &Learned) -> Vec<Verdict> {
    let mode = s.options.mode;
    if mode == ShootMode::Event {
        return cull_rules(items, s, profile, learned);
    }
    let mut adj = s.for_mode();
    // The mode's rules judge the AI's own picks; «AI tự chọn» off is applied after them.
    let ai_pick = adj.options.ai_pick;
    adj.options.ai_pick = true;
    let owned: Vec<Option<Analysis>> = items.iter().map(|a| a.map(|a| mode_view(a, mode))).collect();
    let refs: Vec<Option<&Analysis>> = owned.iter().map(Option::as_ref).collect();
    let mut out = cull_rules(&refs, &adj, profile, learned);
    // Sơn's camera stars decided these: the mode's rules leave them alone.
    let mine = camera_decided(items, &adj.options);
    let kept: Vec<Decision> = out.iter().map(|v| v.decision).collect();
    mode_after(items, &mut out, mode);
    for v in &mut out {
        if mine[v.idx] {
            v.decision = kept[v.idx];
        }
        v.ai_decision = v.decision;
        if !ai_pick && !mine[v.idx] && v.decision != Decision::Rejected(Reason::Broken) {
            v.decision = Decision::Review;
        }
    }
    out
}

/// Whether the camera stars alone decide each photo (as in [`cull_rules`]): not starred while
/// only starred photos count, or starred while stars pick.
fn camera_decided(items: &[Option<&Analysis>], o: &Options) -> Vec<bool> {
    let ok: Vec<&Analysis> = items.iter().flatten().copied().collect();
    let all_locked = ok.len() >= 5 && ok.iter().all(|a| a.protected);
    let min_stars = o.min_stars.max(1);
    items
        .iter()
        .map(|a| match a {
            Some(a) if o.stars != StarMode::Off => {
                let starred = a.stars >= min_stars || (a.protected && !all_locked);
                !starred || o.stars == StarMode::Pick
            }
            _ => false,
        })
        .collect()
}

fn cull_rules(items: &[Option<&Analysis>], s: &Settings, profile: Option<&Profile>, learned: &Learned) -> Vec<Verdict> {
    let o = &s.options;
    let fix = o.fix_instead_of_reject;
    let ranker = profile.filter(|_| o.use_learned);
    let profile = profile.filter(|p| o.use_learned && p.ready());
    // Camera stars. A folder where every file is read-only was copied that way (a disc, a
    // shared drive): the camera's protect lock says nothing there.
    let all_locked = {
        let ok: Vec<&Analysis> = items.iter().flatten().copied().collect();
        ok.len() >= 5 && ok.iter().all(|a| a.protected)
    };
    let min_stars = o.min_stars.max(1);
    let starred = |a: &Analysis| a.stars >= min_stars || (a.protected && !all_locked);
    let stars_on = o.stars != StarMode::Off;
    let learned_all: Vec<Option<f32>> = learned.keep.iter().map(|&p| p.filter(|_| profile.is_some())).collect();
    let norm = if o.show_relative { ShowNorm::of(items) } else { ShowNorm::default() };
    let mut out: Vec<Verdict> = items
        .iter()
        .enumerate()
        .map(|(idx, a)| {
            let Some(a) = a else {
                let d = Decision::Rejected(Reason::Broken);
                return Verdict {
                    idx,
                    score: 0.0,
                    rule_score: 0.0,
                    learned: None,
                    decision: d,
                    ai_decision: d,
                    overridden: false,
                    notes: vec!["Không đọc được file, có thể thẻ nhớ lỗi hoặc file chép dở".into()],
                    fixes: vec![],
                    series: None,
                    moment: 0,
                    time: None,
                    scene: Default::default(),
                    key_people: vec![],
                    unsure: false,
                    maybe_moment: false,
                };
            };
            let (rule, mut notes) = rule_score_in(a, &s.weights, fix, &norm);
            let learned = learned_all[idx];
            // The more Sơn has taught (and the better the model fits him), the more his taste counts.
            let trust = profile.map(|p| p.trust(s.learned_weight)).unwrap_or(0.0);
            let score = match learned {
                Some(p) => r1((1.0 - trust) * rule + trust * 10.0 * p),
                None => rule,
            };
            let mut fixes = vec![];
            let mut decision = first_decision(a, score, s, &norm, &mut notes, &mut fixes);
            if let Some(p) = learned {
                decision = learned_override(decision, p, trust, score, s, &mut notes);
            }
            if stars_on && !starred(a) {
                decision = Decision::Rejected(Reason::NotStarred);
            }
            let offset = if o.multi_camera { s.camera_offsets.get(&a.camera).copied().unwrap_or(0.0) } else { 0.0 };
            let mut key_people: Vec<u32> = a.key_faces.iter().map(|&(_, p)| p).collect();
            key_people.sort_unstable();
            key_people.dedup();
            if o.key_people && !key_people.is_empty() {
                if let Decision::Rejected(r @ (Reason::LowScore | Reason::Composition | Reason::Noise | Reason::Tilted | Reason::Underexposed | Reason::Overexposed)) = decision {
                    decision = Decision::Review;
                    notes.push(format!("Có nhân vật quan trọng: không loại vì {}, để bạn xem", r.label().to_lowercase()));
                }
            }
            if a.width > 0 && a.width.max(a.height) < LOW_RES {
                notes.push(format!("Độ phân giải thấp ({}×{}): đủ đăng web, chưa đủ in lớn", a.width, a.height));
            }
            Verdict {
                idx,
                score,
                rule_score: rule,
                learned,
                decision,
                ai_decision: decision,
                overridden: false,
                notes,
                fixes,
                series: None,
                moment: 0,
                time: a.time.map(|t| t + offset),
                scene: crate::scene::classify(a),
                key_people,
                unsure: false,
                maybe_moment: false,
            }
        })
        .collect();

    let order = timeline(&out);

    // Which frame of a series Sơn keeps, once learned.
    let gain = ranker.map(|p| s.rank_gain.max(0.0) * 2.5 * (2.0 * p.rank_acc - 1.0).max(0.0)).unwrap_or(0.0);
    let rank: Vec<Option<f32>> = learned.rank.iter().map(|&r| r.filter(|_| gain > 0.1)).collect();
    if o.dedupe {
        dedupe(items, &mut out, &order, s, &rank, gain);
    }
    assign_moments(&mut out, &order, s.moment_gap_seconds);
    if o.moments {
        cover_moments(items, &mut out, s);
    }
    if o.key_people {
        cover_key_people(items, &mut out, s);
    }
    if o.story {
        cover_story(items, &mut out, s);
    }
    if o.for_post {
        post_plan(items, &mut out, &order, s, &rank, gain);
    } else if o.per_subject {
        subject_quotas(items, &mut out, &order, s, &rank, gain);
    }
    if let Some(n) = s.max_selected.or(o.for_post.then_some(crate::options::POST_MAX)) {
        limit(&mut out, n, o.for_post);
    }
    if o.cover_everyone {
        cover_everyone(items, &mut out, s);
    }
    for v in &mut out {
        // Sơn's stars are his own choice: they win over anything the AI did afterwards.
        let mine = match (stars_on, items[v.idx]) {
            (true, Some(a)) if !starred(a) => {
                v.decision = Decision::Rejected(Reason::NotStarred);
                true
            }
            (true, Some(a)) => {
                let how = if a.stars > 0 { format!("Bạn gắn {} sao trên máy ảnh", a.stars) } else { "Bạn khóa bảo vệ ảnh này trên máy ảnh".to_string() };
                v.notes.insert(0, how);
                if o.stars == StarMode::Pick {
                    v.decision = Decision::Selected;
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if let (Decision::Rejected(r), Some(a)) = (v.decision, items[v.idx]) {
            if let Some(why) = maybe_moment(a, r, learned.moment.get(v.idx).copied().flatten()) {
                v.maybe_moment = true;
                v.notes.push(format!("Có thể là khoảnh khắc: {why}"));
            }
        }
        v.ai_decision = v.decision;
        // AI picking off: keep its opinion for display, leave the choice to Sơn.
        if !o.ai_pick && !mine && v.decision != Decision::Rejected(Reason::Broken) {
            v.decision = Decision::Review;
        }
    }
    out
}

/// Sơn's learned taste may overrule the fixed rules, except for things he always wants out
/// (closed eyes of the main person, broken files, real blur) and duplicates.
fn learned_override(d: Decision, p: f32, trust: f32, score: f32, s: &Settings, notes: &mut Vec<String>) -> Decision {
    if trust < 0.3 {
        return d;
    }
    match d {
        Decision::Rejected(r) if !matches!(r, Reason::ClosedEyes | Reason::Broken | Reason::Duplicate) && p >= 0.75 => {
            notes.push(format!("AI đã học: bạn hay giữ kiểu ảnh này ({:.0}%), nên không loại vì «{}»", p * 100.0, r.label()));
            if score >= s.threshold && p >= 0.85 {
                Decision::Selected
            } else {
                Decision::Review
            }
        }
        Decision::Selected if p <= 0.25 => {
            notes.push(format!("AI đã học: bạn thường bỏ kiểu ảnh này (chỉ {:.0}% giữ)", p * 100.0));
            Decision::Review
        }
        _ => d,
    }
}

fn first_decision(a: &Analysis, score: f32, s: &Settings, norm: &ShowNorm, notes: &mut Vec<String>, fixes: &mut Vec<String>) -> Decision {
    let fix = s.options.fix_instead_of_reject;
    let review_floor = s.threshold - s.review_margin;
    // A photo with a fault the export can mend. Below the pick score it waits in review with the
    // fix; at the pick score it is chosen, the fix noted (Sơn: if the AI likes it, it is ticked).
    let rescue = |fixes: &mut Vec<String>, what: String| {
        fixes.push(what);
        (score < s.threshold).then_some(Decision::Review)
    };
    if a.people.closed_eyes && s.options.reject_closed_eyes {
        return Decision::Rejected(Reason::ClosedEyes);
    }
    let bright = a.exposure.mean > 118.0 || a.exposure.clip_hi > 0.08;
    if !bright && norm.relaxed() && (norm.dark..DARK_FLOOR).contains(&a.scores.exposure) {
        notes.push("Cả show tối nên ảnh này không bị loại vì thiếu sáng: kéo sáng từ file RAW".into());
    }
    if a.scores.exposure < if bright { DARK_FLOOR } else { norm.dark } {
        let salvageable = a.scores.exposure >= 1.2 && a.exposure.clip_hi < 0.12 && a.exposure.clip_lo < 0.25;
        if !(fix && salvageable && score >= review_floor - 2.0) {
            return Decision::Rejected(if bright { Reason::Overexposed } else { Reason::Underexposed });
        }
        if let Some(d) = rescue(fixes, if bright { "Giảm phơi sáng khoảng 1 stop từ file RAW".into() } else { "Tăng phơi sáng, kéo vùng tối từ file RAW".into() }) {
            return d;
        }
    }
    // After exposure: a very dark or blown frame also measures as soft.
    if a.scores.sharp < norm.sharp {
        return Decision::Rejected(Reason::Blurry);
    }
    if norm.relaxed() && a.scores.sharp < BLUR_FLOOR {
        notes.push("Cả show chụp trong điều kiện khó nên ảnh hơi mềm này không bị loại: chỉ loại ảnh mờ hơn hẳn các ảnh khác".into());
    }
    let tilt = if a.comp.horizon_found { a.comp.tilt_deg.abs() } else { 0.0 };
    if tilt >= 2.0 {
        if fix && tilt <= 10.0 {
            fixes.push(format!("Xoay thẳng {:.1}° rồi crop nhẹ", a.comp.tilt_deg));
        } else if tilt >= 4.0 {
            return Decision::Rejected(Reason::Tilted);
        }
    }
    if a.scores.comp < 3.0 {
        if !(fix && a.comp.border_pen > 1.0 && score >= review_floor - 1.0) {
            return Decision::Rejected(Reason::Composition);
        }
        if let Some(d) = rescue(fixes, "Chủ thể sát mép: thử crop lại cho thoáng".into()) {
            return d;
        }
    }
    if a.scores.noise < 2.0 {
        if !(fix && score >= review_floor - 1.0) {
            return Decision::Rejected(Reason::Noise);
        }
        if let Some(d) = rescue(fixes, "Khử nhiễu khi xuất ảnh".into()) {
            return d;
        }
    }
    if score >= s.threshold && s.options.review_open_mouth && lead_mouth_open(a) {
        notes.push("Nhân vật chính đang há miệng, khẩu hình chưa đẹp: để bạn xem lại".into());
        return Decision::Review;
    }
    if score >= s.threshold && s.options.speaker_head_up && speaker_head_down(a) {
        notes.push("Nhân vật chính đang cúi đầu hoặc nhìn xuống: để bạn xem lại (ảnh đông người thì cúi đầu vẫn giữ)".into());
        return Decision::Review;
    }
    if score >= s.threshold && s.options.mouth_mid_word && lead_mid_word(a) {
        notes.push("Nhân vật chính đang nói dở hoặc miệng méo: để bạn xem lại".into());
        return Decision::Review;
    }
    if score >= s.threshold && s.options.centre_facing {
        if let Some(why) = centre_fault(a) {
            notes.push(format!("Ảnh hàng người đứng: {why}, để bạn xem lại"));
            return Decision::Review;
        }
    }
    if score >= s.threshold {
        if !fixes.is_empty() {
            notes.push("Đạt điểm chọn: đã chọn, nhớ sửa nhẹ trước khi giao".into());
        }
        Decision::Selected
    } else if score >= review_floor {
        Decision::Review
    } else {
        Decision::Rejected(Reason::LowScore)
    }
}

/// Whether one of the two largest main faces has the mouth wide open.
fn lead_mouth_open(a: &Analysis) -> bool {
    let mut main: Vec<_> = a.people.faces.iter().filter(|f| f.main && !f.small).collect();
    main.sort_by(|x, y| (y.bbox[2] * y.bbox[3]).total_cmp(&(x.bbox[2] * x.bbox[3])));
    main.iter().take(2).any(|f| f.mouth_bad && !holds_mic(a, f))
}

/// Holding a microphone up to the mouth: a singer, an MC. Singing and talking is what the photo
/// is about, so an open mouth is the moment, not a fault. Read from the wrists (body pose): a
/// hand just under the chin, in line with the face. A speaker at a lectern has the microphone on
/// a stand and the hands on the desk, far lower.
fn holds_mic(a: &Analysis, f: &crate::faces::FaceInfo) -> bool {
    let Some(b) = &f.body else { return false };
    // Wrists are in fractions of the photo's width; the face box's y and h in fractions of its height.
    let k = 1.0 / a.signature.aspect.max(0.1);
    let (x, y, w, h) = (f.bbox[0], f.bbox[1] * k, f.bbox[2], f.bbox[3] * k);
    b.hands.iter().any(|&(hx, hy)| hx > x - w * 0.5 && hx < x + w * 1.5 && hy > y + h * 0.7 && hy < y + h * 2.0)
}

/// Group consecutive near-identical photos; keep the best `keep_per_series`.
/// Two frames of the same shot: the quick pixel fingerprint matches, or the image model sees the
/// same picture (it is not fooled by a turned head, a small pan or zoom, or a flash that did not
/// fire) with the same people in the same places. `gap` = seconds between them, when known.
fn same_shot(a: &Analysis, b: &Analysis, gap: Option<f64>) -> bool {
    // Under a second apart: the camera firing on continuous drive. Nobody is replaced in that
    // time; faces found or fingerprinted differently (a hall of small faces, dancers turning)
    // are the detector, not other people (HANU9627/9629 0.9 s, 9809/9810 0.7 s).
    if gap.is_some_and(|g| g <= ONE_PRESS) && (crate::visual::similarity_content(&a.embed, &b.embed) >= SAME_SHOT_BURST || metrics::similar(&a.signature, &b.signature)) {
        return true;
    }
    // Someone at the same spot is another person (the next student shaking the same leader's
    // hand, the next group): never one shot, however alike the pictures are.
    if other_people(a, b) {
        return false;
    }
    let content = crate::visual::similarity_content(&a.embed, &b.embed);
    // Same stage, same backdrop, other people (award groups called up one after another):
    // the picture looks alike, even to the pixel fingerprint, the people do not.
    // Only frames of one press of the shutter may differ in faces found (a head turns away
    // and the detector loses it).
    if !same_people_layout(a, b) {
        let burst = gap.is_some_and(|g| g <= BURST_GAP);
        return burst && (content >= SAME_PICTURE || (a.embed.is_empty() && metrics::similar(&a.signature, &b.signature)));
    }
    if metrics::similar(&a.signature, &b.signature) {
        return true;
    }
    if (a.signature.aspect - b.signature.aspect).abs() > 0.05 {
        return false;
    }
    match gap {
        // Pressed again within a second or two: the same shot even if people moved a lot.
        Some(g) if g <= BURST_GAP => content >= SAME_SHOT_BURST,
        // The same group a few seconds later (people shifting, smiling, the photographer
        // re-framing): the faces say it is them.
        Some(_) if same_group(a, b) => content >= SAME_SHOT_BURST,
        Some(_) => content >= SAME_SHOT,
        None => content >= SAME_SHOT_UNTIMED && crate::visual::similarity(&a.embed, &b.embed) >= SAME_SHOT_UNTIMED - 0.03,
    }
}

/// Whether two frames show about the same number of people in about the same places.
fn same_people_layout(a: &Analysis, b: &Analysis) -> bool {
    let centres = |x: &Analysis| -> Vec<(f32, f32)> {
        x.people.faces.iter().filter(|f| f.main && !f.small).map(|f| (f.bbox[0] + f.bbox[2] / 2.0, f.bbox[1] + f.bbox[3] / 2.0)).collect()
    };
    let (ca, cb) = (centres(a), centres(b));
    let (lo, hi) = (ca.len().min(cb.len()), ca.len().max(cb.len()));
    if hi <= 1 {
        return true;
    }
    // A big group: the detector finds a few faces more or less from frame to frame.
    if lo == 0 || hi - lo > (hi / 5).max(1) {
        return false;
    }
    let (small, big) = if ca.len() <= cb.len() { (&ca, &cb) } else { (&cb, &ca) };
    let matched = small.iter().filter(|p| big.iter().any(|q| (p.0 - q.0).abs() < 0.1 && (p.1 - q.1).abs() < 0.12)).count();
    matched as f32 >= 0.6 * hi as f32
}

/// Whether a face in one frame is, by its fingerprint, surely someone who is not in the other
/// frame, while a face stands at the same spot there. Only faces seen well enough count: large,
/// facing the camera.
fn other_people(a: &Analysis, b: &Analysis) -> bool {
    use crate::faceid::{similarity, OTHER_PERSON, SAME_PERSON};
    let (fa, fb) = (known_faces(a), known_faces(b));
    if fa.is_empty() || fb.is_empty() {
        return false;
    }
    let centre = |f: &crate::faces::FaceInfo| (f.bbox[0] + f.bbox[2] / 2.0, f.bbox[1] + f.bbox[3] / 2.0);
    let frontal = |f: &crate::faces::FaceInfo| f.yaw.abs() < 0.3 && !f.turned;
    let stranger = |f: &crate::faces::FaceInfo, others: &[&crate::faces::FaceInfo]| {
        if !frontal(f) || others.iter().any(|g| similarity(&f.id, &g.id).unwrap_or(0.0) >= SAME_PERSON) {
            return false;
        }
        let (cx, cy) = centre(f);
        let near: Vec<_> = others.iter().filter(|g| frontal(g) && (centre(g).0 - cx).abs() < 0.1 && (centre(g).1 - cy).abs() < 0.12).collect();
        !near.is_empty() && near.iter().all(|g| similarity(&f.id, &g.id).unwrap_or(1.0) < OTHER_PERSON)
    };
    fa.iter().any(|f| stranger(f, &fb)) || fb.iter().any(|f| stranger(f, &fa))
}

/// Two people or more, and by their fingerprints the same people in both frames.
fn same_group(a: &Analysis, b: &Analysis) -> bool {
    use crate::faceid::{similarity, SAME_PERSON};
    let (fa, fb) = (known_faces(a), known_faces(b));
    let (lo, hi) = (fa.len().min(fb.len()), fa.len().max(fb.len()));
    if lo < 2 || hi - lo > 1 {
        return false;
    }
    let (small, big) = if fa.len() <= fb.len() { (&fa, &fb) } else { (&fb, &fa) };
    let found = small.iter().filter(|f| big.iter().any(|g| similarity(&f.id, &g.id).unwrap_or(0.0) >= SAME_PERSON)).count();
    found as f32 >= 0.75 * lo as f32
}

/// The same people in the same places, the picture all but unchanged.
fn same_still(a: &Analysis, b: &Analysis) -> bool {
    (a.signature.aspect - b.signature.aspect).abs() <= 0.05
        && same_people_layout(a, b)
        && same_group(a, b)
        && crate::visual::similarity_content(&a.embed, &b.embed) >= SAME_SHOT
}

fn known_faces(x: &Analysis) -> Vec<&crate::faces::FaceInfo> {
    x.people.faces.iter().filter(|f| f.main && !f.small && !f.id.is_empty()).collect()
}

/// Image-model similarity for frames a few seconds apart to count as one shot (measured: re-framed,
/// rotated, brightened copies of one photo score 0.84–0.99, different photos below 0.4).
const SAME_SHOT: f32 = 0.86;
const SAME_SHOT_UNTIMED: f32 = 0.94;
/// Frames this close (seconds) are one press of the shutter, people moving or not.
const BURST_GAP: f64 = 2.0;
/// Best and second frame of a series closer than this (score points): «AI chưa chắc».
const UNSURE_GAP: f32 = 0.3;
/// Frames this close (seconds) come from one press of the shutter.
const ONE_PRESS: f64 = 1.0;
const SAME_SHOT_BURST: f32 = 0.78;
/// Within one press of the shutter, a frame where the detector found other faces still counts
/// when the picture is practically the same.
const SAME_PICTURE: f32 = 0.9;
/// Frames of the same people sitting or standing still this far apart (seconds) are still one
/// shot when the picture has not changed.
const STILL_GAP: f64 = 30.0;
/// A series longer than this (seconds) is a long speech or performance, not one shot: it starts
/// a new series so it keeps a few photos.
const SERIES_SPAN: f64 = 45.0;
/// A shot taken this many times was meant: its best frame is kept when usable.
const MEANT_SHOT: usize = 3;
/// The same for a frame with two people or more.
const MEANT_GROUP: usize = 2;

/// The rules want this photo looked at by Sơn rather than picked (mouth wide open, a speaker
/// looking down).
fn flagged(a: &Analysis, s: &Settings) -> bool {
    (s.options.review_open_mouth && lead_mouth_open(a)) || (s.options.speaker_head_up && speaker_head_down(a)) || (s.options.centre_facing && centre_fault(a).is_some()) || (s.options.mouth_mid_word && lead_mid_word(a))
}

/// One of the two largest main faces caught mid-word or with a twisted mouth (face mesh), and
/// Sơn did not say the mouth is fine.
fn lead_mid_word(a: &Analysis) -> bool {
    // One or two people: in a meeting or a crowd, someone talking is the moment itself.
    if a.people.faces.iter().filter(|f| f.main && !f.small).count() > 2 {
        return false;
    }
    a.people.faces.iter().filter(|f| f.main && !f.small && !f.hand_marks.contains(&crate::eyes::Mark::Mouth) && !holds_mic(a, f)).any(|f| f.talking() || f.lopsided())
}

/// The person the photo is about (alone, or one of two) bows the head or looks down: reading
/// notes, a guest looking at the table. With three people or more it is a moment, and fine.
fn speaker_head_down(a: &Analysis) -> bool {
    let main: Vec<_> = a.people.faces.iter().filter(|f| f.main && !f.small).collect();
    (1..=2).contains(&main.len()) && main.iter().any(|f| f.down || f.eyes_down())
}

fn centre_of(f: &crate::faces::FaceInfo) -> (f32, f32) {
    (f.bbox[0] + f.bbox[2] / 2.0, f.bbox[1] + f.bbox[3] / 2.0)
}

/// People standing side by side for the camera (a group called up on stage, a delegation, a
/// family): three faces or more of about one size, level, close together, someone in it looking
/// at the camera. It is what the photo is of when its faces are the main ones, or when it stands
/// in the middle of the picture and the larger faces are the audience in front (lower down or at
/// the sides).
pub fn posed_row(a: &Analysis) -> Option<Vec<&crate::faces::FaceInfo>> {
    let faces: Vec<&crate::faces::FaceInfo> = a.people.faces.iter().filter(|f| !f.small).collect();
    if faces.len() < 3 {
        return None;
    }
    let mut best: Vec<&crate::faces::FaceInfo> = vec![];
    for seed in &faces {
        let (sy, h) = (centre_of(seed).1, seed.bbox[3].max(1e-4));
        let mut level: Vec<&crate::faces::FaceInfo> = faces.iter().copied().filter(|f| (0.67..=1.5).contains(&(f.bbox[3] / h)) && (centre_of(f).1 - sy).abs() < 0.7 * h).collect();
        level.sort_by(|x, y| centre_of(x).0.total_cmp(&centre_of(y).0));
        let w = level.iter().map(|f| f.bbox[2]).sum::<f32>() / level.len() as f32;
        // Side by side: the run of neighbours, each within a few face widths, holding the seed.
        let mut run: Vec<&crate::faces::FaceInfo> = vec![];
        for f in level {
            if run.last().is_some_and(|l| centre_of(f).0 - centre_of(l).0 > 4.0 * w) {
                if run.iter().any(|g| std::ptr::eq(*g, *seed)) {
                    break;
                }
                run.clear();
            }
            run.push(f);
        }
        if run.len() > best.len() && run.iter().any(|g| std::ptr::eq(*g, *seed)) {
            best = run;
        }
    }
    if best.len() < 3 || best.iter().all(|f| f.turned) {
        return None;
    }
    if best.iter().filter(|f| f.main).count() * 2 >= best.len() {
        return Some(best);
    }
    let n = best.len() as f32;
    let rx = best.iter().map(|f| centre_of(f).0).sum::<f32>() / n;
    let ry = best.iter().map(|f| centre_of(f).1).sum::<f32>() / n;
    let rh = best.iter().map(|f| f.bbox[3]).sum::<f32>() / n;
    let front = a.people.faces.iter().filter(|f| f.main && !best.iter().any(|g| std::ptr::eq(*g, *f))).all(|f| {
        let (x, y) = centre_of(f);
        y > ry + rh || (x - 0.5).abs() > 0.25
    });
    ((rx - 0.5).abs() < 0.2 && front).then_some(best)
}

/// What is wrong with a posed row: the person in the middle (the one the photo is about) has
/// the face turned away or the eyes closed, or many in the row are not looking at the camera.
fn centre_fault(a: &Analysis) -> Option<&'static str> {
    let row = posed_row(a)?;
    let rx = row.iter().map(|f| centre_of(f).0).sum::<f32>() / row.len() as f32;
    let mid = row.iter().min_by(|x, y| (centre_of(x).0 - rx).abs().total_cmp(&(centre_of(y).0 - rx).abs()))?;
    let away = row.iter().filter(|f| f.turned).count();
    if mid.closed {
        Some("người đứng giữa đang nhắm mắt")
    } else if mid.turned {
        Some("người đứng giữa đang quay mặt đi")
    } else if away * 5 >= row.len() * 2 {
        Some("nhiều người trong hàng không nhìn máy")
    } else {
        None
    }
}

/// Best frame first: a frame the rules would pick, then the score, then (with several people)
/// the frame where everyone has their eyes open and heads up.
fn frame_rank(a: Option<&Analysis>, v: &Verdict, s: &Settings, learned: Option<f32>, gain: f32) -> f32 {
    let mut k = v.score;
    if let Some(r) = learned {
        k += gain * r;
    }
    if let Some(a) = a {
        if a.people.faces.iter().filter(|f| f.main).count() >= 2 {
            k += 2.0 * (a.people.open_share() - 1.0) + 0.6 * (a.people.up_share() - 1.0) + 3.0 * (a.people.facing_share() - 1.0);
        }
        if flagged(a, s) {
            k -= 1.5;
        }
    }
    // Usable frames first. With Sơn's learned way of choosing inside a series, a frame the
    // rules left for review can still be the one he would keep.
    let usable = if learned.is_some() { matches!(v.decision, Decision::Selected | Decision::Review) } else { v.decision == Decision::Selected };
    if usable {
        k += 100.0;
    }
    k
}

/// Frames of the same shot, in timeline `order`: each group is one burst or one group photo
/// taken again. `times` are capture times (with camera offsets).
pub fn series(items: &[Option<&Analysis>], times: &[Option<f64>], order: &[usize], dedupe_seconds: f64) -> Vec<Vec<usize>> {
    let mut series: Vec<Vec<usize>> = vec![];
    for &i in order {
        let Some(a) = items[i] else { continue };
        let ti = times[i];
        let joined = series.last_mut().filter(|g| {
            let (&first, &last) = (g.first().unwrap(), g.last().unwrap());
            if let (Some(t), Some(l)) = (ti, times[last]) {
                if (t - l).abs() > dedupe_seconds.max(STILL_GAP) {
                    return false;
                }
            }
            if let (Some(t), Some(f)) = (ti, times[first]) {
                if t - f > SERIES_SPAN.max(dedupe_seconds * 3.0) {
                    return false;
                }
            }
            // Same shot as a photo of the series taken just before (people move, the camera pans
            // a little, so comparing with the last frame alone splits real bursts; comparing with
            // frames long before would chain different groups together).
            g.iter().rev().take(12).any(|&k| {
                let gap = match (ti, times[k]) {
                    (Some(t), Some(u)) => Some((t - u).abs()),
                    _ => None,
                };
                items[k].is_some_and(|b| match gap {
                    // Longer apart: only the same people sitting or standing still, same picture
                    // (a couple on a sofa shot every few seconds through an interview).
                    Some(d) if d > dedupe_seconds => d <= STILL_GAP && same_still(a, b),
                    _ => same_shot(a, b, gap),
                })
            })
        });
        match joined {
            Some(g) => g.push(i),
            None => series.push(vec![i]),
        }
    }
    series
}

fn dedupe(items: &[Option<&Analysis>], out: &mut [Verdict], order: &[usize], s: &Settings, rank: &[Option<f32>], rank_gain: f32) {
    let times: Vec<Option<f64>> = out.iter().map(|v| v.time).collect();
    let series = series(items, &times, order, s.dedupe_seconds);
    for g in series.into_iter().filter(|g| g.len() > 1) {
        let mut ranked = g.clone();
        let key: HashMap<usize, f32> = g.iter().map(|&i| (i, frame_rank(items[i], &out[i], s, rank[i], rank_gain))).collect();
        ranked.sort_by(|&x, &y| key[&y].total_cmp(&key[&x]).then(x.cmp(&y)));
        let best = ranked[0];
        // Two usable frames almost level: the AI should not pretend to know which one he wants.
        if let [a, b, ..] = ranked[..] {
            if key[&a] >= 100.0 && key[&b] >= 100.0 && key[&a] - key[&b] < UNSURE_GAP {
                out[best].unsure = true;
            }
        }
        // The rules picked another frame of this shot, but Sơn's way of choosing prefers this one.
        if rank[best].is_some() && out[best].decision == Decision::Review && !items[best].is_some_and(|a| flagged(a, s)) && g.iter().any(|&i| out[i].decision == Decision::Selected) {
            out[best].decision = Decision::Selected;
            out[best].notes.push("AI đã học: trong một loạt ảnh, bạn hay chọn tấm như tấm này".into());
        }
        let best_name = items[best].map(|a| a.name.clone()).unwrap_or_default();
        for (rank, &i) in ranked.iter().enumerate() {
            out[i].series = Some(best);
            let keepable = matches!(out[i].decision, Decision::Selected | Decision::Review);
            if rank >= s.keep_per_series.max(1) && keepable {
                out[i].decision = Decision::Rejected(Reason::Duplicate);
                out[i].notes.push(format!("Trùng với {best_name} (ảnh đẹp nhất trong loạt {} ảnh)", g.len()));
            }
        }
        // Several frames of one shot: Sơn meant it. Keep the best one if it is usable.
        // People called up in turn (awards, gifts, group photos) are often shot only twice each.
        let group = items[best].is_some_and(|a| a.people.faces.iter().filter(|f| f.main && !f.small).count() >= 2);
        let meant = if group { MEANT_GROUP } else { MEANT_SHOT };
        if s.options.keep_each_shot && g.len() >= meant && !g.iter().any(|&i| out[i].decision == Decision::Selected) {
            let usable = items[best].is_some_and(|a| !a.people.closed_eyes && !a.people.blurred_face && !flagged(a, s));
            let near = out[best].score >= s.threshold - s.review_margin;
            if usable && near && matches!(out[best].decision, Decision::Review | Decision::Rejected(Reason::LowScore)) {
                out[best].decision = Decision::Selected;
                out[best].notes.push(format!("Bạn chụp {} tấm cảnh này: giữ tấm đẹp nhất", g.len()));
            }
        }
    }
}

fn assign_moments(out: &mut [Verdict], order: &[usize], gap: f64) {
    let mut m = 0;
    let mut prev: Option<f64> = None;
    for &i in order {
        if let (Some(t), Some(p)) = (out[i].time, prev) {
            if t - p > gap {
                m += 1;
            }
        }
        if out[i].time.is_some() {
            prev = out[i].time;
        }
        out[i].moment = m;
    }
}

/// Each moment keeps at least its best usable photo.
fn cover_moments(items: &[Option<&Analysis>], out: &mut [Verdict], s: &Settings) {
    let n_moments = out.iter().map(|v| v.moment + 1).max().unwrap_or(0);
    for m in 0..n_moments {
        if out.iter().any(|v| v.moment == m && v.decision == Decision::Selected) {
            continue;
        }
        let floor = s.threshold - 2.5 * s.review_margin.max(0.5);
        let best = out
            .iter()
            .filter(|v| v.moment == m && v.score >= floor)
            .filter(|v| matches!(v.decision, Decision::Review | Decision::Rejected(Reason::LowScore) | Decision::Rejected(Reason::Composition)))
            .filter(|v| items[v.idx].is_some_and(|a| !a.people.closed_eyes && !flagged(a, s)))
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .map(|v| v.idx);
        if let Some(i) = best {
            out[i].decision = Decision::Selected;
            out[i].notes.push("Giữ lại để không thiếu khoảnh khắc này".into());
        }
    }
}

/// A photo that may be picked to fill a gap: not ruined, nobody important blinking.
fn fills_gap(v: &Verdict, a: Option<&Analysis>, floor: f32, s: &Settings) -> bool {
    v.score >= floor
        && v.fixes.is_empty()
        && matches!(v.decision, Decision::Review | Decision::Rejected(Reason::LowScore) | Decision::Rejected(Reason::Composition))
        && a.is_some_and(|a| !a.people.closed_eyes && !a.people.blurred_face && !flagged(a, s))
}

/// Every key person keeps their best usable photo of each moment they are in.
fn cover_key_people(items: &[Option<&Analysis>], out: &mut [Verdict], s: &Settings) {
    let mut seen: Vec<(u32, usize)> = out.iter().flat_map(|v| v.key_people.iter().map(move |&p| (p, v.moment))).collect();
    seen.sort_unstable();
    seen.dedup();
    let floor = s.threshold - 2.0 * s.review_margin.max(0.5);
    for (p, m) in seen {
        if out.iter().any(|v| v.moment == m && v.decision == Decision::Selected && v.key_people.contains(&p)) {
            continue;
        }
        let best = out
            .iter()
            .filter(|v| v.moment == m && v.key_people.contains(&p) && fills_gap(v, items[v.idx], floor, s))
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .map(|v| v.idx);
        if let Some(i) = best {
            out[i].decision = Decision::Selected;
            out[i].notes.push("Ảnh đẹp nhất của nhân vật quan trọng trong khoảnh khắc này".into());
        }
    }
}

/// A face big and clear enough to count someone as "in" a photo (about 9 % of the frame wide in a
/// 3:2 landscape): a guest at a table, a delegate on stage, not a head in the crowd.
const EVERYONE_MIN_AREA: f32 = 0.008;
/// Appearances that make someone part of the event rather than a passer-by.
const EVERYONE_MIN_PHOTOS: usize = 2;
/// Fingerprints kept per person while grouping faces.
const EVERYONE_REPS: usize = 6;

/// Everyone who appears clearly in two photos or more keeps one photo: if none of theirs is
/// picked, the best usable one is added (Cullr's "keeper of everyone"). People seen most often
/// come first, and at most a tenth more photos (at least 3) are added, so a post stays a post.
fn cover_everyone(items: &[Option<&Analysis>], out: &mut [Verdict], s: &Settings) {
    use crate::faceid::{similarity, SAME_PERSON};
    // Group the clear faces of the show into people by fingerprint.
    let mut people: Vec<(Vec<&[i8]>, Vec<usize>)> = vec![];
    for (i, a) in items.iter().enumerate() {
        let Some(a) = a else { continue };
        for f in a.people.faces.iter().filter(|f| f.main && !f.small && !f.id.is_empty() && f.bbox[2] * f.bbox[3] >= EVERYONE_MIN_AREA) {
            let best = people
                .iter()
                .enumerate()
                .filter(|(_, p)| p.1.last() != Some(&i))
                .filter_map(|(k, p)| p.0.iter().filter_map(|r| similarity(r, &f.id)).max_by(f32::total_cmp).map(|v| (k, v)))
                .filter(|&(_, v)| v >= SAME_PERSON)
                .max_by(|a, b| a.1.total_cmp(&b.1));
            match best {
                Some((k, _)) => {
                    if people[k].0.len() < EVERYONE_REPS {
                        people[k].0.push(&f.id);
                    }
                    people[k].1.push(i);
                }
                None => people.push((vec![&f.id], vec![i])),
            }
        }
    }
    people.retain(|p| p.1.len() >= EVERYONE_MIN_PHOTOS);
    people.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    let picked = out.iter().filter(|v| v.decision == Decision::Selected).count();
    let mut budget = (picked / 10).max(3);
    let floor = s.threshold - 2.0 * s.review_margin.max(0.5);
    for (_, photos) in people {
        if budget == 0 {
            break;
        }
        if photos.iter().any(|&i| out[i].decision == Decision::Selected) {
            continue;
        }
        let usable = |v: &Verdict| {
            v.score >= floor
                && v.fixes.is_empty()
                && matches!(v.decision, Decision::Review | Decision::Rejected(Reason::LowScore | Reason::Composition | Reason::Enough))
                && items[v.idx].is_some_and(|a| !a.people.closed_eyes && !a.people.blurred_face && !flagged(a, s))
        };
        let best = photos.iter().map(|&i| &out[i]).filter(|v| usable(v)).max_by(|a, b| a.score.total_cmp(&b.score)).map(|v| v.idx);
        if let Some(i) = best {
            out[i].decision = Decision::Selected;
            out[i].notes.push(format!("Người này có mặt trong {} ảnh mà chưa có ảnh nào được chọn: giữ tấm đẹp nhất", photos.len()));
            budget -= 1;
        }
    }
}

/// The event told whole: each kind of photo it has keeps its best usable one.
fn cover_story(items: &[Option<&Analysis>], out: &mut [Verdict], s: &Settings) {
    let floor = s.threshold - s.review_margin.max(0.5);
    for sc in crate::scene::Scene::ALL {
        if out.iter().any(|v| v.scene == sc && v.decision == Decision::Selected) {
            continue;
        }
        let best = out.iter().filter(|v| v.scene == sc && fills_gap(v, items[v.idx], floor, s)).max_by(|a, b| a.score.total_cmp(&b.score)).map(|v| v.idx);
        if let Some(i) = best {
            out[i].decision = Decision::Selected;
            out[i].notes.push(format!("Đủ loại ảnh kể câu chuyện: tấm «{}» đẹp nhất", sc.label()));
        }
    }
}

/// Photos of the same subject this far apart (seconds) are another time: the closing words, the
/// second group photo of the day.
const SUBJECT_GAP: f64 = 600.0;
/// Frames of a speaker just before or after, too turned to be matched by face: same subject when
/// this close (seconds) and the picture alike.
const SUBJECT_NEXT: f64 = 30.0;
/// The same people caught unposed (a couple talking in their seats, guests at a table): frames
/// this close (seconds) to the last one are the same scene.
const CANDID_GAP: f64 = 180.0;
/// Photos kept of one such scene (someone speaking from the floor, a couple talking): Sơn keeps
/// the best one.
const CANDID_MAX: usize = 1;
/// A scene of the same people this long (seconds) counts again: they are doing something else.
const CANDID_SPAN: f64 = 120.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SubjectKind {
    Speaker,
    Group,
    /// A person alone in the frame: a key person, or a portrait.
    Person,
    /// The same two people or more, unposed (talking, listening, at a table).
    Candid,
}

impl SubjectKind {
    fn max(self, s: &Settings) -> usize {
        match self {
            SubjectKind::Speaker => s.speaker_max,
            SubjectKind::Candid => s.subject_max.min(CANDID_MAX),
            _ => s.subject_max,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SubjectKind::Speaker => "người phát biểu",
            SubjectKind::Group => "nhóm",
            SubjectKind::Person => "nhân vật",
            SubjectKind::Candid => "cảnh",
        }
    }
}

/// What a photo is of, when it is one of the subjects Sơn counts: someone alone at the lectern,
/// a group posing, a person alone (a key person, or a portrait). Faces must be known by their
/// fingerprints to tell one subject from the next.
fn subject_kind(a: &Analysis, v: &Verdict) -> Option<SubjectKind> {
    use crate::scene::Scene;
    let solo = a.people.solo().filter(|f| !f.id.is_empty());
    match v.scene {
        Scene::Speaker if solo.is_some() => Some(SubjectKind::Speaker),
        Scene::Group if known_faces(a).len() >= 2 => Some(SubjectKind::Group),
        Scene::Portrait | Scene::Moment | Scene::Activity if solo.is_some() && (v.scene == Scene::Portrait || !v.key_people.is_empty()) => Some(SubjectKind::Person),
        Scene::Interaction | Scene::Moment | Scene::Activity | Scene::Portrait | Scene::Other if known_faces(a).len() >= 2 => Some(SubjectKind::Candid),
        _ => None,
    }
}

/// Whether two photos of one kind show the same subject.
fn same_subject(kind: SubjectKind, a: &Analysis, va: &Verdict, b: &Analysis, vb: &Verdict) -> bool {
    match kind {
        SubjectKind::Group | SubjectKind::Candid => same_group(a, b),
        _ => {
            if va.key_people.iter().any(|p| vb.key_people.contains(p)) {
                return true;
            }
            let (Some(fa), Some(fb)) = (a.people.solo(), b.people.solo()) else { return false };
            crate::faceid::similarity(&fa.id, &fb.id).unwrap_or(0.0) >= crate::faceid::SAME_PERSON
        }
    }
}

/// One subject: a speaker's speech, one group, one person alone, in timeline order.
pub struct Subject {
    pub kind: SubjectKind,
    pub members: Vec<usize>,
}

/// The subjects Sơn counts photos of (see [`subject_kind`]), photos in timeline `order`.
pub fn subjects(items: &[Option<&Analysis>], out: &[Verdict], order: &[usize]) -> Vec<Subject> {
    let mut subjects: Vec<Subject> = vec![];
    for &i in order {
        let Some(a) = items[i] else { continue };
        let Some(kind) = subject_kind(a, &out[i]) else { continue };
        let t = out[i].time;
        let near = |k: usize, gap: f64| match (t, out[k].time) {
            (Some(x), Some(y)) => (x - y).abs() <= gap,
            _ => true,
        };
        let gap = if kind == SubjectKind::Candid { CANDID_GAP } else { SUBJECT_GAP };
        let together = |k: SubjectKind| matches!(k, SubjectKind::Group | SubjectKind::Candid);
        let found = subjects.iter_mut().rev().find(|g| {
            (g.kind == kind || (together(g.kind) && together(kind)))
                && g.members.last().is_some_and(|&l| near(l, gap))
                && (kind != SubjectKind::Candid || g.members.first().is_some_and(|&f| near(f, CANDID_SPAN)))
                && g.members.iter().rev().take(12).any(|&k| {
                    let Some(b) = items[k] else { return false };
                    if same_subject(kind, a, &out[i], b, &out[k]) {
                        return true;
                    }
                    // The speaker turned away from the camera a moment, someone of the couple
                    // turned to the other: same place, same picture.
                    matches!(kind, SubjectKind::Speaker | SubjectKind::Candid)
                        && near(k, if kind == SubjectKind::Candid { CANDID_GAP } else { SUBJECT_NEXT })
                        && !other_people(a, b)
                        && crate::visual::similarity_content(&a.embed, &b.embed) >= if kind == SubjectKind::Candid { SAME_SHOT } else { SAME_SHOT_BURST }
                })
        });
        match found {
            Some(g) => g.members.push(i),
            None => subjects.push(Subject { kind, members: vec![i] }),
        }
    }
    subjects
}

/// Timeline order: by time when known, then by name order (input order).
pub fn timeline(out: &[Verdict]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..out.len()).collect();
    order.sort_by(|&x, &y| match (out[x].time, out[y].time) {
        (Some(a), Some(b)) => a.total_cmp(&b).then(x.cmp(&y)),
        _ => x.cmp(&y),
    });
    order
}

/// Per subject, as Sơn delivers: at most 3 photos (5 of a speaker), the best ones; and when he
/// has only 1 or 2 of a speaker, a group or a key person, the next best usable frames up to 3.
fn subject_quotas(items: &[Option<&Analysis>], out: &mut [Verdict], order: &[usize], s: &Settings, rank: &[Option<f32>], gain: f32) {
    let subjects = subjects(items, out, order);
    let floor = s.threshold - s.review_margin.max(0.5);
    for g in subjects {
        let key: HashMap<usize, f32> = g.members.iter().map(|&i| (i, frame_rank(items[i], &out[i], s, rank[i], gain))).collect();
        let mut ranked = g.members.clone();
        ranked.sort_by(|&x, &y| key[&y].total_cmp(&key[&x]).then(x.cmp(&y)));
        let picked: Vec<usize> = ranked.iter().copied().filter(|&i| out[i].decision == Decision::Selected).collect();
        let (max, label) = (g.kind.max(s).max(1), g.kind.label());
        for &i in picked.iter().skip(max) {
            out[i].decision = Decision::Rejected(Reason::Enough);
            out[i].notes.push(format!("Đã giữ {max} tấm đẹp nhất của {label} này"));
        }
        // Filling up: a speech, a group, a key person (not every portrait of a guest).
        let fill = match g.kind {
            SubjectKind::Candid => false,
            SubjectKind::Person => g.members.iter().any(|&i| !out[i].key_people.is_empty()),
            _ => true,
        };
        let want = s.subject_fill.min(max);
        let mut n = picked.len().min(max);
        if !fill || n >= want {
            continue;
        }
        for &i in &ranked {
            if n >= want {
                break;
            }
            let a = items[i];
            let sour = a.and_then(|a| a.people.solo()).and_then(|f| f.negative()).unwrap_or(0.0) >= 0.5;
            if out[i].decision != Decision::Selected && !sour && fills_gap(&out[i], a, floor, s) {
                out[i].decision = Decision::Selected;
                out[i].notes.push(format!("Giữ đủ {want} tấm đẹp nhất của {label} này"));
                n += 1;
            }
        }
    }
}

/// Long side (pixels) under which a photo is fine for the web but not for large prints.
const LOW_RES: u32 = 2000;

/// Scenes for a post: a speaker's speech, one group, the same people talking (see [`subjects`]),
/// a burst, and in one moment the photos that show the same thing from about the same place
/// (the stage during one song, the hall from the back, the welcome desk).
fn scenes(items: &[Option<&Analysis>], out: &[Verdict], order: &[usize]) -> Vec<Vec<usize>> {
    let mut of: Vec<Option<usize>> = vec![None; out.len()];
    let mut scenes: Vec<Vec<usize>> = vec![];
    for g in subjects(items, out, order) {
        for &i in &g.members {
            of[i] = Some(scenes.len());
        }
        scenes.push(g.members);
    }
    for &i in order {
        let Some(a) = items[i] else { continue };
        if of[i].is_some() {
            continue;
        }
        // A frame of a burst goes with the burst's best frame.
        let mut found = out[i].series.and_then(|b| of[b]);
        if found.is_none() {
            found = scenes.iter().enumerate().rev().take(30).find_map(|(k, g)| {
                let alike = g.iter().rev().take(12).any(|&j| {
                    out[j].moment == out[i].moment
                        && out[j].scene == out[i].scene
                        && items[j].is_some_and(|b| !other_people(a, b) && same_people_layout(a, b) && crate::visual::similarity_content(&a.embed, &b.embed) >= SAME_SCENE)
                });
                alike.then_some(k)
            });
        }
        match found {
            Some(k) => {
                scenes[k].push(i);
                of[i] = Some(k);
            }
            None => {
                of[i] = Some(scenes.len());
                scenes.push(vec![i]);
            }
        }
    }
    scenes
}

/// Two photos of one moment this alike (image model, content only) show the same scene.
const SAME_SCENE: f32 = 0.8;

/// Sơn posts the show (fanpage, website): one photo of each scene, the best usable one.
fn post_plan(items: &[Option<&Analysis>], out: &mut [Verdict], order: &[usize], s: &Settings, rank: &[Option<f32>], gain: f32) {
    let floor = s.threshold - s.review_margin.max(0.5);
    for g in scenes(items, out, order) {
        let key: HashMap<usize, f32> = g.iter().map(|&i| (i, frame_rank(items[i], &out[i], s, rank[i], gain))).collect();
        let mut ranked = g.clone();
        ranked.sort_by(|&x, &y| key[&y].total_cmp(&key[&x]).then(x.cmp(&y)));
        let best = ranked.iter().copied().find(|&i| out[i].decision == Decision::Selected).or_else(|| ranked.iter().copied().find(|&i| fills_gap(&out[i], items[i], floor, s)));
        let Some(best) = best else { continue };
        if out[best].decision != Decision::Selected {
            out[best].decision = Decision::Selected;
            out[best].notes.push("Tấm đẹp nhất của cảnh này".into());
        }
        let name = items[best].map(|a| a.name.clone()).unwrap_or_default();
        for &i in &g {
            if i != best && out[i].decision == Decision::Selected {
                out[i].decision = Decision::Rejected(Reason::Enough);
                out[i].notes.push(format!("Mỗi cảnh một ảnh: đã chọn {name}"));
            }
        }
    }
}

/// Keep at most `n` selected photos; each moment's best goes in first. For a post the ones left
/// out are dropped (the post is full), otherwise they wait in review.
fn limit(out: &mut [Verdict], n: usize, post: bool) {
    let mut sel: Vec<usize> = out.iter().filter(|v| v.decision == Decision::Selected).map(|v| v.idx).collect();
    if sel.len() <= n {
        return;
    }
    sel.sort_by(|&x, &y| out[y].score.total_cmp(&out[x].score));
    let mut rank_in_moment = HashMap::new();
    let mut key: Vec<(usize, usize)> = vec![];
    for &i in &sel {
        let r = rank_in_moment.entry(out[i].moment).or_insert(0usize);
        key.push((*r, i));
        *r += 1;
    }
    key.sort_by(|a, b| a.0.cmp(&b.0).then(out[b.1].score.total_cmp(&out[a.1].score)));
    for &(_, i) in &key[n..] {
        if post {
            out[i].decision = Decision::Rejected(Reason::Enough);
            out[i].notes.push(format!("Bài đăng đã đủ {n} ảnh"));
        } else {
            out[i].decision = Decision::Review;
            out[i].notes.push(format!("Vượt giới hạn {n} ảnh đã chọn"));
        }
    }
}

/// Apply Sơn's manual choice to one photo.
/// Sơn's own choice. It counts as his even when it matches the AI (with AI picking off, the
/// AI's opinion is only advice).
pub fn set_manual(v: &mut Verdict, d: Decision) {
    v.decision = d;
    v.overridden = true;
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Summary {
    pub total: usize,
    pub selected: usize,
    pub review: usize,
    pub rejected: usize,
    pub by_reason: Vec<(String, usize)>,
    pub moments: usize,
    pub series: usize,
}

pub fn summarize(v: &[Verdict]) -> Summary {
    let mut by: HashMap<Reason, usize> = HashMap::new();
    let mut s = Summary { total: v.len(), ..Default::default() };
    for x in v {
        match x.decision {
            Decision::Selected => s.selected += 1,
            Decision::Review => s.review += 1,
            Decision::Rejected(r) => {
                s.rejected += 1;
                *by.entry(r).or_default() += 1;
            }
        }
    }
    s.by_reason = Reason::ALL.iter().filter_map(|r| by.get(r).map(|n| (r.label().to_string(), *n))).collect();
    s.moments = v.iter().map(|x| x.moment + 1).max().unwrap_or(0);
    s.series = v.iter().filter_map(|x| x.series).collect::<std::collections::HashSet<_>>().len();
    s
}

#[cfg(test)]
mod tests {
    /// The rules before picking for a post (one photo per scene): what most tests check.
    fn classic() -> Settings {
        let mut s = Settings::default();
        s.options.for_post = false;
        s
    }

    use super::*;
    use crate::metrics::Signature;

    fn photo(name: &str, t: f64, sc: [f32; 5], bits: u64) -> Analysis {
        let mut a = Analysis::default();
        a.name = name.into();
        a.time = Some(t);
        a.scores.exposure = sc[0];
        a.scores.sharp = sc[1];
        a.scores.comp = sc[2];
        a.scores.color = sc[3];
        a.scores.noise = sc[4];
        a.exposure.mean = 118.0;
        a.signature = Signature { bits, colors: vec![100; 192], aspect: 1.5 };
        a
    }

    #[test]
    fn a_faulty_photo_with_feeling_is_shown_as_maybe_a_moment() {
        let good = photo("a", 0.0, [9.0, 9.0, 8.0, 8.0, 9.0], 1);
        let mut eyes = photo("c", 200.0, [9.0, 9.0, 8.0, 8.0, 9.0], 3);
        eyes.people.closed_eyes = true;
        eyes.scores.people = Some(3.0);
        let mut hand = eyes.clone();
        hand.name = "h".into();
        hand.time = Some(400.0);
        hand.people.hands_meet = true;
        let items = vec![Some(&good), Some(&eyes), Some(&hand)];
        let v = cull(&items, &classic(), None);
        assert_eq!(v[1].decision, Decision::Rejected(Reason::ClosedEyes));
        assert!(!v[1].maybe_moment && !v[0].maybe_moment);
        assert_eq!(v[2].decision, Decision::Rejected(Reason::ClosedEyes));
        assert!(v[2].maybe_moment, "{:?}", v[2].notes);
        assert!(v[2].notes.iter().any(|n| n.starts_with("Có thể là khoảnh khắc")));
        // Looks like the moments Sơn kept: shown too, with the reason.
        let dim = crate::clip::DIM;
        let mut p = Profile::new("x");
        let vec_of = |k: usize| -> Vec<i8> { (0..dim).map(|j| if j % 5 == k { 60 } else { 0 }).collect() };
        let mut m = Vec::new();
        for n in 0..2 {
            let mut x = learn::Sample::new(format!("/m/{n}.jpg"), &good, true, false, true);
            x.c = vec_of(0);
            x.moment = true;
            m.push(x);
        }
        p.add(m);
        p.train();
        let mut like = eyes.clone();
        like.clip = vec_of(0);
        let items = vec![Some(&good), Some(&eyes), Some(&like)];
        let v = cull(&items, &classic(), Some(&p));
        assert!(!v[1].maybe_moment);
        assert!(v[2].notes.iter().any(|n| n.contains("giống những khoảnh khắc")), "{:?}", v[2].notes);
        // Moments never teach what a good photo is.
        assert!(!p.ready() && p.moment_count() == 2);
    }

    #[test]
    fn shoot_modes_judge_their_own_way() {
        let good = photo("a", 0.0, [9.0, 9.0, 8.0, 8.0, 9.0], 1);
        let mut eyes = photo("c", 200.0, [9.0, 9.0, 8.0, 8.0, 9.0], 3);
        eyes.people.closed_eyes = true;
        eyes.scores.people = Some(3.0);
        let soft = photo("d", 400.0, [9.0, 5.2, 8.0, 8.0, 9.0], 4);
        let items = vec![Some(&good), Some(&eyes), Some(&soft)];
        let mut s = classic();
        // Events: closed eyes out.
        assert_eq!(cull(&items, &s, None)[1].decision, Decision::Rejected(Reason::ClosedEyes));
        // Studio: closed eyes only warned, never rejected for them.
        s.options.mode = ShootMode::Studio;
        let v = cull(&items, &s, None);
        assert_ne!(v[1].decision, Decision::Rejected(Reason::ClosedEyes));
        assert!(v[1].notes.iter().any(|n| n.contains("chỉ cảnh báo")), "{:?}", v[1].notes);
        assert_eq!(v[0].decision, Decision::Selected);
        // Product: faces ignored, a frame softer than product sharpness rejected.
        s.options.mode = ShootMode::Product;
        let v = cull(&items, &s, None);
        assert_eq!(v[0].decision, Decision::Selected);
        assert_ne!(v[1].decision, Decision::Rejected(Reason::ClosedEyes));
        assert_eq!(v[2].decision, Decision::Rejected(Reason::Blurry));
        // Same angle shot twice: the clearly softer frame is a shake.
        let a = photo("p1", 0.0, [9.0, 9.0, 8.0, 8.0, 9.0], 7);
        let b = photo("p2", 60.0, [9.0, 7.0, 8.0, 8.0, 9.0], 7);
        let v = cull(&[Some(&a), Some(&b)], &s, None);
        assert_eq!(v[0].series, v[1].series, "same angle");
        assert_eq!(v[1].decision, Decision::Rejected(Reason::Blurry), "{:?}", v[1].notes);
    }

    #[test]
    fn shoot_modes_keep_camera_stars_and_ai_opinion() {
        // A soft product shot Sơn starred on the camera, with stars picking: still chosen.
        let mut soft = photo("p", 0.0, [9.0, 4.0, 8.0, 8.0, 9.0], 1);
        soft.stars = 3;
        let good = photo("q", 400.0, [9.0, 9.0, 8.0, 8.0, 9.0], 0xF0F0);
        let mut s = classic();
        s.options.mode = ShootMode::Product;
        s.options.stars = StarMode::Pick;
        let v = cull(&[Some(&soft), Some(&good)], &s, None);
        assert_eq!(v[0].decision, Decision::Selected, "{:?}", v[0].notes);
        // «AI tự chọn» off: everything waits for Sơn, but the AI's opinion is still shown.
        s.options.stars = StarMode::Off;
        s.options.ai_pick = false;
        let v = cull(&[Some(&soft), Some(&good)], &s, None);
        assert_eq!(v[0].decision, Decision::Review);
        assert_eq!(v[0].ai_decision, Decision::Rejected(Reason::Blurry));
        assert_eq!(v[1].decision, Decision::Review);
        assert_eq!(v[1].ai_decision, Decision::Selected);
    }

    #[test]
    fn decisions_follow_scores_and_faults() {
        let good = photo("a", 0.0, [9.0, 9.0, 8.0, 8.0, 9.0], 1);
        let blurry = photo("b", 100.0, [9.0, 1.5, 8.0, 8.0, 9.0], 2);
        let mut eyes = photo("c", 200.0, [9.0, 9.0, 8.0, 8.0, 9.0], 3);
        eyes.people.closed_eyes = true;
        eyes.scores.people = Some(3.0);
        let mid = photo("d", 300.0, [7.0, 7.0, 6.5, 7.0, 7.0], 4);
        let items = vec![Some(&good), Some(&blurry), Some(&eyes), Some(&mid), None];
        let v = cull(&items, &classic(), None);
        assert_eq!(v[0].decision, Decision::Selected);
        assert_eq!(v[1].decision, Decision::Rejected(Reason::Blurry));
        assert!(v[1].score <= 4.5);
        assert_eq!(v[2].decision, Decision::Rejected(Reason::ClosedEyes));
        assert_eq!(v[3].decision, Decision::Review);
        assert_eq!(v[4].decision, Decision::Rejected(Reason::Broken));
    }

    #[test]
    fn keeps_best_of_a_burst() {
        let a = photo("a", 0.0, [8.0, 8.0, 8.0, 8.0, 8.0], 0xFF);
        let b = photo("b", 1.0, [9.0, 9.0, 9.0, 9.0, 9.0], 0xFF);
        let c = photo("c", 2.0, [8.5, 8.5, 8.5, 8.5, 8.5], 0xFE);
        let d = photo("d", 3.0, [9.0, 9.0, 9.0, 9.0, 9.0], !0xFF);
        let items = vec![Some(&a), Some(&b), Some(&c), Some(&d)];
        let v = cull(&items, &classic(), None);
        assert_eq!(v[1].decision, Decision::Selected);
        assert_eq!(v[0].decision, Decision::Rejected(Reason::Duplicate));
        assert_eq!(v[2].decision, Decision::Rejected(Reason::Duplicate));
        assert_eq!(v[3].decision, Decision::Selected, "different picture is not a duplicate");
        assert_eq!(v[0].series, Some(1));
    }

    #[test]
    fn moments_and_limits() {
        let a = photo("a", 0.0, [9.0; 5], 1);
        let b = photo("b", 10.0, [8.0; 5], 0xF0F0);
        let c = photo("c", 1000.0, [6.0; 5], 3);
        let items = vec![Some(&a), Some(&b), Some(&c)];
        let mut s = classic();
        let v = cull(&items, &s, None);
        assert_eq!((v[0].moment, v[2].moment), (0, 1));
        assert_ne!(v[2].decision, Decision::Selected);
        s.options.moments = true;
        s.max_selected = Some(2);
        let v = cull(&items, &s, None);
        assert_eq!(v[2].decision, Decision::Selected, "only photo of its moment is kept");
        assert_eq!(v[0].decision, Decision::Selected);
        assert_eq!(v[1].decision, Decision::Review, "limit drops the second photo of moment 0, not moment 1's only photo");
    }

    #[test]
    fn fix_instead_of_reject_rescues_tilt() {
        let mut a = photo("a", 0.0, [9.0, 9.0, 5.0, 9.0, 9.0], 1);
        a.comp.horizon_found = true;
        a.comp.tilt_deg = 5.0;
        let items = vec![Some(&a)];
        let mut s = classic();
        assert_eq!(cull(&items, &s, None)[0].decision, Decision::Rejected(Reason::Tilted));
        s.options.fix_instead_of_reject = true;
        // A good photo that only needs straightening is chosen, the fix noted.
        let v = cull(&items, &s, None);
        assert_eq!(v[0].decision, Decision::Selected, "{:?}", v[0].notes);
        assert!(v[0].fixes[0].starts_with("Xoay thẳng"));
        // Below the pick score it waits in review with the fix.
        s.threshold = v[0].score + 0.5;
        assert_eq!(cull(&items, &s, None)[0].decision, Decision::Review);
    }

    #[test]
    fn camera_stars_filter_or_pick() {
        let mut items: Vec<Analysis> = (0..6u64).map(|i| photo(&format!("p{i}"), i as f64 * 600.0, [8.0; 5], i.wrapping_mul(0x9e37_79b9_7f4a_7c15))).collect();
        items[1].stars = 3;
        items[4].protected = true;
        let refs: Vec<Option<&Analysis>> = items.iter().map(Some).collect();
        let mut s = classic();
        s.options.stars = StarMode::Pick;
        let v = cull(&refs, &s, None);
        let picked: Vec<usize> = v.iter().filter(|x| x.decision.keep()).map(|x| x.idx).collect();
        assert_eq!(picked, vec![1, 4]);
        assert!(v.iter().filter(|x| !x.decision.keep()).all(|x| x.decision == Decision::Rejected(Reason::NotStarred)));
        // Filter: the starred ones still go through the AI; the rest are out.
        s.options.stars = StarMode::Filter;
        let v = cull(&refs, &s, None);
        assert!(v.iter().filter(|x| ![1, 4].contains(&x.idx)).all(|x| x.decision == Decision::Rejected(Reason::NotStarred)));
        assert!(v[1].decision != Decision::Rejected(Reason::NotStarred));
        // Everything read-only (copied from a disc): the lock means nothing.
        for a in &mut items {
            a.protected = true;
        }
        let refs: Vec<Option<&Analysis>> = items.iter().map(Some).collect();
        s.options.stars = StarMode::Pick;
        let v = cull(&refs, &s, None);
        assert_eq!(v.iter().filter(|x| x.decision.keep()).map(|x| x.idx).collect::<Vec<_>>(), vec![1]);
    }

    /// A look vector at cosine ~`c` from look `base` (seeded noise mixed in).
    fn look(base: u32, c: f32, seed: u32) -> Vec<i8> {
        let v = |k: u32, i: usize| (((i as u32).wrapping_mul(2654435761).wrapping_add(k.wrapping_mul(40503)) >> 7) % 200) as f32 - 100.0;
        let mix = (1.0 / (c * c) - 1.0).max(0.0).sqrt();
        let raw: Vec<f32> = (0..crate::visual::FULL).map(|i| v(base, i) + mix * v(seed + 1000, i)).collect();
        // Each part is stored at unit length (scaled to 127), like the real vectors.
        let (d, r) = (crate::visual::DIM, crate::visual::REG);
        let mut out = vec![];
        for part in [&raw[..d], &raw[d..d + r], &raw[d + r..]] {
            let n = part.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            out.extend(part.iter().map(|x| (x / n * 127.0).round().clamp(-127.0, 127.0) as i8));
        }
        out
    }

    fn face(x: f32) -> crate::faces::FaceInfo {
        crate::faces::FaceInfo { bbox: [x, 0.3, 0.06, 0.09], main: true, eye_seen: true, ..Default::default() }
    }

    fn shot(name: &str, t: f64, score: f32, base: u32, c: f32, seed: u32, people: usize) -> Analysis {
        let mut a = photo(name, t, [score; 5], seed as u64 * 7919);
        a.embed = look(base, c, seed);
        a.people.faces = (0..people).map(|k| face(0.1 + k as f32 * 0.13)).collect();
        a
    }

    #[test]
    fn bursts_group_by_picture_and_people() {
        // One press of the shutter, the speaker moving: frames 0.5 s apart, pictures alike.
        let burst: Vec<Analysis> = (0..4).map(|k| shot(&format!("b{k}"), 100.0 + k as f64 * 0.5, 8.0 + k as f32 * 0.2, 1, 0.94, k, 1)).collect();
        let c = crate::visual::similarity_content(&burst[0].embed, &burst[1].embed);
        assert!(c > 0.78 && c < 0.86, "test frames should be in the burst-only band: {c}");
        let refs: Vec<_> = burst.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        assert_eq!(v.iter().filter(|x| x.decision == Decision::Selected).count(), 1, "{:?}", v.iter().map(|x| x.decision).collect::<Vec<_>>());
        assert_eq!(v[3].decision, Decision::Selected);

        // Award groups on one stage: same backdrop, 5, 3, 6 people, photographed a few seconds
        // apart. Each group is its own shot.
        let mut g = vec![];
        for (n, people) in [5usize, 3, 6].iter().enumerate() {
            for k in 0..3 {
                g.push(shot(&format!("g{n}-{k}"), 200.0 + n as f64 * 6.0 + k as f64 * 0.7, 8.2 + k as f32 * 0.1, 2, 0.97, (n * 10 + k) as u32, *people));
            }
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        let picked: Vec<&str> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| g[x.idx].name.as_str()).collect();
        assert_eq!(picked, vec!["g0-2", "g1-2", "g2-2"], "{:?}", v.iter().map(|x| (g[x.idx].name.clone(), x.decision, x.series, x.score)).collect::<Vec<_>>());
    }

    #[test]
    fn frames_under_a_second_apart_are_one_shot_though_the_faces_differ() {
        // Dancers on stage, 0.9 s apart: turning, their face fingerprints do not match.
        let mut a = shot("HANU9627", 500.0, 9.3, 3, 0.97, 1, 3);
        let mut b = shot("HANU9629", 500.9, 9.2, 3, 0.97, 2, 3);
        for (k, f) in a.people.faces.iter_mut().enumerate() {
            f.id = person(70 + k as u32);
        }
        for (k, f) in b.people.faces.iter_mut().enumerate() {
            f.id = person(80 + k as u32);
        }
        assert!(other_people(&a, &b), "the test needs faces the fingerprints tell apart");
        let v = cull(&[Some(&a), Some(&b)], &classic(), None);
        assert_eq!(v.iter().filter(|x| x.decision == Decision::Selected).count(), 1, "{:?}", v.iter().map(|x| (x.decision, x.series)).collect::<Vec<_>>());
    }

    #[test]
    fn for_a_post_each_scene_gives_its_one_best_photo() {
        let ids: Vec<Vec<i8>> = (90..100).map(person).collect();
        let mut g = vec![];
        // A speech: 12 good photos of one speaker over four minutes.
        for k in 0..12u32 {
            let mut a = shot(&format!("pb{k}"), 1000.0 + k as f64 * 20.0, 8.0 + (k % 5) as f32 * 0.2, 100 + k, 1.0, k, 1);
            a.people.faces[0].id = ids[0].clone();
            a.objects = vec![(650, 30)];
            g.push(a);
        }
        // A song on stage from the back of the hall: 10 frames 20 s apart, the same view.
        for k in 0..10u32 {
            let mut a = shot(&format!("ca{k}"), 2000.0 + k as f64 * 20.0, 8.5 + (k % 3) as f32 * 0.2, 7, 0.97, 200 + k, 0);
            a.signature.bits = (k as u64 + 3).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            g.push(a);
        }
        // Three award groups called up one after another, the same backdrop.
        for (n, people) in [5usize, 3, 6].iter().enumerate() {
            for k in 0..2 {
                let mut a = shot(&format!("g{n}-{k}"), 3000.0 + n as f64 * 25.0 + k as f64 * 3.0, 8.2 + k as f32 * 0.1, 2, 0.97, (n * 10 + k) as u32 + 300, *people);
                for (j, f) in a.people.faces.iter_mut().enumerate() {
                    f.id = ids[1 + (n * 3 + j) % 9].clone();
                }
                g.push(a);
            }
        }
        // The welcome desk, nothing quite at the pick score: its best frame still goes in.
        for k in 0..3u32 {
            g.push(shot(&format!("le{k}"), 4000.0 + k as f64 * 15.0, 6.8 + k as f32 * 0.1, 9, 0.97, 400 + k, 0));
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &Settings::default(), None);
        let picked: Vec<&str> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| g[x.idx].name.as_str()).collect();
        let count = |p: &str| picked.iter().filter(|n| n.starts_with(p)).count();
        assert_eq!((count("pb"), count("ca"), count("g0"), count("g1"), count("g2"), count("le")), (1, 1, 1, 1, 1, 1), "{picked:?}");
        assert!(picked.contains(&"le2"), "{picked:?}");
        // The speaker's best pose is the one kept.
        assert!(["pb4", "pb9"].iter().any(|n| picked.contains(n)), "{picked:?}");
    }

    #[test]
    fn a_post_holds_eighty_photos_spread_over_the_moments() {
        // 100 different good photos in 5 moments: 80 go in, 16 of each moment.
        let g: Vec<Analysis> = (0..100u32).map(|k| photo(&format!("p{k}"), (k / 20) as f64 * 1000.0 + (k % 20) as f64 * 30.0, [8.0 + (k % 7) as f32 * 0.2; 5], (k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))).collect();
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &Settings::default(), None);
        let sel: Vec<&Verdict> = v.iter().filter(|x| x.decision == Decision::Selected).collect();
        assert_eq!(sel.len(), crate::options::POST_MAX);
        for m in 0..5 {
            assert_eq!(sel.iter().filter(|x| x.moment == m).count(), 16);
        }
        assert!(v.iter().filter(|x| x.decision != Decision::Selected).all(|x| x.decision == Decision::Rejected(Reason::Enough)));
        // His own limit wins.
        let mut s = Settings::default();
        s.max_selected = Some(30);
        assert_eq!(cull(&refs, &s, None).iter().filter(|x| x.decision == Decision::Selected).count(), 30);
    }

    fn person(k: u32) -> Vec<i8> {
        // Independent pseudo-random vectors: different people are unrelated (|cosine| ~0.1).
        let h = |i: u32| {
            let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B).rotate_left(13);
            x ^= x >> 16;
            x = x.wrapping_mul(0x7FEB_352D);
            x ^= x >> 15;
            x = x.wrapping_mul(0x846C_A68B);
            x ^ (x >> 16)
        };
        let v: Vec<f32> = (0..crate::faceid::DIM as u32).map(|i| (h(i) % 2001) as f32 - 1000.0).collect();
        crate::faceid::quantise(&v).unwrap()
    }

    #[test]
    fn diplomas_handed_one_after_another_keep_one_photo_each() {
        // The same leader on the right hands a diploma to student after student at the same
        // spot, each shot twice, a few seconds apart: the pictures are practically identical,
        // only the student's face tells them apart.
        let ids: Vec<Vec<i8>> = (0..6).map(person).collect();
        for a in 0..6 {
            for b in a + 1..6 {
                assert!(crate::faceid::similarity(&ids[a], &ids[b]).unwrap().abs() < crate::faceid::OTHER_PERSON);
            }
        }
        let mut g = vec![];
        for st in 1..6u32 {
            for k in 0..2 {
                let mut a = photo(&format!("sv{st}-{k}"), 300.0 + st as f64 * 4.0 + k as f64 * 0.8, [8.2 + k as f32 * 0.1; 5], 4242);
                a.embed = look(3, 0.99, st * 10 + k);
                let mut leader = face(0.6);
                leader.id = ids[0].clone();
                let mut student = face(0.35);
                student.id = ids[st as usize].clone();
                a.people.faces = vec![student, leader];
                g.push(a);
            }
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        let picked: Vec<&str> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| g[x.idx].name.as_str()).collect();
        assert_eq!(picked, vec!["sv1-1", "sv2-1", "sv3-1", "sv4-1", "sv5-1"], "{:?}", v.iter().map(|x| (g[x.idx].name.clone(), x.decision, x.series)).collect::<Vec<_>>());

        // Without fingerprints (older analysis) they would all be one shot.
        for a in g.iter_mut() {
            a.people.faces.iter_mut().for_each(|f| f.id.clear());
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        assert_eq!(cull(&refs, &classic(), None).iter().filter(|x| x.decision == Decision::Selected).count(), 1);
    }

    #[test]
    fn one_group_shot_over_several_seconds_is_one_shot() {
        // A group photo: 4 people, 5 frames 3 s apart, people shifting so the pictures differ
        // more than a burst's. Then the next group, 3 s later, same backdrop.
        let ids: Vec<Vec<i8>> = (10..18).map(person).collect();
        let mut g = vec![];
        for (n, who) in [&ids[0..4], &ids[4..8]].iter().enumerate() {
            for k in 0..5 {
                let mut a = shot(&format!("nhom{n}-{k}"), 100.0 + (n * 5 + k) as f64 * 3.0, 8.0 + k as f32 * 0.1, 5, 0.94, (n * 10 + k) as u32, 4);
                // People moved: the pixel fingerprints differ too.
                a.signature.bits = ((n * 5 + k) as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                for (f, id) in a.people.faces.iter_mut().zip(who.iter()) {
                    f.id = id.clone();
                }
                g.push(a);
            }
        }
        let c = crate::visual::similarity_content(&g[0].embed, &g[1].embed);
        assert!(c > 0.78 && c < 0.86, "frames of one group should only match as one group: {c}");
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        let picked: Vec<&str> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| g[x.idx].name.as_str()).collect();
        assert_eq!(picked, vec!["nhom0-4", "nhom1-4"], "{:?}", v.iter().map(|x| (g[x.idx].name.clone(), x.decision, x.series)).collect::<Vec<_>>());
        // Without fingerprints the pictures alone are too different 3 s apart.
        for a in g.iter_mut() {
            a.people.faces.iter_mut().for_each(|f| f.id.clear());
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        assert!(v.iter().filter(|x| x.decision == Decision::Selected).count() > 2, "{:?}", v.iter().map(|x| (g[x.idx].name.clone(), x.decision, x.series, x.score)).collect::<Vec<_>>());
    }

    #[test]
    fn the_story_keeps_one_of_each_kind_and_key_people_are_not_dropped() {
        // Ten good photos of people, and one detail shot (no faces) a little under the pick score.
        let mut g: Vec<Analysis> = (0..10).map(|k| shot(&format!("a{k}"), k as f64 * 100.0, 8.5, 10 + k, 1.0, k, 2)).collect();
        let mut d = photo("logo", 2000.0, [7.0; 5], 99);
        d.embed = look(50, 1.0, 1);
        g.push(d);
        // A key person in a weak photo of its own moment.
        let mut kp = shot("thay", 5000.0, 5.6, 60, 1.0, 3, 1);
        kp.key_faces = vec![(0, 7)];
        g.push(kp);
        let refs: Vec<_> = g.iter().map(Some).collect();
        let mut on = classic();
        on.options.key_people = true;
        let v = cull(&refs, &on, None);
        assert_eq!(v[10].scene, crate::scene::Scene::Detail);
        assert_eq!(v[10].decision, Decision::Selected, "{:?}", v[10].notes);
        assert_eq!(v[11].key_people, vec![7]);
        assert_eq!(v[11].decision, Decision::Selected, "{:?}", v[11].notes);
        let mut s = classic();
        s.options.story = false;
        s.options.key_people = false;
        let v = cull(&refs, &s, None);
        assert_eq!(v[10].decision, Decision::Review);
        assert_eq!(v[11].decision, Decision::Rejected(Reason::LowScore));
        s.options.key_people = true;
        // Too weak to be picked for him alone, but never rejected.
        g[11].scores = crate::analyze::Scores { exposure: 4.5, sharp: 4.5, comp: 4.5, color: 4.5, noise: 4.5, people: None };
        let refs: Vec<_> = g.iter().map(Some).collect();
        assert_eq!(cull(&refs, &s, None)[11].decision, Decision::Review);
    }

    #[test]
    fn a_shot_taken_many_times_keeps_its_best() {
        // Just under the pick score: one is kept anyway (he shot it three times), and in a
        // group the frame where nobody blinks wins.
        let mut g: Vec<Analysis> = (0..3).map(|k| shot(&format!("s{k}"), 50.0 + k as f64, 7.0, 3, 0.95, k, 4)).collect();
        g[0].scores.exposure = 7.3;
        g[0].people.faces[2].closed = true;
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        let picked: Vec<usize> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| x.idx).collect();
        assert_eq!(picked.len(), 1, "{:?}", v.iter().map(|x| (x.decision, x.score)).collect::<Vec<_>>());
        assert_ne!(picked[0], 0, "the frame with someone blinking loses");
        let mut s = classic();
        s.options.keep_each_shot = false;
        s.options.story = false;
        assert!(cull(&refs, &s, None).iter().all(|x| x.decision != Decision::Selected));
    }

    #[test]
    fn a_speaker_looking_down_is_for_review() {
        let mut a = shot("talk", 0.0, 9.0, 4, 1.0, 1, 1);
        a.people.faces[0].down = true;
        let mut b = shot("moment", 500.0, 9.0, 5, 1.0, 2, 3);
        b.people.faces[0].down = true;
        // Head upright, eyelids lowered on the notes (the eye model half sure they are closed).
        let mut c = shot("reading", 1000.0, 9.0, 6, 1.0, 3, 1);
        c.people.faces[0].eye_p = Some(0.5);
        c.people.faces[0].p_closed = 0.26;
        let mut d = shot("eyes up", 1500.0, 9.0, 7, 1.0, 4, 1);
        d.people.faces[0].eye_p = Some(1e-6);
        d.people.faces[0].p_closed = 0.01;
        // One of two people looking down at the table.
        let mut e = shot("pair", 2000.0, 9.0, 8, 1.0, 5, 2);
        e.people.faces[1].eye_p = Some(0.5);
        e.people.faces[1].p_closed = 0.26;
        let refs = vec![Some(&a), Some(&b), Some(&c), Some(&d), Some(&e)];
        let v = cull(&refs, &classic(), None);
        assert_eq!(v[0].decision, Decision::Review);
        assert_eq!(v[1].decision, Decision::Selected, "looking down in a moment with others is fine");
        assert_eq!(v[2].decision, Decision::Review, "{:?}", v[2].notes);
        assert_eq!(v[3].decision, Decision::Selected);
        assert_eq!(v[4].decision, Decision::Review, "{:?}", v[4].notes);
        let mut s = classic();
        s.options.speaker_head_up = false;
        assert_eq!(cull(&refs, &s, None)[0].decision, Decision::Selected);
    }

    #[test]
    fn each_speaker_group_and_key_person_gets_three_to_five() {
        // A speech: 12 good photos of the same speaker at the microphone over four minutes, each
        // its own pose (no bursts). Then a group photo shot 6 times, people shifting, then a key
        // person alone, 2 good frames and 3 just under the pick score.
        let ids: Vec<Vec<i8>> = (30..40).map(person).collect();
        let mut g = vec![];
        for k in 0..12u32 {
            let mut a = shot(&format!("pb{k}"), 1000.0 + k as f64 * 20.0, 8.0 + (k % 5) as f32 * 0.2, 100 + k, 1.0, k, 1);
            a.people.faces[0].id = ids[0].clone();
            a.objects = vec![(650, 30)];
            g.push(a);
        }
        for k in 0..6u32 {
            let mut a = shot(&format!("tt{k}"), 2000.0 + k as f64 * 20.0, 8.2 + k as f32 * 0.1, 200 + k, 1.0, 50 + k, 4);
            for (f, id) in a.people.faces.iter_mut().zip(&ids[1..5]) {
                f.id = id.clone();
            }
            g.push(a);
        }
        for k in 0..5u32 {
            let score = if k < 2 { 8.4 } else { 7.0 + k as f32 * 0.1 };
            let mut a = shot(&format!("nv{k}"), 3000.0 + k as f64 * 40.0, score, 300 + k, 1.0, 80 + k, 1);
            a.people.faces[0].bbox = [0.4, 0.2, 0.2, 0.3];
            a.people.faces[0].id = ids[6].clone();
            a.key_faces = vec![(0, 2)];
            g.push(a);
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        let mut s = classic();
        s.options.story = false;
        let v = cull(&refs, &s, None);
        let names = |pre: &str| v.iter().filter(|x| x.decision == Decision::Selected && g[x.idx].name.starts_with(pre)).map(|x| g[x.idx].name.clone()).collect::<Vec<_>>();
        let dump = || v.iter().map(|x| (g[x.idx].name.clone(), x.scene, x.decision, x.score)).collect::<Vec<_>>();
        assert_eq!(v[0].scene, crate::scene::Scene::Speaker);
        let pb = names("pb");
        assert_eq!(pb.len(), 5, "{:?}", dump());
        // The best five: both at 8.8, both at 8.6, the first at 8.4.
        assert_eq!(pb, vec!["pb2", "pb3", "pb4", "pb8", "pb9"]);
        assert_eq!(v.iter().filter(|x| x.decision == Decision::Rejected(Reason::Enough)).count(), 12 - 5 + 6 - 3, "{:?}", dump());
        assert_eq!(names("tt"), vec!["tt3", "tt4", "tt5"], "{:?}", dump());
        assert_eq!(names("nv").len(), 3, "two good frames and the best one just under: {:?}", dump());
        assert!(names("nv").contains(&"nv4".to_string()));

        // Another speaker right after the first: their own quota.
        for (k, a) in g.iter_mut().take(12).enumerate() {
            if k >= 6 {
                a.people.faces[0].id = ids[7].clone();
            }
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &s, None);
        assert_eq!(v.iter().take(12).filter(|x| x.decision == Decision::Selected).count(), 10);

        // Switched off: every good photo stays picked.
        s.options.per_subject = false;
        let v = cull(&refs, &s, None);
        assert_eq!(v.iter().take(18).filter(|x| x.decision == Decision::Selected).count(), 18);
    }

    #[test]
    fn a_couple_sitting_still_is_one_shot_however_long_apart() {
        // Two people on a sofa, shot every 11 s for a minute and a half: the same picture.
        let (her, him) = (person(40), person(41));
        let mut g: Vec<Analysis> = (0..9)
            .map(|k| {
                let mut a = shot(&format!("sofa-{k}"), 100.0 + k as f64 * 11.0, 8.0 + (k % 4) as f32 * 0.1, 9, 0.97, k as u32, 2);
                a.signature.bits = (k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                a.people.faces[0].id = her.clone();
                a.people.faces[1].id = him.clone();
                a
            })
            .collect();
        // Then another couple on the same sofa.
        for k in 0..2 {
            let mut a = shot(&format!("other-{k}"), 220.0 + k as f64 * 11.0, 8.0, 9, 0.97, 50 + k, 2);
            a.signature.bits = (k as u64 + 50).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            a.people.faces[0].id = person(42);
            a.people.faces[1].id = person(43);
            g.push(a);
        }
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        let picked: Vec<&str> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| g[x.idx].name.as_str()).collect();
        let sofa = picked.iter().filter(|n| n.starts_with("sofa")).count();
        assert!((1..=2).contains(&sofa), "{picked:?}");
        assert_eq!(picked.iter().filter(|n| n.starts_with("other")).count(), 1, "{picked:?}");
    }

    #[test]
    fn the_main_person_caught_mid_word_is_for_review_a_smile_is_not() {
        let mut shape = vec![0u8; 52];
        let mut a = shot("talk", 0.0, 9.0, 4, 1.0, 1, 1);
        a.people.faces[0].shape = shape.clone();
        a.people.faces[0].lips = 0.09;
        let mut b = shot("smile", 500.0, 9.0, 5, 1.0, 2, 1);
        shape[crate::mesh::MOUTH_SMILE[0]] = 230;
        shape[crate::mesh::MOUTH_SMILE[1]] = 230;
        b.people.faces[0].shape = shape;
        b.people.faces[0].lips = 0.17;
        // Talking with half a smile, as guests on the sofa do: kept.
        let mut c = shot("half smile", 1000.0, 9.0, 6, 1.0, 3, 1);
        let mut half = vec![0u8; 52];
        half[crate::mesh::MOUTH_SMILE[0]] = 153;
        half[crate::mesh::MOUTH_SMILE[1]] = 153;
        c.people.faces[0].shape = half;
        c.people.faces[0].lips = 0.126;
        let refs = vec![Some(&a), Some(&b), Some(&c)];
        let v = cull(&refs, &classic(), None);
        assert_eq!(v[0].decision, Decision::Review, "{:?}", v[0].notes);
        assert_eq!(v[1].decision, Decision::Selected);
        assert_eq!(v[2].decision, Decision::Selected);
        // Three people in a meeting, one of them talking: the moment.
        let mut d = shot("meeting", 1500.0, 9.0, 7, 1.0, 4, 3);
        d.people.faces[0].shape = vec![0u8; 52];
        d.people.faces[0].lips = 0.12;
        assert_eq!(cull(&[Some(&d)], &classic(), None)[0].decision, Decision::Selected);
        let mut s = classic();
        s.options.mouth_mid_word = false;
        assert_eq!(cull(&refs, &s, None)[0].decision, Decision::Selected);
        // A singer holding the microphone up to the mouth: singing is the moment (HANU0090).
        // The same mouth with the hands down on a lectern is still for review.
        let mut sing = shot("sing", 3000.0, 9.0, 8, 1.0, 5, 1);
        sing.people.faces[0].shape = vec![0u8; 52];
        sing.people.faces[0].lips = 0.2;
        sing.people.faces[0].mouth_bad = true;
        sing.people.faces[0].body = Some(crate::pose::Body { hands: vec![(0.13, 0.28)], ..Default::default() });
        let mut lectern = sing.clone();
        lectern.people.faces[0].body = Some(crate::pose::Body { hands: vec![(0.13, 0.45)], ..Default::default() });
        let mut s = classic();
        s.options.review_open_mouth = true;
        assert_eq!(cull(&[Some(&sing)], &s, None)[0].decision, Decision::Selected);
        assert_eq!(cull(&[Some(&lectern)], &s, None)[0].decision, Decision::Review);
    }

    #[test]
    fn a_big_group_is_one_shot_though_the_faces_found_vary() {
        // 20 people posing, 4 frames 4 s apart: the detector finds 17 to 20 of them.
        let ids: Vec<Vec<i8>> = (60..66).map(person).collect();
        let g: Vec<Analysis> = (0..4)
            .map(|k| {
                let mut a = shot(&format!("lop-{k}"), 100.0 + k as f64 * 4.0, 8.5 + k as f32 * 0.1, 11, 0.97, k as u32, 0);
                a.signature.bits = (k as u64 + 7).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let n = 20 - k as usize;
                a.people.faces = (0..n).map(|j| crate::faces::FaceInfo { bbox: [0.05 + (j % 10) as f32 * 0.09, 0.3 + (j / 10) as f32 * 0.12, 0.03, 0.05], main: true, eye_seen: true, ..Default::default() }).collect();
                for (f, id) in a.people.faces.iter_mut().zip(ids.iter()) {
                    f.id = id.clone();
                }
                a
            })
            .collect();
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        let picked: Vec<&str> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| g[x.idx].name.as_str()).collect();
        assert_eq!(picked.len(), 1, "{picked:?}");
    }

    #[test]
    fn in_a_group_the_frame_where_everyone_looks_at_the_camera_wins() {
        let ids: Vec<Vec<i8>> = (70..74).map(person).collect();
        let g: Vec<Analysis> = (0..3)
            .map(|k| {
                // The best-scored frame has someone looking away.
                let mut a = shot(&format!("nhom-{k}"), 100.0 + k as f64, 8.0 + if k == 1 { 0.6 } else { 0.0 }, 12, 0.97, k as u32, 4);
                for (f, id) in a.people.faces.iter_mut().zip(ids.iter()) {
                    f.id = id.clone();
                }
                if k != 2 {
                    a.people.faces[3].turned = true;
                }
                a
            })
            .collect();
        let refs: Vec<_> = g.iter().map(Some).collect();
        let v = cull(&refs, &classic(), None);
        let picked: Vec<&str> = v.iter().filter(|x| x.decision == Decision::Selected).map(|x| g[x.idx].name.as_str()).collect();
        assert_eq!(picked, vec!["nhom-2"]);
    }

    #[test]
    fn a_row_on_stage_with_the_middle_person_turned_away_is_for_review() {
        let mut a = photo("row", 0.0, [9.0, 9.0, 8.0, 8.0, 9.0], 1);
        let at = |x: f32, y: f32, w: f32, h: f32, main: bool| crate::faces::FaceInfo { bbox: [x - w / 2.0, y - h / 2.0, w, h], main, main_size: main, eye_seen: true, ..Default::default() };
        // Five people standing on stage, the audience's heads large in front.
        for x in [0.34, 0.41, 0.48, 0.55, 0.62] {
            a.people.faces.push(at(x, 0.38, 0.03, 0.05, false));
        }
        for (x, y) in [(0.15, 0.8), (0.86, 0.7), (0.9, 0.78)] {
            a.people.faces.push(at(x, y, 0.08, 0.13, true));
        }
        assert_eq!(posed_row(&a).map(|r| r.len()), Some(5));
        let s = classic();
        assert_eq!(cull(&[Some(&a)], &s, None)[0].decision, Decision::Selected);
        a.people.faces[1].turned = true;
        assert_eq!(cull(&[Some(&a)], &s, None)[0].decision, Decision::Selected, "someone at the side may turn");
        a.people.faces[2].turned = true;
        let v = cull(&[Some(&a)], &s, None);
        assert_eq!(v[0].decision, Decision::Review);
        assert!(v[0].notes.iter().any(|n| n.contains("quay mặt đi")), "{:?}", v[0].notes);
        // The middle one looks at the camera again, two others in the row do not.
        a.people.faces[2].turned = false;
        a.people.faces[0].turned = true;
        let v = cull(&[Some(&a)], &s, None);
        assert_eq!(v[0].decision, Decision::Review);
        assert!(v[0].notes.iter().any(|n| n.contains("không nhìn máy")), "{:?}", v[0].notes);
        a.people.faces[0].turned = false;
        a.people.faces[2].turned = true;
        let mut off = s.clone();
        off.options.centre_facing = false;
        assert_eq!(cull(&[Some(&a)], &off, None)[0].decision, Decision::Selected);
        // An audience row all looking at the stage is not a posed row.
        for f in a.people.faces.iter_mut().take(5) {
            f.turned = true;
        }
        assert!(posed_row(&a).is_none());
        assert_eq!(cull(&[Some(&a)], &s, None)[0].decision, Decision::Selected);
    }

    #[test]
    fn learns_which_frame_of_a_burst_he_keeps() {
        // Old show: in each award group shot three times he kept the frame where people look up
        // most and dropped those where they look down at the flowers, even though those measured
        // a little better. How much heads are bowed differs a lot from one scene to the next,
        // and whole scenes he skipped are just as upright, so "bowed" alone tells little;
        // comparing frames of the same shot shows how he chooses.
        let bow = |a: &mut Analysis, pitch: f32| {
            for f in a.people.faces.iter_mut().take(2) {
                f.pitch = pitch;
            }
        };
        let mut p = Profile::new("x");
        let mut samples = vec![];
        for n in 0..24u32 {
            let base = 0.2 + ((n * 7) % 7) as f32 * 0.05;
            let skipped = n % 2 == 1;
            for k in 0..3u32 {
                let mut a = shot(&format!("old{n}-{k}"), 1000.0 * n as f64 + k as f64, if k == 0 { 8.0 } else { 8.4 }, 7, 0.97, n * 10 + k, 4);
                // Scenes he skipped: everyone upright, all frames dropped.
                bow(&mut a, if skipped { 0.0 } else if k == 0 { base } else { base + 0.15 });
                let keep = !skipped && k == 0;
                let mut x = learn::Sample::new(format!("/old/{n}-{k}.jpg"), &a, keep, !keep, true);
                x.series = Some(format!("/old/{n}-0.jpg"));
                samples.push(x);
            }
        }
        p.add(samples);
        p.train();
        assert!(p.rank_pairs >= 15 && p.rank_acc > 0.9, "{} {}", p.rank_pairs, p.rank_acc);

        // A new show: the bowed frames again measure better.
        let mut g: Vec<Analysis> = (0..3).map(|k| shot(&format!("new{k}"), 50.0 + k as f64, if k == 1 { 8.0 } else { 8.4 }, 3, 0.97, 500 + k, 4)).collect();
        bow(&mut g[0], 0.25);
        bow(&mut g[1], 0.1);
        bow(&mut g[2], 0.25);
        let refs: Vec<_> = g.iter().map(Some).collect();
        let mut s = classic();
        s.options.story = false;
        let pick = |v: Vec<Verdict>| v.iter().filter(|x| x.decision == Decision::Selected).map(|x| x.idx).collect::<Vec<usize>>();
        assert_ne!(pick(cull(&refs, &s, None)), vec![1], "the rules alone prefer a bowed frame");
        let r: Vec<f32> = g.iter().map(|a| p.rank(&learn::features(a), &a.clip).unwrap()).collect();
        assert!(r[1] > r[0] + 1.0 && r[1] > r[2] + 1.0, "{r:?}");
        let v = cull(&refs, &s, Some(&p));
        assert_eq!(pick(v.clone()), vec![1], "{:?}", v.iter().map(|x| (x.decision, x.score, x.notes.clone())).collect::<Vec<_>>());
    }

    #[test]
    fn a_dark_hall_is_judged_against_itself() {
        // 30 frames of a dark hall: everything measures soft and dark, one frame a bit more so.
        let mut show: Vec<Analysis> = (0..30).map(|i| photo(&format!("h{i}"), i as f64 * 60.0, [3.2, 3.4, 8.0, 7.0, 7.0], i as u64 * 977)).collect();
        show[7].scores.sharp = 2.0;
        show[8].scores.exposure = 2.0;
        show[9].scores.sharp = 0.8;
        let items: Vec<Option<&Analysis>> = show.iter().map(Some).collect();
        let mut s = classic();
        s.options.show_relative = false;
        let v = cull(&items, &s, None);
        assert_eq!(v[7].decision, Decision::Rejected(Reason::Blurry));
        assert_eq!(v[8].decision, Decision::Rejected(Reason::Underexposed));
        s.options.show_relative = true;
        let v = cull(&items, &s, None);
        assert_ne!(v[7].decision, Decision::Rejected(Reason::Blurry), "{:?}", v[7].notes);
        assert_ne!(v[8].decision, Decision::Rejected(Reason::Underexposed), "{:?}", v[8].notes);
        assert!(v[7].notes.iter().any(|n| n.contains("Cả show")));
        // Clearly worse than the rest still goes.
        assert_eq!(v[9].decision, Decision::Rejected(Reason::Blurry));
        // A normal show keeps the fixed floors.
        let normal: Vec<Analysis> = (0..30).map(|i| photo(&format!("n{i}"), i as f64 * 60.0, [8.0, if i == 3 { 2.0 } else { 8.0 }, 8.0, 7.0, 7.0], i as u64 * 977)).collect();
        let items: Vec<Option<&Analysis>> = normal.iter().map(Some).collect();
        assert_eq!(cull(&items, &s, None)[3].decision, Decision::Rejected(Reason::Blurry));
    }

    #[test]
    fn everyone_seen_twice_keeps_one_photo() {
        fn id(k: u64) -> Vec<i8> {
            let mut x = (k + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let v: Vec<f32> = (0..crate::faceid::DIM)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    (x >> 40) as f32 / (1u64 << 24) as f32 - 0.5
                })
                .collect();
            crate::faceid::quantise(&v).unwrap()
        }
        let face = |k: u64| crate::faces::FaceInfo { id: id(k), main: true, main_size: true, eye_seen: true, bbox: [0.4, 0.3, 0.12, 0.18], ..Default::default() };
        // A guest (person 1) in two middling photos; the host (person 0) in good ones.
        let mut v: Vec<Analysis> = (0..6).map(|i| photo(&format!("p{i}"), i as f64 * 300.0, [9.0; 5], i as u64 * 7919)).collect();
        for (i, a) in v.iter_mut().enumerate() {
            a.people.faces = vec![face(if i < 4 { 0 } else { 1 })];
            if i >= 4 {
                a.scores.comp = 4.0;
                a.scores.color = 4.0;
                a.scores.exposure = 6.0;
            }
        }
        let items: Vec<Option<&Analysis>> = v.iter().map(Some).collect();
        let mut s = classic();
        s.options.cover_everyone = false;
        let off = cull(&items, &s, None);
        assert!(off[4..].iter().all(|x| x.decision != Decision::Selected), "{:?}", off.iter().map(|x| (x.decision, x.score)).collect::<Vec<_>>());
        s.options.cover_everyone = true;
        let on = cull(&items, &s, None);
        assert_eq!(on[4..].iter().filter(|x| x.decision == Decision::Selected).count(), 1, "{:?}", on.iter().map(|x| (x.decision, x.score)).collect::<Vec<_>>());
        // Seen once: a passer-by, not added.
        let items: Vec<Option<&Analysis>> = v[..5].iter().map(Some).collect();
        assert_ne!(cull(&items, &s, None)[4].decision, Decision::Selected);
    }
}

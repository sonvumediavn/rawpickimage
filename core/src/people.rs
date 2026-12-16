//! Phase 5, step 1: who each face in «Chỉnh ảnh» is, and the retouch each one gets.
//!
//! One album (the photos of a session) keeps:
//! - a profile per group (Nữ, Nam, Trẻ em, Người lớn tuổi): the face sliders for everyone in it,
//!   starting from the panel's audience presets;
//! - the people marked in it: a name, a group, a few SFace prints (so the app finds the same
//!   person in every other photo of the album) and the sliders changed for that person only;
//! - per photo, faces fixed by hand: «this is X», «nobody marked», «leave this face alone», and
//!   the sliders changed for that face in that photo only.
//!
//! A face's settings, in order: the photo's own sliders; for a person in a group, the group's
//! face sliders; the person's changes; the face's changes. A face nobody marked keeps the
//! photo's sliders as before, so an album without people renders exactly as it did.
//!
//! Who a face is: the person whose prints are most alike (cosine ≥ [`faceid::SAME_PERSON`]) and
//! clearly ahead of the next person ([`MARGIN`]), each person at most once in a photo. Gender and
//! age are never guessed: the group is set by hand, once per person.

use crate::faceid;
use crate::retouch::Settings;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub const VERSION: u32 = 1;
/// The album's file, in the session's «retouch» folder.
pub const FILE: &str = "nguoi.json";
/// The person found must be at least this much more alike than the next one.
pub const MARGIN: f32 = 0.05;
/// Prints kept per person (a new one replaces the oldest): a few angles and lights.
pub const MAX_PRINTS: usize = 12;
/// A face fixed by hand is the one found at the same place again (boxes overlapping this much).
const SAME_PLACE: f32 = 0.3;

/// A group of people retouched alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Group {
    /// Follows the photo's own sliders.
    #[default]
    General,
    Female,
    Male,
    Child,
    Senior,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::General, Group::Female, Group::Male, Group::Child, Group::Senior];

    pub fn label(self) -> &'static str {
        match self {
            Group::General => "Theo ảnh",
            Group::Female => "Nữ",
            Group::Male => "Nam",
            Group::Child => "Trẻ em",
            Group::Senior => "Người lớn tuổi",
        }
    }

    /// The group's starting face sliders (the others start at 0); None for [`Group::General`],
    /// which follows each photo's own sliders. Female, Male and Child are the panel's «Nữ»,
    /// «Nam», «Trẻ em» presets (app/ui/retouch.js RT_AUDIENCE): keep them alike.
    fn start(self) -> Option<&'static [(&'static str, f32)]> {
        const FEMALE: &[(&str, f32)] = &[
            ("skinAi", 80.0), ("blemish", 60.0), ("blemishBody", 40.0), ("smooth", 50.0), ("evenTone", 45.0),
            ("wrinkleForehead", 40.0), ("wrinkleEyes", 40.0), ("darkCircles", 50.0), ("wrinkleMouth", 35.0), ("wrinkleNeck", 40.0),
            ("lips", 25.0), ("skinLight", 30.0), ("bodyEven", 35.0), ("doubleChin", 60.0), ("teeth", 45.0), ("eyes", 35.0),
            ("highlight", 30.0), ("sharpen", 15.0), ("oil", 30.0), ("dodgeBurn", 50.0), ("glow", 30.0), ("bodyAuto", 50.0), ("fabric", 50.0),
        ];
        const MALE: &[(&str, f32)] = &[
            ("skinAi", 60.0), ("blemish", 40.0), ("blemishBody", 20.0), ("smooth", 20.0), ("evenTone", 25.0),
            ("wrinkleForehead", 20.0), ("wrinkleEyes", 20.0), ("darkCircles", 35.0), ("wrinkleMouth", 15.0), ("wrinkleNeck", 15.0),
            ("bodyEven", 15.0), ("teeth", 30.0), ("eyes", 25.0), ("highlight", 10.0), ("sharpen", 30.0), ("oil", 50.0), ("dodgeBurn", 25.0), ("fabric", 40.0),
        ];
        const CHILD: &[(&str, f32)] = &[
            ("skinAi", 40.0), ("blemish", 25.0), ("blemishBody", 15.0), ("smooth", 15.0), ("evenTone", 15.0), ("darkCircles", 15.0),
            ("skinLight", 5.0), ("bodyEven", 10.0), ("teeth", 15.0), ("eyes", 15.0), ("sharpen", 10.0), ("oil", 25.0), ("dodgeBurn", 15.0), ("fabric", 25.0),
        ];
        // Older faces keep most of their lines (taking them all away makes another person) but
        // get the redness and blotches evened out more.
        const SENIOR: &[(&str, f32)] = &[
            ("skinAi", 60.0), ("blemish", 40.0), ("blemishBody", 25.0), ("smooth", 25.0), ("evenTone", 40.0),
            ("wrinkleForehead", 20.0), ("wrinkleEyes", 20.0), ("darkCircles", 35.0), ("wrinkleMouth", 15.0), ("wrinkleNeck", 20.0),
            ("skinLight", 10.0), ("bodyEven", 20.0), ("teeth", 30.0), ("eyes", 30.0), ("highlight", 10.0), ("sharpen", 20.0),
            ("oil", 30.0), ("dodgeBurn", 30.0), ("glow", 10.0), ("fabric", 40.0),
        ];
        match self {
            Group::General => None,
            Group::Female => Some(FEMALE),
            Group::Male => Some(MALE),
            Group::Child => Some(CHILD),
            Group::Senior => Some(SENIOR),
        }
    }

    /// Whether the group whitens yellow teeth from the start.
    fn yellow_teeth(self) -> bool {
        !matches!(self, Group::Child | Group::General)
    }
}

/// The sliders that belong to one face, by their JSON names in [`Settings`]. The rest (light,
/// colour, noise, background, Camera Raw, height and long legs, which stretch the whole frame)
/// belong to the photo.
pub const FACE_KEYS: [&str; 49] = [
    "skinAi", "blemish", "blemishBody", "smooth", "evenTone", "wrinkleForehead", "wrinkleEyes", "wrinkleMouth", "wrinkleNeck",
    "darkCircles", "skinLight", "oil", "bodyEven", "doubleChin", "dodgeBurn", "highlight", "glow", "skinTexture", "lips", "eyes",
    "teeth", "teethYellow", "sharpen", "slimLeft", "slimRight", "templesLeft", "templesRight", "cheekLeft", "cheekRight", "chinLeft",
    "chinRight", "faceSmooth", "bodyAuto", "slimNeck", "slimArms", "slimWaist", "slimLegs", "hairSmooth", "hairFlyaway", "fabric",
    "redVeins", "lipstick", "lipstickColor", "blush", "blushColor", "eyeshadow", "eyeshadowColor", "browFill", "glassesGlare",
];

/// The face settings that are a colour ("#rrggbb"), not a slider.
const COLOUR_KEYS: [&str; 3] = ["lipstickColor", "blushColor", "eyeshadowColor"];

/// A face slider's value, checked and kept in range.
pub fn clean(key: &str, v: &Value) -> Result<Value> {
    if !FACE_KEYS.contains(&key) {
        bail!("Không có thanh «{key}» cho từng khuôn mặt");
    }
    if key == "teethYellow" {
        return match v {
            Value::Bool(b) => Ok(Value::Bool(*b)),
            _ => bail!("«{key}» là công tắc bật / tắt"),
        };
    }
    if COLOUR_KEYS.contains(&key) {
        return match v.as_str().and_then(crate::retouch::hex_colour) {
            Some(c) => Ok(Value::String(c)),
            None => bail!("«{key}» cần một màu dạng #rrggbb"),
        };
    }
    let Some(x) = v.as_f64().filter(|x| x.is_finite()) else { bail!("«{key}» cần một con số") };
    let lo = if key == "skinTexture" { -100.0 } else { 0.0 };
    Ok(serde_json::json!(x.clamp(lo, 100.0).round()))
}

/// The face sliders all at their resting value (what [`Settings::default`] has).
fn rest() -> Map<String, Value> {
    let d = serde_json::to_value(Settings::default()).unwrap_or_default();
    FACE_KEYS.iter().filter_map(|k| Some((k.to_string(), d.get(*k)?.clone()))).collect()
}

/// `s` with these face sliders laid over it (a key that is not a face slider, or a value of the
/// wrong kind, is left out).
pub fn lay(s: &Settings, over: &Map<String, Value>) -> Settings {
    if over.is_empty() {
        let mut out = s.clone();
        out.per_face = None;
        return out;
    }
    let mut v = serde_json::to_value(s).unwrap_or_default();
    if let Value::Object(m) = &mut v {
        for (k, x) in over {
            if let Ok(x) = clean(k, x) {
                m.insert(k.clone(), x);
            }
        }
    }
    let mut out: Settings = serde_json::from_value(v).unwrap_or_else(|_| s.clone());
    // What the app filled in and JSON does not carry.
    out.lut = s.lut.clone();
    out.lut_skin = s.lut_skin.clone();
    out.style = s.style.clone();
    out.per_face = None;
    out
}

/// One person marked in the album.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Person {
    pub id: u32,
    pub name: String,
    pub group: Group,
    /// SFace prints of faces marked as this person (unit length × 127, newest last).
    pub prints: Vec<Vec<i8>>,
    /// Face sliders changed for this person only, over the group's.
    pub overrides: Map<String, Value>,
}

impl Person {
    /// How alike a face with this print is to the person (the best of their prints).
    pub fn likeness(&self, print: &[i8]) -> Option<f32> {
        self.prints.iter().filter_map(|p| faceid::similarity(p, print)).fold(None, |m: Option<f32>, x| Some(m.map_or(x, |m| m.max(x))))
    }
}

/// A face of one photo fixed by hand.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FaceFix {
    /// Where the face is: [x, y, w, h] as fractions of the photo.
    pub rect: [f32; 4],
    /// Marked as this person.
    pub person: Option<u32>,
    /// Not anyone marked (the app took it for someone it is not).
    pub nobody: bool,
    /// Left alone: no retouch on this face.
    pub skip: bool,
    /// Face sliders changed for this face in this photo only.
    pub overrides: Map<String, Value>,
}

impl FaceFix {
    fn is_empty(&self) -> bool {
        self.person.is_none() && !self.nobody && !self.skip && self.overrides.is_empty()
    }
}

/// A face found in a photo: where (fractions of the photo) and its SFace print, when it could
/// be read (big enough).
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub rect: [f32; 4],
    pub print: Option<Vec<i8>>,
}

/// Who a face of the photo is and what it gets, for the panel.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaceState {
    pub rect: [f32; 4],
    pub person: Option<u32>,
    pub name: String,
    pub group: Group,
    /// Marked by hand on this photo (else recognised by the app, or nobody).
    pub by_hand: bool,
    /// How alike it is to the person recognised.
    pub likeness: Option<f32>,
    pub nobody: bool,
    pub skip: bool,
    /// The sliders changed for this face in this photo only.
    pub overrides: Map<String, Value>,
    /// Its print could be read, so the app can find this person in other photos.
    pub print: bool,
}

/// Where a slider is changed: a group's, a person's, or one face's in one photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Tier {
    Group { group: Group },
    Person { person: u32 },
    Face { photo: String, rect: [f32; 4] },
}

/// Everything marked in one album.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Album {
    pub version: u32,
    /// Grows at every change: a photo saved at an older one may need saving again.
    pub rev: u64,
    /// The changes to each group's starting sliders.
    pub profiles: BTreeMap<Group, Map<String, Value>>,
    pub people: Vec<Person>,
    /// Faces fixed by hand, by photo path.
    pub photos: BTreeMap<String, Vec<FaceFix>>,
    pub next_id: u32,
}

fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
    let x1 = a[0].max(b[0]);
    let y1 = a[1].max(b[1]);
    let x2 = (a[0] + a[2]).min(b[0] + b[2]);
    let y2 = (a[1] + a[3]).min(b[1] + b[3]);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    inter / (a[2] * a[3] + b[2] * b[3] - inter).max(1e-9)
}

impl Album {
    /// The album in `dir` (empty when there is none yet, or it cannot be read).
    pub fn load(dir: &Path) -> Album {
        std::fs::read(dir.join(FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// Write it (atomically: a crash leaves the old one).
    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let tmp = path.with_extension("json.tmp");
        let mut a = self.clone();
        a.version = VERSION;
        std::fs::write(&tmp, serde_json::to_vec(&a)?).with_context(|| format!("ghi {}", tmp.display()))?;
        std::fs::rename(&tmp, &path).with_context(|| format!("ghi {}", path.display()))?;
        Ok(())
    }

    /// Nothing marked: every face follows its photo's sliders.
    pub fn is_empty(&self) -> bool {
        self.people.is_empty() && self.photos.is_empty()
    }

    /// The group's face sliders: all of them, as they are now (None for [`Group::General`]).
    pub fn profile(&self, g: Group) -> Option<Map<String, Value>> {
        let start = g.start()?;
        let mut m = rest();
        for (k, v) in start {
            m.insert(k.to_string(), serde_json::json!(v));
        }
        m.insert("teethYellow".into(), Value::Bool(g.yellow_teeth()));
        if let Some(p) = self.profiles.get(&g) {
            for (k, v) in p {
                if let Ok(v) = clean(k, v) {
                    m.insert(k.clone(), v);
                }
            }
        }
        Some(m)
    }

    pub fn person(&self, id: u32) -> Option<&Person> {
        self.people.iter().find(|p| p.id == id)
    }

    fn person_mut(&mut self, id: u32) -> Result<&mut Person> {
        self.people.iter_mut().find(|p| p.id == id).context("Không còn người này trong album")
    }

    fn bump(&mut self) {
        self.rev += 1;
    }

    /// A new person; their print, when given, lets the app find them in other photos.
    pub fn add_person(&mut self, name: &str, group: Group, print: Option<Vec<i8>>) -> u32 {
        self.next_id = self.next_id.max(self.people.iter().map(|p| p.id).max().unwrap_or(0)) + 1;
        let id = self.next_id;
        let name = name.trim().chars().take(40).collect::<String>();
        let name = if name.is_empty() { format!("Người {}", self.people.len() + 1) } else { name };
        self.people.push(Person { id, name, group, prints: print.into_iter().collect(), overrides: Map::new() });
        self.bump();
        id
    }

    /// Another print of person `id` (the oldest goes past [`MAX_PRINTS`]).
    pub fn teach(&mut self, id: u32, print: Vec<i8>) -> Result<()> {
        let p = self.person_mut(id)?;
        if print.len() == faceid::DIM && !p.prints.contains(&print) {
            p.prints.push(print);
            if p.prints.len() > MAX_PRINTS {
                p.prints.remove(0);
            }
        }
        self.bump();
        Ok(())
    }

    /// Rename a person or move them to another group.
    pub fn set_person(&mut self, id: u32, name: Option<&str>, group: Option<Group>) -> Result<()> {
        let p = self.person_mut(id)?;
        if let Some(n) = name {
            let n: String = n.trim().chars().take(40).collect();
            if !n.is_empty() {
                p.name = n;
            }
        }
        if let Some(g) = group {
            p.group = g;
        }
        self.bump();
        Ok(())
    }

    /// Forget person `id`: the faces marked as them follow their photo again.
    pub fn forget(&mut self, id: u32) {
        self.people.retain(|p| p.id != id);
        for fixes in self.photos.values_mut() {
            for f in fixes.iter_mut() {
                if f.person == Some(id) {
                    f.person = None;
                }
            }
            fixes.retain(|f| !f.is_empty());
        }
        self.photos.retain(|_, v| !v.is_empty());
        self.bump();
    }

    fn fix_index(fixes: &[FaceFix], rect: [f32; 4]) -> Option<usize> {
        fixes.iter().enumerate().map(|(i, f)| (i, iou(f.rect, rect))).filter(|(_, o)| *o >= SAME_PLACE).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    /// The face of `photo` at `rect` as fixed by hand, if it is.
    pub fn fix_of(&self, photo: &str, rect: [f32; 4]) -> Option<&FaceFix> {
        let fixes = self.photos.get(photo)?;
        Self::fix_index(fixes, rect).map(|i| &fixes[i])
    }

    /// Change how the face of `photo` at `rect` is fixed by hand (a fix left with nothing in it
    /// goes away).
    pub fn edit_fix(&mut self, photo: &str, rect: [f32; 4], f: impl FnOnce(&mut FaceFix)) {
        let fixes = self.photos.entry(photo.to_string()).or_default();
        let i = match Self::fix_index(fixes, rect) {
            Some(i) => i,
            None => {
                fixes.push(FaceFix { rect, ..Default::default() });
                fixes.len() - 1
            }
        };
        f(&mut fixes[i]);
        fixes[i].rect = rect;
        fixes.retain(|x| !x.is_empty());
        if fixes.is_empty() {
            self.photos.remove(photo);
        }
        self.bump();
    }

    /// Set slider `key` at `tier` (`Value::Null` takes that tier's change away).
    pub fn tune(&mut self, tier: &Tier, key: &str, value: &Value) -> Result<()> {
        let v = if value.is_null() {
            if !FACE_KEYS.contains(&key) {
                bail!("Không có thanh «{key}» cho từng khuôn mặt");
            }
            None
        } else {
            Some(clean(key, value)?)
        };
        let put = |m: &mut Map<String, Value>| match &v {
            Some(v) => {
                m.insert(key.to_string(), v.clone());
            }
            None => {
                m.remove(key);
            }
        };
        match tier {
            Tier::Group { group } => {
                if *group == Group::General {
                    bail!("Nhóm «Theo ảnh» dùng thanh trượt của từng ảnh");
                }
                let m = self.profiles.entry(*group).or_default();
                put(m);
                if m.is_empty() {
                    self.profiles.remove(group);
                }
                self.bump();
            }
            Tier::Person { person } => {
                put(&mut self.person_mut(*person)?.overrides);
                self.bump();
            }
            Tier::Face { photo, rect } => self.edit_fix(photo, *rect, |f| put(&mut f.overrides)),
        }
        Ok(())
    }

    /// Take every change at `tier` away (a group back to its starting sliders).
    pub fn reset(&mut self, tier: &Tier) -> Result<()> {
        match tier {
            Tier::Group { group } => {
                self.profiles.remove(group);
                self.bump();
            }
            Tier::Person { person } => {
                self.person_mut(*person)?.overrides.clear();
                self.bump();
            }
            Tier::Face { photo, rect } => self.edit_fix(photo, *rect, |f| f.overrides.clear()),
        }
        Ok(())
    }

    /// Who a face with this print is: the person most alike, when surely them and clearly not
    /// the next person, with how alike.
    pub fn identify(&self, print: &[i8]) -> Option<(u32, f32)> {
        self.ranked(print, &[]).into_iter().next()
    }

    /// The people a print could be, surest first, leaving out `taken`: only one whose likeness
    /// passes and is clearly ahead of the next person not taken.
    fn ranked(&self, print: &[i8], taken: &[u32]) -> Option<(u32, f32)> {
        let mut v: Vec<(u32, f32)> = self.people.iter().filter(|p| !taken.contains(&p.id)).filter_map(|p| Some((p.id, p.likeness(print)?))).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        let best = *v.first()?;
        let next = v.get(1).map(|x| x.1).unwrap_or(-1.0);
        (best.1 >= faceid::SAME_PERSON && best.1 - next >= MARGIN).then_some(best)
    }

    /// The settings of each face in `seen` (in its order) for photo `photo` edited with `s`,
    /// what the panel shows of them, and whether any face differs from `s` at all.
    pub fn resolve(&self, photo: &str, s: &Settings, seen: &[Seen]) -> (Vec<Settings>, Vec<FaceState>, bool) {
        let fixes = self.photos.get(photo).map(|v| v.as_slice()).unwrap_or(&[]);
        // Each fix goes to the face found at its place (the best overlap first).
        let mut pairs: Vec<(usize, usize, f32)> = vec![];
        for (fi, f) in fixes.iter().enumerate() {
            for (si, x) in seen.iter().enumerate() {
                let o = iou(f.rect, x.rect);
                if o >= SAME_PLACE {
                    pairs.push((fi, si, o));
                }
            }
        }
        pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
        let mut fix_of: Vec<Option<&FaceFix>> = vec![None; seen.len()];
        let mut used = vec![false; fixes.len()];
        for (fi, si, _) in pairs {
            if !used[fi] && fix_of[si].is_none() {
                used[fi] = true;
                fix_of[si] = Some(&fixes[fi]);
            }
        }
        // Who each face is: marked by hand first, then the surest matches, each person once.
        let mut who: Vec<Option<(u32, Option<f32>, bool)>> = vec![None; seen.len()];
        let mut taken: Vec<u32> = vec![];
        for (si, f) in fix_of.iter().enumerate() {
            if let Some(id) = f.and_then(|f| f.person).filter(|id| self.person(*id).is_some()) {
                who[si] = Some((id, None, true));
                taken.push(id);
            }
        }
        loop {
            let mut best: Option<(usize, u32, f32)> = None;
            for (si, x) in seen.iter().enumerate() {
                if who[si].is_some() || fix_of[si].is_some_and(|f| f.nobody || f.skip) {
                    continue;
                }
                let Some(print) = &x.print else { continue };
                if let Some((id, sim)) = self.ranked(print, &taken) {
                    if best.is_none_or(|b| sim > b.2) {
                        best = Some((si, id, sim));
                    }
                }
            }
            let Some((si, id, sim)) = best else { break };
            who[si] = Some((id, Some(sim), false));
            taken.push(id);
        }
        let mut changed = false;
        let mut out = Vec::with_capacity(seen.len());
        let mut states = Vec::with_capacity(seen.len());
        for (si, x) in seen.iter().enumerate() {
            let fix = fix_of[si];
            let person = who[si].and_then(|(id, _, _)| self.person(id));
            let skip = fix.is_some_and(|f| f.skip);
            let mut m = Map::new();
            if skip {
                m = rest();
            } else {
                if let Some(p) = person {
                    if let Some(pr) = self.profile(p.group) {
                        m = pr;
                    }
                    m.extend(p.overrides.clone());
                }
                if let Some(f) = fix {
                    m.extend(f.overrides.clone());
                }
            }
            changed |= !m.is_empty();
            out.push(lay(s, &m));
            states.push(FaceState {
                rect: x.rect,
                person: person.map(|p| p.id),
                name: person.map(|p| p.name.clone()).unwrap_or_default(),
                group: person.map(|p| p.group).unwrap_or_default(),
                by_hand: who[si].is_some_and(|w| w.2),
                likeness: who[si].and_then(|w| w.1),
                nobody: fix.is_some_and(|f| f.nobody),
                skip,
                overrides: fix.map(|f| f.overrides.clone()).unwrap_or_default(),
                print: x.print.is_some(),
            });
        }
        (out, states, changed)
    }

    /// Photos with a face of their own changed or left alone.
    pub fn photos_with_own_faces(&self) -> Vec<&str> {
        self.photos.iter().filter(|(_, v)| v.iter().any(|f| f.skip || !f.overrides.is_empty())).map(|(k, _)| k.as_str()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A print pointing mostly along axis `a`, a little along `b` (unit length × 127).
    fn print(a: usize, b: usize, mix: f32) -> Vec<i8> {
        let mut v = vec![0f32; faceid::DIM];
        v[a] = 1.0;
        v[b] += mix;
        faceid::quantise(&v).unwrap()
    }

    fn seen(x: f32, p: Option<Vec<i8>>) -> Seen {
        Seen { rect: [x, 0.2, 0.1, 0.15], print: p }
    }

    #[test]
    fn face_keys_are_settings_and_the_rest_is_the_photos() {
        let d = serde_json::to_value(Settings::default()).unwrap();
        for k in FACE_KEYS {
            assert!(d.get(k).is_some(), "{k} is not a setting");
        }
        for k in ["exposure", "background", "dev", "height", "longLegs", "denoise", "look"] {
            assert!(!FACE_KEYS.contains(&k), "{k} belongs to the photo");
        }
        assert_eq!(rest().len(), FACE_KEYS.len());
    }

    #[test]
    fn groups_start_from_the_panels_presets() {
        let a = Album::default();
        let f = a.profile(Group::Female).unwrap();
        assert_eq!(f["smooth"], serde_json::json!(50.0));
        assert_eq!(f["bodyAuto"], serde_json::json!(50.0));
        assert_eq!(f["teethYellow"], Value::Bool(true));
        assert_eq!(f["slimWaist"], serde_json::json!(0.0));
        let c = a.profile(Group::Child).unwrap();
        assert_eq!(c["wrinkleEyes"], serde_json::json!(0.0));
        assert_eq!(c["teethYellow"], Value::Bool(false));
        assert!(a.profile(Group::General).is_none());
        // Every start value is a real face slider.
        for g in Group::ALL {
            for (k, _) in g.start().unwrap_or(&[]) {
                assert!(FACE_KEYS.contains(k), "{k}");
            }
        }
    }

    #[test]
    fn group_then_person_then_face() {
        let mut a = Album::default();
        let photo = "D:/show/IMG_1.CR3";
        let bride = a.add_person("Cô dâu", Group::Female, Some(print(0, 1, 0.1)));
        a.tune(&Tier::Group { group: Group::Female }, "smooth", &serde_json::json!(70)).unwrap();
        a.tune(&Tier::Person { person: bride }, "eyes", &serde_json::json!(55)).unwrap();
        let s = Settings { smooth: 10.0, eyes: 5.0, exposure: 20.0, ..Default::default() };
        let faces = [seen(0.1, Some(print(0, 1, 0.12))), seen(0.6, Some(print(9, 10, 0.1)))];
        let (per, st, changed) = a.resolve(photo, &s, &faces);
        assert!(changed);
        // The bride: the group's skin, her own eyes; the photo's light stays.
        assert_eq!((per[0].smooth, per[0].eyes, per[0].exposure, per[0].dodge_burn), (70.0, 55.0, 20.0, 50.0));
        assert_eq!(st[0].person, Some(bride));
        assert!(!st[0].by_hand && st[0].likeness.unwrap() > 0.9);
        // Nobody marked: the photo's own sliders, exactly.
        assert_eq!(per[1], s);
        assert_eq!(st[1].person, None);
        // This photo only: her smile a little brighter here.
        a.tune(&Tier::Face { photo: photo.into(), rect: faces[0].rect }, "teeth", &serde_json::json!(80)).unwrap();
        let (per, st, _) = a.resolve(photo, &s, &faces);
        assert_eq!((per[0].smooth, per[0].eyes, per[0].teeth), (70.0, 55.0, 80.0));
        assert_eq!(st[0].overrides.get("teeth"), Some(&serde_json::json!(80.0)));
        // Another photo does not get it.
        let (per, _, _) = a.resolve("D:/show/IMG_2.CR3", &s, &faces);
        assert_eq!(per[0].teeth, 45.0);
        // Taking the changes away again.
        a.reset(&Tier::Person { person: bride }).unwrap();
        a.reset(&Tier::Group { group: Group::Female }).unwrap();
        let (per, _, _) = a.resolve("D:/show/IMG_2.CR3", &s, &faces);
        assert_eq!((per[0].smooth, per[0].eyes), (50.0, 35.0));
    }

    #[test]
    fn a_general_person_keeps_the_photos_sliders_with_their_own_changes() {
        let mut a = Album::default();
        let id = a.add_person("", Group::General, Some(print(3, 4, 0.1)));
        assert_eq!(a.person(id).unwrap().name, "Người 1");
        a.tune(&Tier::Person { person: id }, "sharpen", &serde_json::json!(40)).unwrap();
        let s = Settings { smooth: 33.0, ..Default::default() };
        let (per, _, _) = a.resolve("p", &s, &[seen(0.3, Some(print(3, 4, 0.11)))]);
        assert_eq!((per[0].smooth, per[0].sharpen), (33.0, 40.0));
    }

    #[test]
    fn unsure_or_shared_matches_are_left_unmarked() {
        let mut a = Album::default();
        let x = a.add_person("A", Group::Female, Some(print(0, 1, 0.0)));
        let y = a.add_person("B", Group::Male, Some(print(1, 0, 0.0)));
        // Halfway between the two: not surely either.
        assert_eq!(a.identify(&print(0, 1, 1.0)), None);
        // Close to A only.
        assert_eq!(a.identify(&print(0, 1, 0.2)).map(|r| r.0), Some(x));
        // Someone else entirely.
        assert_eq!(a.identify(&print(7, 8, 0.2)), None);
        // Two faces in one photo both like A: the closer one is A, the other nobody (never A
        // twice), and B is not forced on it.
        let faces = [seen(0.1, Some(print(0, 1, 0.3))), seen(0.5, Some(print(0, 1, 0.1)))];
        let (_, st, _) = a.resolve("p", &Settings::default(), &faces);
        assert_eq!((st[0].person, st[1].person), (None, Some(x)));
        let _ = y;
    }

    #[test]
    fn hand_marks_win_and_faces_can_be_left_alone() {
        let mut a = Album::default();
        let x = a.add_person("A", Group::Female, Some(print(0, 1, 0.0)));
        let y = a.add_person("B", Group::Male, None);
        let photo = "p";
        let faces = [seen(0.1, Some(print(0, 1, 0.1))), seen(0.5, None)];
        // The app would take face 0 for A; it is B here, and face 1 is A (too small to read).
        a.edit_fix(photo, faces[0].rect, |f| f.person = Some(y));
        a.edit_fix(photo, faces[1].rect, |f| f.person = Some(x));
        let (per, st, _) = a.resolve(photo, &Settings::default(), &faces);
        assert_eq!((st[0].person, st[1].person), (Some(y), Some(x)));
        assert!(st[0].by_hand && st[1].by_hand);
        assert_eq!((per[0].oil, per[1].oil), (50.0, 30.0));
        // «Không phải người này»: nobody, the photo's sliders.
        a.edit_fix(photo, faces[0].rect, |f| {
            f.person = None;
            f.nobody = true;
        });
        let s = Settings { smooth: 12.0, ..Default::default() };
        let (per, st, _) = a.resolve(photo, &s, &faces);
        assert_eq!((st[0].person, st[0].nobody), (None, true));
        assert_eq!(per[0], s);
        // «Để nguyên mặt này»: nothing on that face, even with the photo's sliders up.
        a.edit_fix(photo, faces[0].rect, |f| f.skip = true);
        let (per, st, _) = a.resolve(photo, &s, &faces);
        assert!(st[0].skip);
        assert_eq!(per[0].smooth, 0.0);
        // Found a little elsewhere by another detection (the full-size photo): the same fix.
        let moved = [Seen { rect: [0.105, 0.21, 0.1, 0.14], print: None }];
        let (_, st, _) = a.resolve(photo, &s, &moved);
        assert!(st[0].skip);
        // Forgetting a person frees their faces.
        a.forget(x);
        let (_, st, _) = a.resolve(photo, &s, &faces);
        assert_eq!(st[1].person, None);
        assert!(a.photos[photo].len() == 1, "{:?}", a.photos);
    }

    #[test]
    fn misspelt_or_wrong_kinds_of_sliders_are_refused() {
        let mut a = Album::default();
        let g = Tier::Group { group: Group::Female };
        assert!(a.tune(&g, "smoth", &serde_json::json!(10)).is_err());
        assert!(a.tune(&g, "exposure", &serde_json::json!(10)).is_err());
        assert!(a.tune(&g, "smooth", &serde_json::json!("lots")).is_err());
        assert!(a.tune(&g, "teethYellow", &serde_json::json!(1)).is_err());
        assert!(a.tune(&Tier::Group { group: Group::General }, "smooth", &serde_json::json!(10)).is_err());
        assert!(a.tune(&Tier::Person { person: 99 }, "smooth", &serde_json::json!(10)).is_err());
        assert!(a.tune(&g, "lipstickColor", &serde_json::json!(40)).is_err());
        assert!(a.tune(&g, "lipstickColor", &serde_json::json!("đỏ")).is_err());
        assert!(a.tune(&g, "lipstick", &serde_json::json!("#b4344d")).is_err());
        a.tune(&g, "smooth", &serde_json::json!(250)).unwrap();
        a.tune(&g, "skinTexture", &serde_json::json!(-300)).unwrap();
        a.tune(&g, "blushColor", &serde_json::json!("#E6877E")).unwrap();
        let p = a.profile(Group::Female).unwrap();
        assert_eq!((p["smooth"].as_f64(), p["skinTexture"].as_f64()), (Some(100.0), Some(-100.0)));
        assert_eq!(p["blushColor"], serde_json::json!("#e6877e"));
        // A person's colour reaches the settings their face is drawn with.
        let mut m = Map::new();
        m.insert("lipstick".into(), serde_json::json!(70));
        m.insert("lipstickColor".into(), serde_json::json!("#C0392B"));
        let s = lay(&Settings::default(), &m);
        assert_eq!((s.lipstick, s.lipstick_color.as_str()), (70.0, "#c0392b"));
        // A value read from an edited file goes through the same checks.
        let mut m = Map::new();
        m.insert("smooth".into(), serde_json::json!("x"));
        m.insert("exposure".into(), serde_json::json!(90));
        m.insert("eyes".into(), serde_json::json!(20));
        let s = lay(&Settings::default(), &m);
        assert_eq!((s.smooth, s.exposure, s.eyes), (0.0, 0.0, 20.0));
    }

    #[test]
    fn keeps_a_few_prints_and_survives_a_round_trip() {
        let mut a = Album::default();
        let id = a.add_person("A", Group::Senior, Some(print(0, 1, 0.0)));
        for k in 0..20 {
            a.teach(id, print(0, 2 + k, 0.2)).unwrap();
        }
        assert_eq!(a.person(id).unwrap().prints.len(), MAX_PRINTS);
        let rev = a.rev;
        a.set_person(id, Some("  Ông nội "), Some(Group::Male)).unwrap();
        assert!(a.rev > rev);
        assert_eq!(a.person(id).unwrap().name, "Ông nội");
        let dir = tempfile::tempdir().unwrap();
        a.save(dir.path()).unwrap();
        let mut b = Album::load(dir.path());
        b.version = a.version;
        assert_eq!(b, a);
        assert!(Album::load(&dir.path().join("nothing")).is_empty());
    }
}

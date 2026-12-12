//! Per-photo analysis: load the preview once, run the cheap measures, and only run face analysis
//! on photos that survive the first pass.

use crate::exif::Exif;
use crate::faces::{self, People};
use crate::metrics::{self, Color, Composition, Exposure, Gray, Noise, Sharpness, Signature};
use crate::preview::{self, SourceKind};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Criteria in display order.
pub const CRITERIA: [&str; 6] = ["exposure", "sharp", "comp", "color", "noise", "people"];

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Scores {
    pub exposure: f32,
    pub sharp: f32,
    pub comp: f32,
    pub color: f32,
    pub noise: f32,
    pub people: Option<f32>,
}

impl Scores {
    pub fn get(&self, k: &str) -> Option<f32> {
        match k {
            "exposure" => Some(self.exposure),
            "sharp" => Some(self.sharp),
            "comp" => Some(self.comp),
            "color" => Some(self.color),
            "noise" => Some(self.noise),
            "people" => self.people,
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Analysis {
    /// File used for scoring (a JPEG twin is preferred over RAW: same picture, faster).
    pub path: PathBuf,
    /// All files that belong to this photo (e.g. IMG_0001.CR3 + IMG_0001.JPG + .xmp).
    pub files: Vec<PathBuf>,
    pub name: String,
    pub kind: SourceKind,
    pub exif: Exif,
    pub camera: String,
    pub time: Option<f64>,
    pub width: u32,
    pub height: u32,
    pub scores: Scores,
    pub exposure: Exposure,
    pub sharp: Sharpness,
    pub noise: Noise,
    pub color: Color,
    pub comp: Composition,
    pub people: People,
    /// Whether face analysis ran (skipped for photos already ruined in pass 1).
    pub faces_checked: bool,
    pub signature: Signature,
    pub thumb: Option<PathBuf>,
    /// How the photo looks, for learning Sơn's taste from pictures ([`crate::visual`]).
    #[serde(default, with = "crate::visual::hex")]
    pub embed: Vec<i8>,
    /// Stars given on the camera or in Lightroom (0 = none), see [`crate::rating`].
    #[serde(default)]
    pub stars: u8,
    /// Locked ("protect") on the camera.
    #[serde(default)]
    pub protected: bool,
    /// How beautiful the whole picture looks to people in general, 0–10 ([`crate::aesthetic`]);
    /// None without the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aesthetic: Option<f32>,
    /// Sơn's crop for export (set by the app from the session, never cached).
    #[serde(skip)]
    pub crop: Option<crate::crop::Rect>,
    /// How the photo looks to CLIP ([`crate::clip`]): taste learning, LAION beauty, kind of
    /// scene. Empty without the CLIP model (it is downloaded once) or for older analyses until
    /// they are topped up from the thumbnail.
    #[serde(default, with = "crate::visual::hex", skip_serializing_if = "Vec::is_empty")]
    pub clip: Vec<i8>,
    /// What the image model sees: likeliest ImageNet classes as (class, percent).
    #[serde(default)]
    pub objects: Vec<(u16, u8)>,
    /// Faces of the people Sơn marked as key people: (face number, person id). Set by the app
    /// from his list, never cached.
    #[serde(skip)]
    pub key_faces: Vec<(usize, u32)>,
}

pub struct Analyzer {
    #[cfg(feature = "faces")]
    pub faces: Option<faces::FaceDetector>,
    #[cfg(feature = "faces")]
    pub visual: Option<crate::visual::Embedder>,
    #[cfg(feature = "faces")]
    pub eyes: Option<crate::eyes::EyeModel>,
    #[cfg(feature = "faces")]
    pub ids: Option<crate::faceid::FaceId>,
    #[cfg(feature = "faces")]
    pub pose: Option<crate::pose::PoseModel>,
    #[cfg(feature = "faces")]
    pub beauty: Option<crate::aesthetic::AestheticModel>,
    #[cfg(feature = "faces")]
    pub mesh: Option<crate::mesh::MeshModel>,
    #[cfg(feature = "faces")]
    pub clip: Option<crate::clip::ClipModel>,
    pub thumbs_dir: Option<PathBuf>,
}

impl Analyzer {
    /// Take the CLIP model (downloaded into the app's data folder) into use.
    #[cfg(feature = "faces")]
    pub fn load_clip(&mut self, path: &Path) -> anyhow::Result<()> {
        self.clip = Some(crate::clip::ClipModel::load(path)?);
        Ok(())
    }

    /// CLIP is loaded.
    pub fn has_clip(&self) -> bool {
        #[cfg(feature = "faces")]
        return self.clip.is_some();
        #[cfg(not(feature = "faces"))]
        false
    }

    /// An analysis from before CLIP (or before the model arrived): add the CLIP vector from its
    /// thumbnail (480 px, plenty for CLIP's 224) instead of analysing the photo again.
    pub fn top_up_clip(&self, a: &mut Analysis) -> bool {
        #[cfg(feature = "faces")]
        if let (Some(m), true) = (&self.clip, a.clip.is_empty()) {
            let img = a.thumb.as_ref().and_then(|t| image::open(t).ok()).map(|i| i.to_rgb8());
            if let Some(e) = img.and_then(|i| m.embed(&i).ok()) {
                a.clip = e;
                return true;
            }
        }
        let _ = a;
        false
    }

    /// `face_model` is the YuNet file; the image model ([`crate::visual::MODEL`]) is looked
    /// for in the same folder.
    pub fn new(face_model: Option<&Path>, thumbs_dir: Option<PathBuf>) -> (Self, Option<String>) {
        #[cfg(feature = "faces")]
        {
            let visual = face_model
                .and_then(|p| p.parent())
                .map(|d| d.join(crate::visual::MODEL))
                .filter(|p| p.exists())
                .and_then(|p| crate::visual::Embedder::load(&p).ok());
            let (det, warn) = match face_model {
                Some(p) if p.exists() => match faces::FaceDetector::load(p) {
                    Ok(d) => (Some(d), None),
                    Err(e) => (None, Some(format!("Không nạp được mô hình khuôn mặt: {e}"))),
                },
                _ => (None, Some("Chưa có mô hình nhận diện khuôn mặt, tiêu chí «Người» tạm bỏ qua".to_string())),
            };
            let eyes = face_model
                .and_then(|p| p.parent())
                .map(|d| d.join(crate::eyes::MODEL))
                .filter(|p| p.exists())
                .and_then(|p| crate::eyes::EyeModel::load(&p).ok());
            let ids = face_model
                .and_then(|p| p.parent())
                .map(|d| d.join(crate::faceid::MODEL))
                .filter(|p| p.exists())
                .and_then(|p| crate::faceid::FaceId::load(&p).ok());
            let pose = face_model
                .and_then(|p| p.parent())
                .map(|d| d.join(crate::pose::MODEL))
                .filter(|p| p.exists())
                .and_then(|p| crate::pose::PoseModel::load(&p).ok());
            let beauty = face_model
                .and_then(|p| p.parent())
                .map(|d| d.join(crate::aesthetic::MODEL))
                .filter(|p| p.exists())
                .and_then(|p| crate::aesthetic::AestheticModel::load(&p).ok());
            let mesh = face_model.and_then(|p| p.parent()).filter(|d| d.join(crate::mesh::MODEL).exists()).and_then(|d| crate::mesh::MeshModel::load(d).ok());
            (Self { faces: det, visual, eyes, ids, pose, beauty, mesh, clip: None, thumbs_dir }, warn)
        }
        #[cfg(not(feature = "faces"))]
        {
            let _ = face_model;
            (Self { thumbs_dir }, Some("Bản dựng không có nhận diện khuôn mặt".to_string()))
        }
    }

    pub fn analyze(&self, path: &Path, files: Vec<PathBuf>, _idx: usize) -> Result<Analysis> {
        // One decode at >=1280 px long side (DCT-scaled), everything else derives from it.
        let pv = preview::load(path, 1280)?;
        let hi = pv.rgb;
        let a640 = metrics::resize_long(&hi, 640);
        let g640 = Gray::from_rgb(&a640);
        let ghi = Gray::from_rgb(&hi);

        let mut exposure = metrics::exposure(&g640);
        let sig_hi = metrics::noise_sigma(&ghi);
        // Downscaling averages noise away roughly in proportion to the scale factor.
        let sig_native = sig_hi / pv.scale.max(0.05);
        let noise = metrics::noise(sig_native, pv.exif.iso);
        let sharp = metrics::sharpness(&ghi, sig_hi);
        let color = metrics::color(&a640, &g640);
        let mut comp = metrics::composition(&a640, &g640);
        let signature = metrics::signature(&a640, &g640);

        // Pass 2 (faces) only for photos that are not already ruined. Exposure doesn't count:
        // a blown projector screen behind a well-lit speaker is a normal event photo.
        let ruined = sharp.score < 2.5;
        let mut people = People::default();
        let mut faces_checked = false;
        #[cfg(feature = "faces")]
        if let (Some(det), false) = (&self.faces, ruined) {
            if let Ok(raw) = det.detect(&hi, 0.6) {
                // A wide shot (a hall with the speaker far away at the lectern): every face is
                // tiny here, so look again at full resolution before judging eyes and faces.
                // Faces of a medium size (a speaker half way down the hall, a group of ten) are
                // also measured again on the full picture: eyes, sharpness and expression read on
                // 40 pixels are guesses, on 120 they are facts.
                people = match far_faces(path, &hi, &raw, det) {
                    Some((big, raw2)) => {
                        let mut p = faces::assess_with(&big, &Gray::from_rgb(&big), &raw2, self.eyes.as_ref(), self.ids.as_ref());
                        if let Some(mm) = &self.mesh {
                            read_mesh(mm, &big, &mut p);
                        }
                        p
                    }
                    None => {
                        let mut p = faces::assess_with(&hi, &ghi, &raw, self.eyes.as_ref(), self.ids.as_ref());
                        if let Some(mm) = &self.mesh {
                            read_mesh(mm, &hi, &mut p);
                        }
                        p
                    }
                };
                if let Some(pm) = &self.pose {
                    read_bodies(pm, &hi, &mut people);
                    // Body cut at a joint by the frame edge: the crop to avoid.
                    let cuts: Vec<String> = {
                        let mut v: Vec<String> = people.faces.iter().filter(|f| f.main).filter_map(|f| f.body.as_ref()).flat_map(|b| b.cut.iter().cloned()).collect();
                        v.sort();
                        v.dedup();
                        v
                    };
                    if !cuts.is_empty() {
                        // Legs cut at the knee or ankle hurt most; an elbow at the bottom edge of
                        // a half-length shot is common and only costs a little.
                        let legs = cuts.iter().any(|c| matches!(c.as_str(), "đầu gối" | "cổ chân" | "bàn chân"));
                        comp.score = (comp.score - if legs { 0.8 } else { 0.4 }).max(0.0);
                        comp.notes.push(format!("Khung cắt ngang khớp ({}), nên crop ở giữa đùi, giữa cẳng chân hoặc chừa trọn tay chân", cuts.join(", ")));
                    }
                }
                faces_checked = true;
            }
        }
        let _ = ruined;
        subject_exposure(&mut exposure, &people);
        if let Some((ex, ey)) = people.eye_center {
            // With people in frame, the subject is their eyes.
            let (p3, pc, pos) = metrics::placement(ex, ey);
            let pc_portrait = (1.0 - (ex - 0.5).abs() / 0.12).clamp(0.0, 1.0) * (1.0 - (ey - 1.0 / 3.0).abs() / 0.15).clamp(0.0, 1.0) * 0.9;
            let pos = pos.max(pc_portrait);
            comp.score = (comp.score + 7.0 * (pos - comp.pos)).clamp(0.0, 10.0);
            comp.pos = pos;
            comp.cx = ex;
            comp.cy = ey;
            comp.notes.retain(|n| !n.starts_with("Chủ thể") && !n.starts_with("Không có chủ thể"));
            comp.notes.insert(
                0,
                if p3 >= pc.max(pc_portrait) && p3 > 0.55 {
                    "Mắt người nằm gần điểm mạnh 1/3"
                } else if pc_portrait > 0.5 || pc > 0.5 {
                    "Chân dung cân giữa, mắt ở khoảng 1/3 trên"
                } else {
                    "Vị trí mắt chưa theo 1/3, thử crop lại"
                }
                .into(),
            );
        }
        // Sharpest tile far from the subject: focus probably landed on the background.
        let t = metrics::SHARP_GRID as f32;
        let (bx, by) = (((sharp.best % metrics::SHARP_GRID) as f32 + 0.5) / t, ((sharp.best / metrics::SHARP_GRID) as f32 + 0.5) / t);
        let mut sharp = sharp;
        if sharp.score >= 5.0 && ((bx - comp.cx).powi(2) + (by - comp.cy).powi(2)).sqrt() > 0.38 {
            sharp.notes.push("Vùng nét nhất nằm xa chủ thể, có thể lấy nét nhầm hậu cảnh".into());
        }

        #[cfg(feature = "faces")]
        let (embed, objects) = self.visual.as_ref().and_then(|v| v.look(&hi).ok()).unwrap_or_default();
        #[cfg(not(feature = "faces"))]
        let (embed, objects) = (vec![], vec![]);
        #[cfg(feature = "faces")]
        let aesthetic = self.beauty.as_ref().and_then(|m| m.mean(&a640)).map(|m| (crate::aesthetic::to_score(m) * 10.0).round() / 10.0);
        #[cfg(not(feature = "faces"))]
        let aesthetic = None;
        #[cfg(feature = "faces")]
        let clip = self.clip.as_ref().and_then(|m| m.embed(&a640).ok()).unwrap_or_default();
        #[cfg(not(feature = "faces"))]
        let clip: Vec<i8> = vec![];
        let thumb = self.thumbs_dir.as_ref().and_then(|d| {
            let t = metrics::resize_long(&hi, 480);
            // Named after the file, not its position, so cached thumbnails stay right
            // when the folder's contents change.
            let p = d.join(format!("{}.jpg", file_key(path)));
            std::fs::write(&p, metrics::encode_jpeg(&t, 82).ok()?).ok()?;
            Some(p)
        });

        let r1 = |v: f32| (v * 10.0).round() / 10.0;
        let scores = Scores {
            exposure: r1(exposure.score),
            sharp: r1(sharp.score),
            comp: r1(comp.score),
            color: r1(color.score),
            noise: r1(noise.score),
            people: people.score.map(r1),
        };
        Ok(Analysis {
            name: path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            path: path.to_path_buf(),
            files,
            kind: pv.kind,
            camera: pv.exif.camera_id(),
            time: pv.exif.timestamp(),
            exif: pv.exif,
            width: pv.native_w,
            height: pv.native_h,
            scores,
            exposure,
            sharp,
            noise,
            color,
            comp,
            people,
            faces_checked,
            signature,
            thumb,
            embed,
            objects,
            stars: 0,
            protected: false,
            aesthetic,
            clip,
            crop: None,
            key_faces: vec![],
        })
    }
}

/// Judge exposure on the people when there are any: blown screens, stage lights and windows
/// behind a well-exposed face are part of the event, not a mistake.
fn subject_exposure(e: &mut metrics::Exposure, p: &People) {
    let main: Vec<&faces::FaceInfo> = p.faces.iter().filter(|f| f.main && !f.small).collect();
    if main.is_empty() {
        return;
    }
    let lum = main.iter().map(|f| f.lum).sum::<f32>() / main.len() as f32;
    if !(70.0..=205.0).contains(&lum) {
        return;
    }
    // 10 at a mid-tone face, ~6.5 at the edges of the good range.
    let face_score = 10.0 - ((lum - 135.0).abs() / 70.0).powi(2) * 3.5;
    let blended = 0.25 * e.score + 0.75 * face_score;
    if blended > e.score + 0.2 {
        e.score = blended.clamp(0.0, 10.0);
        e.notes.retain(|n| !n.starts_with("Phơi sáng cân đối"));
        e.notes.insert(0, "Mặt người đủ sáng; vùng cháy sáng nằm ở nền (màn chiếu, đèn, cửa sổ) nên chỉ trừ nhẹ".into());
    }
}

/// Short stable name for cache files derived from a photo's path.
pub fn file_key(path: &Path) -> String {
    let s = path.to_string_lossy();
    format!("{:08x}{:08x}", crc32fast::hash(s.as_bytes()), crc32fast::hash(s.chars().rev().collect::<String>().as_bytes()))
}

/// Group files of one shot (same folder + stem): RAW + JPEG twins, XMP sidecars.
/// Returns (file used for scoring, all files), sorted by name.
pub fn collect(dir: &Path, recursive: bool) -> std::io::Result<Vec<(PathBuf, Vec<PathBuf>)>> {
    collect_with(dir, recursive, true)
}

/// Like [`collect`]; `skip_ours = false` also walks folders this app wrote (to learn from them).
pub fn collect_with(dir: &Path, recursive: bool, skip_ours: bool) -> std::io::Result<Vec<(PathBuf, Vec<PathBuf>)>> {
    let mut all = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)? {
            let e = e?;
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.starts_with("._") {
                continue;
            }
            let ft = e.file_type()?;
            if ft.is_dir() {
                // Never re-scan our own output.
                let ours = name.ends_with("_da-loc") || name.ends_with(" - Anh chon") || name.ends_with(crate::export::OUT_SUFFIX) || name.ends_with(crate::ingest::STAR_SUFFIX) || p.join(crate::pipeline::COPY_MARKER).exists();
                if recursive && !(skip_ours && ours) {
                    stack.push(p);
                }
            } else {
                all.push(p);
            }
        }
    }
    let mut out = group_shots(all, dir);
    // The same photo copied into a subfolder (a set of picks Sơn copied out earlier): count it
    // once, where it sits highest in the folder tree. Same file name and same size is a copy;
    // an edited copy differs in size and stays.
    out.sort_by_key(|(p, _)| (p.components().count(), p.clone()));
    let mut seen = std::collections::HashSet::new();
    out.retain(|(p, _)| {
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        size == 0 || seen.insert((name, size))
    });
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn stem_key(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Files of one shot (same folder + stem) together, with the file used for scoring first in
/// each pair; files that are neither pictures nor XMP sidecars are left out.
fn group_shots(all: Vec<PathBuf>, dir: &Path) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut groups: std::collections::BTreeMap<(PathBuf, String), Vec<PathBuf>> = Default::default();
    for p in all {
        let ext = preview::ext_of(&p);
        if !(preview::is_supported(&p) || ext == "xmp") {
            continue;
        }
        let stem = stem_key(&p);
        groups.entry((p.parent().unwrap_or(dir).to_path_buf(), stem)).or_default().push(p);
    }
    let mut out = vec![];
    for (_, mut files) in groups {
        files.sort();
        files.dedup();
        // Prefer a JPEG twin for scoring (full-size, no container to parse), else the RAW.
        let jpeg = files.iter().find(|p| matches!(preview::ext_of(p).as_str(), "jpg" | "jpeg"));
        let raw = files.iter().find(|p| preview::is_raw(p));
        let other = files.iter().find(|p| preview::is_supported(p));
        if let Some(main) = jpeg.or(raw).or(other) {
            out.push((main.clone(), files.clone()));
        }
    }
    out
}

/// Shots of photos picked one by one (not a whole folder): each comes with its twins of the same
/// name in its folder (RAW + JPEG, XMP), as a folder scan groups them, so an export still takes
/// the RAW along. Files that are not pictures are left out. Sorted by path.
pub fn collect_files(files: &[PathBuf]) -> Vec<(PathBuf, Vec<PathBuf>)> {
    // Folder -> the stems picked there, and the picked files themselves.
    let mut wanted: std::collections::BTreeMap<PathBuf, (std::collections::BTreeSet<String>, Vec<PathBuf>)> = Default::default();
    for f in files.iter().filter(|f| f.is_file() && preview::is_supported(f)) {
        let dir = f.parent().map(Path::to_path_buf).unwrap_or_default();
        let e = wanted.entry(dir).or_default();
        e.0.insert(stem_key(f));
        e.1.push(f.clone());
    }
    let mut all = vec![];
    for (dir, (stems, picked)) in wanted {
        let before = all.len();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let p = e.path();
                if !name.starts_with('.') && stems.contains(&stem_key(&p)) && p.is_file() {
                    all.push(p);
                }
            }
        }
        // The picked files always count, even when the folder can't be listed.
        for f in picked {
            if !all[before..].contains(&f) {
                all.push(f);
            }
        }
    }
    let mut out = group_shots(all, Path::new(""));
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Re-decide the eyes in an analysed photo with Sơn's corrections (no pixels needed).
pub fn rejudge(a: &mut Analysis, book: &crate::eyes::EyeBook, photo: &str) {
    if a.people.faces.is_empty() {
        return;
    }
    let faces = std::mem::take(&mut a.people.faces);
    a.people = faces::judge(faces, book, Some(photo));
    a.scores.people = a.people.score.map(|v| (v * 10.0).round() / 10.0);
}

/// Faces narrower than this (pixels of the analysis image) are too small to judge.
#[cfg(feature = "faces")]
const FAR_FACE: f32 = 40.0;
/// When the largest face is narrower than this, faces are measured again on the full picture.
#[cfg(feature = "faces")]
const CLOSE_FACE: f32 = 110.0;

/// Body pose of the largest main faces ([`crate::pose`]), on the analysis image `img` (the
/// faces' boxes are fractions, so any size of the same picture works).
/// The face mesh on the largest main faces (mouth mid-word or twisted, eyes looking down), then
/// the faces judged again with it.
#[cfg(feature = "faces")]
fn read_mesh(mm: &crate::mesh::MeshModel, img: &image::RgbImage, people: &mut People) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let mut order: Vec<usize> = (0..people.faces.len()).filter(|&i| people.faces[i].main && !people.faces[i].small && people.faces[i].bbox[2] * w >= crate::mesh::MIN_FACE).collect();
    if order.is_empty() {
        return;
    }
    order.sort_by(|&a, &b| {
        let ar = |i: usize| people.faces[i].bbox[2] * people.faces[i].bbox[3];
        ar(b).total_cmp(&ar(a))
    });
    order.truncate(crate::mesh::MAX_FACES);
    for i in order {
        let f = &people.faces[i];
        if let Some(s) = mm.measure(img, [f.bbox[0] * w, f.bbox[1] * h, f.bbox[2] * w, f.bbox[3] * h]) {
            people.faces[i].shape = s.blend;
            people.faces[i].lips = s.lips;
        }
    }
    let faces = std::mem::take(&mut people.faces);
    *people = faces::judge(faces, &crate::eyes::EyeBook::default(), None);
}

#[cfg(feature = "faces")]
fn read_bodies(pm: &crate::pose::PoseModel, img: &image::RgbImage, people: &mut People) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let mut order: Vec<usize> = (0..people.faces.len()).filter(|&i| people.faces[i].main && people.faces[i].bbox[2] * w >= crate::pose::MIN_FACE).collect();
    order.sort_by(|&a, &b| {
        let ar = |i: usize| people.faces[i].bbox[2] * people.faces[i].bbox[3];
        ar(b).total_cmp(&ar(a))
    });
    order.truncate(crate::pose::MAX_PEOPLE);
    for i in order {
        let f = &people.faces[i];
        let bx = [f.bbox[0] * w, f.bbox[1] * h, f.bbox[2] * w, f.bbox[3] * h];
        let body = pm.skeleton(img, bx).and_then(|s| crate::pose::judge(&s, bx, w, h));
        people.faces[i].body = body;
    }
    // Hand over the face, hands meeting: judged again with the bodies.
    let faces = std::mem::take(&mut people.faces);
    *people = faces::judge(faces, &crate::eyes::EyeBook::default(), None);
}
/// Faces looked at again at most (the largest ones).
#[cfg(feature = "faces")]
const FAR_MAX: usize = 10;
/// Side of one window in the mosaic the far faces are re-detected on (two by two make the
/// detector's input).
#[cfg(feature = "faces")]
const MOSAIC_CELL: u32 = 320;

/// Second look for wide shots where every face is small: find more far faces by detecting on
/// nine overlapping windows of the picture, then decode the photo at about three times the size and re-detect
/// each face in a window around it, so eyes, head and identity are measured on real pixels.
/// Returns the large image with the faces in its coordinates, or None when not worth it.
#[cfg(feature = "faces")]
fn far_faces(path: &Path, hi: &image::RgbImage, raw: &[faces::RawFace], det: &faces::FaceDetector) -> Option<(image::RgbImage, Vec<faces::RawFace>)> {
    // Only photos with people in them: photos without any face don't pay for this.
    let widest = raw.iter().map(|f| f.w).fold(0f32, f32::max);
    if raw.is_empty() || widest >= CLOSE_FACE {
        return None;
    }
    let (w, h) = hi.dimensions();
    let long = w.max(h);
    if widest >= FAR_FACE {
        // Medium faces: the detector already saw them well; only measure them on more pixels.
        let big = preview::load(path, (long * 3).min(4000)).ok()?.rgb;
        if big.width().max(big.height()) < long * 3 / 2 {
            return None;
        }
        let k = big.width() as f32 / w as f32;
        let out = raw.iter().map(|f| faces::RawFace { x: f.x * k, y: f.y * k, w: f.w * k, h: f.h * k, score: f.score, lm: f.lm.map(|(a, b)| (a * k, b * k)) }).collect();
        return Some((big, out));
    }
    // More far faces (the speaker when only people in the audience were found).
    let mut found: Vec<faces::RawFace> = raw.to_vec();
    // With FAR_MAX faces already found, only the largest FAR_MAX are looked at again anyway:
    // the faces the windows would add are smaller still, so they would be dropped.
    let spots: &[f32] = if raw.len() >= FAR_MAX { &[] } else { &[0.0, 0.3, 0.6] };
    // 3 × 3 overlapping windows, each 2/5 of the picture: the detector sees it ~2.5× closer.
    let (tw, th) = (w * 2 / 5, h * 2 / 5);
    for (x0, y0) in spots.iter().flat_map(|&a| spots.iter().map(move |&b| (((w as f32) * a) as u32, ((h as f32) * b) as u32))) {
        let (x0, y0) = (x0.min(w - tw), y0.min(h - th));
        let tile = image::imageops::crop_imm(hi, x0, y0, tw, th).to_image();
        for mut f in det.detect(&tile, 0.6).unwrap_or_default() {
            f.x += x0 as f32;
            f.y += y0 as f32;
            for p in &mut f.lm {
                p.0 += x0 as f32;
                p.1 += y0 as f32;
            }
            let (cx, cy) = (f.x + f.w / 2.0, f.y + f.h / 2.0);
            if !found.iter().any(|g| cx > g.x && cx < g.x + g.w && cy > g.y && cy < g.y + g.h) {
                found.push(f);
            }
        }
    }
    let big = preview::load(path, (long * 3).min(4000)).ok()?.rgb;
    if big.width().max(big.height()) < long * 9 / 5 {
        return None; // the source has no more detail than what was already looked at
    }
    found.sort_by(|a, b| (b.w * b.h).total_cmp(&(a.w * a.h)));
    found.truncate(FAR_MAX);
    let k = big.width() as f32 / w as f32;
    let (bw, bh) = (big.width() as f32, big.height() as f32);
    // A window twice the face around each face. Four windows share one detector run (a 2 × 2
    // mosaic), so the face is as large there (half a window: ~160 px) as it was when each
    // window had a run of its own: same landmarks, a quarter of the runs.
    struct Win {
        scaled: faces::RawFace,
        x0: f32,
        y0: f32,
        scale: f32,
    }
    let wins: Vec<(Win, image::RgbImage)> = found
        .iter()
        .map(|f| {
            let scaled = faces::RawFace { x: f.x * k, y: f.y * k, w: f.w * k, h: f.h * k, score: f.score, lm: f.lm.map(|(a, b)| (a * k, b * k)) };
            let side = (scaled.w.max(scaled.h) * 2.0).max(160.0);
            let (cx, cy) = (scaled.x + scaled.w / 2.0, scaled.y + scaled.h / 2.0);
            let x0 = (cx - side / 2.0).clamp(0.0, (bw - side).max(0.0)).floor();
            let y0 = (cy - side / 2.0).clamp(0.0, (bh - side).max(0.0)).floor();
            let (cw, ch) = ((side.min(bw - x0) as u32).max(1), (side.min(bh - y0) as u32).max(1));
            let scale = MOSAIC_CELL as f32 / cw.max(ch) as f32;
            let crop = image::imageops::crop_imm(&big, x0 as u32, y0 as u32, cw, ch).to_image();
            let (nw, nh) = (((cw as f32 * scale).round() as u32).clamp(1, MOSAIC_CELL), ((ch as f32 * scale).round() as u32).clamp(1, MOSAIC_CELL));
            let cell = metrics::resize(&crop, nw, nh);
            (Win { scaled, x0, y0, scale }, cell)
        })
        .collect();
    let mut out: Vec<faces::RawFace> = wins.iter().map(|(w, _)| w.scaled).collect();
    for (n, chunk) in wins.chunks(4).enumerate() {
        let mut mosaic = image::RgbImage::new(MOSAIC_CELL * 2, MOSAIC_CELL * 2);
        for (j, (_, cell)) in chunk.iter().enumerate() {
            image::imageops::replace(&mut mosaic, cell, ((j % 2) as u32 * MOSAIC_CELL) as i64, ((j / 2) as u32 * MOSAIC_CELL) as i64);
        }
        let seen = det.detect(&mosaic, 0.5).unwrap_or_default();
        for (j, (win, _)) in chunk.iter().enumerate() {
            let (ox, oy) = ((j % 2) as f32 * MOSAIC_CELL as f32, (j / 2) as f32 * MOSAIC_CELL as f32);
            let back = |x: f32, y: f32| (win.x0 + (x - ox) / win.scale, win.y0 + (y - oy) / win.scale);
            let s = &win.scaled;
            let (cx, cy) = (s.x + s.w / 2.0, s.y + s.h / 2.0);
            let cell = MOSAIC_CELL as f32;
            let best = seen
                .iter()
                .filter(|g| {
                    let (gx, gy) = (g.x + g.w / 2.0, g.y + g.h / 2.0);
                    gx >= ox && gx < ox + cell && gy >= oy && gy < oy + cell
                })
                .map(|g| {
                    let (x, y) = back(g.x, g.y);
                    faces::RawFace { x, y, w: g.w / win.scale, h: g.h / win.scale, score: g.score, lm: g.lm.map(|(a, b)| back(a, b)) }
                })
                .min_by(|a, b| {
                    let d = |g: &faces::RawFace| (g.x + g.w / 2.0 - cx).powi(2) + (g.y + g.h / 2.0 - cy).powi(2);
                    d(a).total_cmp(&d(b))
                })
                .filter(|g| (g.x + g.w / 2.0 - cx).abs() < s.w.max(8.0) && (g.y + g.h / 2.0 - cy).abs() < s.h.max(8.0));
            if let Some(g) = best {
                out[n * 4 + j] = g;
            }
        }
    }
    Some((big, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_in_a_subfolder_counts_once() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("261202_Le trao hoc bong Thai lan");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(dir.path().join("HANU9600.JPG"), vec![1u8; 300]).unwrap();
        std::fs::write(dir.path().join("HANU9601.JPG"), vec![1u8; 300]).unwrap();
        std::fs::write(sub.join("HANU9600.JPG"), vec![1u8; 300]).unwrap();
        // Edited after the copy: another photo.
        std::fs::write(sub.join("HANU9601.JPG"), vec![1u8; 280]).unwrap();
        let got: Vec<_> = collect(dir.path(), true).unwrap().into_iter().map(|(p, _)| p).collect();
        assert_eq!(got, vec![sub.join("HANU9601.JPG"), dir.path().join("HANU9600.JPG"), dir.path().join("HANU9601.JPG")]);
    }
}

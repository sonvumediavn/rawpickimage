//! «Chỉnh ảnh»: the retouching tab. Previews are made on a ~1600 px copy (faces, the person mask
//! and the AI parts cached per photo, so moving a slider only re-renders the rest), and on an
//! ~800 px copy while a slider is being dragged; saving works on the full picture. Zoomed in,
//! the part on screen is cut from a render at full size ([`op_detail`]).

use super::*;
use rawpick_core::faces::{FaceDetector, RawFace};
use rawpick_core::people::{self, Album, FaceState, Group, Seen, Tier};
use rawpick_core::rawdev::{self, Linear};
use rawpick_core::retouch::{self, Plane, Segmenter, Settings};
use std::sync::OnceLock;

const PREVIEW_LONG: u32 = 1600;
/// The quick preview shown while a slider moves: a quarter of the pixels, so about four times
/// faster; the sharp one follows when the slider is let go.
const DRAFT_LONG: u32 = 800;
/// AI results kept per photo (each about 8 MB at 1600 px).
const AI_KEEP: usize = 3;
const PRESETS_FILE: &str = "retouch-presets.json";
/// Colour looks learned from photo pairs or imported, one .cube file each.
const LOOKS_DIR: &str = "mau-hoc";
/// The person mask is refined at most this big, then scaled up (memory on 24 MP+ photos).
const MASK_LONG: u32 = 3000;
/// The sharp view while zoomed in renders the photo at most this big (a 45 MP frame at full
/// size would need gigabytes for the AI parts and the masks).
const DETAIL_LONG: u32 = 5000;

#[derive(Default)]
struct State {
    cache: Mutex<Option<Cached>>,
    det: Mutex<Option<Arc<FaceDetector>>>,
    seg: Mutex<Option<Arc<Segmenter>>>,
    pose: Mutex<Option<Arc<rawpick_core::pose::PoseModel>>>,
    mesh: Mutex<Option<Arc<rawpick_core::mesh::MeshModel>>>,
    parser: Mutex<Option<Arc<retouch::FaceParser>>>,
    inpaint: Mutex<Option<Arc<retouch::FaceAi>>>,
    /// Who a face is (SFace), for the people marked in an album.
    faceid: Mutex<Option<Arc<rawpick_core::faceid::FaceId>>>,
    /// The people marked in the album of the session being retouched, with its work folder.
    album: Mutex<Option<(PathBuf, Album)>>,
    /// The faces of the photo previewed last, as the panel numbers them (taken apart from the
    /// preview's own lock, which a render holds for seconds).
    seen: Mutex<Option<(PathBuf, Vec<Seen>)>>,
    /// Learned looks read so far: the table, and the one for skin when it was learned apart.
    looks: Mutex<std::collections::HashMap<String, LookTables>>,
    /// Colour matches from one sample photo read so far.
    styles: Mutex<std::collections::HashMap<String, Arc<rawpick_core::develop::Style>>>,
    /// Newest preview asked for: older ones still running give up.
    ticket: AtomicU32,
    /// The photo at full size for the zoomed-in view, and the newest such ask.
    zoom: Mutex<Option<Zoom>>,
    zticket: AtomicU32,
}

/// The sharp view while zoomed in: the photo decoded at full size (up to [`DETAIL_LONG`]) with
/// what the preview found on it scaled up (no second detection, so both agree), its AI parts
/// (only the newest: they are big), and the newest edit of it, so panning only cuts out another
/// part.
struct Zoom {
    c: Cached,
    /// The preview's findings are in `c` (faces, extras, and the person mask, bodies and clothes
    /// once the preview had them).
    synced: bool,
    shown: Option<(String, Arc<retouch::Rendered>)>,
}

struct Cached {
    path: PathBuf,
    img: image::RgbImage,
    faces: Vec<RawFace>,
    extras: Vec<retouch::FaceExtra>,
    /// Who each face is (SFace prints; None for a face too small to tell).
    prints: Vec<Option<Vec<i8>>>,
    person: Option<Plane>,
    bodies: Option<Vec<rawpick_core::pose::Skeleton>>,
    /// Whose body `bodies` is (the face's place in `faces`).
    body_of: Option<usize>,
    /// The clothes maps are in `extras` (made the first time «Là phẳng quần áo» is used).
    clothes: bool,
    /// The close-up maps of the eyes are in `extras` (made the first time «Khử lóa kính» is used).
    glasses: bool,
    /// The AI parts of recent previews, newest first: blemishes filled, then the skin model over
    /// that. Sliders other than theirs re-render from these without running the models again.
    filled: Vec<(FillKey, Arc<image::RgbImage>)>,
    staged: Vec<(StageKey, Arc<image::RgbImage>)>,
    /// The same at the quick preview's size.
    draft: Option<Draft>,
    /// The photo's own size, which «100%» refers to.
    full: (u32, u32),
    /// RAW files: the sensor data, to develop again with another white balance or exposure.
    /// `img` is the photo as shot (what faces are found and the AI parts made on).
    raw: Option<Arc<Linear>>,
    /// The photo developed with recent edits' white balance and exposure, newest first.
    bases: Vec<(RawKey, Arc<image::RgbImage>)>,
    /// Phase 5: the background the inpainter made behind the person, tile by tile, for reshaping
    /// that keeps the background as shot (made from `img`).
    plate_tiles: retouch::PlateTiles,
}

/// What developing a RAW file depends on: the white balance and exposure sliders (as bits).
#[derive(Clone, Copy, PartialEq)]
struct RawKey {
    temp: u32,
    tint: u32,
    ev: u32,
}

impl RawKey {
    fn of(d: &rawpick_core::develop::Develop) -> RawKey {
        RawKey { temp: d.temp.to_bits(), tint: d.tint.to_bits(), ev: d.exposure.to_bits() }
    }

    fn as_shot(&self) -> bool {
        f32::from_bits(self.temp) == 0.0 && f32::from_bits(self.tint) == 0.0 && f32::from_bits(self.ev) == 0.0
    }
}

/// `raw` developed with the white balance and exposure of `s`, or None when that is the photo
/// as shot.
fn developed(raw: &Linear, s: &Settings) -> Option<image::RgbImage> {
    if RawKey::of(&s.dev).as_shot() {
        return None;
    }
    Some(rawdev::render(raw, &raw.color.look(s.dev.temp, s.dev.tint, s.dev.exposure)))
}

/// For a RAW file the white balance and exposure are applied while developing it (on the
/// sensor's linear data): the colour panels must not apply them a second time.
fn without_raw_parts(s: &Settings) -> Settings {
    let mut s = s.clone();
    s.dev.temp = 0.0;
    s.dev.tint = 0.0;
    s.dev.exposure = 0.0;
    s
}

/// The light a RAW file was shot under and the one the sliders give now (kelvin, tint), as
/// Lightroom would show them.
#[derive(Serialize, Clone, Copy)]
pub struct RawWb {
    shot: [f64; 2],
    now: [f64; 2],
}

fn raw_wb(raw: Option<&Arc<Linear>>, s: &Settings) -> Option<RawWb> {
    let c = &raw?.color;
    let shot = c.as_shot_k?;
    let now = c.kelvin(s.dev.temp, s.dev.tint)?;
    let r = |v: (f64, f64)| [v.0.round(), (v.1 * 10.0).round() / 10.0];
    Some(RawWb { shot: r(shot), now: r(now) })
}

/// The amounts `f` gives for the photo and each of its faces, as one number (their bits hashed,
/// so equal amounts give equal numbers; 0 when every one is 0).
fn amounts(s: &Settings, f: impl Fn(&Settings) -> f32) -> u64 {
    use std::hash::{Hash, Hasher};
    if !s.any(|x| f(x) > 0.0) {
        return 0;
    }
    let mut h = std::hash::DefaultHasher::new();
    f(s).max(0.0).to_bits().hash(&mut h);
    for x in s.per_face.iter().flat_map(|v| v.iter()) {
        f(x).max(0.0).to_bits().hash(&mut h);
    }
    h.finish().max(1)
}

/// What the AI fill depends on: each face's blemish and glasses-glare amounts. The person mask
/// only counts for the body's blemishes: the face's are found the same with or without it.
#[derive(Clone, Copy, PartialEq)]
struct FillKey {
    blemish: u64,
    body: u64,
    glare: u64,
    person: bool,
}

/// Nothing filled: the untouched picture.
const NO_FILL: FillKey = FillKey { blemish: 0, body: 0, glare: 0, person: false };

impl FillKey {
    fn of(s: &Settings, person: bool) -> FillKey {
        let (blemish, body, glare) = (amounts(s, |x| x.blemish), amounts(s, |x| x.blemish_body), amounts(s, |x| x.glasses_glare));
        if blemish == 0 && body == 0 && glare == 0 {
            return NO_FILL;
        }
        FillKey { blemish, body, glare, person: person && body != 0 }
    }
}

/// What the AI parts together depend on.
#[derive(Clone, Copy, PartialEq)]
struct StageKey {
    fill: FillKey,
    skin_ai: u64,
}

/// The photo at the quick preview's size, with what was found on it scaled to match.
struct Draft {
    img: image::RgbImage,
    faces: Vec<RawFace>,
    extras: Vec<retouch::FaceExtra>,
    person: Option<Plane>,
    bodies: Option<Vec<rawpick_core::pose::Skeleton>>,
    staged: Option<(StageKey, image::RgbImage)>,
    /// RAW: the photo developed for the newest edit, at this size.
    base: Option<(RawKey, Arc<image::RgbImage>)>,
}

fn remember<K: PartialEq + Copy>(v: &mut Vec<(K, Arc<image::RgbImage>)>, k: K, img: Arc<image::RgbImage>) {
    v.retain(|(x, _)| *x != k);
    v.insert(0, (k, img));
    v.truncate(AI_KEEP);
}

fn recall<K: PartialEq>(v: &[(K, Arc<image::RgbImage>)], k: &K) -> Option<Arc<image::RgbImage>> {
    v.iter().find(|(x, _)| x == k).map(|(_, i)| i.clone())
}

impl Cached {
    /// The picture after the AI parts for `s`. While a slider is dragged (`quick`), a blemish
    /// amount not filled yet is shown without the AI fill (the skin step still takes the spots
    /// out, only less cleanly) rather than waiting seconds for it; letting go fills it.
    fn staged(&mut self, s: &Settings, person: bool, ai: Option<&dyn retouch::Inpainter>, quick: bool) -> (StageKey, Arc<image::RgbImage>) {
        let Some(ai) = ai else {
            return (StageKey { fill: NO_FILL, skin_ai: 0 }, Arc::new(self.img.clone()));
        };
        let mut key = StageKey { fill: FillKey::of(s, person), skin_ai: amounts(s, |x| x.skin_ai) };
        if let Some(i) = recall(&self.staged, &key) {
            return (key, i);
        }
        if quick && key.fill != NO_FILL && recall(&self.filled, &key.fill).is_none() {
            key.fill = NO_FILL;
            if let Some(i) = recall(&self.staged, &key) {
                return (key, i);
            }
        }
        let person = if key.fill.person { self.person.as_ref() } else { None };
        let filled = if key.fill == NO_FILL {
            None
        } else if let Some(i) = recall(&self.filled, &key.fill) {
            Some(i)
        } else {
            let f = Arc::new(retouch::ai_fill_pass(&self.img, &self.faces, &self.extras, person, s, ai));
            remember(&mut self.filled, key.fill, f.clone());
            Some(f)
        };
        let staged = if key.skin_ai != 0 {
            Arc::new(retouch::ai_skin_pass(filled.as_deref().unwrap_or(&self.img), &self.faces, &self.extras, s, ai))
        } else {
            filled.unwrap_or_else(|| Arc::new(self.img.clone()))
        };
        remember(&mut self.staged, key, staged.clone());
        (key, staged)
    }

    /// RAW files: the photo developed with the white balance and exposure of `s` (kept for the
    /// next previews); None when that is the photo as shot, or not a RAW file.
    fn base(&mut self, s: &Settings) -> Option<Arc<image::RgbImage>> {
        let raw = self.raw.clone()?;
        let k = RawKey::of(&s.dev);
        if k.as_shot() {
            return None;
        }
        if let Some(b) = recall(&self.bases, &k) {
            return Some(b);
        }
        let b = Arc::new(developed(&raw, s)?);
        remember(&mut self.bases, k, b.clone());
        Some(b)
    }

    /// The quick preview's copy of the photo, made once.
    fn draft(&mut self) -> &mut Draft {
        if self.draft.is_none() {
            let img = metrics::resize_long(&self.img, DRAFT_LONG);
            let f = img.width() as f32 / self.img.width() as f32;
            self.draft = Some(Draft {
                faces: self.faces.iter().map(|x| x.scaled(f)).collect(),
                extras: self.extras.iter().map(|x| x.scaled(f)).collect(),
                person: None,
                bodies: None,
                staged: None,
                base: None,
                img,
            });
        }
        let (w, h) = (self.draft.as_ref().unwrap().img.width(), self.draft.as_ref().unwrap().img.height());
        let f = w as f32 / self.img.width() as f32;
        let d = self.draft.as_mut().unwrap();
        if d.person.is_none() {
            d.person = self.person.as_ref().map(|p| p.resize(w as usize, h as usize));
        }
        if d.bodies.is_none() {
            d.bodies = self.bodies.as_ref().map(|b| b.iter().map(|x| x.scaled(f)).collect());
        }
        d
    }
}

fn st() -> &'static State {
    static S: OnceLock<State> = OnceLock::new();
    S.get_or_init(State::default)
}

fn models_dir(app: &App) -> PathBuf {
    app.data_dir.join("models")
}

fn seg_path(app: &App) -> PathBuf {
    models_dir(app).join(retouch::SEG_MODEL)
}

fn seg_ready(app: &App) -> bool {
    std::fs::metadata(seg_path(app)).map(|m| m.len() == retouch::SEG_BYTES).unwrap_or(false)
}

fn face_model_path(app: &App) -> Option<PathBuf> {
    app.handle.get().and_then(|h| find_model(h, &app.data_dir)).or_else(|| {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models").join(FACE_MODEL);
        p.exists().then_some(p)
    })
}

fn detector(app: &App) -> Option<Arc<FaceDetector>> {
    let mut d = st().det.lock().unwrap();
    if d.is_none() {
        *d = FaceDetector::load(&face_model_path(app)?).ok().map(Arc::new);
    }
    d.clone()
}

/// The body landmark model sits next to the face model.
fn pose_model(app: &App) -> Option<Arc<rawpick_core::pose::PoseModel>> {
    let mut d = st().pose.lock().unwrap();
    if d.is_none() {
        let p = face_model_path(app)?.parent()?.join(rawpick_core::pose::MODEL);
        *d = rawpick_core::pose::PoseModel::load(&p).ok().map(Arc::new);
    }
    d.clone()
}

/// The 478-point face mesh model sits next to the face model too.
fn mesh_model(app: &App) -> Option<Arc<rawpick_core::mesh::MeshModel>> {
    let mut d = st().mesh.lock().unwrap();
    if d.is_none() {
        let dir = face_model_path(app)?.parent()?.to_path_buf();
        *d = rawpick_core::mesh::MeshModel::load(&dir).ok().map(Arc::new);
    }
    d.clone()
}

/// The skin / hair / clothes segmenter, next to the face model as well.
fn parser(app: &App) -> Option<Arc<retouch::FaceParser>> {
    let mut d = st().parser.lock().unwrap();
    if d.is_none() {
        let p = face_model_path(app)?.parent()?.join(retouch::PARSE_MODEL);
        *d = retouch::FaceParser::load(&p).ok().map(Arc::new);
    }
    d.clone()
}

/// The AI models for faces: blemish fill (MI-GAN), skin retouch and blemish finder (next to the
/// face model too).
fn inpainter(app: &App) -> Option<Arc<retouch::FaceAi>> {
    let mut d = st().inpaint.lock().unwrap();
    if d.is_none() {
        let dir = face_model_path(app)?.parent()?.to_path_buf();
        *d = retouch::FaceAi::load(&dir).map(Arc::new);
    }
    d.clone()
}

/// SFace, which tells people apart, next to the face model as well.
fn face_reader(app: &App) -> Option<Arc<rawpick_core::faceid::FaceId>> {
    let mut d = st().faceid.lock().unwrap();
    if d.is_none() {
        let p = face_model_path(app)?.parent()?.join(rawpick_core::faceid::MODEL);
        *d = rawpick_core::faceid::FaceId::load(&p).ok().map(Arc::new);
    }
    d.clone()
}

/// Who each of `faces` is: their SFace prints (None for a face too small to tell). Read at the
/// preview's size, for the saved photo too, so a face is told the same in both.
fn prints_of(app: &App, img: &image::RgbImage, faces: &[RawFace]) -> Vec<Option<Vec<i8>>> {
    let Some(r) = face_reader(app).filter(|_| !faces.is_empty()) else { return vec![None; faces.len()] };
    let small;
    let (pic, f) = if img.width().max(img.height()) > PREVIEW_LONG {
        small = metrics::resize_long(img, PREVIEW_LONG);
        (&small, small.width() as f32 / img.width() as f32)
    } else {
        (img, 1.0)
    };
    faces
        .iter()
        .map(|x| {
            let x = x.scaled(f);
            (x.w >= rawpick_core::faceid::MIN_SIDE).then(|| r.describe(pic, &x.lm)).flatten()
        })
        .collect()
}

/// The faces of a photo as the album sees them: where (fractions of the photo) and who.
fn seen_of(faces: &[RawFace], prints: &[Option<Vec<i8>>], w: u32, h: u32) -> Vec<Seen> {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    faces.iter().enumerate().map(|(i, f)| Seen { rect: [f.x / w, f.y / h, f.w / w, f.h / h], print: prints.get(i).cloned().flatten() }).collect()
}

fn album_dir(work: &Path) -> PathBuf {
    work.join("retouch")
}

/// Work on the album of the session whose work folder is `work` (read once, then kept). Never
/// called with the album's lock taken first and then the preview's.
fn with_album<T>(work: &Path, f: impl FnOnce(&mut Album) -> T) -> T {
    let mut g = st().album.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().map(|(p, _)| p != work).unwrap_or(true) {
        *g = Some((work.to_path_buf(), Album::load(&album_dir(work))));
    }
    f(&mut g.as_mut().unwrap().1)
}

/// `s` with each face's own settings for the people marked in the album (none marked: `s` as
/// it is), and who each face is, for the panel.
fn with_people(work: &Path, photo: &Path, s: &Settings, seen: &[Seen]) -> (Settings, Vec<FaceState>) {
    let (per, states, changed) = with_album(work, |a| a.resolve(&photo.display().to_string(), s, seen));
    let mut s = s.clone();
    s.per_face = changed.then(|| Arc::new(per));
    (s, states)
}

/// Exact outlines (eyes, brows, lips, face) and the skin map around each face.
fn extras_of(app: &App, img: &image::RgbImage, faces: &[RawFace]) -> Vec<retouch::FaceExtra> {
    let (m, p) = (mesh_model(app), parser(app));
    // The skin map takes ~0.3 s a face: the biggest dozen (an event hall keeps the colour test
    // for the rest).
    let mut by_size: Vec<usize> = (0..faces.len()).collect();
    by_size.sort_by(|a, b| faces[*b].w.partial_cmp(&faces[*a].w).unwrap_or(std::cmp::Ordering::Equal));
    let big: Vec<usize> = by_size.into_iter().take(12).collect();
    faces
        .iter()
        .enumerate()
        .map(|(i, f)| retouch::FaceExtra {
            mesh: m.as_ref().and_then(|m| m.points(img, [f.x, f.y, f.w, f.h])).unwrap_or_default(),
            parse: if big.contains(&i) { p.as_ref().and_then(|p| p.parse(img, f)).map(Arc::new) } else { None },
            clothes: None,
            glasses: None,
        })
        .collect()
}

/// The clothes over the whole body of the biggest few people, for «Là phẳng quần áo».
fn add_clothes(app: &App, img: &image::RgbImage, faces: &[RawFace], extras: &mut [retouch::FaceExtra]) {
    let Some(p) = parser(app) else { return };
    let mut by_size: Vec<usize> = (0..faces.len().min(extras.len())).collect();
    by_size.sort_by(|a, b| faces[*b].w.partial_cmp(&faces[*a].w).unwrap_or(std::cmp::Ordering::Equal));
    for i in by_size.into_iter().take(4) {
        extras[i].clothes = p.parse_body(img, &faces[i]).map(Arc::new);
    }
}

/// A close look at the eyes of the biggest few faces (where a glasses frame shows), for
/// «Khử lóa kính».
fn add_glasses(app: &App, img: &image::RgbImage, faces: &[RawFace], extras: &mut [retouch::FaceExtra]) {
    let Some(p) = parser(app) else { return };
    let mut by_size: Vec<usize> = (0..faces.len().min(extras.len())).collect();
    by_size.sort_by(|a, b| faces[*b].w.partial_cmp(&faces[*a].w).unwrap_or(std::cmp::Ordering::Equal));
    for i in by_size.into_iter().take(6) {
        extras[i].glasses = p.parse_eyes(img, &extras[i].mesh).map(Arc::new);
    }
}

/// Whose body is reshaped: the biggest face (the main subject) among those whose settings ask
/// for it (with people marked, a man's settings may not, the woman's beside him may).
fn body_face_for(s: &Settings, faces: &[RawFace]) -> Option<usize> {
    (0..faces.len()).filter(|&i| s.face(i).needs_body()).max_by(|&a, &b| faces[a].w.total_cmp(&faces[b].w))
}

/// Body landmarks of the person with face `who`.
fn bodies_of(app: &App, img: &image::RgbImage, faces: &[RawFace], who: Option<usize>) -> Vec<rawpick_core::pose::Skeleton> {
    let (Some(pm), Some(f)) = (pose_model(app), who.and_then(|i| faces.get(i))) else { return vec![] };
    pm.skeleton(img, [f.x, f.y, f.w, f.h]).filter(|s| s.conf > 0.5).into_iter().collect()
}

fn segmenter(app: &App) -> Option<Arc<Segmenter>> {
    if !seg_ready(app) {
        return None;
    }
    let mut s = st().seg.lock().unwrap();
    if s.is_none() {
        *s = Segmenter::load(&seg_path(app)).ok().map(Arc::new);
    }
    s.clone()
}

fn faces_of(app: &App, img: &image::RgbImage) -> Vec<RawFace> {
    // Faces too small to see any retouching are left alone.
    let min = img.width().max(img.height()) as f32 / 60.0;
    detector(app).and_then(|d| d.detect(img, 0.6).ok()).unwrap_or_default().into_iter().filter(|f| f.w >= min).collect()
}

/// Whether the person mask is used: a new background, lighter skin over the whole body, or
/// clothes (it keeps the ironing off the background), for the photo or any of its faces.
fn wants_person(s: &Settings) -> bool {
    s.needs_mask() || s.any(|s| s.needs_hair() || s.skin_light > 0.0 || s.even_tone > 0.0 || s.body_even > 0.0 || s.blemish_body > 0.0 || s.fabric > 0.0)
}

/// Whether the person mask is made at all: for the steps above, or for reshaping that keeps the
/// background as shot (then only the background plate uses it).
fn mask_needed(s: &Settings) -> bool {
    wants_person(s) || retouch::keeps_background(s)
}

/// The background behind the people of `c` for the moves of `s`, made from `c.img` (`quick`:
/// only when its tiles are made already). None when the background is not kept.
fn plate_for(c: &mut Cached, s: &Settings, bodies: &[rawpick_core::pose::Skeleton], ai: Option<&dyn retouch::Inpainter>, quick: bool) -> Option<retouch::Plate> {
    let (Some(pm), Some(ai)) = (c.person.as_ref(), ai) else { return None };
    if !retouch::keeps_background(s) {
        return None;
    }
    let moves = retouch::reshape_of(c.img.width(), c.img.height(), &c.faces, &c.extras, bodies, s);
    retouch::plate(&c.img, pm, &moves, ai, &mut c.plate_tiles, quick)
}

/// Where the segmenter's outline of the people in photo `path` is kept: by the file and its
/// size and time, so a photo replaced under the same name is looked at again.
fn mask_file(work: &Path, path: &Path) -> Option<PathBuf> {
    let m = std::fs::metadata(path).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(work.join("retouch").join("mat-na").join(format!("{}-{:x}-{:x}-u2net.png", rawpick_core::analyze::file_key(path), m.len(), t)))
}

/// The segmenter's outline (its own 320×320 output) of the people in `img`, photo `path`: kept
/// on disk (16-bit PNG), so the model, seconds per photo, looks at each photo once. The preview,
/// the zoomed-in view and saving all reuse it (the model sees the photo at 320 px whatever size
/// it is given).
fn person_low(app: &App, work: &Path, path: &Path, img: &image::RgbImage) -> Option<Plane> {
    let file = mask_file(work, path);
    if let Some(p) = file.as_ref().and_then(|f| image::open(f).ok()).map(|i| i.to_luma16()) {
        let (w, h) = (p.width() as usize, p.height() as usize);
        return Some(Plane { w, h, d: p.as_raw().iter().map(|&v| v as f32 / 65535.0).collect() });
    }
    let low = segmenter(app)?.person(img).ok()?;
    if let Some(f) = file {
        let px: Vec<u16> = low.d.iter().map(|v| (v.clamp(0.0, 1.0) * 65535.0).round() as u16).collect();
        if let Some(g) = image::ImageBuffer::<image::Luma<u16>, _>::from_raw(low.w as u32, low.h as u32, px) {
            let mut out = vec![];
            if image::DynamicImage::ImageLuma16(g).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).is_ok() {
                let _ = write_atomic(&f, &out);
            }
        }
    }
    Some(low)
}

/// Person mask at the size of `img` (photo `path` of the session kept in `work`).
fn person_mask(app: &App, work: &Path, path: &Path, img: &image::RgbImage) -> Option<Plane> {
    let low = person_low(app, work, path, img)?;
    let (w, h) = (img.width(), img.height());
    if w.max(h) <= MASK_LONG {
        return Some(retouch::refine_mask(img, &low));
    }
    let small = metrics::resize_long(img, MASK_LONG);
    Some(retouch::refine_mask(&small, &low).resize(w as usize, h as usize))
}

fn photo_path(app: &App, id: u32, idx: usize) -> Result<(PathBuf, PathBuf), String> {
    let map = app.sessions.lock().unwrap();
    let s = map.get(&id).ok_or("Phiên đã đóng")?;
    let path = s.items.get(idx).ok_or("Sai ảnh")?.path.clone();
    let work = pipeline::work_dir(&app.data_dir, s.source.as_ref().ok_or("Phiên chưa có thư mục")?);
    Ok((path, work))
}

fn write_atomic(out: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(out.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = out.with_extension(format!("{}.tmp", rand_u32()));
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

type LookTables = (Arc<rawpick_core::lut::Lut>, Option<Arc<rawpick_core::lut::Lut>>);

fn looks_dir(app: &App) -> PathBuf {
    app.data_dir.join(LOOKS_DIR)
}

/// A look's skin table sits next to it as "<name>.skin.cube".
const SKIN_SUFFIX: &str = ".skin";

/// Names of the learned / imported looks, A→Z.
pub fn op_looks(app: &App) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(looks_dir(app))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    (p.extension().map(|x| x.eq_ignore_ascii_case("cube")).unwrap_or(false))
                        .then(|| p.file_stem().map(|s| s.to_string_lossy().to_string()))
                        .flatten()
                        .filter(|n| !n.to_lowercase().ends_with(SKIN_SUFFIX))
                })
                .collect()
        })
        .unwrap_or_default();
    for n in op_styles(app) {
        if !v.contains(&n) {
            v.push(n);
        }
    }
    v.sort_by_key(|s| s.to_lowercase());
    v
}

/// A colour match from one sample: "<name>.style.json", with "<name>.style.jpg" to show.
const STYLE_SUFFIX: &str = ".style.json";

/// Names of the colour matches learned from one sample photo, A→Z.
pub fn op_styles(app: &App) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(looks_dir(app))
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(STYLE_SUFFIX).map(|s| s.to_string())).collect())
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

fn style_of(app: &App, name: &str) -> Option<Arc<rawpick_core::develop::Style>> {
    let mut m = st().styles.lock().unwrap();
    if let Some(s) = m.get(name) {
        return Some(s.clone());
    }
    let s: rawpick_core::develop::Style = serde_json::from_slice(&std::fs::read(looks_dir(app).join(format!("{name}{STYLE_SUFFIX}"))).ok()?).ok()?;
    let s = Arc::new(s);
    m.insert(name.to_string(), s.clone());
    Some(s)
}

/// The tables of a look, read once.
fn look_lut(app: &App, name: &str) -> Option<LookTables> {
    let mut m = st().looks.lock().unwrap();
    if let Some(l) = m.get(name) {
        return Some(l.clone());
    }
    let read = |file: String| std::fs::read_to_string(looks_dir(app).join(file)).ok().and_then(|t| rawpick_core::lut::Lut::from_cube(&t).ok()).map(Arc::new);
    let l = (read(format!("{name}.cube"))?, read(format!("{name}{SKIN_SUFFIX}.cube")));
    m.insert(name.to_string(), l.clone());
    Some(l)
}

/// The look named in the settings, ready to render.
fn with_look(app: &App, mut s: Settings) -> Settings {
    s.style = if s.look.is_empty() { None } else { style_of(app, &s.look) };
    if s.style.is_some() {
        s.lut = None;
        s.lut_skin = None;
        return s;
    }
    let l = if s.look.is_empty() { None } else { look_lut(app, &s.look) };
    s.lut = l.as_ref().map(|l| l.0.clone());
    s.lut_skin = l.and_then(|l| l.1);
    s
}

/// A name safe as a file name.
fn look_name(name: &str) -> Result<String, String> {
    let n: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { ' ' } else { c }).collect();
    let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut n: String = n.chars().take(60).collect();
    // "x.skin" would read as the skin table of a look "x".
    while n.to_lowercase().ends_with(SKIN_SUFFIX) {
        n.truncate(n.len() - SKIN_SUFFIX.len());
    }
    let n = n.trim().to_string();
    if n.is_empty() || n.starts_with('.') {
        return Err("Tên màu không hợp lệ".into());
    }
    Ok(n)
}

fn save_look(app: &App, name: &str, look: &rawpick_core::lut::Look) -> Result<(), String> {
    let dir = looks_dir(app);
    write_atomic(&dir.join(format!("{name}.cube")), look.rest.to_cube(name).as_bytes())?;
    let skin = dir.join(format!("{name}{SKIN_SUFFIX}.cube"));
    match &look.skin {
        Some(k) => write_atomic(&skin, k.to_cube(&format!("{name} (da)")).as_bytes())?,
        None => {
            let _ = std::fs::remove_file(&skin);
        }
    }
    st().looks.lock().unwrap().remove(name);
    Ok(())
}

#[derive(Serialize)]
pub struct LearnReport {
    name: String,
    pairs: usize,
    /// Files that could not be used, with why.
    skipped: Vec<String>,
    looks: Vec<String>,
    /// Skin got its own table (faces were found in the pairs).
    skin: bool,
}

/// The original for an edited file: the same name, or a name the edited one starts with
/// ("IMG_1234" for "IMG_1234-Edit", "IMG_1234_1", "IMG_1234 (2)").
fn original_for<'a>(edited: &Path, originals: &'a [PathBuf]) -> Option<&'a PathBuf> {
    let stem = edited.file_stem()?.to_string_lossy().to_lowercase();
    let mut best: Option<(&PathBuf, usize)> = None;
    for o in originals {
        let os = o.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if os.is_empty() {
            continue;
        }
        let fits = stem == os || (stem.starts_with(&os) && stem[os.len()..].starts_with(|c: char| "-_ .(".contains(c)));
        // The same name in RAW and JPG: prefer the JPG/TIFF the photographer sees, then RAW.
        let rank = os.len() * 2 + usize::from(!rawpick_core::preview::is_raw(o));
        if fits && best.map(|(_, r)| rank > r).unwrap_or(true) {
            best = Some((o, rank));
        }
    }
    best.map(|(p, _)| p)
}

fn photos_in(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("Không mở được thư mục {}: {e}", dir.display()))?;
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && rawpick_core::preview::is_supported(p)).collect();
    v.sort();
    Ok(v)
}

/// Learn a colour look from the photos in `edited_dir` and their originals in `orig_dir`.
pub fn op_learn_look(app: &Arc<App>, orig_dir: &str, edited_dir: &str, name: &str) -> Result<LearnReport, String> {
    let name = look_name(name)?;
    let originals = photos_in(Path::new(orig_dir))?;
    let edited = photos_in(Path::new(edited_dir))?;
    if edited.is_empty() {
        return Err("Thư mục ảnh đã sửa không có ảnh nào".into());
    }
    let on_step = emitter(app, None);
    let mut fit = rawpick_core::lut::Fitter::default();
    let mut skipped = vec![];
    let n = edited.len();
    for (k, e) in edited.iter().enumerate() {
        on_step(k, n, "Đang học màu từ ảnh mẫu");
        let fname = e.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let Some(o) = original_for(e, &originals) else {
            skipped.push(format!("{fname}: không thấy ảnh gốc cùng tên"));
            continue;
        };
        let load = |p: &Path| preview::load(p, 1024).map(|pv| pv.rgb).map_err(|e| format!("{e:#}"));
        match (load(o), load(e)) {
            (Ok(a), Ok(b)) => {
                // Where the original shows skin: skin gets its own table.
                let skin = parser(app).and_then(|pr| retouch::skin_map(&a, &faces_of(app, &a), &pr));
                if let Err(why) = fit.add(&a, &b, skin.as_ref()) {
                    skipped.push(format!("{fname}: {why}"));
                }
            }
            (Err(why), _) | (_, Err(why)) => skipped.push(format!("{fname}: {why}")),
        }
    }
    on_step(n, n, "Đang học màu từ ảnh mẫu");
    if fit.pairs == 0 {
        return Err(format!("Không có cặp ảnh nào dùng được. {}", skipped.first().cloned().unwrap_or_default()));
    }
    let look = fit.finish();
    save_look(app, &name, &look)?;
    Ok(LearnReport { name, pairs: fit.pairs, skipped, looks: op_looks(app), skin: look.skin.is_some() })
}

/// Bring in a .cube look made elsewhere (Lightroom, Photoshop, Resolve…).
pub fn op_import_look(app: &App, path: &str) -> Result<Vec<String>, String> {
    let p = Path::new(path);
    let text = std::fs::read_to_string(p).map_err(|e| format!("Không đọc được file: {e}"))?;
    let lut = rawpick_core::lut::Lut::from_cube(&text).map_err(|e| format!("{e:#}"))?;
    let name = look_name(&p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())?;
    save_look(app, &name, &rawpick_core::lut::Look { rest: lut, skin: None })?;
    Ok(op_looks(app))
}

pub fn op_delete_look(app: &App, name: &str) -> Result<Vec<String>, String> {
    let name = look_name(name)?;
    let _ = std::fs::remove_file(looks_dir(app).join(format!("{name}.cube")));
    let _ = std::fs::remove_file(looks_dir(app).join(format!("{name}{SKIN_SUFFIX}.cube")));
    let _ = std::fs::remove_file(looks_dir(app).join(format!("{name}{STYLE_SUFFIX}")));
    let _ = std::fs::remove_file(looks_dir(app).join(format!("{name}.style.jpg")));
    st().looks.lock().unwrap().remove(&name);
    st().styles.lock().unwrap().remove(&name);
    Ok(op_looks(app))
}

#[derive(Serialize)]
pub struct Info {
    seg_ready: bool,
    seg_mb: u64,
    faces_ok: bool,
    presets: serde_json::Value,
    looks: Vec<String>,
    /// Which of `looks` are colour matches from one sample photo, with the sample to show.
    styles: Vec<StyleInfo>,
    defaults: Settings,
    quick: Settings,
}

pub fn op_info(app: &Arc<App>) -> Info {
    Info {
        seg_ready: seg_ready(app),
        seg_mb: retouch::SEG_BYTES / 1_000_000,
        faces_ok: detector(app).is_some(),
        presets: op_presets(app),
        looks: op_looks(app),
        styles: style_infos(app),
        defaults: Settings::default(),
        quick: Settings::quick(),
    }
}

pub fn op_presets(app: &App) -> serde_json::Value {
    std::fs::read(app.data_dir.join(PRESETS_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| serde_json::json!([]))
}

pub fn op_save_presets(app: &App, presets: serde_json::Value) -> Result<serde_json::Value, String> {
    let bytes = serde_json::to_vec_pretty(&presets).map_err(|e| e.to_string())?;
    write_atomic(&app.data_dir.join(PRESETS_FILE), &bytes)?;
    Ok(presets)
}

#[derive(Serialize)]
pub struct PreviewOut {
    /// Edited preview (JPEG, or PNG for a transparent background); None when a newer one was asked.
    path: Option<String>,
    before: String,
    faces: usize,
    person: bool,
    body: bool,
    /// The photo's own size in pixels (what «100%» means when zoomed in).
    full: [u32; 2],
    /// With a colour match from a sample: how close this photo came, and what to nudge.
    closeness: Option<rawpick_core::develop::Closeness>,
    /// RAW files: the light it was shot under and the one the sliders give (K, tint).
    raw: Option<RawWb>,
    /// Who each face is (in the order the panel numbers them) and what it gets.
    people: Vec<FaceState>,
}

/// `draft`: a quick, smaller preview while a slider is being dragged.
pub fn op_preview(app: &Arc<App>, id: u32, idx: usize, s: Settings, draft: bool) -> Result<PreviewOut, String> {
    let s = with_look(app, s);
    let ticket = st().ticket.fetch_add(1, Ordering::SeqCst) + 1;
    let (path, work) = photo_path(app, id, idx)?;
    let key = rawpick_core::analyze::file_key(&path);
    let dir = work.join("retouch");
    // "-r": RAW files show their developed sensor data now, not the embedded JPEG.
    let before = dir.join(format!("{key}-goc-r.jpg"));
    let mut cache = st().cache.lock().unwrap();
    if st().ticket.load(Ordering::SeqCst) != ticket {
        return Ok(PreviewOut { path: None, before: before.display().to_string(), faces: 0, person: false, body: false, full: [0, 0], closeness: None, raw: None, people: vec![] });
    }
    if cache.as_ref().map(|c| c.path != path).unwrap_or(true) {
        // Another photo: the big copy of the last one goes (never waiting for it: a zoomed
        // render may be running).
        if let Ok(mut z) = st().zoom.try_lock() {
            if z.as_ref().is_some_and(|z| z.c.path != path) {
                *z = None;
            }
        }
        let Loaded { img, full, raw } = load_retouch(&path, PREVIEW_LONG)?;
        let faces = faces_of(app, &img);
        let extras = extras_of(app, &img, &faces);
        let prints = prints_of(app, &img, &faces);
        if !before.exists() {
            write_atomic(&before, &metrics::encode_jpeg(&img, 90).map_err(|e| format!("{e:#}"))?)?;
        }
        *st().seen.lock().unwrap_or_else(|e| e.into_inner()) = Some((path.clone(), seen_of(&faces, &prints, img.width(), img.height())));
        *cache = Some(Cached { path: path.clone(), img, faces, extras, prints, person: None, bodies: None, body_of: None, clothes: false, glasses: false, filled: vec![], staged: vec![], draft: None, full, raw, bases: vec![], plate_tiles: Default::default() });
    }
    let c = cache.as_mut().unwrap();
    // Phase 5: each face with the settings of who it is, for the people marked in the album.
    let (s, people) = with_people(&work, &path, &s, &seen_of(&c.faces, &c.prints, c.img.width(), c.img.height()));
    // While a slider is dragged, a mask only the kept background needs is not waited for (it
    // takes seconds): that quick picture bends the background, the one on release keeps it.
    if c.person.is_none() && (wants_person(&s) || (!draft && retouch::keeps_background(&s))) {
        c.person = person_mask(app, &work, &path, &c.img);
        c.draft = None;
    }
    let who = body_face_for(&s, &c.faces);
    if who.is_some() && (c.bodies.is_none() || c.body_of != who) {
        c.bodies = Some(bodies_of(app, &c.img, &c.faces, who));
        c.body_of = who;
        c.draft = None;
    }
    if s.any(|x| x.fabric > 0.0) && !c.clothes {
        add_clothes(app, &c.img, &c.faces, &mut c.extras);
        c.clothes = true;
        c.draft = None;
    }
    if s.any(|x| x.glasses_glare > 0.0) && !c.glasses {
        add_glasses(app, &c.img, &c.faces, &mut c.extras);
        c.glasses = true;
        c.draft = None;
    }
    let use_person = wants_person(&s) && c.person.is_some();
    let ai = inpainter(app);
    let (skey, staged) = c.staged(&s, use_person, ai.as_deref().map(|m| m as &dyn retouch::Inpainter), draft);
    let needs_body = s.any(|x| x.needs_body());
    let (faces, has_body) = (c.faces.len(), needs_body && c.bodies.as_ref().is_some_and(|b| !b.is_empty()));
    // RAW: developed again with this edit's white balance and exposure, the AI parts carried
    // over; the colour panels then skip those two.
    let s_run = if c.raw.is_some() { without_raw_parts(&s) } else { s.clone() };
    let base = c.base(&s);
    // The background behind a reshaped person (the inpainter's tiles are kept for the photo;
    // while a slider is dragged they are not waited for, the background then bends for a moment).
    let plate = {
        let bodies = if needs_body { c.bodies.clone().unwrap_or_default() } else { vec![] };
        plate_for(c, &s, &bodies, ai.as_deref().map(|m| m as &dyn retouch::Inpainter), draft)
    };
    let r = if draft && c.img.width().max(c.img.height()) > DRAFT_LONG {
        let cw = c.img.width();
        let d = c.draft();
        let plate = plate.map(|p| p.scaled(d.img.width() as f32 / cw as f32, d.img.width(), d.img.height()));
        if d.staged.as_ref().map(|(k, _)| *k != skey).unwrap_or(true) {
            d.staged = Some((skey, metrics::resize(&staged, d.img.width(), d.img.height())));
        }
        let mut small = d.staged.as_ref().unwrap().1.clone();
        let small_base = base.as_ref().map(|b| {
            let k = RawKey::of(&s.dev);
            if d.base.as_ref().map(|(x, _)| *x != k).unwrap_or(true) {
                d.base = Some((k, Arc::new(metrics::resize(b, d.img.width(), d.img.height()))));
            }
            d.base.as_ref().unwrap().1.clone()
        });
        if let Some(b) = &small_base {
            small = rawdev::rebase(&small, &d.img, b);
        }
        let plate = match (&small_base, plate) {
            (Some(b), Some(p)) => Some(p.rebased(&d.img, b)),
            (_, p) => p,
        };
        let person = if use_person { d.person.as_ref() } else { None };
        let bodies = if needs_body { d.bodies.clone().unwrap_or_default() } else { vec![] };
        retouch::render_staged(small_base.as_deref().unwrap_or(&d.img), small, &d.faces, &d.extras, &bodies, person, plate.as_ref(), &s_run)
    } else {
        let person = if use_person { c.person.as_ref() } else { None };
        let bodies = if needs_body { c.bodies.clone().unwrap_or_default() } else { vec![] };
        let (staged, plate) = match &base {
            Some(b) => (rawdev::rebase(&staged, &c.img, b), plate.map(|p| p.rebased(&c.img, b))),
            None => ((*staged).clone(), plate),
        };
        retouch::render_staged(base.as_deref().unwrap_or(&c.img), staged, &c.faces, &c.extras, &bodies, person, plate.as_ref(), &s_run)
    };
    let (bytes, ext) = match r.to_rgba() {
        Some(rgba) => {
            let mut out = vec![];
            rgba.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
            (out, "png")
        }
        None => (metrics::encode_jpeg(&r.rgb, if draft { 85 } else { 90 }).map_err(|e| format!("{e:#}"))?, "jpg"),
    };
    // A new name each time (the page would show the cached old one), older ones cleared but
    // the last one: the page shows it until this one arrives, and its GPU preview may still be
    // reading it.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut old: Vec<(std::time::SystemTime, PathBuf)> = rd
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("xem-"))
            .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
            .collect();
        old.sort();
        old.pop();
        for (_, p) in old {
            let _ = std::fs::remove_file(p);
        }
    }
    let out = dir.join(format!("xem-{key}-{ticket}.{ext}"));
    write_atomic(&out, &bytes)?;
    // How close the match came (sharp previews only: the skin map fits the 1600 px photo).
    let closeness = match (&s.style, draft) {
        (Some(style), false) => {
            let cover = retouch::SkinCover::new(c.extras.iter().filter_map(|x| x.parse.as_deref()));
            let now = match &cover {
                Some(cv) => {
                    let f = |x: u32, y: u32| cv.at(x, y);
                    rawpick_core::develop::measure(&r.rgb, Some(&f as &dyn Fn(u32, u32) -> f32))
                }
                None => rawpick_core::develop::measure(&r.rgb, None),
            };
            Some(rawpick_core::develop::closeness(&now, style))
        }
        _ => None,
    };
    let raw = raw_wb(c.raw.as_ref(), &s);
    Ok(PreviewOut { path: Some(out.display().to_string()), before: before.display().to_string(), faces, person: use_person, body: has_body, full: [c.full.0, c.full.1], closeness, raw, people })
}

#[derive(Serialize)]
pub struct DetailOut {
    /// That part of the photo, sharp (JPEG, or PNG for a transparent background); None when a
    /// newer one was asked, or the photo has no preview yet.
    path: Option<String>,
    /// The part it shows, [x, y, w, h] as fractions of the photo.
    crop: [f32; 4],
    /// Shown at the render's own pixels: zooming further in shows nothing more.
    sharpest: bool,
}

/// The part `crop` ([x, y, w, h], fractions of the photo) of the edit at full size, at most
/// `long` pixels on its long side: the sharp view while zoomed in. `before`: of the untouched
/// photo instead. Uses what the preview of the same photo found, so it follows a preview.
pub fn op_detail(app: &Arc<App>, id: u32, idx: usize, s: Settings, crop: [f32; 4], long: u32, before: bool) -> Result<DetailOut, String> {
    let s = with_look(app, s);
    // Only the edited view waits its turn: the untouched one is a quick cut. A newer ask, or a
    // new preview (a slider moved: this edit is old), stops it so the preview gets the processor.
    let ticket = if before { 0 } else { st().zticket.fetch_add(1, Ordering::SeqCst) + 1 };
    let shown = st().ticket.load(Ordering::SeqCst);
    let newer = || !before && (st().zticket.load(Ordering::SeqCst) != ticket || st().ticket.load(Ordering::SeqCst) != shown);
    let Some(crop) = rawpick_core::crop::clean(crop) else {
        return Ok(DetailOut { path: None, crop, sharpest: false });
    };
    let none = || Ok(DetailOut { path: None, crop, sharpest: false });
    let (path, work) = photo_path(app, id, idx)?;
    let mut zoom = st().zoom.lock().unwrap();
    if newer() {
        return none();
    }
    if zoom.as_ref().map(|z| z.c.path != path).unwrap_or(true) {
        *zoom = None;
        let Loaded { img, full, raw } = load_retouch(&path, DETAIL_LONG)?;
        let c = Cached { path: path.clone(), img, faces: vec![], extras: vec![], prints: vec![], person: None, bodies: None, body_of: None, clothes: false, glasses: false, filled: vec![], staged: vec![], draft: None, full, raw, bases: vec![], plate_tiles: Default::default() };
        *zoom = Some(Zoom { c, synced: false, shown: None });
    }
    let z = zoom.as_mut().unwrap();
    // What the preview found, scaled up (taken under its lock, scaled after).
    let found = {
        let cache = st().cache.lock().unwrap();
        let Some(p) = cache.as_ref().filter(|p| p.path == path) else {
            return none();
        };
        let bodies = if z.c.bodies.is_none() || z.c.body_of != p.body_of { p.bodies.clone().map(|b| (p.body_of, b)) } else { None };
        let parts = (!z.synced || (p.clothes && !z.c.clothes) || (p.glasses && !z.c.glasses)).then(|| (p.faces.clone(), p.extras.clone(), p.clothes, p.glasses));
        (p.img.width(), bodies, parts, seen_of(&p.faces, &p.prints, p.img.width(), p.img.height()))
    };
    let (pw, bodies, parts, seen) = found;
    // The same faces as the preview's (scaled up, in its order), so the same people.
    let s = with_people(&work, &path, &s, &seen).0;
    let f = z.c.img.width() as f32 / pw.max(1) as f32;
    if let Some((faces, extras, clothes, glasses)) = parts {
        z.c.faces = faces.iter().map(|x| x.scaled(f)).collect();
        z.c.extras = extras.iter().map(|x| x.scaled(f)).collect();
        z.c.clothes = clothes;
        z.c.glasses = glasses;
        z.c.filled.clear();
        z.c.staged.clear();
        z.synced = true;
        z.shown = None;
    }
    if let Some((who, b)) = bodies {
        z.c.bodies = Some(b.iter().map(|x| x.scaled(f)).collect());
        z.c.body_of = who;
        z.shown = None;
    }
    // The person's outline is found again at this size, as saving does: the preview's, blown
    // up, would show softer hair edges than the saved photo has.
    if !before && mask_needed(&s) && z.c.person.is_none() {
        if newer() {
            return none();
        }
        z.c.person = person_mask(app, &work, &path, &z.c.img);
        z.shown = None;
    }
    let shown = if before {
        None
    } else {
        let key = serde_json::to_string(&s).unwrap_or_default() + &serde_json::to_string(&s.per_face.as_deref()).unwrap_or_default();
        match &z.shown {
            Some((k, r)) if *k == key => Some(r.clone()),
            _ => {
                z.shown = None;
                let use_person = wants_person(&s) && z.c.person.is_some();
                let ai = inpainter(app);
                if newer() {
                    return none();
                }
                let (_, staged) = z.c.staged(&s, use_person, ai.as_deref().map(|m| m as &dyn retouch::Inpainter), false);
                // Each is the size of the photo: keep only the newest.
                z.c.filled.truncate(1);
                z.c.staged.truncate(1);
                let s_run = if z.c.raw.is_some() { without_raw_parts(&s) } else { s.clone() };
                if newer() {
                    return none();
                }
                let base = z.c.base(&s);
                z.c.bases.truncate(1);
                let bodies = if s.any(|x| x.needs_body()) { z.c.bodies.clone().unwrap_or_default() } else { vec![] };
                let plate = plate_for(&mut z.c, &s, &bodies, ai.as_deref().map(|m| m as &dyn retouch::Inpainter), false);
                if newer() {
                    return none();
                }
                let (staged, plate) = match &base {
                    Some(b) => (rawdev::rebase(&staged, &z.c.img, b), plate.map(|p| p.rebased(&z.c.img, b))),
                    None => ((*staged).clone(), plate),
                };
                let person = if use_person { z.c.person.as_ref() } else { None };
                let Some(r) = retouch::render_staged_or_stop(base.as_deref().unwrap_or(&z.c.img), staged, &z.c.faces, &z.c.extras, &bodies, person, plate.as_ref(), &s_run, &newer) else {
                    return none();
                };
                let r = Arc::new(r);
                z.shown = Some((key, r.clone()));
                Some(r)
            }
        }
    };
    let (iw, ih) = z.c.img.dimensions();
    let x0 = ((crop[0] * iw as f32).floor() as u32).min(iw - 1);
    let y0 = ((crop[1] * ih as f32).floor() as u32).min(ih - 1);
    let x1 = (((crop[0] + crop[2]) * iw as f32).ceil() as u32).clamp(x0 + 1, iw);
    let y1 = (((crop[1] + crop[3]) * ih as f32).ceil() as u32).clamp(y0 + 1, ih);
    let used = [x0 as f32 / iw as f32, y0 as f32 / ih as f32, (x1 - x0) as f32 / iw as f32, (y1 - y0) as f32 / ih as f32];
    let long = long.clamp(64, DETAIL_LONG);
    let (cw, ch) = (x1 - x0, y1 - y0);
    let sharpest = cw.max(ch) <= long;
    let (ow, oh) = if sharpest {
        (cw, ch)
    } else {
        let k = long as f32 / cw.max(ch) as f32;
        (((cw as f32 * k).round() as u32).max(1), ((ch as f32 * k).round() as u32).max(1))
    };
    let cut = |img: &image::RgbImage| {
        let part = image::imageops::crop_imm(img, x0, y0, cw, ch).to_image();
        if sharpest { part } else { metrics::resize(&part, ow, oh) }
    };
    let (bytes, ext) = match shown.as_deref() {
        None => (metrics::encode_jpeg(&cut(&z.c.img), 92).map_err(|e| format!("{e:#}"))?, "jpg"),
        Some(r) => match &r.alpha {
            None => (metrics::encode_jpeg(&cut(&r.rgb), 92).map_err(|e| format!("{e:#}"))?, "jpg"),
            Some(a) => {
                let rgb = cut(&r.rgb);
                let mut a = image::imageops::crop_imm(a, x0, y0, cw, ch).to_image();
                if !sharpest {
                    a = image::imageops::resize(&a, ow, oh, image::imageops::FilterType::Triangle);
                }
                let part = retouch::Rendered { rgb, alpha: Some(a) }.to_rgba().ok_or("PNG")?;
                let mut out = vec![];
                part.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
                (out, "png")
            }
        },
    };
    if newer() {
        return none();
    }
    drop(zoom);
    // Its own name each time, the older ones of the same side cleared (the other side's may
    // still be on its way to the page).
    let dir = work.join("retouch");
    let side = if before { "goc" } else { "sua" };
    let prefix = format!("zoom-{side}-");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let out = dir.join(format!("{prefix}{}-{}.{ext}", rawpick_core::analyze::file_key(&path), rand_u32()));
    write_atomic(&out, &bytes)?;
    Ok(DetailOut { path: Some(out.display().to_string()), crop: used, sharpest })
}

/// Download the person model (176 MB, once), with progress in the busy box.
pub fn op_fetch(app: &Arc<App>) -> Result<bool, String> {
    let on_step = emitter(app, None);
    retouch::fetch_seg_model(&models_dir(app), &|got, total| {
        on_step((got / 1_000_000) as usize, (total / 1_000_000) as usize, "Đang tải mô hình tách nền (MB)")
    })
    .map_err(|e| format!("{e:#}"))?;
    // Cached previews were made without it.
    if let Some(c) = st().cache.lock().unwrap().as_mut() {
        c.person = None;
        c.draft = None;
    }
    Ok(seg_ready(app))
}

#[derive(Serialize)]
pub struct SaveReport {
    out_dir: String,
    saved: usize,
    errors: Vec<String>,
    /// RAW photos whose colour settings went into their .xmp for Lightroom.
    xmp: usize,
    /// RAW photos already edited in Lightroom: their .xmp was left as it was.
    xmp_lightroom: usize,
    /// Photos with a transparent background saved as PNG although JPG was asked for.
    png_for_alpha: usize,
}

/// «<folder> anh chinh» next to the show's folder.
fn out_dir_for(source: &Path) -> PathBuf {
    let name = source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "anh".into());
    source.parent().unwrap_or(source).join(format!("{name} anh chinh"))
}

/// How «Chỉnh ảnh» saves: the file format, size and folder, and whether the camera's EXIF goes
/// with each photo.
pub struct SaveAs {
    /// JPG, TIFF or PNG (Keep: JPG).
    pub format: rawpick_core::convert::Format,
    /// JPG quality.
    pub quality: u8,
    /// Long side in pixels; 0 keeps the photo's own size (never enlarged).
    pub long_side: u32,
    /// The folder to save into; None: «<folder> anh chinh» beside the show's folder.
    pub dest: Option<PathBuf>,
    /// The camera's EXIF (when it was taken, camera, lens, GPS, author) goes into each photo.
    pub exif: bool,
}

/// Photos saved at once: two when the computer has the cores for it. Each holds a full-size
/// photo and its AI parts (about a gigabyte at 45 MP), and the models of one photo run partly
/// on one core, so a second photo uses the others meanwhile.
fn save_workers(n: usize) -> usize {
    let cores = std::thread::available_parallelism().map(|c| c.get()).unwrap_or(1);
    if cores >= 4 { n.min(2) } else { 1 }
}

/// Size `w`×`h` brought down to a long side of `long` (0: as it is).
fn fit_long(w: u32, h: u32, long: u32) -> (u32, u32) {
    let l = w.max(h);
    if long == 0 || l <= long {
        return (w, h);
    }
    let k = long as f64 / l as f64;
    (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1))
}

/// Names of the saved photos, in the order given: a second photo of one name (another camera,
/// another folder) gets _2, a third _3, whichever is finished first.
fn save_names(paths: &[PathBuf]) -> Vec<String> {
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    paths
        .iter()
        .map(|p| {
            let stem = p.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| "anh".into());
            let k = seen.entry(stem.to_lowercase()).or_insert(0);
            *k += 1;
            if *k == 1 { stem } else { format!("{stem}_{k}") }
        })
        .collect()
}

/// What saving one photo did: its .xmp for Lightroom (None: none written, Some(false): an edit
/// made in Lightroom kept), and whether it went to PNG for its transparency.
struct SavedOne {
    xmp: Option<bool>,
    png_for_alpha: bool,
}

/// Save photos `idxs` edited with `given` as `how` says. `own`: a photo with an edit of its
/// own is saved with that edit, the others with `given`. `xmp`: a RAW photo's colour settings
/// also go into its .xmp, so Lightroom / Camera Raw opens it with the same colours (an edit
/// made in Lightroom is never overwritten). Each saved photo keeps the edit it was saved with.
pub fn op_save(app: &Arc<App>, id: u32, idxs: Vec<usize>, given: Settings, how: SaveAs, own: bool, xmp: bool) -> Result<SaveReport, String> {
    let (paths, source, src_dirs) = {
        let map = app.sessions.lock().unwrap();
        let sess = map.get(&id).ok_or("Phiên đã đóng")?;
        let paths: Vec<PathBuf> = idxs.iter().filter_map(|i| sess.items.get(*i).map(|x| x.path.clone())).collect();
        let dirs: std::collections::HashSet<PathBuf> = sess.items.iter().filter_map(|x| x.path.parent().map(|d| d.to_path_buf())).collect();
        (paths, sess.source.clone().ok_or("Phiên chưa có thư mục")?, dirs)
    };
    let work = pipeline::work_dir(&app.data_dir, Path::new(&source));
    let book = own.then(|| recipe_book(&work));
    // People marked in the album: every face is looked at, to give each the settings of who it is.
    let marked = !with_album(&work, |a| a.is_empty());
    if paths.is_empty() {
        return Err("Chưa có ảnh nào để chỉnh".into());
    }
    let out_dir = how.dest.clone().unwrap_or_else(|| out_dir_for(Path::new(&source)));
    // The originals' folders stay as they were: edits beside them would be read as new photos.
    let same = |a: &Path, b: &Path| a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y);
    if src_dirs.iter().any(|d| same(d, &out_dir)) {
        return Err("Chọn thư mục khác thư mục chứa ảnh gốc để lưu ảnh đã chỉnh".into());
    }
    std::fs::create_dir_all(&out_dir).map_err(|e| export_err(&e))?;
    // «… anh chinh» is the app's own: saving a photo again replaces its earlier edit. In a
    // folder chosen by hand, a file already there is never replaced (the new one gets _2).
    let claimed: Mutex<Option<std::collections::HashSet<PathBuf>>> = Mutex::new(how.dest.is_some().then(Default::default));
    let on_step = emitter(app, None);
    app.card_cancel.store(false, Ordering::SeqCst);
    let names = save_names(&paths);
    let n = paths.len();
    let mine_of = |p: &Path| -> Settings { book.as_ref().and_then(|b| b.get(p)).and_then(|r| serde_json::from_value(r.settings.clone()).ok()).unwrap_or_else(|| given.clone()) };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Result<SavedOne, String>)>> = Mutex::new(Vec::with_capacity(n));
    on_step(0, n, "Đang chỉnh và lưu ảnh");
    std::thread::scope(|sc| {
        for _ in 0..save_workers(n) {
            sc.spawn(|| loop {
                if app.card_cancel.load(Ordering::SeqCst) {
                    break;
                }
                let k = next.fetch_add(1, Ordering::SeqCst);
                if k >= n {
                    break;
                }
                let p = &paths[k];
                let r = save_one(app, &work, p, &mine_of(p), marked, &out_dir.join(&names[k]), &how, xmp, &claimed);
                results.lock().unwrap().push((k, r));
                on_step(done.fetch_add(1, Ordering::SeqCst) + 1, n, "Đang chỉnh và lưu ảnh");
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(k, _)| *k);
    let mut rep = SaveReport { out_dir: out_dir.display().to_string(), saved: 0, errors: vec![], xmp: 0, xmp_lightroom: 0, png_for_alpha: 0 };
    let mut kept = vec![];
    for (k, r) in results {
        let p = &paths[k];
        match r {
            Ok(one) => {
                rep.saved += 1;
                match one.xmp {
                    Some(true) => rep.xmp += 1,
                    Some(false) => rep.xmp_lightroom += 1,
                    None => {}
                }
                rep.png_for_alpha += one.png_for_alpha as usize;
                kept.push((p.clone(), mine_of(p)));
            }
            Err(e) => rep.errors.push(format!("{}: {e}", p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default())),
        }
    }
    if let Err(e) = keep_edits(&work, kept) {
        rep.errors.push(format!("Không ghi nhớ được chỉnh riêng của từng ảnh: {e}"));
    }
    Ok(rep)
}

/// Edit photo `p` with `mine` and save it as `dst` (no extension yet) the way `how` says.
/// `claimed`: in a folder chosen by hand, the files this batch has taken (a file already there
/// is never replaced); None in the app's own folder.
#[allow(clippy::too_many_arguments)]
fn save_one(app: &App, work: &Path, p: &Path, mine: &Settings, marked: bool, dst: &Path, how: &SaveAs, xmp: bool, claimed: &Mutex<Option<std::collections::HashSet<PathBuf>>>) -> Result<SavedOne, String> {
    use rawpick_core::convert::{self, Format};
    use rawpick_core::meta::Pixels;
    let s = with_look(app, mine.clone());
    let Loaded { img, raw, .. } = load_retouch(p, u32::MAX)?;
    // RAW: developed with this edit's white balance and exposure (the AI parts are
    // made on the photo as shot, then carried over, as in the preview).
    let base = raw.as_deref().and_then(|r| developed(r, &s));
    let is_raw = raw.is_some();
    // Its white balance in Kelvin, for Lightroom (a RAW photo only).
    let wb = raw.as_deref().and_then(|r| r.color.kelvin(s.dev.temp, s.dev.tint));
    drop(raw);
    let faces = if s.needs_faces() || s.style.is_some() || marked { faces_of(app, &img) } else { vec![] };
    let s = if marked && !faces.is_empty() {
        let seen = seen_of(&faces, &prints_of(app, &img, &faces), img.width(), img.height());
        with_people(work, p, &s, &seen).0
    } else {
        s.clone()
    };
    let s_run = if is_raw { without_raw_parts(&s) } else { s.clone() };
    let mut extras = extras_of(app, &img, &faces);
    if s.any(|x| x.fabric > 0.0) {
        add_clothes(app, &img, &faces, &mut extras);
    }
    if s.any(|x| x.glasses_glare > 0.0) {
        add_glasses(app, &img, &faces, &mut extras);
    }
    let mask = if mask_needed(&s) { person_mask(app, work, p, &img) } else { None };
    let person = if wants_person(&s) { mask.as_ref() } else { None };
    let bodies = bodies_of(app, &img, &faces, body_face_for(&s, &faces));
    let ai = inpainter(app);
    let staged = match ai.as_deref() {
        Some(ai) => {
            let filled = retouch::ai_fill_pass(&img, &faces, &extras, person, &s, ai);
            retouch::ai_skin_pass(&filled, &faces, &extras, &s, ai)
        }
        None => img.clone(),
    };
    // The background behind a reshaped person, made on the photo as shot.
    let plate = match (&mask, ai.as_deref()) {
        (Some(pm), Some(ai)) if retouch::keeps_background(&s) => {
            let moves = retouch::reshape_of(img.width(), img.height(), &faces, &extras, &bodies, &s);
            retouch::plate(&img, pm, &moves, ai, &mut retouch::PlateTiles::default(), false)
        }
        _ => None,
    };
    let r = match &base {
        None => retouch::render_staged(&img, staged, &faces, &extras, &bodies, person, plate.as_ref(), &s_run),
        Some(b) => {
            let staged = rawdev::rebase(&staged, &img, b);
            let plate = plate.map(|p| p.rebased(&img, b));
            retouch::render_staged(b, staged, &faces, &extras, &bodies, person, plate.as_ref(), &s_run)
        }
    };
    drop((mask, img, base));
    let (w0, h0) = r.rgb.dimensions();
    let (w, h) = fit_long(w0, h0, how.long_side);
    let rgba = r.to_rgba();
    let mut fmt = if how.format == Format::Keep { Format::Jpeg } else { how.format };
    // A transparent background needs a format that keeps it.
    let png_for_alpha = rgba.is_some() && fmt == Format::Jpeg;
    if png_for_alpha {
        fmt = Format::Png;
    }
    let tags = if how.exif { rawpick_core::meta::exported(p, w, h) } else { None };
    let small = |raw: &[u8], ch: u8| metrics::resize_fine(raw, w0, h0, w, h, ch).ok_or_else(|| "không thu nhỏ được ảnh".to_string());
    let bytes = match rgba {
        Some(a) if (w, h) == (w0, h0) => convert::encode_px(Pixels::Rgba(&a), fmt, how.quality, tags.as_ref()),
        Some(a) => {
            let a = image::RgbaImage::from_raw(w, h, small(a.as_raw(), 4)?).ok_or("ảnh lỗi")?;
            convert::encode_px(Pixels::Rgba(&a), fmt, how.quality, tags.as_ref())
        }
        None if (w, h) == (w0, h0) => convert::encode_px(Pixels::Rgb(&r.rgb), fmt, how.quality, tags.as_ref()),
        None => {
            let c = image::RgbImage::from_raw(w, h, small(r.rgb.as_raw(), 3)?).ok_or("ảnh lỗi")?;
            convert::encode_px(Pixels::Rgb(&c), fmt, how.quality, tags.as_ref())
        }
    }
    .map_err(|e| format!("{e:#}"))?;
    drop(r);
    let named = |k: usize| {
        let mut f = dst.as_os_str().to_owned();
        if k > 1 {
            f.push(format!("_{k}"));
        }
        f.push(".");
        f.push(fmt.ext());
        PathBuf::from(f)
    };
    let file = match claimed.lock().unwrap().as_mut() {
        // The app's folder: the same photo saved again replaces its earlier edit.
        None => named(1),
        Some(taken) => {
            let mut k = 1;
            while named(k).exists() || taken.contains(&named(k)) {
                k += 1;
            }
            taken.insert(named(k));
            named(k)
        }
    };
    write_atomic(&file, &bytes)?;
    // Lightroom reads a DNG's settings from inside the file, never from a .xmp beside it.
    let dng = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dng"));
    let mut xmp_done = None;
    if xmp && wb.is_some() && !dng {
        match rawpick_core::xmp::write_develop(p, &rawpick_core::develop::to_crs(&s.dev, wb)) {
            Ok(v) => xmp_done = Some(v),
            Err(e) => return Err(format!("đã lưu ảnh nhưng không ghi được .xmp: {e:#}")),
        }
    }
    Ok(SavedOne { xmp: xmp_done, png_for_alpha })
}

// ------------------------------------------------------------------ each photo's own edit

/// One change to the book at a time (the page and a batch save may both write it).
static BOOK: Mutex<()> = Mutex::new(());

fn recipe_book(work: &Path) -> rawpick_core::recipe::RecipeBook {
    rawpick_core::recipe::RecipeBook::load(&work.join("retouch"))
}

/// Only what differs from the defaults (`{}` for an untouched photo): the book stays small
/// even when a whole show has edits of its own.
fn slim(v: &serde_json::Value, d: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::Value;
    match (v, d) {
        (Value::Object(a), Value::Object(b)) => {
            let mut out = serde_json::Map::new();
            for (k, x) in a {
                match b.get(k) {
                    Some(y) => {
                        if let Some(z) = slim(x, y) {
                            out.insert(k.clone(), z);
                        }
                    }
                    None => {
                        out.insert(k.clone(), x.clone());
                    }
                }
            }
            (!out.is_empty()).then_some(Value::Object(out))
        }
        _ => (v != d).then(|| v.clone()),
    }
}

fn recipe_value(s: &Settings) -> serde_json::Value {
    let d = serde_json::to_value(Settings::default()).unwrap_or_default();
    serde_json::to_value(s).ok().and_then(|v| slim(&v, &d)).unwrap_or_else(|| serde_json::json!({}))
}

/// These photos now have these edits of their own.
fn keep_edits(work: &Path, edits: Vec<(PathBuf, Settings)>) -> Result<(), String> {
    if edits.is_empty() {
        return Ok(());
    }
    let _g = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    let mut b = recipe_book(work);
    let mut changed = false;
    for (p, s) in edits {
        changed |= b.set(&p, Some(recipe_value(&s)));
    }
    if changed {
        b.save().map_err(|e| format!("{e:#}"))?;
    }
    Ok(())
}

/// The photo's own edit (every setting, defaults filled in), if it has one.
pub fn op_recipe_get(app: &App, id: u32, idx: usize) -> Result<Option<Settings>, String> {
    let (path, work) = photo_path(app, id, idx)?;
    let b = recipe_book(&work);
    Ok(b.get(&path).and_then(|r| serde_json::from_value(r.settings.clone()).ok()))
}

/// Give the photo this edit of its own (made on it in «Chỉnh ảnh»).
pub fn op_recipe_set(app: &App, id: u32, idx: usize, s: Settings) -> Result<bool, String> {
    let (path, work) = photo_path(app, id, idx)?;
    keep_edits(&work, vec![(path, s)])?;
    Ok(true)
}

/// The photos of the session that have an edit of their own.
pub fn op_recipes(app: &App, id: u32) -> Result<Vec<usize>, String> {
    let (items, source) = {
        let map = app.sessions.lock().unwrap();
        let s = map.get(&id).ok_or("Phiên đã đóng")?;
        let items: Vec<PathBuf> = s.items.iter().map(|x| x.path.clone()).collect();
        (items, s.source.clone().ok_or("Phiên chưa có thư mục")?)
    };
    let work = pipeline::work_dir(&app.data_dir, Path::new(&source));
    let b = recipe_book(&work);
    let mut mine: std::collections::HashSet<PathBuf> = b.photos().into_iter().collect();
    // A face changed or left alone in a photo is an edit of that photo too.
    mine.extend(with_album(&work, |a| a.photos_with_own_faces().into_iter().map(PathBuf::from).collect::<Vec<_>>()));
    if mine.is_empty() {
        return Ok(vec![]);
    }
    Ok(items.iter().enumerate().filter(|(_, p)| mine.contains(*p)).map(|(i, _)| i).collect())
}

// ------------------------------------------------------------------ people (Phase 5)

/// A change to the people marked in the album, from the panel. Faces are numbered as the
/// preview of photo `idx` found them (`PreviewOut::people`).
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum PeopleOp {
    /// Face `face` of photo `idx` is someone new, in `group`.
    New {
        idx: usize,
        face: usize,
        #[serde(default)]
        name: String,
        group: Group,
    },
    /// Face `face` of photo `idx` is `person`.
    Is { idx: usize, face: usize, person: u32 },
    /// Face `face` of photo `idx` is none of the people marked (the app mistook it).
    Nobody { idx: usize, face: usize },
    /// Leave face `face` of photo `idx` alone (`skip`), or retouch it again.
    Skip { idx: usize, face: usize, skip: bool },
    /// Face `face` of photo `idx`: who it is goes back to what the app finds by itself.
    Auto { idx: usize, face: usize },
    /// Rename a person or move them to another group.
    Person {
        person: u32,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        group: Option<Group>,
    },
    Forget { person: u32 },
    /// One slider at a tier; `null` takes that tier's change away. `keep`: write the album now
    /// (when the slider is let go; while it is dragged only the album in memory changes).
    Tune {
        tier: PageTier,
        key: String,
        value: serde_json::Value,
        #[serde(default)]
        keep: bool,
    },
    /// Every change at a tier taken away (a group back to its starting sliders).
    Reset { tier: PageTier },
}

/// Where a slider is changed, as the panel names it.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PageTier {
    Group { group: Group },
    Person { person: u32 },
    Face { idx: usize, face: usize },
}

#[derive(Serialize)]
pub struct GroupView {
    group: Group,
    label: &'static str,
    /// Its face sliders as they are now (None: «Theo ảnh», the photo's own).
    values: Option<serde_json::Map<String, serde_json::Value>>,
    /// Changed from its starting sliders.
    changed: bool,
}

#[derive(Serialize)]
pub struct PersonView {
    id: u32,
    name: String,
    group: Group,
    /// How many faces the app learned them from (0: it cannot find them in other photos).
    prints: usize,
    overrides: serde_json::Map<String, serde_json::Value>,
}

/// The album as the panel shows it.
#[derive(Serialize)]
pub struct AlbumView {
    rev: u64,
    groups: Vec<GroupView>,
    people: Vec<PersonView>,
    /// The sliders that belong to a face (the rest belong to the photo).
    face_keys: Vec<&'static str>,
}

fn album_view(a: &Album) -> AlbumView {
    AlbumView {
        rev: a.rev,
        groups: Group::ALL.iter().map(|g| GroupView { group: *g, label: g.label(), values: a.profile(*g), changed: a.profiles.contains_key(g) }).collect(),
        people: a.people.iter().map(|p| PersonView { id: p.id, name: p.name.clone(), group: p.group, prints: p.prints.len(), overrides: p.overrides.clone() }).collect(),
        face_keys: people::FACE_KEYS.to_vec(),
    }
}

fn session_work(app: &App, id: u32) -> Result<PathBuf, String> {
    let map = app.sessions.lock().unwrap();
    let s = map.get(&id).ok_or("Phiên đã đóng")?;
    Ok(pipeline::work_dir(&app.data_dir, s.source.as_ref().ok_or("Phiên chưa có thư mục")?))
}

/// The people marked in the session's album.
pub fn op_people_view(app: &App, id: u32) -> Result<AlbumView, String> {
    let work = session_work(app, id)?;
    Ok(with_album(&work, |a| album_view(a)))
}

/// Face `face` of photo `idx` as its preview found it: the photo, where the face is, who.
fn seen_face(app: &App, id: u32, idx: usize, face: usize) -> Result<(PathBuf, Seen), String> {
    let (path, _) = photo_path(app, id, idx)?;
    let seen = st().seen.lock().unwrap_or_else(|e| e.into_inner());
    let (p, v) = seen.as_ref().filter(|(p, _)| *p == path).ok_or("Ảnh này chưa xem trước xong, thử lại sau giây lát")?;
    Ok((p.clone(), v.get(face).cloned().ok_or("Không còn khuôn mặt này trong ảnh")?))
}

/// Change the people marked in the album (see [`PeopleOp`]).
pub fn op_people(app: &App, id: u32, op: serde_json::Value) -> Result<AlbumView, String> {
    let op: PeopleOp = serde_json::from_value(op).map_err(|e| format!("Sai thao tác: {e}"))?;
    let work = session_work(app, id)?;
    let tier = |t: PageTier| -> Result<Tier, String> {
        Ok(match t {
            PageTier::Group { group } => Tier::Group { group },
            PageTier::Person { person } => Tier::Person { person },
            PageTier::Face { idx, face } => {
                let (p, f) = seen_face(app, id, idx, face)?;
                Tier::Face { photo: p.display().to_string(), rect: f.rect }
            }
        })
    };
    let at = |idx: usize, face: usize| -> Result<(String, Seen), String> {
        let (p, f) = seen_face(app, id, idx, face)?;
        Ok((p.display().to_string(), f))
    };
    let mut keep = true;
    let r: Result<(), String> = match op {
        PeopleOp::New { idx, face, name, group } => {
            let (photo, f) = at(idx, face)?;
            with_album(&work, |a| {
                let pid = a.add_person(&name, group, f.print.clone());
                a.edit_fix(&photo, f.rect, |x| {
                    x.person = Some(pid);
                    x.nobody = false;
                });
            });
            Ok(())
        }
        PeopleOp::Is { idx, face, person } => {
            let (photo, f) = at(idx, face)?;
            with_album(&work, |a| {
                if let Some(pr) = f.print.clone() {
                    a.teach(person, pr).map_err(|e| format!("{e:#}"))?;
                } else if a.person(person).is_none() {
                    return Err("Không còn người này trong album".to_string());
                }
                a.edit_fix(&photo, f.rect, |x| {
                    x.person = Some(person);
                    x.nobody = false;
                });
                Ok(())
            })
        }
        PeopleOp::Nobody { idx, face } => {
            let (photo, f) = at(idx, face)?;
            with_album(&work, |a| {
                a.edit_fix(&photo, f.rect, |x| {
                    x.person = None;
                    x.nobody = true;
                })
            });
            Ok(())
        }
        PeopleOp::Skip { idx, face, skip } => {
            let (photo, f) = at(idx, face)?;
            with_album(&work, |a| a.edit_fix(&photo, f.rect, |x| x.skip = skip));
            Ok(())
        }
        PeopleOp::Auto { idx, face } => {
            let (photo, f) = at(idx, face)?;
            with_album(&work, |a| {
                a.edit_fix(&photo, f.rect, |x| {
                    x.person = None;
                    x.nobody = false;
                })
            });
            Ok(())
        }
        PeopleOp::Person { person, name, group } => with_album(&work, |a| a.set_person(person, name.as_deref(), group).map_err(|e| format!("{e:#}"))),
        PeopleOp::Forget { person } => {
            with_album(&work, |a| a.forget(person));
            Ok(())
        }
        PeopleOp::Tune { tier: t, key, value, keep: k } => {
            keep = k;
            let t = tier(t)?;
            with_album(&work, |a| a.tune(&t, &key, &value).map_err(|e| format!("{e:#}")))
        }
        PeopleOp::Reset { tier: t } => {
            let t = tier(t)?;
            with_album(&work, |a| a.reset(&t).map_err(|e| format!("{e:#}")))
        }
    };
    r?;
    with_album(&work, |a| {
        if keep {
            a.save(&album_dir(&work)).map_err(|e| format!("Không ghi được danh sách người: {e:#}"))?;
        }
        Ok(album_view(a))
    })
}

fn export_err(e: &std::io::Error) -> String {
    rawpick_core::export::explain_io(e)
}

// ------------------------------------------------------------------ Camera Raw panels, colour match

#[derive(Serialize)]
pub struct StyleInfo {
    name: String,
    /// The sample photo, small (for the chip's tooltip / preview).
    thumb: Option<String>,
    /// The sample had faces: skin is matched on its own.
    skin: bool,
}

fn style_infos(app: &App) -> Vec<StyleInfo> {
    op_styles(app)
        .into_iter()
        .map(|n| {
            let t = looks_dir(app).join(format!("{n}.style.jpg"));
            let skin = style_of(app, &n).map(|s| s.skin.is_some()).unwrap_or(false);
            StyleInfo { thumb: t.exists().then(|| t.display().to_string()), name: n, skin }
        })
        .collect()
}

#[derive(Serialize)]
pub struct StyleReport {
    name: String,
    looks: Vec<String>,
    styles: Vec<StyleInfo>,
    skin: bool,
}

/// Learn a colour match from ONE sample photo (any photo: someone else's, a screenshot, a RAW).
pub fn op_learn_style(app: &Arc<App>, path: &str, name: &str) -> Result<StyleReport, String> {
    let name = look_name(name)?;
    let p = Path::new(path);
    let img = load_retouch(p, PREVIEW_LONG).map_err(|e| format!("Không mở được ảnh mẫu: {e}"))?.img;
    let faces = faces_of(app, &img);
    let skin = parser(app).and_then(|pa| retouch::skin_map(&img, &faces, &pa));
    let f = skin.as_ref().map(|m| move |x: u32, y: u32| m.get_pixel(x.min(m.width() - 1), y.min(m.height() - 1))[0] as f32 / 255.0);
    let style = match &f {
        Some(f) => rawpick_core::develop::measure(&img, Some(f as &dyn Fn(u32, u32) -> f32)),
        None => rawpick_core::develop::measure(&img, None),
    };
    let dir = looks_dir(app);
    write_atomic(&dir.join(format!("{name}{STYLE_SUFFIX}")), &serde_json::to_vec_pretty(&style).map_err(|e| e.to_string())?)?;
    let thumb = metrics::resize_long(&img, 360);
    write_atomic(&dir.join(format!("{name}.style.jpg")), &metrics::encode_jpeg(&thumb, 88).map_err(|e| format!("{e:#}"))?)?;
    // A .cube of the same name would hide behind the match: remove it.
    let _ = std::fs::remove_file(dir.join(format!("{name}.cube")));
    let _ = std::fs::remove_file(dir.join(format!("{name}{SKIN_SUFFIX}.cube")));
    st().looks.lock().unwrap().remove(&name);
    st().styles.lock().unwrap().remove(&name);
    Ok(StyleReport { skin: style.skin.is_some(), name, looks: op_looks(app), styles: style_infos(app) })
}

/// The photo the preview shows (1600 px), loaded if needed.
fn preview_img(app: &App, id: u32, idx: usize) -> Result<image::RgbImage, String> {
    let (path, _) = photo_path(app, id, idx)?;
    if let Some(c) = st().cache.lock().unwrap().as_ref() {
        if c.path == path {
            return Ok(c.img.clone());
        }
    }
    Ok(load_retouch(&path, PREVIEW_LONG)?.img)
}

/// «Tự động» like Lightroom's Auto, for this photo.
pub fn op_auto(app: &Arc<App>, id: u32, idx: usize) -> Result<rawpick_core::develop::Develop, String> {
    Ok(rawpick_core::develop::auto(&preview_img(app, id, idx)?))
}

/// The colour match in the settings, worked out for this photo, as sliders (at its strength).
pub fn op_style_sliders(app: &Arc<App>, id: u32, idx: usize, s: Settings) -> Result<rawpick_core::develop::Develop, String> {
    let s = with_look(app, s);
    let Some(style) = s.style.clone() else { return Err("Màu đang dùng không phải màu bắt chước từ ảnh mẫu".into()) };
    let img = preview_img(app, id, idx)?;
    Ok(rawpick_core::develop::fit(&img, &style, None).scaled(s.look_amount / 100.0))
}

/// Save the colour settings as a Lightroom / Camera Raw preset (.xmp) or a 3D LUT (.cube) at
/// `path`. A colour match is worked out for this photo and included.
pub fn op_export_preset(app: &Arc<App>, id: u32, idx: usize, s: Settings, path: &str, name: &str) -> Result<String, String> {
    let s = with_look(app, s);
    let mut d = s.dev.clone();
    if let Some(style) = s.style.clone() {
        let img = preview_img(app, id, idx)?;
        d = rawpick_core::develop::fit(&img, &style, None).scaled(s.look_amount / 100.0).plus(&d);
    }
    let p = Path::new(path);
    let cube = p.extension().map(|e| e.eq_ignore_ascii_case("cube")).unwrap_or(false);
    let text = if cube {
        let mut lut = rawpick_core::develop::to_lut(&d, 33);
        // A learned table goes first, like in the app.
        if let Some(l) = &s.lut {
            let a = s.look_amount / 100.0;
            for v in lut.d.iter_mut() {
                let o = l.at(*v);
                *v = [v[0] + (o[0] - v[0]) * a, v[1] + (o[1] - v[1]) * a, v[2] + (o[2] - v[2]) * a];
            }
        }
        lut.to_cube(name)
    } else {
        rawpick_core::develop::to_xmp(&d, name)
    };
    std::fs::write(p, text).map_err(|e| format!("Không ghi được {}: {e}", p.display()))?;
    Ok(p.display().to_string())
}

/// Use a photo of the show as the sample («Lấy ảnh đang xem làm ảnh mẫu»).
pub fn op_learn_style_from(app: &Arc<App>, id: u32, idx: usize, name: &str) -> Result<StyleReport, String> {
    let (path, _) = photo_path(app, id, idx)?;
    op_learn_style(app, &path.display().to_string(), name)
}

// ------------------------------------------------------------------ RAW sensor data, read ahead

/// A photo read for retouching: upright, as shot, its full size, and for RAW files the sensor
/// data it was developed from (to develop again with another white balance or exposure).
struct Loaded {
    img: image::RgbImage,
    full: (u32, u32),
    raw: Option<Arc<Linear>>,
}

/// Photos read ahead (the next ones in the strip), so going to the next photo is instant even
/// for RAW files, whose real development takes about a second. Key: path and long side.
fn ahead() -> &'static Mutex<Vec<((PathBuf, u32), Loaded)>> {
    static A: OnceLock<Mutex<Vec<((PathBuf, u32), Loaded)>>> = OnceLock::new();
    A.get_or_init(|| Mutex::new(vec![]))
}

/// A photo for retouching, upright, at most `long` px, and its full size. RAW files are
/// developed from their sensor data (all highlights and colours the camera recorded); when the
/// RAW decoder does not know a camera, its embedded JPEG is used as before.
fn load_retouch(path: &Path, long: u32) -> Result<Loaded, String> {
    // Taken out under one lock, in its own block: a guard made in an `if let` condition lives
    // through the whole body, so locking `ahead` again in there never returned (and the
    // preview, which calls this holding the cache, froze every later preview with it).
    let read = {
        let mut a = ahead().lock().unwrap();
        a.iter().position(|(k, _)| k.0 == path && k.1 == long).map(|i| a.remove(i).1)
    };
    match read {
        Some(v) => Ok(v),
        None => read_retouch(path, long),
    }
}

fn read_retouch(path: &Path, long: u32) -> Result<Loaded, String> {
    if preview::is_raw(path) {
        match rawdev::decode_linear(path, long) {
            Ok(lin) => {
                let img = rawdev::render(&lin, &rawdev::RawLook { gains: lin.color.as_shot, exposure: 0.0 });
                return Ok(Loaded { img, full: (lin.full_w, lin.full_h), raw: Some(Arc::new(lin)) });
            }
            Err(e) => eprintln!("RAW {}: {e:#}, dùng ảnh JPEG nhúng", path.display()),
        }
    }
    let pv = preview::load(path, long).map_err(|e| format!("{e:#}"))?;
    let full = (pv.native_w, pv.native_h);
    let img = if pv.rgb.width().max(pv.rgb.height()) > long { metrics::resize_long(&pv.rgb, long) } else { pv.rgb };
    Ok(Loaded { img, full, raw: None })
}

/// Read the photos `idxs` ahead in the background (at preview size), keeping at most three.
pub fn op_prefetch(app: &Arc<App>, id: u32, idxs: Vec<usize>) -> Result<bool, String> {
    let paths: Vec<PathBuf> = idxs.iter().take(2).filter_map(|i| photo_path(app, id, *i).ok().map(|p| p.0)).collect();
    std::thread::spawn(move || {
        for p in paths {
            let have = ahead().lock().unwrap().iter().any(|(k, _)| k.0 == p && k.1 == PREVIEW_LONG);
            let shown = st().cache.lock().map(|c| c.as_ref().is_some_and(|c| c.path == p)).unwrap_or(false);
            if have || shown {
                continue;
            }
            if let Ok(v) = read_retouch(&p, PREVIEW_LONG) {
                let mut a = ahead().lock().unwrap();
                a.push(((p, PREVIEW_LONG), v));
                while a.len() > 3 {
                    a.remove(0);
                }
            }
        }
    });
    Ok(true)
}

// ------------------------------------------------------------------ GPU preview (Phase 4)

/// What the page's GPU preview develops while a colour slider moves (gpu.js): the photo the
/// preview shows, at the preview's size (see [`rawdev::gpu_source`]).
pub fn op_gpu_source(app: &Arc<App>, id: u32, idx: usize) -> Result<Vec<u8>, String> {
    let (path, _) = photo_path(app, id, idx)?;
    let (img, raw) = {
        let cache = st().cache.lock().unwrap();
        match cache.as_ref().filter(|c| c.path == path) {
            Some(c) => (Some(c.img.clone()), c.raw.clone()),
            None => (None, None),
        }
    };
    let (img, raw) = match img {
        Some(i) => (i, raw),
        None => {
            let l = load_retouch(&path, PREVIEW_LONG)?;
            (l.img, l.raw)
        }
    };
    Ok(rawdev::gpu_source(raw.as_deref(), &img))
}

/// A preview file the page shows (the GPU preview starts from it): only files of the app's
/// own folder.
pub fn op_file_bytes(app: &App, path: &str) -> Result<Vec<u8>, String> {
    let base = app.data_dir.canonicalize().unwrap_or_else(|_| app.data_dir.clone());
    let c = Path::new(path).canonicalize().ok().filter(|c| c.starts_with(&base) && c.is_file()).ok_or("Không có ảnh này")?;
    if !c.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("png")) {
        return Err("Không được phép".into());
    }
    std::fs::read(&c).map_err(|e| e.to_string())
}

#[cfg(test)]
mod recipe_tests {
    use super::*;

    #[test]
    fn a_photo_keeps_only_what_was_changed() {
        let mut s = Settings::default();
        s.smooth = 40.0;
        s.dev.exposure = -0.5;
        s.dev.hue[2] = 10.0;
        let v = recipe_value(&s);
        let o = v.as_object().unwrap();
        assert_eq!(o.len(), 2, "{v}");
        assert_eq!(o["dev"].as_object().unwrap().len(), 2, "{v}");
        // Read back: the rest from the defaults.
        let back: Settings = serde_json::from_value(v).unwrap();
        assert_eq!(back, s);
        // Untouched: an empty edit of its own (not «no edit», which would follow the screen).
        assert_eq!(recipe_value(&Settings::default()), serde_json::json!({}));
    }

    #[test]
    fn edits_are_kept_by_photo() {
        let dir = std::env::temp_dir().join(format!("svm-recipe-{}", rand_u32()));
        std::fs::create_dir_all(&dir).unwrap();
        let photo = dir.join("DSC_0001.NEF");
        std::fs::write(&photo, b"raw").unwrap();
        let work = dir.join("work");
        let mut s = Settings::default();
        s.dev.temp = 12.0;
        keep_edits(&work, vec![(photo.clone(), s.clone())]).unwrap();
        let b = recipe_book(&work);
        let got: Settings = serde_json::from_value(b.get(&photo).unwrap().settings.clone()).unwrap();
        assert_eq!(got, s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

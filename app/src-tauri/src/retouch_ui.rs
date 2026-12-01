//! «Chỉnh ảnh»: the retouching tab. Previews are made on a ~1600 px copy (faces and the person
//! mask cached per photo, so moving a slider only re-renders); saving works on the full picture.

use super::*;
use rawpick_core::faces::{FaceDetector, RawFace};
use rawpick_core::retouch::{self, Plane, Segmenter, Settings};
use std::sync::OnceLock;

const PREVIEW_LONG: u32 = 1600;
const PRESETS_FILE: &str = "retouch-presets.json";
/// The person mask is refined at most this big, then scaled up (memory on 24 MP+ photos).
const MASK_LONG: u32 = 3000;

#[derive(Default)]
struct State {
    cache: Mutex<Option<Cached>>,
    det: Mutex<Option<Arc<FaceDetector>>>,
    seg: Mutex<Option<Arc<Segmenter>>>,
    pose: Mutex<Option<Arc<rawpick_core::pose::PoseModel>>>,
    mesh: Mutex<Option<Arc<rawpick_core::mesh::MeshModel>>>,
    parser: Mutex<Option<Arc<retouch::FaceParser>>>,
    inpaint: Mutex<Option<Arc<retouch::MiGan>>>,
    /// Newest preview asked for: older ones still running give up.
    ticket: AtomicU32,
}

struct Cached {
    path: PathBuf,
    img: image::RgbImage,
    faces: Vec<RawFace>,
    extras: Vec<retouch::FaceExtra>,
    person: Option<Plane>,
    bodies: Option<Vec<rawpick_core::pose::Skeleton>>,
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

/// The AI that fills blemishes and moles (next to the face model too).
fn inpainter(app: &App) -> Option<Arc<retouch::MiGan>> {
    let mut d = st().inpaint.lock().unwrap();
    if d.is_none() {
        let p = face_model_path(app)?.parent()?.join(retouch::INPAINT_MODEL);
        *d = retouch::MiGan::load(&p).ok().map(Arc::new);
    }
    d.clone()
}

/// Exact outlines (eyes, brows, lips, face) and the skin map around each face.
fn extras_of(app: &App, img: &image::RgbImage, faces: &[RawFace]) -> Vec<retouch::FaceExtra> {
    let (m, p) = (mesh_model(app), parser(app));
    // The skin map takes ~0.3 s a face: only the biggest few (crowds keep the colour test).
    let mut by_size: Vec<usize> = (0..faces.len()).collect();
    by_size.sort_by(|a, b| faces[*b].w.partial_cmp(&faces[*a].w).unwrap_or(std::cmp::Ordering::Equal));
    let big: Vec<usize> = by_size.into_iter().take(6).collect();
    faces
        .iter()
        .enumerate()
        .map(|(i, f)| retouch::FaceExtra {
            mesh: m.as_ref().and_then(|m| m.points(img, [f.x, f.y, f.w, f.h])).unwrap_or_default(),
            parse: if big.contains(&i) { p.as_ref().and_then(|p| p.parse(img, f)).map(Arc::new) } else { None },
        })
        .collect()
}

/// Body landmarks of the largest people (the main subjects).
fn bodies_of(app: &App, img: &image::RgbImage, faces: &[RawFace]) -> Vec<rawpick_core::pose::Skeleton> {
    let Some(pm) = pose_model(app) else { return vec![] };
    let mut big: Vec<&RawFace> = faces.iter().collect();
    big.sort_by(|a, b| b.w.partial_cmp(&a.w).unwrap_or(std::cmp::Ordering::Equal));
    big.into_iter().take(1).filter_map(|f| pm.skeleton(img, [f.x, f.y, f.w, f.h])).filter(|s| s.conf > 0.5).collect()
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

/// Whether the person mask is used: a new background, or lighter skin over the whole body.
fn wants_person(s: &Settings) -> bool {
    s.needs_mask() || s.needs_hair() || s.skin_light > 0.0 || s.even_tone > 0.0 || s.body_even > 0.0 || s.blemish_body > 0.0
}

/// Person mask at the size of `img`.
fn person_mask(app: &App, img: &image::RgbImage) -> Option<Plane> {
    let seg = segmenter(app)?;
    let low = seg.person(img).ok()?;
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

#[derive(Serialize)]
pub struct Info {
    seg_ready: bool,
    seg_mb: u64,
    faces_ok: bool,
    presets: serde_json::Value,
    defaults: Settings,
    quick: Settings,
}

pub fn op_info(app: &Arc<App>) -> Info {
    Info {
        seg_ready: seg_ready(app),
        seg_mb: retouch::SEG_BYTES / 1_000_000,
        faces_ok: detector(app).is_some(),
        presets: op_presets(app),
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
}

pub fn op_preview(app: &Arc<App>, id: u32, idx: usize, s: Settings) -> Result<PreviewOut, String> {
    let ticket = st().ticket.fetch_add(1, Ordering::SeqCst) + 1;
    let (path, work) = photo_path(app, id, idx)?;
    let key = rawpick_core::analyze::file_key(&path);
    let dir = work.join("retouch");
    let before = dir.join(format!("{key}-goc.jpg"));
    let mut cache = st().cache.lock().unwrap();
    if st().ticket.load(Ordering::SeqCst) != ticket {
        return Ok(PreviewOut { path: None, before: before.display().to_string(), faces: 0, person: false, body: false });
    }
    if cache.as_ref().map(|c| c.path != path).unwrap_or(true) {
        let pv = preview::load(&path, PREVIEW_LONG).map_err(|e| format!("{e:#}"))?;
        let img = if pv.rgb.width().max(pv.rgb.height()) > PREVIEW_LONG { metrics::resize_long(&pv.rgb, PREVIEW_LONG) } else { pv.rgb };
        let faces = faces_of(app, &img);
        let extras = extras_of(app, &img, &faces);
        if !before.exists() {
            write_atomic(&before, &metrics::encode_jpeg(&img, 90).map_err(|e| format!("{e:#}"))?)?;
        }
        *cache = Some(Cached { path: path.clone(), img, faces, extras, person: None, bodies: None });
    }
    let c = cache.as_mut().unwrap();
    if wants_person(&s) && c.person.is_none() {
        c.person = person_mask(app, &c.img);
    }
    if s.needs_body() && c.bodies.is_none() {
        c.bodies = Some(bodies_of(app, &c.img, &c.faces));
    }
    let person = if wants_person(&s) { c.person.as_ref() } else { None };
    let bodies = if s.needs_body() { c.bodies.clone().unwrap_or_default() } else { vec![] };
    let ai = inpainter(app);
    let r = retouch::render(&c.img, &c.faces, &c.extras, &bodies, person, &s, ai.as_deref().map(|m| m as &dyn retouch::Inpainter));
    let (bytes, ext) = match r.to_rgba() {
        Some(rgba) => {
            let mut out = vec![];
            rgba.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
            (out, "png")
        }
        None => (metrics::encode_jpeg(&r.rgb, 90).map_err(|e| format!("{e:#}"))?, "jpg"),
    };
    // A new name each time (the page would show the cached old one), older ones cleared.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("xem-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let out = dir.join(format!("xem-{key}-{ticket}.{ext}"));
    write_atomic(&out, &bytes)?;
    Ok(PreviewOut { path: Some(out.display().to_string()), before: before.display().to_string(), faces: c.faces.len(), person: person.is_some(), body: !bodies.is_empty() })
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
    }
    Ok(seg_ready(app))
}

#[derive(Serialize)]
pub struct SaveReport {
    out_dir: String,
    saved: usize,
    errors: Vec<String>,
}

/// «<folder> anh chinh» next to the show's folder.
fn out_dir_for(source: &Path) -> PathBuf {
    let name = source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "anh".into());
    source.parent().unwrap_or(source).join(format!("{name} anh chinh"))
}

pub fn op_save(app: &Arc<App>, id: u32, idxs: Vec<usize>, s: Settings, quality: u8) -> Result<SaveReport, String> {
    let (paths, source) = {
        let map = app.sessions.lock().unwrap();
        let sess = map.get(&id).ok_or("Phiên đã đóng")?;
        let paths: Vec<PathBuf> = idxs.iter().filter_map(|i| sess.items.get(*i).map(|x| x.path.clone())).collect();
        (paths, sess.source.clone().ok_or("Phiên chưa có thư mục")?)
    };
    if paths.is_empty() {
        return Err("Chưa có ảnh nào để chỉnh".into());
    }
    let out_dir = out_dir_for(Path::new(&source));
    std::fs::create_dir_all(&out_dir).map_err(|e| export_err(&e))?;
    let on_step = emitter(app, None);
    app.card_cancel.store(false, Ordering::SeqCst);
    let mut used: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let (mut saved, mut errors) = (0usize, vec![]);
    let n = paths.len();
    for (k, p) in paths.iter().enumerate() {
        if app.card_cancel.load(Ordering::SeqCst) {
            break;
        }
        on_step(k, n, "Đang chỉnh và lưu ảnh");
        let mut one = || -> Result<(), String> {
            let img = rawpick_core::convert::decode_full(p).map_err(|e| format!("{e:#}"))?;
            let faces = if s.needs_faces() { faces_of(app, &img) } else { vec![] };
            let extras = extras_of(app, &img, &faces);
            let person = if wants_person(&s) { person_mask(app, &img) } else { None };
            let bodies = if s.needs_body() { bodies_of(app, &img, &faces) } else { vec![] };
            let ai = inpainter(app);
            let r = retouch::render(&img, &faces, &extras, &bodies, person.as_ref(), &s, ai.as_deref().map(|m| m as &dyn retouch::Inpainter));
            drop(person);
            let stem = p.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| "anh".into());
            let (bytes, ext) = match r.to_rgba() {
                Some(rgba) => {
                    let mut out = vec![];
                    rgba.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
                    (out, "png")
                }
                None => (metrics::encode_jpeg(&r.rgb, quality.clamp(60, 100)).map_err(|e| format!("{e:#}"))?, "jpg"),
            };
            // Saving the same photo again replaces its earlier edit (this folder is ours);
            // two files with one name in this batch get _2.
            let mut dst = out_dir.join(format!("{stem}.{ext}"));
            let mut k = 2;
            while used.contains(&dst) {
                dst = out_dir.join(format!("{stem}_{k}.{ext}"));
                k += 1;
            }
            used.insert(dst.clone());
            write_atomic(&dst, &bytes)
        };
        match one() {
            Ok(()) => saved += 1,
            Err(e) => errors.push(format!("{}: {e}", p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default())),
        }
    }
    on_step(n, n, "Đang chỉnh và lưu ảnh");
    Ok(SaveReport { out_dir: out_dir.display().to_string(), saved, errors })
}

fn export_err(e: &std::io::Error) -> String {
    rawpick_core::export::explain_io(e)
}

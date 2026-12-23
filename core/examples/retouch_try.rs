//! Try «Chỉnh ảnh» on one picture: retouch_try in.jpg out.png [seg.onnx] [settings-json]
use rawpick_core::faces::FaceDetector;
use rawpick_core::retouch::{self, Settings};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let img = image::open(&a[1])?.to_rgb8();
    let mut s: Settings = match a.get(4) { Some(j) => serde_json::from_str(j)?, None => Settings::quick() };
    // LOOK=/path/name: a learned look (name.cube, and name.skin.cube when there is one).
    if let Ok(l) = std::env::var("LOOK") {
        let read = |f: String| std::fs::read_to_string(f).ok().and_then(|t| rawpick_core::lut::Lut::from_cube(&t).ok()).map(std::sync::Arc::new);
        s.lut = read(format!("{l}.cube"));
        s.lut_skin = read(format!("{l}.skin.cube"));
        s.look = "x".into();
    }
    let t = Instant::now();
    let det = FaceDetector::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../models/face_detection_yunet_2023mar.onnx")))?;
    let faces = det.detect(&img, 0.6)?;
    eprintln!("faces {:?} in {:?}", faces.iter().map(|f| (f.x as i32, f.y as i32, f.w as i32)).collect::<Vec<_>>(), t.elapsed());
    let pose = rawpick_core::pose::PoseModel::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../models/pose_estimation_mediapipe_2023mar.onnx")))?;
    let bodies: Vec<_> = if s.needs_body() { faces.iter().take(1).filter_map(|f| pose.skeleton(&img, [f.x, f.y, f.w, f.h])).collect() } else { vec![] };
    eprintln!("bodies {} {:?}", bodies.len(), bodies.first().map(|b| [11usize,12,13,14,15,16,23,24,25,26,27,28].iter().map(|i| (b.pts[*i].x as i32, b.pts[*i].y as i32, (b.pts[*i].vis*100.0) as i32)).collect::<Vec<_>>()));
    let mesh = rawpick_core::mesh::MeshModel::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../models")))?;
    let parser = retouch::FaceParser::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../models/selfie_multiclass_256x256.onnx")))?;
    let t = Instant::now();
    let extras: Vec<retouch::FaceExtra> = faces
        .iter()
        .map(|f| {
            let points = if std::env::var("NOMESH").is_ok() { vec![] } else { mesh.points(&img, [f.x, f.y, f.w, f.h]).unwrap_or_default() };
            retouch::FaceExtra {
                parse: if std::env::var("NOPARSE").is_ok() { None } else { parser.parse(&img, f).map(std::sync::Arc::new) },
                clothes: if s.fabric > 0.0 { parser.parse_body(&img, f).map(std::sync::Arc::new) } else { None },
                glasses: if s.glasses_glare > 0.0 { parser.parse_eyes(&img, &points).map(std::sync::Arc::new) } else { None },
                mesh: points,
            }
        })
        .collect();
    eprintln!("extras {:?} in {:?}", extras.iter().map(|x| (x.mesh.len(), x.parse.is_some())).collect::<Vec<_>>(), t.elapsed());
    if let Ok(p) = std::env::var("MESH_DUMP") {
        std::fs::write(p, serde_json::to_string(&extras.iter().map(|x| x.mesh.clone()).collect::<Vec<_>>())?)?;
    }
    let mut person = None;
    if a.get(3).map(|x| x != "x").unwrap_or(false) {
        let t = Instant::now();
        let seg = retouch::Segmenter::load(std::path::Path::new(&a[3]))?;
        eprintln!("seg load {:?}", t.elapsed());
        let t = Instant::now();
        let low = seg.person(&img)?;
        eprintln!("seg run {:?}", t.elapsed());
        person = Some(retouch::refine_mask(&img, &low));
    }
    let ai = if std::env::var("NOAI").is_ok() { None } else { retouch::FaceAi::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../models"))) };
    let t = Instant::now();
    let r = retouch::render(&img, &faces, &extras, &bodies, person.as_ref(), &s, ai.as_ref().map(|m| m as &dyn retouch::Inpainter));
    eprintln!("render {:?}", t.elapsed());
    // BENCH=1: what moving a slider costs in the app, which keeps the AI parts.
    if let (Ok(_), Some(ai)) = (std::env::var("BENCH"), ai.as_ref()) {
        let t = Instant::now();
        let filled = retouch::ai_fill_pass(&img, &faces, &extras, person.as_ref(), &s, ai);
        eprintln!("ai fill {:?}", t.elapsed());
        let t = Instant::now();
        let staged = retouch::ai_skin_pass(&filled, &faces, &extras, &s, ai);
        eprintln!("ai skin, model remembered {:?}", t.elapsed());
        let mut s2 = s.clone();
        s2.smooth = (s.smooth + 20.0).min(100.0);
        let t = Instant::now();
        let _ = retouch::render_staged(&img, staged.clone(), &faces, &extras, &bodies, person.as_ref(), None, &s2);
        eprintln!("other slider, full size {:?}", t.elapsed());
        let small = rawpick_core::metrics::resize_long(&img, 800);
        let f = small.width() as f32 / img.width() as f32;
        let sf: Vec<_> = faces.iter().map(|x| x.scaled(f)).collect();
        let sx: Vec<_> = extras.iter().map(|x| x.scaled(f)).collect();
        let sp = person.as_ref().map(|p| p.resize(small.width() as usize, small.height() as usize));
        let sb: Vec<_> = bodies.iter().map(|b| b.scaled(f)).collect();
        let t = Instant::now();
        let st = rawpick_core::metrics::resize(&staged, small.width(), small.height());
        let d = retouch::render_staged(&small, st, &sf, &sx, &sb, sp.as_ref(), None, &s2);
        eprintln!("other slider, quick preview {:?}", t.elapsed());
        d.rgb.save(format!("{}.draft.png", a[2]))?;
    }
    match r.to_rgba() { Some(x) => x.save(&a[2])?, None => r.rgb.save(&a[2])? }
    Ok(())
}

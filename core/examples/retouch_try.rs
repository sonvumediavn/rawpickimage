//! Try «Chỉnh ảnh» on one picture: retouch_try in.jpg out.png [seg.onnx] [settings-json]
use rawpick_core::faces::FaceDetector;
use rawpick_core::retouch::{self, Settings};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let img = image::open(&a[1])?.to_rgb8();
    let s: Settings = match a.get(4) { Some(j) => serde_json::from_str(j)?, None => Settings::quick() };
    let t = Instant::now();
    let det = FaceDetector::load(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../models/face_detection_yunet_2023mar.onnx")))?;
    let faces = det.detect(&img, 0.6)?;
    eprintln!("faces {:?} in {:?}", faces.iter().map(|f| (f.x as i32, f.y as i32, f.w as i32)).collect::<Vec<_>>(), t.elapsed());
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
    let t = Instant::now();
    let r = retouch::render(&img, &faces, person.as_ref(), &s);
    eprintln!("render {:?}", t.elapsed());
    match r.to_rgba() { Some(x) => x.save(&a[2])?, None => r.rgb.save(&a[2])? }
    Ok(())
}

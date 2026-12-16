//! Colour match from one sample: match_try sample.jpg photo.jpg out.jpg [amount] [dev-json]
use rawpick_core::faces::FaceDetector;
use rawpick_core::retouch::{self, Settings};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let models = concat!(env!("CARGO_MANIFEST_DIR"), "/../models");
    let det = FaceDetector::load(&Path::new(models).join("face_detection_yunet_2023mar.onnx"))?;
    let parser = retouch::FaceParser::load(&Path::new(models).join("selfie_multiclass_256x256.onnx"))?;
    let sample = image::open(&a[1])?.to_rgb8();
    let sf = det.detect(&sample, 0.6)?;
    let skin = retouch::skin_map(&sample, &sf, &parser);
    let f = skin.as_ref().map(|m| move |x: u32, y: u32| m.get_pixel(x.min(m.width() - 1), y.min(m.height() - 1))[0] as f32 / 255.0);
    let style = match &f {
        Some(f) => rawpick_core::develop::measure(&sample, Some(f as &dyn Fn(u32, u32) -> f32)),
        None => rawpick_core::develop::measure(&sample, None),
    };
    eprintln!("style {}", serde_json::to_string(&style)?);
    let img = image::open(&a[2])?.to_rgb8();
    let faces = det.detect(&img, 0.6)?;
    let extras: Vec<retouch::FaceExtra> = faces.iter().map(|f| retouch::FaceExtra { mesh: vec![], parse: parser.parse(&img, f).map(std::sync::Arc::new), clothes: None, glasses: None }).collect();
    let mut s = Settings::default();
    if let Some(j) = a.get(5) {
        s.dev = serde_json::from_str(j)?;
    }
    s.look = "x".into();
    s.look_amount = a.get(4).and_then(|v| v.parse().ok()).unwrap_or(100.0);
    s.style = Some(std::sync::Arc::new(style.clone()));
    let t = std::time::Instant::now();
    let r = retouch::render(&img, &faces, &extras, &[], None, &s, None);
    eprintln!("render {:?}", t.elapsed());
    let d = rawpick_core::develop::fit(&img, &style, None);
    eprintln!("fit {}", serde_json::to_string(&d)?);
    r.rgb.save(&a[3])?;
    Ok(())
}

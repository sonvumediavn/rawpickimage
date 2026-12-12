//! Learn a colour look from photo pairs and try it:
//! lut_try out.cube target target-out.png orig1 edited1 [orig2 edited2 …]
//! Skin gets its own table (face parser); NOSKIN=1 learns one table for everything.
use rawpick_core::faces::FaceDetector;
use rawpick_core::lut::Fitter;
use rawpick_core::retouch::{self, FaceParser};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let models = concat!(env!("CARGO_MANIFEST_DIR"), "/../models");
    let det = FaceDetector::load(&Path::new(models).join("face_detection_yunet_2023mar.onnx"))?;
    let parser = FaceParser::load(&Path::new(models).join(retouch::PARSE_MODEL))?;
    let use_skin = std::env::var("NOSKIN").is_err();
    let skin_of = |img: &image::RgbImage| {
        if !use_skin {
            return None;
        }
        let faces = det.detect(img, 0.6).ok()?;
        retouch::skin_map(img, &faces, &parser)
    };
    let mut fit = Fitter::default();
    for p in a[4..].chunks(2) {
        let (o, e) = (image::open(&p[0])?.to_rgb8(), image::open(&p[1])?.to_rgb8());
        let sk = skin_of(&o);
        if let Some(m) = &sk {
            m.save("/tmp/rt/skin_map.png")?;
        }
        match fit.add(&o, &e, sk.as_ref()) {
            Ok(()) => eprintln!("pair {} ok (skin map: {})", p[1], sk.is_some()),
            Err(why) => eprintln!("pair {} skipped: {why}", p[1]),
        }
    }
    let look = fit.finish();
    std::fs::write(&a[1], look.rest.to_cube("thu"))?;
    if let Some(k) = &look.skin {
        std::fs::write(a[1].replace(".cube", ".skin.cube"), k.to_cube("thu da"))?;
    }
    let mut img = image::open(&a[2])?.to_rgb8();
    if let Ok(pr) = std::env::var("PROBE") {
        let m = skin_of(&img);
        for xy in pr.split(';') {
            let v: Vec<u32> = xy.split(',').filter_map(|t| t.parse().ok()).collect();
            let p = img.get_pixel(v[0], v[1]);
            let c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
            let f = |o: [f32; 3]| [(o[0] * 255.0) as u8, (o[1] * 255.0) as u8, (o[2] * 255.0) as u8];
            eprintln!("({},{}) src {:?} skin {:?} rest {:?} skinlut {:?}", v[0], v[1], p.0, m.as_ref().map(|m| m.get_pixel(v[0], v[1])[0]), f(look.rest.at(c)), look.skin.as_ref().map(|k| f(k.at(c))));
        }
    }
    match (&look.skin, skin_of(&img)) {
        (Some(k), Some(m)) => look.rest.apply_mixed(&mut img, 1.0, k, |x, y| m.get_pixel(x, y)[0] as f32 / 255.0),
        _ => look.rest.apply(&mut img, 1.0),
    }
    eprintln!("skin table: {}", look.skin.is_some());
    img.save(&a[3])?;
    Ok(())
}

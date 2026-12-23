//! «Khử lóa kính» through the real face detector, face mesh, close-up face parse and inpainter,
//! on the public-domain NASA portrait wearing a pair of glasses drawn here (dark frames, a bridge):
//! a flash spot on one lens and a green coating sheen on the other come off; the same glasses
//! without glare and the face without glasses are left as they are. Skipped when the YuNet model
//! is missing, unless RAWPICK_REQUIRE_MODEL=1 (set in CI after scripts/fetch-models.sh); the mesh,
//! face-parse and inpainting models are in the repository.
#![cfg(feature = "faces")]

use image::RgbImage;
use rawpick_core::faces::{FaceDetector, RawFace};
use rawpick_core::retouch::{self, FaceExtra, Settings};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn models() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../models");
    if dir.join("face_detection_yunet_2023mar.onnx").exists() {
        Some(dir)
    } else if std::env::var("RAWPICK_REQUIRE_MODEL").as_deref() == Ok("1") {
        panic!("thiếu mô hình YuNet trong {}", dir.display());
    } else {
        eprintln!("bỏ qua: chưa có mô hình YuNet (chạy scripts/fetch-models.sh)");
        None
    }
}

fn lin(v: u8) -> f32 {
    let v = v as f32 / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn enc(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

/// The face's frame: the irises, eye distance, along the eyes and down the face.
struct Frame {
    iris: [(f32, f32); 2],
    ed: f32,
    ux: (f32, f32),
    down: (f32, f32),
}

impl Frame {
    fn of(m: &[(f32, f32)]) -> Frame {
        let (r, l) = (m[468], m[473]);
        let ed = ((l.0 - r.0).powi(2) + (l.1 - r.1).powi(2)).sqrt();
        let ux = ((l.0 - r.0) / ed, (l.1 - r.1) / ed);
        Frame { iris: [r, l], ed, ux, down: (-ux.1, ux.0) }
    }

    /// Centre of the lens over eye `e`: a little outward and down from the iris.
    fn lens_centre(&self, e: usize) -> (f32, f32) {
        let out = if e == 0 { -1.0 } else { 1.0 };
        let c = self.iris[e];
        (c.0 + (out * 0.05 * self.ux.0 + 0.07 * self.down.0) * self.ed, c.1 + (out * 0.05 * self.ux.1 + 0.07 * self.down.1) * self.ed)
    }

    /// Signed distance (pixels) from the lens outline over eye `e`, a rounded rectangle 0.8 × 0.6
    /// eye distances: negative inside the glass.
    fn lens_sd(&self, e: usize, p: (f32, f32)) -> f32 {
        let c = self.lens_centre(e);
        let (dx, dy) = (p.0 - c.0, p.1 - c.1);
        let u = dx * self.ux.0 + dy * self.ux.1;
        let v = dx * self.down.0 + dy * self.down.1;
        let (hw, hh, rad) = (0.40 * self.ed, 0.30 * self.ed, 0.12 * self.ed);
        let (qx, qy) = (u.abs() - (hw - rad), v.abs() - (hh - rad));
        (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)) - rad
    }
}

/// The portrait with glasses on (no glare), and the glare added to it: a flash spot low on the
/// subject's right lens (white, burnt out at its middle), a green coating sheen on the left one.
/// Also gives how much glare each pixel got (linear, summed over the channels).
fn with_glasses(img: &RgbImage, f: &Frame) -> (RgbImage, RgbImage, Vec<f32>) {
    let (w, h) = img.dimensions();
    let mut clean = img.clone();
    let mut glare = img.clone();
    let mut added = vec![0f32; (w * h) as usize];
    let t = 0.05 * f.ed;
    let spot = (f.iris[0].0 + (0.10 * f.ux.0 + 0.17 * f.down.0) * f.ed, f.iris[0].1 + (0.10 * f.ux.1 + 0.17 * f.down.1) * f.ed);
    for y in 0..h {
        for x in 0..w {
            let p = (x as f32 + 0.5, y as f32 + 0.5);
            let sd = [f.lens_sd(0, p), f.lens_sd(1, p)];
            // The rim: a dark brown band just outside each lens, and a bridge between them.
            let rim = sd.iter().map(|d| (1.0 - ((d - t / 2.0).abs() - t / 2.0).max(0.0)).clamp(0.0, 1.0)).fold(0f32, f32::max);
            let mid = ((f.iris[0].0 + f.iris[1].0) / 2.0, (f.iris[0].1 + f.iris[1].1) / 2.0);
            let (du, dv) = ((p.0 - mid.0) * f.ux.0 + (p.1 - mid.1) * f.ux.1, (p.0 - mid.0) * f.down.0 + (p.1 - mid.1) * f.down.1);
            let bridge = if du.abs() < 0.12 * f.ed && (dv + 0.02 * f.ed).abs() < 0.025 * f.ed { 1.0 } else { 0.0 };
            let fr = rim.max(bridge);
            let px = *img.get_pixel(x, y);
            let mut c = [lin(px[0]), lin(px[1]), lin(px[2])];
            let brown = [0.03, 0.02, 0.015];
            for k in 0..3 {
                c[k] = c[k] * (1.0 - fr) + brown[k] * fr;
            }
            clean.put_pixel(x, y, image::Rgb([enc(c[0]), enc(c[1]), enc(c[2])]));
            let mut l = [0f32; 3];
            if sd[0] < 0.0 {
                let (ex, ey) = ((p.0 - spot.0) / (0.11 * f.ed), (p.1 - spot.1) / (0.06 * f.ed));
                let b = 1.1 * (-(ex * ex + ey * ey)).exp();
                l = [b, b, b];
            } else if sd[1] < 0.0 {
                l = [0.3 * 0.05, 0.9 * 0.05, 0.5 * 0.05];
            }
            for k in 0..3 {
                l[k] *= 1.0 - fr;
            }
            added[(y * w + x) as usize] = l.iter().sum();
            glare.put_pixel(x, y, image::Rgb([enc(c[0] + l[0]), enc(c[1] + l[1]), enc(c[2] + l[2])]));
        }
    }
    (clean, glare, added)
}

struct Kit {
    faces: Vec<RawFace>,
    mesh: Vec<(f32, f32)>,
    parser: retouch::FaceParser,
    ai: retouch::MiGan,
}

impl Kit {
    fn extras(&self, img: &RgbImage) -> Vec<FaceExtra> {
        let f = &self.faces[0];
        let glasses = self.parser.parse_eyes(img, &self.mesh).map(Arc::new);
        assert!(glasses.is_some(), "the close look at the eyes");
        vec![FaceExtra { mesh: self.mesh.clone(), parse: self.parser.parse(img, f).map(Arc::new), clothes: None, glasses }]
    }

    fn deglare(&self, img: &RgbImage) -> RgbImage {
        let s = Settings { glasses_glare: 100.0, ..Settings::default() };
        retouch::ai_fill_pass(img, &self.faces, &self.extras(img), None, &s, &self.ai)
    }
}

#[test]
fn glasses_glare_comes_off_and_nothing_else_changes() {
    let Some(dir) = models() else { return };
    let img = image::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/chan-dung.jpg")).unwrap().to_rgb8();
    let faces = FaceDetector::load(&dir.join("face_detection_yunet_2023mar.onnx")).unwrap().detect(&img, 0.6).unwrap();
    assert_eq!(faces.len(), 1, "{faces:?}");
    let f = &faces[0];
    let mesh = rawpick_core::mesh::MeshModel::load(&dir).unwrap().points(&img, [f.x, f.y, f.w, f.h]).expect("lưới mặt");
    let kit = Kit {
        faces: faces.clone(),
        mesh: mesh.clone(),
        parser: retouch::FaceParser::load(&dir.join(retouch::PARSE_MODEL)).unwrap(),
        ai: retouch::MiGan::load(&dir.join("migan_512_places2.onnx")).unwrap(),
    };
    let fr = Frame::of(&mesh);
    let (w, h) = img.dimensions();

    // No glasses: not one pixel changes.
    assert_eq!(kit.deglare(&img).as_raw(), img.as_raw(), "a face without glasses was changed");

    let (clean, glare, added) = with_glasses(&img, &fr);
    let px = |a: &RgbImage, i: usize| {
        let p = a.get_pixel(i as u32 % w, i as u32 / w);
        [lin(p[0]), lin(p[1]), lin(p[2])]
    };
    let sd_at = |i: usize, e: usize| fr.lens_sd(e, ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5)) / fr.ed;
    let eye_at = |i: usize| {
        let p = ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
        fr.iris.iter().map(|c| ((p.0 - c.0) / (0.3 * fr.ed)).powi(2) + ((p.1 - c.1) / (0.12 * fr.ed)).powi(2)).fold(f32::MAX, f32::min) < 1.0
    };
    let n = (w * h) as usize;

    // The same glasses without glare: hardly a change inside the lenses, none outside them.
    let out = kit.deglare(&clean);
    if std::env::var("RT_SAVE").is_ok() {
        let _ = clean.save(std::env::temp_dir().join("glare_clean_in.png"));
        let _ = out.save(std::env::temp_dir().join("glare_clean_out.png"));
        let _ = glare.save(std::env::temp_dir().join("glare_in.png"));
        let _ = kit.deglare(&glare).save(std::env::temp_dir().join("glare_out.png"));
    }
    let (mut inner, mut cnt, mut outside_max) = (0f32, 0f32, 0u8);
    for i in 0..n {
        let (a, b) = (clean.get_pixel(i as u32 % w, i as u32 / w), out.get_pixel(i as u32 % w, i as u32 / w));
        let d = (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap();
        if sd_at(i, 0) < 0.0 || sd_at(i, 1) < 0.0 {
            inner += d as f32;
            cnt += 1.0;
        } else if sd_at(i, 0) > 0.02 && sd_at(i, 1) > 0.02 {
            // (The drawn rim's soft inner edge aside.)
            outside_max = outside_max.max(d);
        }
    }
    let inner = inner / cnt;
    eprintln!("clean glasses: mean change in the lenses {inner:.2}, most outside {outside_max}");
    assert!(inner < 1.5, "clean glasses changed {inner:.2} on average");
    assert_eq!(outside_max, 0, "a pixel outside the lenses changed");

    // With glare: the flash spot's core comes back close to the skin under it.
    let out = kit.deglare(&glare);
    let (mut before, mut after, mut m) = (0f32, 0f32, 0f32);
    for i in 0..n {
        if sd_at(i, 0) < -0.04 && added[i] > 0.9 && !eye_at(i) {
            let (c, g, o) = (px(&clean, i), px(&glare, i), px(&out, i));
            before += (0..3).map(|k| (g[k] - c[k]).abs()).sum::<f32>();
            after += (0..3).map(|k| (o[k] - c[k]).abs()).sum::<f32>();
            m += 1.0;
        }
    }
    eprintln!("flash spot: {m} px, error {:.3} -> {:.3}", before / m, after / m);
    assert!(m > 30.0, "the spot is on the lens");
    assert!(after < 0.5 * before, "the flash spot stayed: error {:.3} of {:.3}", after / m, before / m);

    // The green sheen: the left lens's skin goes most of the way back to its own colour.
    let ratio = |a: &RgbImage| {
        let (mut g, mut r) = (0f32, 0f32);
        for i in 0..n {
            if sd_at(i, 1) < -0.06 && !eye_at(i) {
                let p = px(a, i);
                g += p[1];
                r += p[0];
            }
        }
        g / r
    };
    let (gc, gg, go) = (ratio(&clean), ratio(&glare), ratio(&out));
    eprintln!("green sheen: G/R clean {gc:.3}, with glare {gg:.3}, after {go:.3}");
    assert!((go - gc).abs() < 0.5 * (gg - gc), "the green sheen stayed: G/R {go:.3} (clean {gc:.3}, glare {gg:.3})");

    // Outside the glasses nothing moved.
    for i in 0..n {
        if sd_at(i, 0) > 0.06 && sd_at(i, 1) > 0.06 {
            let (a, b) = (glare.get_pixel(i as u32 % w, i as u32 / w), out.get_pixel(i as u32 % w, i as u32 / w));
            assert_eq!(a, b, "pixel {} {} outside the glasses changed", i as u32 % w, i as u32 / w);
        }
    }
}

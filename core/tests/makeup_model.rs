//! Make-up through the real face detector and 478-point face mesh, on a real portrait (the
//! public-domain NASA photo): each kind lands where it belongs and nowhere else. Skipped when
//! the YuNet model is missing, unless RAWPICK_REQUIRE_MODEL=1 (set in CI after
//! scripts/fetch-models.sh); the mesh and face-parse models are in the repository.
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

struct Portrait {
    img: RgbImage,
    faces: Vec<RawFace>,
    extras: Vec<FaceExtra>,
    mesh: Vec<(f32, f32)>,
}

fn portrait(dir: &Path) -> Portrait {
    let img = image::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/chan-dung.jpg")).unwrap().to_rgb8();
    let faces = FaceDetector::load(&dir.join("face_detection_yunet_2023mar.onnx")).unwrap().detect(&img, 0.6).unwrap();
    assert_eq!(faces.len(), 1, "{faces:?}");
    let f = &faces[0];
    let mesh = rawpick_core::mesh::MeshModel::load(dir).unwrap().points(&img, [f.x, f.y, f.w, f.h]).expect("lưới mặt");
    let parse = retouch::FaceParser::load(&dir.join(retouch::PARSE_MODEL)).unwrap().parse(&img, f).map(Arc::new);
    let extras = vec![FaceExtra { mesh: mesh.clone(), parse, clothes: None, glasses: None }];
    Portrait { img, faces, extras, mesh }
}

fn mid(m: &[(f32, f32)], ix: &[usize]) -> (f32, f32) {
    let n = ix.len() as f32;
    (ix.iter().map(|&i| m[i].0).sum::<f32>() / n, ix.iter().map(|&i| m[i].1).sum::<f32>() / n)
}

/// Mean change of a channel (0–255) over the disk of radius `r` round `c`.
fn change(a: &RgbImage, b: &RgbImage, c: (f32, f32), r: f32) -> f32 {
    let (mut sum, mut n) = (0f32, 0f32);
    for y in (c.1 - r).floor() as i64..=(c.1 + r).ceil() as i64 {
        for x in (c.0 - r).floor() as i64..=(c.0 + r).ceil() as i64 {
            if ((x as f32 + 0.5 - c.0).powi(2) + (y as f32 + 0.5 - c.1).powi(2)).sqrt() > r {
                continue;
            }
            let (p, q) = (a.get_pixel(x as u32, y as u32), b.get_pixel(x as u32, y as u32));
            sum += (0..3).map(|k| (p[k] as f32 - q[k] as f32).abs()).sum::<f32>() / 3.0;
            n += 1.0;
        }
    }
    sum / n.max(1.0)
}

#[test]
fn makeup_lands_where_the_mesh_says() {
    let Some(dir) = models() else { return };
    let p = portrait(&dir);
    let m = &p.mesh;
    let ed = ((m[468].0 - m[473].0).powi(2) + (m[468].1 - m[473].1).powi(2)).sqrt();
    let plain = retouch::render(&p.img, &p.faces, &p.extras, &[], None, &Settings::default(), None).rgb;
    let with = |f: &dyn Fn(&mut Settings)| {
        let mut s = Settings::default();
        f(&mut s);
        retouch::render(&p.img, &p.faces, &p.extras, &[], None, &s, None).rgb
    };
    // Where to look (the subject's right side, then left): the lower lip, the teeth of the
    // smile, the cheeks, the irises, the lids above the eyes, the brows, the forehead.
    let lip = mid(m, &[14, 17]);
    let teeth = mid(m, &[13, 14]);
    let cheeks = [mid(m, &[50, 101, 118]), mid(m, &[280, 330, 347])];
    let irises = [m[468], m[473]];
    let lid = |i: usize| {
        let top = m[[159, 386][i]];
        let up = (mid(m, &[13, 14]).0 - mid(m, &[468, 473]).0, mid(m, &[13, 14]).1 - mid(m, &[468, 473]).1);
        let l = (up.0 * up.0 + up.1 * up.1).sqrt();
        (top.0 - up.0 / l * 0.06 * ed, top.1 - up.1 / l * 0.06 * ed)
    };
    let brows = [mid(m, &[46, 53, 52, 65, 55, 107, 66, 105, 63, 70]), mid(m, &[276, 283, 282, 295, 285, 336, 296, 334, 293, 300])];
    let forehead = m[151];
    let r = (0.04 * ed).max(2.0);
    let report = |name: &str, img: &RgbImage| {
        let c = |pt| change(&plain, img, pt, r);
        let v = [c(lip), c(teeth), c(cheeks[0]), c(cheeks[1]), c(irises[0]), c(irises[1]), c(lid(0)), c(lid(1)), c(brows[0]), c(brows[1]), c(forehead)];
        eprintln!("{name}: môi {:.1}, răng {:.1}, má {:.1} {:.1}, mống mắt {:.1} {:.1}, mí {:.1} {:.1}, mày {:.1} {:.1}, trán {:.1}", v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10]);
        v
    };
    eprintln!("ed {ed:.0} px, đo trong vòng {r:.1} px");

    let v = report("son", &with(&|s| s.lipstick = 100.0));
    assert!(v[0] > 15.0, "son không lên môi");
    assert!(v[1] < 3.0, "son dính răng");
    assert!(v[2..].iter().all(|x| *x < 0.5), "son lan ra ngoài môi");

    let v = report("má hồng", &with(&|s| s.blush = 100.0));
    assert!(v[2] > 3.0 && v[3] > 3.0, "má hồng không lên má");
    assert!(v[0] < 1.0 && v[1] < 0.5 && v[4] < 0.5 && v[5] < 0.5 && v[10] < 0.5, "má hồng lan sang môi / mắt / trán");

    let v = report("phấn mắt", &with(&|s| s.eyeshadow = 100.0));
    assert!(v[6] > 3.0 && v[7] > 3.0, "phấn mắt không lên mí");
    assert!(v[4] < 0.5 && v[5] < 0.5, "phấn mắt dính vào mắt");
    assert!(v[0] < 0.5 && v[2] < 0.5 && v[3] < 0.5 && v[10] < 0.5, "phấn mắt lan xuống má / môi / trán");

    let v = report("lông mày", &with(&|s| s.brow_fill = 100.0));
    assert!(v[8] + v[9] > 1.0, "lông mày không đậm hơn");
    assert!(v[0] < 0.5 && v[2] < 0.5 && v[3] < 0.5 && v[4] < 0.5 && v[5] < 0.5 && v[10] < 0.5, "tô lông mày lan ra chỗ khác");

    // The colour picked is the colour the lips get.
    let red = with(&|s| {
        s.lipstick = 100.0;
        s.lipstick_color = "#c0392b".into();
    });
    let pink = with(&|s| {
        s.lipstick = 100.0;
        s.lipstick_color = "#d4617d".into();
    });
    let at = |img: &RgbImage| *img.get_pixel(lip.0 as u32, lip.1 as u32);
    let (a, b) = (at(&red), at(&pink));
    assert!(a[2] + 20 < b[2], "son đỏ {a:?} phải ít xanh lam hơn son hồng {b:?}");

    // A face the mesh did not find gets no make-up.
    let bare: Vec<FaceExtra> = p.extras.iter().map(|x| FaceExtra { mesh: vec![], ..x.clone() }).collect();
    let mut s = Settings::default();
    (s.lipstick, s.blush, s.eyeshadow, s.brow_fill, s.red_veins) = (100.0, 100.0, 100.0, 100.0, 100.0);
    let none = retouch::render(&p.img, &p.faces, &bare, &[], None, &s, None).rgb;
    let base = retouch::render(&p.img, &p.faces, &bare, &[], None, &Settings::default(), None).rgb;
    assert!(none == base, "không có lưới mặt thì không trang điểm");
}

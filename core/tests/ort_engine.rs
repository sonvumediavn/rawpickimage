//! The models through ONNX Runtime give what tract gives, on a real portrait (the public-domain
//! NASA photo). Needs the runtime library: RAWPICK_ORT_DIR = the folder holding
//! libonnxruntime.so (onnxruntime.dll on Windows), else the test is skipped.
#![cfg(feature = "faces")]

use rawpick_core::infer::{self, Net, Use};
use std::path::{Path, PathBuf};
use std::time::Instant;
use tract_onnx::prelude::*;

fn models() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../models")
}

fn photo(side: usize) -> image::RgbImage {
    let img = image::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/chan-dung.jpg")).unwrap().to_rgb8();
    image::imageops::resize(&img, side as u32, side as u32, image::imageops::FilterType::Triangle)
}

/// NCHW or NHWC input from the photo, mapped by `f`.
fn input(side: usize, ch: usize, nhwc: bool, f: impl Fn(usize, f32) -> f32) -> Tensor {
    let img = photo(side);
    let shape: Vec<usize> = if nhwc { vec![1, side, side, ch] } else { vec![1, ch, side, side] };
    let mut v = vec![0f32; side * side * ch];
    for y in 0..side {
        for x in 0..side {
            let p = img.get_pixel(x as u32, y as u32);
            for c in 0..ch {
                let raw = if c < 3 { p[c] as f32 } else { 0.0 };
                let i = if nhwc { (y * side + x) * ch + c } else { (c * side + y) * side + x };
                v[i] = f(c, raw);
            }
        }
    }
    Tensor::from_shape(&shape, &v).unwrap()
}

fn floats(t: &Tensor) -> Vec<f32> {
    t.to_plain_array_view::<f32>().unwrap().iter().copied().collect()
}

#[test]
fn onnx_runtime_matches_tract_on_the_retouch_models() {
    let Some(dir) = std::env::var_os("RAWPICK_ORT_DIR").map(PathBuf::from) else {
        eprintln!("bỏ qua: chưa đặt RAWPICK_ORT_DIR");
        return;
    };
    let m = models();
    infer::configure(infer::Setup { dir, gpu: true, probe: Some(m.join("selfie_multiclass_256x256.onnx")), data: None });
    let st = infer::warm_up();
    eprintln!("{st:?}");
    assert!(st.runtime, "{st:?}");
    // On Windows with SVM_GPU_SOFTWARE (GitHub's machines have no card) the software adapter is
    // tried: ONNX Runtime refuses DirectML there (C0262002, ERROR_GRAPHICS_INVALID_DISPLAY_ADAPTER),
    // which shows the DirectML part is reached; the models then run in ONNX Runtime on the CPU.
    // Elsewhere: the CPU, and why.
    let soft = cfg!(windows) && std::env::var_os("SVM_GPU_SOFTWARE").is_some();
    if soft {
        assert!(st.gpu.is_some() || st.note.as_deref().is_some_and(|n| n.contains("C0262002")), "{st:?}");
    } else {
        assert!(st.gpu.is_none() && st.note.is_some(), "{st:?}");
    }
    let card = st.gpu.is_some();

    let seg = dirs_seg();
    let cases: Vec<(PathBuf, Vec<usize>, Tensor)> = vec![
        (m.join("selfie_multiclass_256x256.onnx"), vec![1, 256, 256, 3], input(256, 3, true, |_, v| v / 127.5 - 1.0)),
        (m.join("skin_gen.onnx"), vec![1, 3, 512, 512], input(512, 3, false, |_, v| v / 127.5 - 1.0)),
        (m.join("skin_det.onnx"), vec![1, 3, 768, 768], input(768, 3, false, |_, v| v / 127.5 - 1.0)),
        (m.join("migan_512_places2.onnx"), vec![1, 4, 512, 512], input(512, 4, false, |c, v| if c == 3 { 0.5 } else { v / 127.5 - 1.0 })),
        (m.join("face_recognition_sface_2021dec.onnx"), vec![1, 3, 112, 112], input(112, 3, false, |_, v| v)),
        (m.join("face_mesh_mediapipe.onnx"), vec![1, 256, 256, 3], input(256, 3, true, |_, v| v / 255.0)),
        (seg, vec![1, 3, 320, 320], input(320, 3, false, |c, v| (v / 255.0 - [0.485, 0.456, 0.406][c]) / [0.229, 0.224, 0.225][c])),
    ];
    for (path, shape, x) in cases {
        if !path.exists() {
            eprintln!("bỏ qua {}: chưa có", path.display());
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let t = Instant::now();
        let ort = Net::load(&path, &shape, Use::Alone).unwrap();
        let lo = t.elapsed();
        assert_eq!(ort.on_gpu(), card, "{name}");
        // tract, as before (Shared without a card is tract; with one, build it by hand).
        let t = Instant::now();
        let tract = tract_onnx::onnx().model_for_path(&path).unwrap().with_input_fact(0, f32::fact(&shape).into()).unwrap().into_optimized().unwrap().into_runnable().unwrap();
        let lt = t.elapsed();
        let t = Instant::now();
        let a = ort.run(tvec!(x.clone())).unwrap();
        let ro = t.elapsed();
        let t = Instant::now();
        let b: Vec<Tensor> = tract.run(tvec!(x.clone().into())).unwrap().into_iter().map(|v| v.into_tensor()).collect();
        let rt = t.elapsed();
        assert_eq!(a.len(), b.len(), "{name}");
        for (p, q) in a.iter().zip(&b) {
            assert_eq!(p.shape(), q.shape(), "{name}");
            let (p, q) = (floats(p), floats(q));
            let span = q.iter().fold(1e-3f32, |m, v| m.max(v.abs()));
            let worst = p.iter().zip(&q).map(|(u, v)| (u - v).abs()).fold(0f32, f32::max);
            assert!(worst <= span * 1e-3, "{name}: lệch {worst} trên {span}");
        }
        eprintln!("{name:40} ONNX Runtime ({}) nạp {lo:>9.2?} chạy {ro:>9.2?} | tract nạp {lt:>9.2?} chạy {rt:>9.2?}", if card { "card" } else { "CPU" });
    }
}

/// The person outline model, downloaded in the app (not in the repository).
fn dirs_seg() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let p = home.join(".local/share/vn.sonvumedia.rawpick/models/u2net_human_seg.onnx");
    if p.exists() {
        p
    } else {
        models().join("u2net_human_seg.onnx")
    }
}

//! CLIP ViT-B/32 (OpenAI, MIT licence): a much stronger "eye" than the ImageNet MobileNet in
//! [`crate::visual`]. The best open-source culling apps (Pelli Instant, Facet) use CLIP for three
//! things, and so does Raw Pick:
//! - how alike two photos look, so the AI learns Sơn's taste from the pictures he keeps and drops;
//! - how beautiful a photo looks to people in general (LAION aesthetic predictor v1 for ViT-B/32,
//!   MIT: one line of 512 numbers on top of the CLIP vector);
//! - what kind of event photo it is, by comparing with written descriptions ("a person speaking
//!   into a microphone at a podium"…), worked out once and saved in
//!   `models/clip_vit_b32_extra.json`, so the app never runs CLIP's text half.
//!
//! The image model (176 MB, float16 weights) is not in the installer: the app downloads it once
//! from the project's GitHub release into its own data folder. Without it everything works as
//! before.

use crate::scene::Scene;
use image::RgbImage;
use serde::Deserialize;
use std::sync::OnceLock;

/// File name of the model inside the app's data `models/` folder.
pub const MODEL: &str = "clip_vit_b32_visual.onnx";
/// Where it is downloaded from on first use, and its size and checksum.
pub const URL: &str = "https://github.com/sonvumediavn/rawpickimage/releases/download/clip-vit-b32-v1/clip_vit_b32_visual.onnx";
pub const SHA256: &str = "d90e5db7ef9dcfef619bcf47edad9b93f3d406d6b8a68e9db45af239867591c9";
pub const BYTES: u64 = 175_972_148;
/// Length of a CLIP vector.
pub const DIM: usize = 512;

#[derive(Deserialize)]
struct Head {
    weight: Vec<f32>,
    bias: f32,
}

#[derive(Deserialize)]
struct Extra {
    side: usize,
    mean: [f32; 3],
    std: [f32; 3],
    logit_scale: f32,
    aesthetic: Head,
    scenes: std::collections::BTreeMap<String, Vec<f32>>,
    quality: std::collections::BTreeMap<String, Vec<f32>>,
}

fn extra() -> &'static Extra {
    static E: OnceLock<Extra> = OnceLock::new();
    E.get_or_init(|| serde_json::from_str(include_str!("../../models/clip_vit_b32_extra.json")).expect("clip_vit_b32_extra.json"))
}

/// A usable CLIP vector (photos analysed before CLIP have none).
pub fn usable(e: &[i8]) -> bool {
    e.len() == DIM
}

/// How alike two photos look, −1…1 (0 when either has no CLIP vector).
pub fn similarity(a: &[i8], b: &[i8]) -> f32 {
    if !usable(a) || !usable(b) {
        return 0.0;
    }
    let dot: i32 = a.iter().zip(b).map(|(x, y)| *x as i32 * *y as i32).sum();
    dot as f32 / (127.0 * 127.0)
}

fn dot(e: &[i8], v: &[f32]) -> f32 {
    e.iter().zip(v).map(|(a, b)| *a as f32 / 127.0 * b).sum()
}

/// LAION's aesthetic rating (about 1–10, ordinary photos 4–6), None without a CLIP vector.
pub fn laion(e: &[i8]) -> Option<f32> {
    usable(e).then(|| dot(e, &extra().aesthetic.weight) + extra().aesthetic.bias)
}

/// [`laion`] on the 0–10 scale of [`crate::aesthetic::to_score`] (an ordinary photo near 5).
pub fn aesthetic(e: &[i8]) -> Option<f32> {
    laion(e).map(|r| ((r - 3.0) / 4.0 * 10.0).clamp(0.0, 10.0))
}

/// Looks like a professional event photo rather than a careless snapshot: −1…1, about 0 when
/// unsure. A hint for the learner, not a rule.
pub fn pro_look(e: &[i8]) -> Option<f32> {
    let q = &extra().quality;
    let (p, s) = (q.get("pro")?, q.get("snap")?);
    usable(e).then(|| ((dot(e, p) - dot(e, s)) * extra().logit_scale / 4.0).tanh())
}

/// The likeliest kind of event photo from the written descriptions, with its probability.
pub fn scene(e: &[i8]) -> Option<(Scene, f32)> {
    if !usable(e) {
        return None;
    }
    let x = extra();
    let mut logits: Vec<(Scene, f32)> = Scene::ALL
        .iter()
        .filter_map(|&s| {
            let key = serde_json::to_value(s).ok()?.as_str()?.to_string();
            Some((s, dot(e, x.scenes.get(&key)?) * x.logit_scale))
        })
        .collect();
    if logits.is_empty() {
        return None;
    }
    let m = logits.iter().map(|l| l.1).fold(f32::MIN, f32::max);
    let sum: f32 = logits.iter().map(|l| (l.1 - m).exp()).sum();
    for l in &mut logits {
        l.1 = (l.1 - m).exp() / sum;
    }
    logits.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))
}

#[cfg(feature = "faces")]
pub struct ClipModel {
    model: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>,
}

#[cfg(feature = "faces")]
impl ClipModel {
    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        use tract_onnx::prelude::*;
        let s = extra().side;
        let model = tract_onnx::onnx().model_for_path(path)?.with_input_fact(0, f32::fact([1, 3, s, s]).into())?.into_optimized()?.into_runnable()?;
        Ok(Self { model })
    }

    /// The photo's CLIP vector, unit length, as signed bytes. As CLIP was trained: the short side
    /// to 224, the middle 224 × 224.
    pub fn embed(&self, img: &RgbImage) -> anyhow::Result<Vec<i8>> {
        use tract_onnx::prelude::*;
        let x = extra();
        let s = x.side as u32;
        let (w, h) = (img.width(), img.height());
        anyhow::ensure!(w > 0 && h > 0, "ảnh rỗng");
        let k = s as f32 / w.min(h) as f32;
        let (nw, nh) = (((w as f32 * k).round() as u32).max(s), ((h as f32 * k).round() as u32).max(s));
        let small = image::imageops::resize(img, nw, nh, image::imageops::FilterType::CatmullRom);
        let (l, t) = ((nw - s) / 2, (nh - s) / 2);
        let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, 3, x.side, x.side), |(_, c, yy, xx)| {
            (small.get_pixel(l + xx as u32, t + yy as u32)[c] as f32 / 255.0 - x.mean[c]) / x.std[c]
        })
        .into();
        let out = self.model.run(tvec!(input.into()))?;
        let v: Vec<f32> = out[0].to_plain_array_view::<f32>()?.iter().copied().collect();
        anyhow::ensure!(v.len() == DIM, "CLIP trả về {} số", v.len());
        let n = v.iter().map(|a| a * a).sum::<f32>().sqrt().max(1e-6);
        Ok(v.iter().map(|a| (a / n * 127.0).round().clamp(-127.0, 127.0) as i8).collect())
    }
}

/// The model is in `dir` and whole.
pub fn ready(dir: &std::path::Path) -> bool {
    std::fs::metadata(dir.join(MODEL)).map(|m| BYTES > 0 && m.len() == BYTES).unwrap_or(false)
}

/// Download the model into `dir` (once), checking its size and checksum.
pub fn fetch(dir: &std::path::Path, progress: &dyn Fn(u64, u64)) -> anyhow::Result<std::path::PathBuf> {
    use std::io::{Read, Write};
    let dst = dir.join(MODEL);
    if ready(dir) {
        return Ok(dst);
    }
    anyhow::ensure!(BYTES > 0, "chưa có bản mô hình CLIP để tải");
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{MODEL}.part"));
    let resp = ureq::get(URL).call().map_err(|e| anyhow::anyhow!("không tải được mô hình CLIP (cần mạng Internet lần đầu): {e}"))?;
    let mut rd = resp.into_reader();
    let mut f = std::fs::File::create(&tmp)?;
    let mut buf = vec![0u8; 1 << 16];
    let mut got = 0u64;
    let mut sha = crate::retouch::Sha256::new();
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n])?;
        sha.update(&buf[..n]);
        got += n as u64;
        progress(got, BYTES);
    }
    f.sync_all()?;
    drop(f);
    let sum = sha.hex();
    if got != BYTES || sum != SHA256 {
        let _ = std::fs::remove_file(&tmp);
        anyhow::bail!("mô hình CLIP tải về bị lỗi ({got} byte), thử lại sau");
    }
    std::fs::rename(&tmp, &dst)?;
    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_and_head_are_there() {
        let x = extra();
        assert_eq!(x.aesthetic.weight.len(), DIM);
        for s in Scene::ALL {
            let key = serde_json::to_value(s).unwrap().as_str().unwrap().to_string();
            assert_eq!(x.scenes.get(&key).map(|v| v.len()), Some(DIM), "{key}");
        }
        // A vector equal to the speaker description reads as a speaker photo.
        let sp = &x.scenes["speaker"];
        let e: Vec<i8> = sp.iter().map(|v| (v * 127.0).round() as i8).collect();
        assert_eq!(scene(&e).map(|s| s.0), Some(Scene::Speaker));
    }

    #[cfg(feature = "faces")]
    #[test]
    fn sees_a_portrait_like_pytorch_did() {
        let dir = std::env::var("RAWPICK_CLIP_DIR").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../models"));
        let Ok(m) = ClipModel::load(&dir.join(MODEL)) else {
            eprintln!("no CLIP model, skipped");
            return;
        };
        let img = image::open(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/chan-dung.jpg")).unwrap().to_rgb8();
        let e = m.embed(&img).unwrap();
        let (sc, p) = scene(&e).unwrap();
        eprintln!("scene {sc:?} {p:.2}, laion {:?}, pro {:?}", laion(&e), pro_look(&e));
        assert_eq!(sc, Scene::Portrait);
    }
}

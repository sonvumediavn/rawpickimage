//! The face up close: MediaPipe's 478-point face mesh and its 52 expression measures
//! (blendshapes), Apache-2.0, converted from Google's face_landmarker.task. They read what the
//! five detector points cannot: lips apart mid-word, a lopsided mouth, eyes looking down at notes.

use image::RgbImage;

pub const MODEL: &str = "face_mesh_mediapipe.onnx";
pub const BLEND: &str = "face_blendshapes_mediapipe.onnx";
/// Side of the mesh model's input.
const SIDE: usize = 256;
/// Faces narrower than this (pixels) are not measured: the lips are a few pixels.
pub const MIN_FACE: f32 = 48.0;
/// Faces measured per photo at most (the largest ones).
pub const MAX_FACES: usize = 6;

/// Blendshapes used (index in the model's 52 outputs).
pub const EYE_BLINK: [usize; 2] = [9, 10];
pub const EYE_LOOK_DOWN: [usize; 2] = [11, 12];
pub const JAW_OPEN: usize = 25;
pub const MOUTH_LEFT: usize = 33;
pub const MOUTH_RIGHT: usize = 39;
pub const MOUTH_PRESS: [usize; 2] = [36, 37];
pub const MOUTH_SMILE: [usize; 2] = [44, 45];

/// The mesh points the blendshape model reads (MediaPipe's kLandmarksSubsetIdxs).
const SUBSET: [usize; 146] = [
    0, 1, 4, 5, 6, 7, 8, 10, 13, 14, 17, 21, 33, 37, 39, 40, 46, 52, 53, 54, 55, 58, 61, 63, 65, 66, 67, 70, 78, 80, 81, 82, 84, 87, 88, 91, 93, 95, 103, 105, 107, 109, 127, 132, 133, 136, 144, 145, 146, 148, 149, 150, 152, 153, 154, 155,
    157, 158, 159, 160, 161, 162, 163, 168, 172, 173, 176, 178, 181, 185, 191, 195, 197, 234, 246, 249, 251, 263, 267, 269, 270, 276, 282, 283, 284, 285, 288, 291, 293, 295, 296, 297, 300, 308, 310, 311, 312, 314, 317, 318, 321, 323, 324, 332, 334, 336,
    338, 356, 361, 362, 365, 373, 374, 375, 377, 378, 379, 380, 381, 382, 384, 385, 386, 387, 388, 389, 390, 397, 398, 400, 402, 405, 409, 415, 454, 466, 468, 469, 470, 471, 472, 473, 474, 475, 476, 477,
];

/// What the mesh read on one face.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The 52 blendshapes, 0–255.
    pub blend: Vec<u8>,
    /// Gap between the inner lips over the inner mouth width (closed ≈ 0.02, mid-word ≈ 0.09,
    /// a broad smile ≈ 0.17).
    pub lips: f32,
}

#[cfg(feature = "faces")]
pub struct MeshModel {
    mesh: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>,
    blend: std::sync::Arc<tract_onnx::prelude::TypedRunnableModel>,
}

#[cfg(feature = "faces")]
impl MeshModel {
    pub fn load(dir: &std::path::Path) -> anyhow::Result<Self> {
        use tract_onnx::prelude::*;
        let mesh = tract_onnx::onnx().model_for_path(dir.join(MODEL))?.with_input_fact(0, f32::fact([1, SIDE, SIDE, 3]).into())?.into_optimized()?.into_runnable()?;
        let blend = tract_onnx::onnx().model_for_path(dir.join(BLEND))?.with_input_fact(0, f32::fact([1, 146, 2]).into())?.into_optimized()?.into_runnable()?;
        Ok(Self { mesh, blend })
    }

    /// The 478 mesh points (468 face + 10 iris) of the face in `bbox` (x, y, w, h in `img`
    /// pixels), in picture pixels; None when the box holds no face.
    pub fn points(&self, img: &RgbImage, bbox: [f32; 4]) -> Option<Vec<(f32, f32)>> {
        use tract_onnx::prelude::*;
        let [x, y, w, h] = bbox;
        if w < MIN_FACE {
            return None;
        }
        // A square around the face with room for the chin and forehead, as the model was trained.
        let side = w.max(h) * 1.5;
        let (x0, y0) = (x + w / 2.0 - side / 2.0, y + h / 2.0 - side / 2.0);
        let k = side / SIDE as f32;
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let input: Tensor = tract_ndarray::Array4::<f32>::from_shape_fn((1, SIDE, SIDE, 3), |(_, r, c, ch)| {
            // Bilinear sample, black outside the photo.
            let (sx, sy) = (x0 + (c as f32 + 0.5) * k - 0.5, y0 + (r as f32 + 0.5) * k - 0.5);
            if sx < 0.0 || sy < 0.0 || sx > iw - 1.0 || sy > ih - 1.0 {
                return 0.0;
            }
            let (fx, fy) = (sx.floor(), sy.floor());
            let (ax, ay) = (sx - fx, sy - fy);
            let (px, py) = (fx as u32, fy as u32);
            let (qx, qy) = ((px + 1).min(img.width() - 1), (py + 1).min(img.height() - 1));
            let v = |u: u32, v: u32| img.get_pixel(u, v)[ch] as f32;
            let top = v(px, py) * (1.0 - ax) + v(qx, py) * ax;
            let bot = v(px, qy) * (1.0 - ax) + v(qx, qy) * ax;
            (top * (1.0 - ay) + bot * ay) / 255.0
        })
        .into();
        let out = self.mesh.run(tvec!(input.into())).ok()?;
        let face: f32 = out.get(1).and_then(|t| t.to_plain_array_view::<f32>().ok()).and_then(|s| s.iter().next().copied()).unwrap_or(0.0);
        if 1.0 / (1.0 + (-face).exp()) < 0.5 {
            return None;
        }
        let pts: Vec<f32> = out[0].to_plain_array_view::<f32>().ok()?.iter().copied().collect();
        if pts.len() < 478 * 3 {
            return None;
        }
        Some((0..478).map(|i| (x0 + pts[i * 3] * k, y0 + pts[i * 3 + 1] * k)).collect())
    }

    /// Measure the face in `bbox` (x, y, w, h in `img` pixels).
    pub fn measure(&self, img: &RgbImage, bbox: [f32; 4]) -> Option<Shape> {
        use tract_onnx::prelude::*;
        let pts = self.points(img, bbox)?;
        let at = |i: usize| pts[i];
        let d = |a: (f32, f32), b: (f32, f32)| ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
        let lips = d(at(13), at(14)) / d(at(78), at(308)).max(1.0);
        let sub: Tensor = tract_ndarray::Array3::<f32>::from_shape_fn((1, 146, 2), |(_, i, j)| {
            let p = at(SUBSET[i]);
            if j == 0 { p.0 } else { p.1 }
        })
        .into();
        let b = self.blend.run(tvec!(sub.into())).ok()?;
        let blend: Vec<u8> = b[0].to_plain_array_view::<f32>().ok()?.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
        (blend.len() == 52).then_some(Shape { blend, lips })
    }
}

#[cfg(all(test, feature = "faces"))]
mod tests {
    use super::*;

    #[test]
    fn reads_a_smile_and_parted_lips() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../models");
        let Ok(m) = MeshModel::load(&dir) else {
            eprintln!("no mesh model, skipped");
            return;
        };
        let img = image::open(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/chan-dung.jpg")).unwrap().to_rgb8();
        let (w, h) = (img.width() as f32, img.height() as f32);
        let t = std::time::Instant::now();
        let s = m.measure(&img, [0.349 * w, 0.124 * h, 0.178 * w, 0.217 * h]).expect("a face");
        eprintln!("mesh + blendshapes: {:?}", t.elapsed());
        let smile = (s.blend[MOUTH_SMILE[0]] as f32 + s.blend[MOUTH_SMILE[1]] as f32) / 510.0;
        assert!(smile > 0.7, "smile {smile}");
        assert!(s.lips > 0.12, "lips {}", s.lips);
    }
}

//! The 1:1 loupe beside the photo: the main face (or, with no face, the sharpest part of the
//! frame) cut out at the file's own pixels, to judge focus without zooming.

use crate::faces::People;
use crate::metrics::{self, Gray};
use image::RgbImage;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LoupeKind {
    Face,
    Focus,
}

/// Where to look, as a fraction of the upright photo: the biggest main face (a little above its
/// centre, where the eyes are), else the sharpest of an 8×8 grid of the frame.
pub fn target(img: &RgbImage, people: Option<&People>) -> ((f32, f32), LoupeKind) {
    let face = people.and_then(|p| {
        p.faces
            .iter()
            .filter(|f| f.main || p.faces.len() == 1)
            .max_by(|a, b| (a.bbox[2] * a.bbox[3]).total_cmp(&(b.bbox[2] * b.bbox[3])))
    });
    if let Some(f) = face {
        return ((f.bbox[0] + f.bbox[2] / 2.0, f.bbox[1] + f.bbox[3] * 0.42), LoupeKind::Face);
    }
    let small = metrics::resize_long(img, 1024);
    let s = metrics::sharpness(&Gray::from_rgb(&small), 0.0);
    let g = metrics::SHARP_GRID;
    let (tx, ty) = (s.best % g, s.best / g);
    (((tx as f32 + 0.5) / g as f32, (ty as f32 + 0.5) / g as f32), LoupeKind::Focus)
}

/// A `size`×`size` window of `img` at its own pixels around `at` (kept inside the photo).
pub fn cut(img: &RgbImage, at: (f32, f32), size: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    let (cw, ch) = (size.min(w).max(1), size.min(h).max(1));
    let cx = (at.0.clamp(0.0, 1.0) * w as f32) as i64 - cw as i64 / 2;
    let cy = (at.1.clamp(0.0, 1.0) * h as f32) as i64 - ch as i64 / 2;
    let x = cx.clamp(0, (w - cw) as i64) as u32;
    let y = cy.clamp(0, (h - ch) as i64) as u32;
    image::imageops::crop_imm(img, x, y, cw, ch).to_image()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::faces::FaceInfo;

    #[test]
    fn looks_at_the_face_else_the_sharp_part() {
        // Flat photo with fine detail only in its lower right part.
        let img = RgbImage::from_fn(800, 600, |x, y| {
            let v = if x > 600 && y > 450 && (x + y) % 2 == 0 { 255 } else { 120 };
            image::Rgb([v, v, v])
        });
        let (at, k) = target(&img, None);
        assert_eq!(k, LoupeKind::Focus);
        assert!(at.0 > 0.7 && at.1 > 0.7, "{at:?}");
        let p = People { faces: vec![FaceInfo { bbox: [0.1, 0.2, 0.2, 0.3], main: true, ..Default::default() }], ..Default::default() };
        let (at, k) = target(&img, Some(&p));
        assert_eq!(k, LoupeKind::Face);
        assert!((at.0 - 0.2).abs() < 1e-5);
        let c = cut(&img, (0.99, 0.99), 300);
        assert_eq!(c.dimensions(), (300, 300));
        assert_eq!(cut(&img, (0.5, 0.5), 1000).dimensions(), (800, 600));
    }
}

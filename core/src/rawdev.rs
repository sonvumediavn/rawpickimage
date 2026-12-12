//! Real RAW development for «Chỉnh ảnh»: the sensor data itself (rawler: Canon CR2/CR3, Nikon
//! NEF, Sony ARW, Fujifilm RAF, Panasonic RW2, Olympus ORF, Pentax PEF, DNG, …) instead of the
//! camera's small embedded JPEG. The camera JPEG has already clipped what was too bright and
//! baked in the camera's white balance; the RAW still has those highlights, so «Vùng sáng −»
//! brings back a white dress or a bright sky, and colours have room to move.
//!
//! The sensor data is linear light. It is demosaiced, white balanced as shot, turned to sRGB
//! with the camera's colour matrix, averaged down to the size asked for (in linear light), and
//! rendered with a gentle film-like curve whose shoulder keeps everything up to about one stop
//! over the sensor's white instead of clipping it. Culling keeps using the embedded JPEG (tens
//! of times faster); only the retouch tab pays for this.

use anyhow::{anyhow, Result};
use image::RgbImage;
use rayon::prelude::*;
use std::path::Path;

/// A developed RAW: the picture, and the full size of the photo (upright) it was made from.
pub struct Developed {
    pub rgb: RgbImage,
    pub full_w: u32,
    pub full_h: u32,
}

/// Decode and develop a RAW file to at most `max_long` pixels on its long side, upright.
pub fn develop(path: &Path, max_long: u32) -> Result<Developed> {
    use rawler::imgop::develop::{Intermediate, ProcessingStep, RawDevelop};
    let raw = std::panic::catch_unwind(|| rawler::decode_file(path)).map_err(|_| anyhow!("bộ đọc RAW lỗi với file này"))?.map_err(|e| anyhow!("{e}"))?;
    let steps = [
        ProcessingStep::Rescale,
        ProcessingStep::Demosaic,
        ProcessingStep::FujiRotate,
        ProcessingStep::CropActiveArea,
        ProcessingStep::WhiteBalance,
        ProcessingStep::Calibrate,
        ProcessingStep::CropDefault,
    ];
    let dev = RawDevelop::new_with(&steps);
    let inter = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dev.develop_intermediate(&raw))).map_err(|_| anyhow!("không giải mã được dữ liệu RAW"))?.map_err(|e| anyhow!("{e}"))?;
    let (w, h, data) = match inter {
        Intermediate::ThreeColor(p) => (p.width, p.height, p.data),
        Intermediate::Monochrome(p) => {
            let (w, h) = (p.width, p.height);
            (w, h, p.data.into_iter().map(|v| [v, v, v]).collect())
        }
        Intermediate::FourColor(_) => return Err(anyhow!("cảm biến 4 màu chưa hỗ trợ")),
    };
    if w == 0 || h == 0 {
        return Err(anyhow!("ảnh RAW rỗng"));
    }
    let lin = shrink(&data, w, h, max_long);
    let img = render(&lin.0, lin.1, lin.2);
    let f = raw.orientation.to_flips();
    let (full_w, full_h) = if f.0 { (h as u32, w as u32) } else { (w as u32, h as u32) };
    Ok(Developed { rgb: orient(img, f), full_w, full_h })
}

/// Average down (in linear light, so edges and highlights stay right) to `max_long`.
fn shrink(d: &[[f32; 3]], w: usize, h: usize, max_long: u32) -> (Vec<[f32; 3]>, usize, usize) {
    let long = w.max(h);
    let k = (long as f32 / max_long.max(1) as f32).max(1.0);
    if k <= 1.0 {
        return (d.to_vec(), w, h);
    }
    let (nw, nh) = (((w as f32 / k).round() as usize).max(1), ((h as f32 / k).round() as usize).max(1));
    let out: Vec<[f32; 3]> = (0..nh)
        .into_par_iter()
        .flat_map_iter(|y| {
            let y0 = (y as f32 * k) as usize;
            let y1 = (((y + 1) as f32 * k) as usize).clamp(y0 + 1, h);
            (0..nw).map(move |x| {
                let x0 = (x as f32 * k) as usize;
                let x1 = (((x + 1) as f32 * k) as usize).clamp(x0 + 1, w);
                let mut s = [0f32; 3];
                for yy in y0..y1 {
                    for p in &d[yy * w + x0..yy * w + x1] {
                        s[0] += p[0];
                        s[1] += p[1];
                        s[2] += p[2];
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)) as f32;
                [s[0] / n, s[1] / n, s[2] / n]
            })
        })
        .collect();
    (out, nw, nh)
}

#[inline]
fn lin_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Linear sensor light → 8-bit sRGB: a small exposure lift (camera JPEGs sit about half a stop
/// over the raw data), clipped channels mixed toward white like Lightroom's highlight
/// reconstruction, a shoulder that rolls everything up to ~2× white into the top instead of
/// clipping, and a gentle S-curve for the "camera" look.
fn render(d: &[[f32; 3]], w: usize, h: usize) -> RgbImage {
    let lift = 2f32.powf(0.5);
    let mut out = RgbImage::new(w as u32, h as u32);
    out.as_mut().par_chunks_mut(w * 3).zip(d.par_chunks(w)).for_each(|(row, src)| {
        for (p, c) in row.chunks_exact_mut(3).zip(src) {
            let mut c = [c[0].max(0.0) * lift, c[1].max(0.0) * lift, c[2].max(0.0) * lift];
            // A channel past white has lost its colour: move toward the pixel's brightness.
            let m = c[0].max(c[1]).max(c[2]);
            if m > 1.0 * lift {
                let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                let k = ((m - lift) / lift).clamp(0.0, 1.0);
                for v in c.iter_mut() {
                    *v += (y.max(*v) - *v) * k;
                }
            }
            for ch in 0..3 {
                // Shoulder from 0.8: 2.2× white lands at ~0.995.
                let x = c[ch];
                let t = if x <= 0.8 { x } else { 0.8 + 0.2 * (1.0 - (-(x - 0.8) / 0.2 * 0.55).exp()) };
                let s = lin_to_srgb(t.min(1.0));
                // Gentle S around the middle.
                let s = s + 0.18 * s * (1.0 - s) * (2.0 * s - 1.0);
                p[ch] = (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    });
    out
}

/// Apply the file's orientation: (transpose, flip horizontally, flip vertically), flips first.
fn orient(img: RgbImage, f: (bool, bool, bool)) -> RgbImage {
    let (t, fh, fv) = f;
    let mut img = img;
    if fh {
        image::imageops::flip_horizontal_in_place(&mut img);
    }
    if fv {
        image::imageops::flip_vertical_in_place(&mut img);
    }
    if t {
        let (w, h) = img.dimensions();
        let mut o = RgbImage::new(h, w);
        for (x, y, p) in img.enumerate_pixels() {
            o.put_pixel(y, x, *p);
        }
        img = o;
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_keeps_order_and_rolls_off() {
        let d: Vec<[f32; 3]> = (0..=40).map(|i| [i as f32 / 20.0; 3]).collect();
        let img = render(&d, d.len(), 1);
        let mut last = 0u8;
        for p in img.pixels() {
            assert!(p[0] >= last);
            last = p[0];
        }
        // 1× white is not clipped yet: what is brighter still shows (highlight recovery).
        assert!(img.get_pixel(20, 0)[0] < 255);
        assert!(img.get_pixel(30, 0)[0] > img.get_pixel(20, 0)[0]);
    }

    #[test]
    fn orient_transposes() {
        let img = RgbImage::from_fn(3, 2, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let o = orient(img, (true, false, false));
        assert_eq!(o.dimensions(), (2, 3));
        assert_eq!(o.get_pixel(1, 2)[0], 2);
    }
}

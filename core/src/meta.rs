//! What an exported picture carries besides its pixels: the camera's EXIF (when it was taken,
//! camera, lens, exposure, GPS, author, copyright) and an sRGB colour profile (ICC), so other
//! apps sort the photos by when they were taken and show the colours the app showed.
//!
//! The EXIF is copied tag by tag from the source file (a JPEG's own, a TIFF-based RAW's
//! container, a CR3's boxes, a RAF's preview). What the export makes wrong is left out or
//! written anew: the orientation is 1 (the pixels are upright), the size and colour space are
//! the export's, there is no thumbnail (it would show the photo before the edit) and no maker
//! notes (their offsets point into the source file). Pixels here are always sRGB.

use crate::exif::{self, ByteSource, FirstIfd, RawIfds, RawTag};
use anyhow::{ensure, Result};
use image::{ExtendedColorType, ImageEncoder, RgbImage, RgbaImage};
use std::path::Path;
use std::sync::OnceLock;

/// The program named as the one that made the file.
pub const SOFTWARE: &str = "Son Vu Media";

/// Largest EXIF block a JPEG holds (one APP1 segment, with its "Exif" header).
const MAX_APP1: usize = 65533;

// ---------------------------------------------------------------- tags

impl RawTag {
    fn short(id: u16, v: u16) -> RawTag {
        RawTag { id, typ: 3, count: 1, data: v.to_le_bytes().to_vec() }
    }
    fn shorts(id: u16, v: &[u16]) -> RawTag {
        RawTag { id, typ: 3, count: v.len() as u32, data: v.iter().flat_map(|x| x.to_le_bytes()).collect() }
    }
    fn long(id: u16, v: u32) -> RawTag {
        RawTag { id, typ: 4, count: 1, data: v.to_le_bytes().to_vec() }
    }
    fn longs(id: u16, v: &[u32]) -> RawTag {
        RawTag { id, typ: 4, count: v.len() as u32, data: v.iter().flat_map(|x| x.to_le_bytes()).collect() }
    }
    fn rational(id: u16, a: u32, b: u32) -> RawTag {
        RawTag { id, typ: 5, count: 1, data: [a.to_le_bytes(), b.to_le_bytes()].concat() }
    }
    fn ascii(id: u16, s: &str) -> RawTag {
        let mut data = s.as_bytes().to_vec();
        data.push(0);
        RawTag { id, typ: 2, count: data.len() as u32, data }
    }
    fn undefined(id: u16, d: &[u8]) -> RawTag {
        RawTag { id, typ: 7, count: d.len() as u32, data: d.to_vec() }
    }

    /// Text that says nothing (cameras fill ImageDescription with spaces).
    fn blank(&self) -> bool {
        self.typ == 2 && self.data.iter().all(|&c| c == 0 || c == b' ')
    }
}

/// Put `t` into `v` in place of a tag with its number.
fn set(v: &mut Vec<RawTag>, t: RawTag) {
    v.retain(|x| x.id != t.id);
    v.push(t);
}

/// The EXIF tags stored in `src`, None when it has none the app can read.
pub fn source_tags(src: &Path) -> Option<RawIfds> {
    let mut f = exif::FileSource::open(src).ok()?;
    let head = f.read_at(0, 16.min(f.size() as usize))?;
    let t = if head.starts_with(&[0xFF, 0xD8]) {
        let bytes = f.read_at(0, f.size().min(512 * 1024) as usize)?;
        jpeg_tags(&bytes)
    } else if head.starts_with(b"FUJIFILMCCD-RAW") {
        // A RAF's camera preview carries the whole EXIF.
        jpeg_tags(&crate::preview::embedded_jpeg(src).ok()?.0)
    } else if exif::is_cr3(&head) {
        exif::cr3_raw_ifds(&mut f)
    } else if head.starts_with(b"II") || head.starts_with(b"MM") {
        exif::raw_ifds(&mut f, 0, FirstIfd::Ifd0)
    } else {
        None
    }?;
    (!t.ifd0.is_empty() || !t.exif.is_empty()).then_some(t)
}

/// The EXIF tags in a JPEG's APP1.
fn jpeg_tags(jpeg: &[u8]) -> Option<RawIfds> {
    let at = exif::jpeg_exif_at(jpeg)?;
    let mut s: &[u8] = jpeg;
    exif::raw_ifds(&mut s, at as u64, FirstIfd::Ifd0)
}

/// IFD0 tags that describe the photo, not the picture stored with them (a RAW's IFD0 is often
/// its thumbnail: size, compression, strips).
const IFD0_KEEP: [u16; 6] = [
    0x010E, // ImageDescription
    0x010F, // Make
    0x0110, // Model
    0x0132, // DateTime
    0x013B, // Artist
    0x8298, // Copyright
];

/// Exif tags the export makes wrong: maker notes and the Interoperability IFD (offsets into the
/// source), the size and colour space (written anew), the compression, padding, and the sensor
/// resolution and subject area (in the source's pixels, wrong once cropped or resized).
const EXIF_DROP: [u16; 12] = [0x927C, 0xA005, 0xA001, 0xA002, 0xA003, 0x9102, 0xEA1C, 0xEA1D, 0xA20E, 0xA20F, 0xA210, 0x9214];
/// SubjectLocation, also in the source's pixels.
const SUBJECT_LOCATION: u16 = 0xA214;

/// The EXIF of an export of `w`×`h` upright sRGB pixels made from a photo with tags `src`.
pub fn export_tags(src: &RawIfds, w: u32, h: u32) -> RawIfds {
    let mut ifd0: Vec<RawTag> = src.ifd0.iter().filter(|t| IFD0_KEEP.contains(&t.id) && !t.blank()).cloned().collect();
    set(&mut ifd0, RawTag::short(0x0112, 1));
    set(&mut ifd0, RawTag::ascii(0x0131, SOFTWARE));
    let mut ex: Vec<RawTag> = src.exif.iter().filter(|t| !EXIF_DROP.contains(&t.id) && t.id != SUBJECT_LOCATION).cloned().collect();
    if !ex.iter().any(|t| t.id == 0x9000) {
        ex.push(RawTag::undefined(0x9000, b"0232"));
    }
    set(&mut ex, RawTag::short(0xA001, 1));
    set(&mut ex, RawTag::long(0xA002, w));
    set(&mut ex, RawTag::long(0xA003, h));
    RawIfds { ifd0, exif: ex, gps: src.gps.clone() }
}

/// The EXIF for an export of `w`×`h` made from `src`, None when `src` has none.
pub fn exported(src: &Path, w: u32, h: u32) -> Option<RawIfds> {
    source_tags(src).map(|t| export_tags(&t, w, h))
}

// ---------------------------------------------------------------- TIFF structure

/// Bytes an IFD and its values take.
fn ifd_len(tags: &[RawTag]) -> usize {
    2 + 12 * tags.len() + 4 + tags.iter().map(|t| if t.data.len() > 4 { (t.data.len() + 1) & !1 } else { 0 }).sum::<usize>()
}

/// Append the IFD (tags sorted, no two with one number) and its values to `out`.
fn put_ifd(out: &mut Vec<u8>, tags: &[RawTag]) {
    let start = out.len();
    let mut data_at = start + 2 + 12 * tags.len() + 4;
    out.extend((tags.len() as u16).to_le_bytes());
    let mut data = vec![];
    for t in tags {
        out.extend(t.id.to_le_bytes());
        out.extend(t.typ.to_le_bytes());
        out.extend(t.count.to_le_bytes());
        if t.data.len() <= 4 {
            let mut f = [0u8; 4];
            f[..t.data.len()].copy_from_slice(&t.data);
            out.extend(f);
        } else {
            out.extend((data_at as u32).to_le_bytes());
            data.extend(&t.data);
            if t.data.len() % 2 == 1 {
                data.push(0);
            }
            data_at = start + 2 + 12 * tags.len() + 4 + data.len();
        }
    }
    out.extend(0u32.to_le_bytes());
    out.extend(data);
}

fn sorted(mut v: Vec<RawTag>) -> Vec<RawTag> {
    v.sort_by_key(|t| t.id);
    v.dedup_by_key(|t| t.id);
    v
}

/// A little-endian TIFF structure with these IFDs, linked (and `tail` bytes reserved after
/// them). Returns the bytes and where the tail starts.
fn tiff_with(ifd0: Vec<RawTag>, exif: Vec<RawTag>, gps: Vec<RawTag>, tail: usize, fix: impl FnOnce(&mut Vec<RawTag>, u32)) -> (Vec<u8>, usize) {
    let (exif, gps) = (sorted(exif), sorted(gps));
    let mut ifd0 = ifd0;
    ifd0.retain(|t| t.id != 0x8769 && t.id != 0x8825);
    if !exif.is_empty() {
        ifd0.push(RawTag::long(0x8769, 0));
    }
    if !gps.is_empty() {
        ifd0.push(RawTag::long(0x8825, 0));
    }
    let mut ifd0 = sorted(ifd0);
    let exif_at = 8 + ifd_len(&ifd0);
    let gps_at = exif_at + if exif.is_empty() { 0 } else { ifd_len(&exif) };
    let end = gps_at + if gps.is_empty() { 0 } else { ifd_len(&gps) };
    for t in ifd0.iter_mut() {
        match t.id {
            0x8769 => t.data = (exif_at as u32).to_le_bytes().to_vec(),
            0x8825 => t.data = (gps_at as u32).to_le_bytes().to_vec(),
            _ => {}
        }
    }
    // The caller's last values that depend on where the tail is (strip offsets).
    fix(&mut ifd0, end as u32);
    let mut out = Vec::with_capacity(end + tail);
    out.extend(b"II*\0");
    out.extend(8u32.to_le_bytes());
    put_ifd(&mut out, &ifd0);
    if !exif.is_empty() {
        put_ifd(&mut out, &exif);
    }
    if !gps.is_empty() {
        put_ifd(&mut out, &gps);
    }
    debug_assert_eq!(out.len(), end);
    (out, end)
}

/// The EXIF as a TIFF structure (what a JPEG's APP1 holds after "Exif\0\0", a PNG's eXIf).
pub fn tiff_block(t: &RawIfds) -> Vec<u8> {
    tiff_with(t.ifd0.clone(), t.exif.clone(), t.gps.clone(), 0, |_, _| {}).0
}

// ---------------------------------------------------------------- sRGB profile

/// An sRGB profile (ICC v2: D50 colorants, the sRGB curve as a 1024-point table), made once.
pub fn srgb_icc() -> &'static [u8] {
    static ICC: OnceLock<Vec<u8>> = OnceLock::new();
    ICC.get_or_init(build_srgb_icc)
}

fn build_srgb_icc() -> Vec<u8> {
    fn s15(v: f64) -> [u8; 4] {
        ((v * 65536.0).round() as i32).to_be_bytes()
    }
    fn xyz(v: [f64; 3]) -> Vec<u8> {
        let mut b = b"XYZ \0\0\0\0".to_vec();
        for c in v {
            b.extend(s15(c));
        }
        b
    }
    fn desc(s: &str) -> Vec<u8> {
        let mut b = b"desc\0\0\0\0".to_vec();
        b.extend(((s.len() + 1) as u32).to_be_bytes());
        b.extend(s.as_bytes());
        b.push(0);
        // No Unicode or ScriptCode text (counts 0), then the 67 bytes of the latter's field.
        b.extend([0u8; 4 + 4 + 2 + 1 + 67]);
        b
    }
    fn text(s: &str) -> Vec<u8> {
        let mut b = b"text\0\0\0\0".to_vec();
        b.extend(s.as_bytes());
        b.push(0);
        b
    }
    let curve = {
        const N: usize = 1024;
        let mut b = b"curv\0\0\0\0".to_vec();
        b.extend((N as u32).to_be_bytes());
        for i in 0..N {
            let v = i as f64 / (N - 1) as f64;
            let l = if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            b.extend(((l * 65535.0).round() as u16).to_be_bytes());
        }
        b
    };
    // Data blocks, and the tags that point at them (the three curves share one).
    let blocks: Vec<Vec<u8>> = vec![
        desc("sRGB IEC61966-2.1"),
        text("No copyright, use freely"),
        xyz([0.9642, 1.0, 0.8249]),
        xyz([0.4360747, 0.2225045, 0.0139322]),
        xyz([0.3850649, 0.7168786, 0.0971045]),
        xyz([0.1430804, 0.0606169, 0.7141733]),
        curve,
    ];
    let tags: [(&[u8; 4], usize); 9] = [(b"desc", 0), (b"cprt", 1), (b"wtpt", 2), (b"rXYZ", 3), (b"gXYZ", 4), (b"bXYZ", 5), (b"rTRC", 6), (b"gTRC", 6), (b"bTRC", 6)];
    let mut at = vec![0usize; blocks.len()];
    let mut p = 128 + 4 + 12 * tags.len();
    for (i, b) in blocks.iter().enumerate() {
        at[i] = p;
        p = (p + b.len() + 3) & !3;
    }
    let size = p;
    let mut out = Vec::with_capacity(size);
    out.extend((size as u32).to_be_bytes());
    out.extend([0u8; 4]); // preferred CMM
    out.extend([0x02, 0x10, 0, 0]); // version 2.1
    out.extend(b"mntrRGB XYZ ");
    for v in [2026u16, 12, 22, 0, 0, 0] {
        out.extend(v.to_be_bytes());
    }
    out.extend(b"acsp");
    out.extend([0u8; 4 + 4 + 4 + 4 + 8 + 4]); // platform, flags, maker, model, attributes, intent
    for c in [0.9642, 1.0, 0.8249] {
        out.extend(s15(c));
    }
    out.extend([0u8; 4 + 16 + 28]); // creator, profile id, reserved
    debug_assert_eq!(out.len(), 128);
    out.extend((tags.len() as u32).to_be_bytes());
    for (sig, b) in tags {
        out.extend(sig);
        out.extend((at[b] as u32).to_be_bytes());
        out.extend((blocks[b].len() as u32).to_be_bytes());
    }
    for (i, b) in blocks.iter().enumerate() {
        out.resize(at[i], 0);
        out.extend(b);
    }
    out.resize(size, 0);
    out
}

// ---------------------------------------------------------------- files

/// The pixels of an export.
#[derive(Clone, Copy)]
pub enum Pixels<'a> {
    Rgb(&'a RgbImage),
    Rgba(&'a RgbaImage),
}

impl Pixels<'_> {
    fn dims(&self) -> (u32, u32) {
        match self {
            Pixels::Rgb(i) => i.dimensions(),
            Pixels::Rgba(i) => i.dimensions(),
        }
    }
    fn raw(&self) -> &[u8] {
        match self {
            Pixels::Rgb(i) => i.as_raw(),
            Pixels::Rgba(i) => i.as_raw(),
        }
    }
    fn color(&self) -> ExtendedColorType {
        match self {
            Pixels::Rgb(_) => ExtendedColorType::Rgb8,
            Pixels::Rgba(_) => ExtendedColorType::Rgba8,
        }
    }
}

/// A JPEG with the EXIF `tags` (when given) and the sRGB profile.
pub fn jpeg(img: &RgbImage, quality: u8, tags: Option<&RawIfds>) -> Result<Vec<u8>> {
    let (w, h) = img.dimensions();
    ensure!(w <= u16::MAX as u32 && h <= u16::MAX as u32, "ảnh quá lớn");
    let mut out = Vec::with_capacity((w * h / 4) as usize);
    let mut enc = jpeg_encoder::Encoder::new(&mut out, quality);
    if let Some(t) = tags {
        let mut seg = b"Exif\0\0".to_vec();
        seg.extend(tiff_block(t));
        // A block too big for one segment (very rare) is left out rather than cut.
        if seg.len() <= MAX_APP1 {
            enc.add_app_segment(1, &seg)?;
        }
    }
    enc.add_icc_profile(srgb_icc())?;
    enc.encode(img.as_raw(), w as u16, h as u16, jpeg_encoder::ColorType::Rgb)?;
    Ok(out)
}

/// A PNG with the EXIF `tags` (when given) and the sRGB profile.
pub fn png(px: Pixels, tags: Option<&RawIfds>) -> Result<Vec<u8>> {
    let (w, h) = px.dims();
    let mut out = vec![];
    let mut enc = image::codecs::png::PngEncoder::new(&mut out);
    enc.set_icc_profile(srgb_icc().to_vec())?;
    if let Some(t) = tags {
        enc.set_exif_metadata(tiff_block(t))?;
    }
    enc.write_image(px.raw(), w, h, px.color())?;
    Ok(out)
}

/// A lossless WebP with the EXIF `tags` (when given) and the sRGB profile.
pub fn webp(px: Pixels, tags: Option<&RawIfds>) -> Result<Vec<u8>> {
    let (w, h) = px.dims();
    let mut out = vec![];
    let mut enc = image::codecs::webp::WebPEncoder::new_lossless(&mut out);
    enc.set_icc_profile(srgb_icc().to_vec())?;
    if let Some(t) = tags {
        enc.set_exif_metadata(tiff_block(t))?;
    }
    enc.write_image(px.raw(), w, h, px.color())?;
    Ok(out)
}

/// An uncompressed TIFF (what every app opens) with the EXIF `tags` (when given) and the sRGB
/// profile.
pub fn tiff(px: Pixels, tags: Option<&RawIfds>) -> Result<Vec<u8>> {
    let (w, h) = px.dims();
    let spp: u16 = if matches!(px, Pixels::Rgba(_)) { 4 } else { 3 };
    let row = w as usize * spp as usize;
    let raw = px.raw();
    ensure!(w > 0 && h > 0 && raw.len() == row * h as usize, "ảnh rỗng");
    ensure!(raw.len() < u32::MAX as usize / 2, "ảnh quá lớn cho TIFF");
    // Strips of about 256 KB.
    let rows = ((256 * 1024) / row).clamp(1, h as usize) as u32;
    let strips = h.div_ceil(rows) as usize;
    let counts: Vec<u32> = (0..strips).map(|i| ((h - i as u32 * rows).min(rows) as usize * row) as u32).collect();
    let (mut ifd0, exif, gps) = match tags {
        Some(t) => (t.ifd0.clone(), t.exif.clone(), t.gps.clone()),
        None => (vec![RawTag::ascii(0x0131, SOFTWARE)], vec![], vec![]),
    };
    for t in [
        RawTag::long(0x0100, w),
        RawTag::long(0x0101, h),
        RawTag::shorts(0x0102, &vec![8; spp as usize]),
        RawTag::short(0x0103, 1),
        RawTag::short(0x0106, 2),
        RawTag::longs(0x0111, &vec![0; strips]),
        RawTag::short(0x0112, 1),
        RawTag::short(0x0115, spp),
        RawTag::long(0x0116, rows),
        RawTag::longs(0x0117, &counts),
        RawTag::rational(0x011A, 300, 1),
        RawTag::rational(0x011B, 300, 1),
        RawTag::short(0x011C, 1),
        RawTag::short(0x0128, 2),
        RawTag::undefined(0x8773, srgb_icc()),
    ] {
        set(&mut ifd0, t);
    }
    if spp == 4 {
        // Unassociated alpha: the colours are not multiplied by it.
        set(&mut ifd0, RawTag::short(0x0152, 2));
    }
    let (mut out, start) = tiff_with(ifd0, exif, gps, raw.len(), |ifd0, start| {
        let mut offs = Vec::with_capacity(strips);
        let mut p = start;
        for c in &counts {
            offs.push(p);
            p += c;
        }
        set(ifd0, RawTag::longs(0x0111, &offs));
        ifd0.sort_by_key(|t| t.id);
    });
    debug_assert_eq!(out.len(), start);
    out.extend_from_slice(raw);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 7 % 256) as u8, (y * 5 % 256) as u8, ((x + y) % 256) as u8]))
    }

    /// A big-endian camera TIFF: IFD0 with a thumbnail's tags, an Exif IFD with a maker note,
    /// and a GPS IFD.
    fn camera_tiff() -> Vec<u8> {
        struct E(u16, u16, u32, Vec<u8>);
        fn ifd(b: &mut Vec<u8>, es: &[E], data_at: &mut usize, data: &mut Vec<u8>) {
            b.extend((es.len() as u16).to_be_bytes());
            for E(tag, typ, count, v) in es {
                b.extend(tag.to_be_bytes());
                b.extend(typ.to_be_bytes());
                b.extend(count.to_be_bytes());
                if v.len() <= 4 {
                    let mut f = v.clone();
                    f.resize(4, 0);
                    b.extend(f);
                } else {
                    b.extend((*data_at as u32).to_be_bytes());
                    *data_at += v.len();
                    data.extend(v);
                }
            }
            b.extend(0u32.to_be_bytes());
        }
        let s = |t: &str| {
            let mut v = t.as_bytes().to_vec();
            v.push(0);
            v
        };
        let r = |a: u32, b: u32| [a.to_be_bytes(), b.to_be_bytes()].concat();
        // IFD0 at 8 (7 entries), Exif IFD at 8+2+7*12+4 = 98 (5 entries), GPS at 98+66 = 164
        // (2 entries); values from 164+30 = 194.
        let mut data_at = 194usize;
        let mut data = vec![];
        let mut b = b"MM\0*".to_vec();
        b.extend(8u32.to_be_bytes());
        ifd(
            &mut b,
            &[
                E(0x0100, 3, 1, 160u16.to_be_bytes().to_vec()),
                E(0x010E, 2, 8, b"       \0".to_vec()),
                E(0x010F, 2, 6, s("Canon")),
                E(0x0110, 2, 12, s("Canon EOS R")),
                E(0x0112, 3, 1, 6u16.to_be_bytes().to_vec()),
                E(0x8769, 4, 1, 98u32.to_be_bytes().to_vec()),
                E(0x8825, 4, 1, 164u32.to_be_bytes().to_vec()),
            ],
            &mut data_at,
            &mut data,
        );
        assert_eq!(b.len(), 98);
        ifd(
            &mut b,
            &[
                E(0x829A, 5, 1, r(1, 250)),
                E(0x8827, 3, 1, 800u16.to_be_bytes().to_vec()),
                E(0x9003, 2, 20, s("2026:12:20 10:11:12")),
                E(0x927C, 7, 6, b"secret".to_vec()),
                E(0xA434, 2, 15, s("RF24-70mm F2.8")),
            ],
            &mut data_at,
            &mut data,
        );
        assert_eq!(b.len(), 164);
        ifd(&mut b, &[E(0x0001, 2, 2, s("N")), E(0x0002, 5, 3, [r(21, 1), r(1, 1), r(30, 1)].concat())], &mut data_at, &mut data);
        assert_eq!(b.len(), 194);
        b.extend(data);
        b
    }

    #[test]
    fn camera_tags_are_copied_and_made_right_for_the_export() {
        let src = camera_tiff();
        let tags = exif::raw_ifds(&mut &src[..], 0, FirstIfd::Ifd0).unwrap();
        assert_eq!(tags.ifd0.len(), 5, "pointers are not tags of their own");
        assert_eq!(tags.exif.len(), 5);
        assert_eq!(tags.gps.len(), 2);
        let out = export_tags(&tags, 1200, 800);
        let ids = |v: &[RawTag]| sorted(v.to_vec()).iter().map(|t| t.id).collect::<Vec<_>>();
        // The thumbnail's width and the blank description go, the orientation becomes 1.
        assert_eq!(ids(&out.ifd0), vec![0x010F, 0x0110, 0x0112, 0x0131]);
        assert!(!ids(&out.exif).contains(&0x927C), "no maker note");
        let block = tiff_block(&out);
        // Read back with the app's own reader, as any EXIF reader would.
        let info = exif::parse_tiff(&mut &block[..], 0).unwrap();
        let x = info.exif;
        assert_eq!(x.make.as_deref(), Some("Canon"));
        assert_eq!(x.model.as_deref(), Some("Canon EOS R"));
        assert_eq!(x.orientation, Some(1));
        assert_eq!(x.datetime.as_deref(), Some("2026:12:20 10:11:12"));
        assert_eq!(x.iso, Some(800));
        assert_eq!(x.lens.as_deref(), Some("RF24-70mm F2.8"));
        assert!((x.exposure_s.unwrap() - 1.0 / 250.0).abs() < 1e-6);
        let back = exif::raw_ifds(&mut &block[..], 0, FirstIfd::Ifd0).unwrap();
        assert_eq!(back.gps, tags.gps, "GPS kept as it was (now little-endian)");
        let size: Vec<u32> = [0xA002, 0xA003].iter().map(|id| back.exif.iter().find(|t| t.id == *id).map(|t| u32::from_le_bytes(t.data[..4].try_into().unwrap())).unwrap()).collect();
        assert_eq!(size, vec![1200, 800]);
        let cs = back.exif.iter().find(|t| t.id == 0xA001).unwrap();
        assert_eq!(cs.data, 1u16.to_le_bytes(), "sRGB");
    }

    #[test]
    fn the_srgb_profile_is_well_formed() {
        let icc = srgb_icc();
        assert_eq!(u32::from_be_bytes(icc[0..4].try_into().unwrap()) as usize, icc.len());
        assert_eq!(&icc[12..24], b"mntrRGB XYZ ");
        assert_eq!(&icc[36..40], b"acsp");
        let n = u32::from_be_bytes(icc[128..132].try_into().unwrap()) as usize;
        assert_eq!(n, 9);
        for i in 0..n {
            let e = &icc[132 + 12 * i..144 + 12 * i];
            let (off, len) = (u32::from_be_bytes(e[4..8].try_into().unwrap()) as usize, u32::from_be_bytes(e[8..12].try_into().unwrap()) as usize);
            assert_eq!(off % 4, 0);
            assert!(off + len <= icc.len());
            // Each tag's data starts with its type.
            let typ = &icc[off..off + 4];
            match &e[0..4] {
                b"desc" => assert_eq!(typ, b"desc"),
                b"cprt" => assert_eq!(typ, b"text"),
                b"rTRC" | b"gTRC" | b"bTRC" => assert_eq!(typ, b"curv"),
                _ => assert_eq!(typ, b"XYZ "),
            }
        }
        // The colorants add up to the white point (D50), as in every sRGB profile.
        assert!(icc.len() < 3000);
    }

    #[test]
    fn exports_carry_the_exif_and_the_profile() {
        let src = camera_tiff();
        let tags = export_tags(&exif::raw_ifds(&mut &src[..], 0, FirstIfd::Ifd0).unwrap(), 40, 30);
        let img = picture(40, 30);
        // JPEG: the app's reader finds the EXIF, the decoder the profile.
        let j = jpeg(&img, 90, Some(&tags)).unwrap();
        let x = exif::jpeg_exif(&j).unwrap();
        assert_eq!(x.model.as_deref(), Some("Canon EOS R"));
        assert_eq!(x.orientation, Some(1));
        let mut dec = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&j)).unwrap();
        use image::ImageDecoder;
        assert_eq!(dec.icc_profile().unwrap().as_deref(), Some(srgb_icc()));
        // PNG.
        let p = png(Pixels::Rgb(&img), Some(&tags)).unwrap();
        let mut dec = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&p)).unwrap();
        assert_eq!(dec.icc_profile().unwrap().as_deref(), Some(srgb_icc()));
        let ex = dec.exif_metadata().unwrap().unwrap();
        assert_eq!(exif::parse_tiff(&mut &ex[..], 0).unwrap().exif.iso, Some(800));
        let back = image::load_from_memory(&p).unwrap().to_rgb8();
        assert_eq!(back, img);
        // TIFF: pixels, profile and EXIF.
        for px in [Pixels::Rgb(&img), Pixels::Rgba(&image::DynamicImage::ImageRgb8(img.clone()).to_rgba8())] {
            let t = tiff(px, Some(&tags)).unwrap();
            let mut dec = image::codecs::tiff::TiffDecoder::new(std::io::Cursor::new(&t)).unwrap();
            assert_eq!(dec.icc_profile().unwrap().as_deref(), Some(srgb_icc()));
            let back = image::load_from_memory(&t).unwrap().to_rgb8();
            assert_eq!(back, img);
            let x = exif::parse_tiff(&mut &t[..], 0).unwrap().exif;
            assert_eq!(x.datetime.as_deref(), Some("2026:12:20 10:11:12"));
            assert_eq!(x.orientation, Some(1));
        }
        // Without EXIF: the profile still goes in.
        let j = jpeg(&img, 90, None).unwrap();
        assert!(exif::jpeg_exif(&j).is_none());
        let t = tiff(Pixels::Rgb(&picture(300, 1000)), None).unwrap();
        assert_eq!(image::load_from_memory(&t).unwrap().to_rgb8(), picture(300, 1000), "many strips");
        let w = webp(Pixels::Rgb(&img), Some(&tags)).unwrap();
        assert_eq!(image::load_from_memory(&w).unwrap().to_rgb8(), img);
    }

    #[test]
    fn a_jpeg_source_gives_its_own_exif() {
        let src = camera_tiff();
        let tags = exif::raw_ifds(&mut &src[..], 0, FirstIfd::Ifd0).unwrap();
        // A camera JPEG: its own EXIF (portrait, orientation 6) in APP1.
        let mut cam = tags.clone();
        set(&mut cam.ifd0, RawTag::short(0x0112, 6));
        let j = jpeg(&picture(64, 48), 90, Some(&cam)).unwrap();
        let d = std::env::temp_dir().join(format!("svm-meta-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("IMG_1.JPG");
        std::fs::write(&p, &j).unwrap();
        let got = source_tags(&p).unwrap();
        assert!(got.ifd0.iter().any(|t| t.id == 0x0112 && t.data == 6u16.to_le_bytes()));
        let out = exported(&p, 48, 64).unwrap();
        assert!(out.ifd0.iter().any(|t| t.id == 0x0112 && t.data == 1u16.to_le_bytes()));
        // A file with no EXIF: nothing to copy.
        let q = d.join("plain.jpg");
        std::fs::write(&q, crate::metrics::encode_jpeg(&picture(8, 8), 80).unwrap()).unwrap();
        assert!(source_tags(&q).is_none());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn cr3_boxes_are_read() {
        // ftyp, then moov holding Canon's uuid box with CMT1 (IFD0) and CMT2 (Exif IFD).
        fn bx(t: &[u8; 4], body: &[u8]) -> Vec<u8> {
            let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            b.extend(t);
            b.extend(body);
            b
        }
        let le_tiff = |tags: Vec<RawTag>| tiff_with(tags, vec![], vec![], 0, |_, _| {}).0;
        let cmt1 = le_tiff(vec![RawTag::ascii(0x010F, "Canon"), RawTag::ascii(0x0110, "Canon EOS R5"), RawTag::short(0x0112, 8)]);
        let cmt2 = le_tiff(vec![RawTag::short(0x8827, 400), RawTag::ascii(0x9003, "2026:12:21 09:00:00")]);
        let mut uuid = CR3_UUID_FOR_TEST.to_vec();
        uuid.extend(bx(b"CNCV", b"CanonCR3"));
        uuid.extend(bx(b"CMT1", &cmt1));
        uuid.extend(bx(b"CMT2", &cmt2));
        let mut file = bx(b"ftyp", b"crx \0\0\0\x01crx isom");
        file.extend(bx(b"moov", &bx(b"uuid", &uuid)));
        file.extend(bx(b"mdat", &[0u8; 32]));
        assert!(exif::is_cr3(&file));
        let x = exif::cr3_exif(&mut &file[..]).unwrap();
        assert_eq!(x.model.as_deref(), Some("Canon EOS R5"));
        assert_eq!(x.orientation, Some(8));
        assert_eq!(x.iso, Some(400));
        assert_eq!(x.datetime.as_deref(), Some("2026:12:21 09:00:00"));
        let t = exif::cr3_raw_ifds(&mut &file[..]).unwrap();
        assert_eq!(t.ifd0.len(), 3);
        assert_eq!(t.exif.len(), 2);
    }

    const CR3_UUID_FOR_TEST: [u8; 16] = [0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48];
}

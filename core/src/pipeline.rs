//! A culling session: scan a folder, analyse every shot in parallel (with a cache so reopening a
//! folder is instant), decide, learn and export. Shared by the CLI and the desktop app.

use crate::analyze::{self, Analysis, Analyzer};
use crate::cull::{self, Decision, Settings, Verdict};
use crate::export::{self, Entry, ExportOptions, ExportReport};
use crate::learn::{Profile, Sample};
use crate::options::{self, Suggestion};
use anyhow::Result;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub path: PathBuf,
    pub files: Vec<PathBuf>,
    pub analysis: Option<Analysis>,
    pub error: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Cache {
    /// key: path|size|mtime
    entries: HashMap<String, Analysis>,
}

/// Bump when the analysis measures something new, so cached results are redone once.
const ANALYSIS_VERSION: u32 = 10;

fn cache_key(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("v{ANALYSIS_VERSION}|{}|{}|{}", p.display(), m.len(), t))
}

/// Analyses kept in a work folder's cache, by photo path, whatever version measured them (an
/// older one lacks the newest measurements, nothing more). Entries that no longer read are skipped.
pub fn cached_analyses(work: &Path) -> HashMap<String, Analysis> {
    #[derive(Deserialize)]
    struct Raw {
        entries: HashMap<String, serde_json::Value>,
    }
    let Some(raw) = std::fs::read(work.join("cache.json")).ok().and_then(|b| serde_json::from_slice::<Raw>(&b).ok()) else {
        return HashMap::new();
    };
    let mut best: HashMap<String, (u32, Analysis)> = HashMap::new();
    for (k, v) in raw.entries {
        // "v<version>|<path>|<size>|<mtime>"; the path itself may hold '|'.
        let Some((ver, rest)) = k.split_once('|') else { continue };
        let ver: u32 = ver.trim_start_matches('v').parse().unwrap_or(0);
        let mut parts = rest.rsplitn(3, '|');
        let (Some(_mtime), Some(_size), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        if best.get(path).is_some_and(|(v0, _)| *v0 >= ver) {
            continue;
        }
        if let Ok(a) = serde_json::from_value::<Analysis>(v) {
            best.insert(path.to_string(), (ver, a));
        }
    }
    best.into_iter().map(|(k, (_, a))| (k, a)).collect()
}

/// Working folder for one source folder inside the app's data folder.
pub fn work_dir(data_dir: &Path, source: &Path) -> PathBuf {
    let h = crc32fast::hash(source.to_string_lossy().as_bytes());
    data_dir.join("sessions").join(format!("{h:08x}"))
}

/// Threads to use: leave one core for the UI on small machines.
pub fn threads() -> usize {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    if n <= 2 {
        n
    } else {
        n - 1
    }
}

pub struct Progress<'a> {
    pub on_step: &'a (dyn Fn(usize, usize, &str) + Sync),
    pub cancel: &'a AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Timing {
    pub photos: usize,
    pub seconds: f32,
    pub per_photo_ms: f32,
    pub from_cache: usize,
}

pub fn analyze_all(source: &Path, recursive: bool, analyzer: &Analyzer, work: Option<&Path>, p: &Progress) -> Result<(Vec<Item>, Timing)> {
    let groups = analyze::collect(source, recursive)?;
    analyze_groups(groups, analyzer, work, p, "Đang phân tích ảnh")
}

/// Shots found in some sources, grouped by the folder whose cache they use.
pub type Parts = Vec<(PathBuf, Vec<(PathBuf, Vec<PathBuf>)>)>;

/// A source that is one photo (not a folder): a picture file, or a missing path that looks like one.
pub fn is_single_photo(p: &Path) -> bool {
    !p.is_dir() && crate::preview::is_supported(p)
}

/// Every shot of a session's sources (whole folders and photos picked one by one), split by the
/// folder whose cache it uses: a folder its own, a single photo the folder it sits in (opening
/// that folder later is then instant too). A shot found twice counts once, where it is found
/// first: the same path, or the same file name and size (a copy in another folder). Sources that
/// no longer exist are skipped.
pub fn collect_sources(sources: &[PathBuf], recursive: bool) -> Result<Parts> {
    let mut parts: Parts = vec![];
    fn add(parts: &mut Parts, home: PathBuf, groups: Vec<(PathBuf, Vec<PathBuf>)>) {
        match parts.iter_mut().find(|(h, _)| *h == home) {
            Some((_, g)) => g.extend(groups),
            None => parts.push((home, groups)),
        }
    }
    let mut singles = vec![];
    for s in sources {
        if s.is_dir() {
            add(&mut parts, s.clone(), analyze::collect(s, recursive)?);
        } else if s.is_file() {
            singles.push(s.clone());
        }
    }
    for g in analyze::collect_files(&singles) {
        let home = g.0.parent().map(Path::to_path_buf).unwrap_or_default();
        add(&mut parts, home, vec![g]);
    }
    let mut seen = std::collections::HashSet::new();
    let mut copies = std::collections::HashSet::new();
    for (_, groups) in parts.iter_mut() {
        groups.retain(|(p, _)| {
            if !seen.insert(p.clone()) {
                return false;
            }
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            size == 0 || copies.insert((name, size))
        });
    }
    parts.retain(|(_, g)| !g.is_empty());
    Ok(parts)
}

/// Analyse every source of a session in one go (see [`collect_sources`]), each part with the
/// cache and thumbnails of its own work folder under `data_dir`. Progress counts all the shots.
pub fn analyze_sources(sources: &[PathBuf], recursive: bool, analyzer: &mut Analyzer, data_dir: &Path, p: &Progress) -> Result<(Vec<Item>, Timing)> {
    let t0 = Instant::now();
    let parts = collect_sources(sources, recursive)?;
    let total: usize = parts.iter().map(|(_, g)| g.len()).sum();
    let (mut items, mut hits, mut base) = (vec![], 0, 0);
    for (home, groups) in parts {
        let work = work_dir(data_dir, &home);
        let thumbs = work.join("thumbs");
        std::fs::create_dir_all(&thumbs)?;
        analyzer.thumbs_dir = Some(thumbs);
        let n = groups.len();
        let step = move |k: usize, _: usize, stage: &str| (p.on_step)(base + k, total, stage);
        let part = Progress { on_step: &step, cancel: p.cancel };
        let (mut got, t) = analyze_groups(groups, analyzer, Some(&work), &part, "Đang phân tích ảnh")?;
        hits += t.from_cache;
        items.append(&mut got);
        base += n;
    }
    items.sort_by(|a, b| a.path.cmp(&b.path));
    let secs = t0.elapsed().as_secs_f32();
    let timing = Timing { photos: total, seconds: secs, per_photo_ms: if total > 0 { secs * 1000.0 / total as f32 } else { 0.0 }, from_cache: hits };
    Ok((items, timing))
}

/// Analyse shots already grouped by [`analyze::collect`], `stage` names the work in progress.
pub fn analyze_groups(groups: Vec<(PathBuf, Vec<PathBuf>)>, analyzer: &Analyzer, work: Option<&Path>, p: &Progress, stage: &str) -> Result<(Vec<Item>, Timing)> {
    let t0 = Instant::now();
    let cache_file = work.map(|w| w.join("cache.json"));
    let cache: Cache = cache_file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let done = AtomicUsize::new(0);
    let hits = AtomicUsize::new(0);
    let total = groups.len();
    (p.on_step)(0, total, stage);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads()).build()?;
    let items: Vec<Item> = pool.install(|| {
        groups
            .into_par_iter()
            .enumerate()
            .map(|(i, (path, files))| {
                if p.cancel.load(Ordering::Relaxed) {
                    return Item { path, files, analysis: None, error: Some("Đã dừng".into()) };
                }
                let key = cache_key(&path);
                let cached = key.as_ref().and_then(|k| cache.entries.get(k)).filter(|a| a.thumb.as_ref().is_none_or(|t| t.exists()));
                let res = match cached {
                    Some(a) => {
                        hits.fetch_add(1, Ordering::Relaxed);
                        let mut a = a.clone();
                        a.files = files.clone();
                        analyzer.top_up_clip(&mut a);
                        Ok(a)
                    }
                    None => analyzer.analyze(&path, files.clone(), i),
                };
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                (p.on_step)(n, total, stage);
                match res {
                    Ok(mut a) => {
                        // Read fresh every time: stars may be added in Lightroom after analysis.
                        let r = crate::rating::read(if files.is_empty() { std::slice::from_ref(&path) } else { &files });
                        a.stars = r.stars;
                        a.protected = r.protected;
                        Item { path, files, analysis: Some(a), error: None }
                    }
                    Err(e) => Item { path, files, analysis: None, error: Some(format!("{e:#}")) },
                }
            })
            .collect()
    });
    if let Some(f) = cache_file {
        let mut c = cache;
        c.entries.retain(|k, _| k.starts_with(&format!("v{ANALYSIS_VERSION}|")));
        for it in &items {
            if let (Some(a), Some(k)) = (&it.analysis, cache_key(&it.path)) {
                c.entries.insert(k, a.clone());
            }
        }
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&f, serde_json::to_vec(&c)?);
    }
    let secs = t0.elapsed().as_secs_f32();
    let timing = Timing { photos: total, seconds: secs, per_photo_ms: if total > 0 { secs * 1000.0 / total as f32 } else { 0.0 }, from_cache: hits.into_inner() };
    Ok((items, timing))
}

pub fn decide(items: &[Item], settings: &Settings, profile: Option<&Profile>) -> Vec<Verdict> {
    let refs: Vec<Option<&Analysis>> = items.iter().map(|i| i.analysis.as_ref()).collect();
    cull::cull(&refs, settings, profile)
}

pub fn suggestions(items: &[Item], source: &Path) -> Vec<Suggestion> {
    let refs: Vec<&Analysis> = items.iter().filter_map(|i| i.analysis.as_ref()).collect();
    options::suggest(&refs, Some(source))
}

/// Keep manual choices (keyed by file path) across re-culls with new settings.
pub fn apply_overrides(verdicts: &mut [Verdict], items: &[Item], overrides: &HashMap<String, Decision>) {
    for (v, it) in verdicts.iter_mut().zip(items) {
        if let Some(d) = overrides.get(&it.path.display().to_string()) {
            cull::set_manual(v, *d);
        }
    }
}

/// Every analysed photo becomes a training sample: kept = Sơn's final "Đã chọn".
pub fn training_samples(items: &[Item], verdicts: &[Verdict]) -> Vec<Sample> {
    items
        .iter()
        .zip(verdicts)
        .filter_map(|(it, v)| {
            let a = it.analysis.as_ref()?;
            let mut x = Sample::new(it.path.display().to_string(), a, v.decision.keep(), v.ai_decision.keep(), v.overridden);
            // Frames of one shot: which one Sơn kept teaches the AI how he chooses in a burst.
            x.series = series_tag(items, verdicts, v.idx);
            Some(x)
        })
        .collect()
}

/// Name shared by the frames of one series in the learned samples: the path of its first frame
/// (the best frame changes as Sơn chooses; the first one does not).
pub fn series_tag(items: &[Item], verdicts: &[Verdict], idx: usize) -> Option<String> {
    let b = verdicts.get(idx)?.series?;
    let first = verdicts.iter().filter(|x| x.series == Some(b)).map(|x| x.idx).min()?;
    items.get(first).map(|it| it.path.display().to_string())
}

pub fn export_all(_source: &Path, items: &[Item], verdicts: &[Verdict], marks: &HashMap<String, crate::xmp::Mark>, out_dir: &Path, opts: &ExportOptions, p: &Progress) -> Result<ExportReport> {
    let parts = crate::xmp::part_starts(verdicts);
    let entries: Vec<Entry> = items
        .iter()
        .zip(verdicts)
        .map(|(it, v)| Entry {
            files: &it.files,
            analysis: it.analysis.as_ref(),
            verdict: v,
            meta: Some(crate::xmp::meta_for(v, it.analysis.as_ref(), marks.get(&it.path.display().to_string()), parts.get(&v.moment).copied())),
        })
        .collect();
    export::export(&entries, out_dir, opts, &|n, t| (p.on_step)(n, t, "Đang xuất ảnh"), p.cancel)
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GatherReport {
    pub dir: PathBuf,
    pub photos: usize,
    /// Files copied now.
    pub files: usize,
    /// Files already there, identical (an earlier run).
    pub skipped: usize,
    pub bytes: u64,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct XmpReport {
    /// Sidecars written (RAW photos only: Lightroom reads no sidecar for a JPEG).
    pub written: usize,
    /// Photos with no RAW file, skipped.
    pub skipped_jpeg: usize,
    pub errors: Vec<String>,
}

/// Write stars, labels and keywords into the `.xmp` sidecar beside every RAW of the session, so
/// Lightroom / Capture One importing the folder see the culling. Only sidecars are written
/// (Lightroom's own edits in them kept); the RAW files are never opened for writing.
pub fn write_xmp_beside(items: &[Item], verdicts: &[Verdict], marks: &HashMap<String, crate::xmp::Mark>, p: &Progress) -> XmpReport {
    let parts = crate::xmp::part_starts(verdicts);
    let mut rep = XmpReport::default();
    let total = items.len();
    for (n, (it, v)) in items.iter().zip(verdicts).enumerate() {
        if p.cancel.load(Ordering::Relaxed) {
            rep.errors.push("Đã dừng theo yêu cầu".into());
            break;
        }
        (p.on_step)(n, total, "Đang ghi XMP");
        let Some(raw) = it.files.iter().find(|f| crate::preview::is_raw(f)) else {
            rep.skipped_jpeg += 1;
            continue;
        };
        let meta = crate::xmp::meta_for(v, it.analysis.as_ref(), marks.get(&it.path.display().to_string()), parts.get(&v.moment).copied());
        match crate::xmp::write_sidecar(raw, &meta) {
            Ok(_) => rep.written += 1,
            Err(e) => rep.errors.push(format!("{e:#}")),
        }
    }
    (p.on_step)(total, total, "Đang ghi XMP");
    rep
}

/// Marker left in a copy folder so later scans of the source folder skip it.
pub const COPY_MARKER: &str = ".sonvu-anh-chon";

/// Copy the selected photos (RAW + JPEG twin + XMP, byte for byte, checksum-verified) into a
/// sub-folder of the source folder. The originals are not touched.
pub fn gather_selected(source: &Path, items: &[Item], verdicts: &[Verdict], sub: &str, p: &Progress) -> Result<GatherReport> {
    let sub = sub.trim().trim_matches(['/', '\\']);
    anyhow::ensure!(!sub.is_empty() && !sub.contains("..") && !sub.contains(['/', '\\', ':']), "Tên thư mục không hợp lệ");
    let dir = source.join(sub);
    std::fs::create_dir_all(&dir)?;
    let _ = std::fs::write(dir.join(COPY_MARKER), "Thư mục ảnh chọn do Son Vu Media chép ra, không phân tích lại.\n");
    let mut rep = GatherReport { dir: dir.clone(), ..Default::default() };
    let chosen: Vec<&Item> = items.iter().zip(verdicts).filter(|(it, v)| v.decision == Decision::Selected && !it.path.starts_with(&dir)).map(|(it, _)| it).collect();
    let total = chosen.len();
    for (n, it) in chosen.into_iter().enumerate() {
        if p.cancel.load(Ordering::Relaxed) {
            rep.errors.push("Đã dừng theo yêu cầu".into());
            break;
        }
        (p.on_step)(n, total, "Đang chép ảnh đã chọn vào thư mục con");
        // Straight into the folder, whatever sub-folder of the show the photo was in.
        let target = dir.clone();
        let mut copied_any = false;
        for f in &it.files {
            let name = f.file_name().unwrap_or_default();
            let mut dst = target.join(name);
            // Same name but a different file already there: keep both.
            let mut k = 2;
            while dst.exists() && !same_file_content(f, &dst) {
                let stem = f.file_stem().unwrap_or_default().to_string_lossy();
                let ext = f.extension().map(|x| format!(".{}", x.to_string_lossy())).unwrap_or_default();
                dst = target.join(format!("{stem}_{k}{ext}"));
                k += 1;
            }
            match export::copy_verified(f, &dst) {
                Ok(Some(b)) => {
                    rep.files += 1;
                    rep.bytes += b;
                    copied_any = true;
                }
                Ok(None) => {
                    rep.skipped += 1;
                    copied_any = true;
                }
                Err(e) => rep.errors.push(format!("{e:#}")),
            }
        }
        rep.photos += copied_any as usize;
    }
    (p.on_step)(total, total, "Đang chép ảnh đã chọn vào thư mục con");
    Ok(rep)
}

fn same_file_content(a: &Path, b: &Path) -> bool {
    matches!((export::crc_file(a), export::crc_file(b)), (Ok(x), Ok(y)) if x == y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_selected_shots_with_their_twins_and_keeps_originals() {
        let t = tempfile::tempdir().unwrap();
        let src = t.path().join("Cuoi");
        std::fs::create_dir_all(src.join("Cam2")).unwrap();
        let raw = src.join("Cam2/DSC_1.NEF");
        let jpg = src.join("Cam2/DSC_1.JPG");
        let other = src.join("DSC_9.JPG");
        for (p, b) in [(&raw, &b"raw"[..]), (&jpg, b"jpg"), (&other, b"x")] {
            std::fs::write(p, b).unwrap();
        }
        let items = vec![
            Item { path: jpg.clone(), files: vec![jpg.clone(), raw.clone()], analysis: None, error: None },
            Item { path: other.clone(), files: vec![other.clone()], analysis: None, error: None },
        ];
        let refs: Vec<Option<&Analysis>> = vec![None, None];
        let mut v = cull::cull(&refs, &Settings::default(), None);
        cull::set_manual(&mut v[0], Decision::Selected);
        let cancel = AtomicBool::new(false);
        let p = Progress { on_step: &|_, _, _| {}, cancel: &cancel };
        let r = gather_selected(&src, &items, &v, "Anh-da-chon", &p).unwrap();
        assert_eq!((r.photos, r.files), (1, 2), "{:?}", r.errors);
        assert_eq!(std::fs::read(src.join("Anh-da-chon/DSC_1.NEF")).unwrap(), b"raw");
        assert!(raw.exists() && jpg.exists() && other.exists(), "originals stay");
        // Again: nothing new to copy, no duplicates.
        let r = gather_selected(&src, &items, &v, "Anh-da-chon", &p).unwrap();
        assert_eq!((r.files, r.skipped), (0, 2));
        // The copy folder is not analysed again.
        let groups = crate::analyze::collect(&src, true).unwrap();
        assert!(groups.iter().all(|(p, _)| !p.starts_with(src.join("Anh-da-chon"))));
        assert!(gather_selected(&src, &items, &v, "../x", &p).is_err());
    }

    #[test]
    fn a_session_holds_several_folders_and_single_photos() {
        let t = tempfile::tempdir().unwrap();
        let d = t.path();
        let put = |rel: &str, bytes: &[u8]| {
            let p = d.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let a = put("show/Cam1/A.JPG", b"a-jpeg");
        put("show/Cam1/A.NEF", b"a-raw");
        put("show/Cam1/A.xmp", b"x");
        let b = put("show/Cam2/B.JPG", b"b-jpeg");
        let c_raw = put("le/C.CR3", b"c-raw");
        let c = put("le/C.JPG", b"c-jpeg");
        let notes = put("le/ghi chu.txt", b"n");
        let e = put("le/E.JPG", b"e-jpeg");
        put("le/F.JPG", b"f-jpeg");
        // The same photo copied into another folder.
        put("chep/A.JPG", b"a-jpeg");

        // A single photo brings its twins along; files that aren't pictures are left out.
        let g = analyze::collect_files(&[c_raw.clone(), notes, e.clone()]);
        assert_eq!(g, vec![(c.clone(), vec![c_raw.clone(), c.clone()]), (e.clone(), vec![e.clone()])]);

        let sources = vec![d.join("show/Cam1"), d.join("show/Cam2"), c_raw.clone(), d.join("chep"), a.clone(), d.join("mat roi")];
        let parts = collect_sources(&sources, true).unwrap();
        let homes: Vec<&PathBuf> = parts.iter().map(|(h, _)| h).collect();
        assert_eq!(homes, vec![&d.join("show/Cam1"), &d.join("show/Cam2"), &d.join("le")], "the copy and the missing folder add nothing");
        let mains: Vec<&PathBuf> = parts.iter().flat_map(|(_, g)| g.iter().map(|(p, _)| p)).collect();
        assert_eq!(mains, vec![&a, &b, &c], "each shot once");
        assert_eq!(parts[0].1[0].1.len(), 3, "RAW, JPEG and XMP of A together");
        assert!(is_single_photo(&c_raw) && is_single_photo(&d.join("mat/IMG_1.JPG")) && !is_single_photo(&d.join("show")));
    }

    #[test]
    fn moves_read_only_files_and_keeps_the_mark() {
        let t = tempfile::tempdir().unwrap();
        let a = t.path().join("a.JPG");
        std::fs::write(&a, b"protected shot").unwrap();
        let mut p = std::fs::metadata(&a).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(&a, p).unwrap();
        std::fs::create_dir(t.path().join("sub")).unwrap();
        let b = t.path().join("sub/a.JPG");
        export::move_verified(&a, &b).unwrap();
        assert!(!a.exists());
        assert_eq!(std::fs::read(&b).unwrap(), b"protected shot");
        assert!(std::fs::metadata(&b).unwrap().permissions().readonly());
    }
}

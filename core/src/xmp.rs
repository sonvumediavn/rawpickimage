//! `.xmp` sidecars that Lightroom, Camera Raw, Bridge and Capture One read: the stars
//! (`xmp:Rating`, −1 = rejected), the colour label (`xmp:Label`) and keywords
//! (`lr:hierarchicalSubject` and the flat `dc:subject`).
//!
//! A sidecar written by Lightroom holds the photo's whole edit, so it is never rebuilt: only
//! these fields are replaced, everything else stays byte for byte. Keywords the photographer
//! typed are kept; only the ones this app wrote before (under [`ROOT`]) are swapped.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Top of the keyword tree this app writes: «Son Vu Media|Đã chọn», «Son Vu Media|Cảnh|…».
pub const ROOT: &str = "Son Vu Media";
/// The app's name before 2026-12-12: keywords under it are ours too (swapped, never doubled).
const OLD_ROOT: &str = "SonVu Raw Pick";

const NS_XMP: &str = "http://ns.adobe.com/xap/1.0/";
const NS_LR: &str = "http://ns.adobe.com/lightroom/1.0/";
const NS_DC: &str = "http://purl.org/dc/elements/1.1/";

/// Colour labels as Lightroom names them (Capture One reads the same words).
pub const LABELS: [&str; 5] = ["Red", "Yellow", "Green", "Blue", "Purple"];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meta {
    /// 1–5 stars, 0 none, −1 rejected. `None` leaves the sidecar's rating alone.
    pub rating: Option<i8>,
    /// Colour label; `Some("")` removes it, `None` leaves it alone.
    pub label: Option<String>,
    /// Keyword paths under [`ROOT`], parts joined with `|` (e.g. `"Cảnh|Phát biểu"`).
    pub keywords: Vec<String>,
    /// The app owns the stars and label of a sidecar it wrote before: there a `None` rating
    /// becomes 0 and a `None` label is removed, so stars or a reject cleared in the app do not
    /// stay behind. A sidecar the app never wrote keeps Lightroom's own stars and label.
    pub replace_ours: bool,
}

/// What a sidecar (or the XMP packet inside a RAW/JPEG) says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Read {
    pub rating: Option<i8>,
    pub label: Option<String>,
    pub hierarchical: Vec<String>,
}

/// Stars and colour label the photographer gave inside the app (keys 1–5 and 6–9).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Mark {
    /// 0–5.
    pub stars: u8,
    /// One of [`LABELS`].
    pub label: Option<String>,
}

impl Mark {
    pub fn is_empty(&self) -> bool {
        self.stars == 0 && self.label.is_none()
    }
}

/// «14:32» from the timeline's seconds (camera clock, counted from 2000-01-01).
fn clock(t: f64) -> String {
    let d = (t.rem_euclid(86_400.0)) as u32;
    format!("{:02}:{:02}", d / 3600, d / 60 % 60)
}

/// What to write for one photo: the stars given in the app (else those from the camera, −1 when
/// rejected), its label, and keywords for the decision, kind of photo, AI score and the part of
/// the event it belongs to («Đoạn 03 · 14:32», by time; rename the part in Lightroom).
pub fn meta_for(v: &crate::cull::Verdict, a: Option<&crate::analyze::Analysis>, mark: Option<&Mark>, part_start: Option<f64>) -> Meta {
    use crate::cull::Decision;
    let stars = mark.map(|m| m.stars).filter(|&s| s > 0).or_else(|| a.map(|a| a.stars).filter(|&s| s > 0));
    let rating = match (stars, v.decision) {
        (Some(s), _) => Some(s.min(5) as i8),
        (None, Decision::Rejected(_)) => Some(-1),
        (None, _) => None,
    };
    let mut keywords = vec![match v.decision {
        Decision::Selected => "Đã chọn".to_string(),
        Decision::Review => "Cần xem lại".to_string(),
        Decision::Rejected(r) => format!("Bị loại|{}", r.label()),
    }];
    if a.is_some() {
        keywords.push(format!("Cảnh|{}", v.scene.label()));
        keywords.push(format!("Điểm AI|{} điểm", v.score.floor().clamp(0.0, 10.0) as u8));
    }
    if let Some(t) = part_start {
        keywords.push(format!("Đoạn sự kiện|Đoạn {:02} · {}", v.moment + 1, clock(t)));
    }
    Meta { rating, label: mark.map(|m| m.label.clone().unwrap_or_default()), keywords, replace_ours: true }
}

/// When each part of the event (`Verdict::moment`) starts.
pub fn part_starts(verdicts: &[crate::cull::Verdict]) -> std::collections::HashMap<usize, f64> {
    let mut m = std::collections::HashMap::new();
    for v in verdicts {
        if let Some(t) = v.time {
            let e = m.entry(v.moment).or_insert(t);
            if t < *e {
                *e = t;
            }
        }
    }
    m
}

/// The sidecar Lightroom pairs with `photo`: same folder, same name, `.xmp`.
pub fn sidecar_for(photo: &Path) -> PathBuf {
    photo.with_extension("xmp")
}

/// Read the fields this module writes.
pub fn read(x: &str) -> Read {
    Read {
        rating: field(x, "xmp:Rating").and_then(|v| v.trim().parse::<f32>().ok()).map(|v| v.round().clamp(-1.0, 5.0) as i8),
        label: field(x, "xmp:Label").map(|v| unescape(&v)).filter(|v| !v.is_empty()),
        hierarchical: bag_items(x, "lr:hierarchicalSubject"),
    }
}

/// Read a sidecar from disk (none = all empty).
pub fn read_file(p: &Path) -> Read {
    std::fs::read(p).map(|b| read(&String::from_utf8_lossy(&b))).unwrap_or_default()
}

/// `existing` with `m` written in (a new packet when there is none).
pub fn merge(existing: Option<&str>, m: &Meta) -> String {
    let base = existing.filter(|x| x.contains("<rdf:Description")).map(str::to_string).unwrap_or_else(empty_packet);
    let mut x = base;
    // Old keywords of ours (their leaves sit in dc:subject too).
    let old_h = bag_items(&x, "lr:hierarchicalSubject");
    let ours = |k: &str| [ROOT, OLD_ROOT].iter().any(|r| k == *r || k.strip_prefix(r).is_some_and(|t| t.starts_with('|')));
    let ours_before: Vec<&String> = old_h.iter().filter(|k| ours(k)).collect();
    let own = m.replace_ours && !ours_before.is_empty();
    let rating = m.rating.or(own.then_some(0));
    let label = m.label.clone().or_else(|| own.then(String::new));
    let old_leaves: Vec<String> = ours_before.iter().filter_map(|k| k.rsplit('|').next().map(str::to_string)).collect();
    let mut hier: Vec<String> = old_h.iter().filter(|k| !ours_before.contains(k)).cloned().collect();
    let mut flat: Vec<String> = bag_items(&x, "dc:subject").into_iter().filter(|k| !old_leaves.contains(k)).collect();
    for k in &m.keywords {
        let full = format!("{ROOT}|{k}");
        if !hier.contains(&full) {
            hier.push(full);
        }
        if let Some(leaf) = k.rsplit('|').next().filter(|l| !l.is_empty()) {
            if !flat.iter().any(|f| f == leaf) {
                flat.push(leaf.to_string());
            }
        }
    }

    if let Some(r) = rating {
        x = remove_field(&x, "xmp:Rating");
        x = add_attr(&x, "xmp:Rating", &r.clamp(-1, 5).to_string());
    }
    if let Some(l) = &label {
        x = remove_field(&x, "xmp:Label");
        if !l.is_empty() {
            x = add_attr(&x, "xmp:Label", l);
        }
    }
    x = remove_element(&x, "lr:hierarchicalSubject");
    x = remove_element(&x, "dc:subject");
    let mut children = String::new();
    if !flat.is_empty() {
        children.push_str(&bag("dc:subject", &flat));
    }
    if !hier.is_empty() {
        children.push_str(&bag("lr:hierarchicalSubject", &hier));
    }
    if !children.is_empty() {
        x = add_children(&x, &children);
    }
    for (p, ns) in [("xmp", NS_XMP), ("lr", NS_LR), ("dc", NS_DC)] {
        if !x.contains(&format!("xmlns:{p}=")) {
            x = add_attr(&x, &format!("xmlns:{p}"), ns);
        }
    }
    x
}

/// Write `m` into the sidecar of `photo` (created when missing), atomically.
pub fn write_sidecar(photo: &Path, m: &Meta) -> Result<PathBuf> {
    let p = sidecar_for(photo);
    write_into(&p, m)?;
    Ok(p)
}

/// Write `m` into the sidecar at `p` itself (created when missing), atomically.
pub fn write_into(p: &Path, m: &Meta) -> Result<()> {
    let existing = std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    let body = merge(existing.as_deref(), m);
    if existing.as_deref() == Some(body.as_str()) {
        return Ok(());
    }
    let tmp = p.with_extension("xmp.tmp");
    std::fs::write(&tmp, body.as_bytes()).with_context(|| format!("ghi {}", tmp.display()))?;
    std::fs::rename(&tmp, p).with_context(|| format!("ghi {}", p.display()))?;
    Ok(())
}

const NS_CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";
/// This app's own namespace: `svm:Develop` marks the crs: colour settings as written by the app.
const NS_SVM: &str = "http://ns.sonvumedia.vn/1.0/";

/// A photo's colour settings as Camera Raw / Lightroom fields (`crs:`): attributes, and the
/// point curves (`crs:ToneCurvePV2012…`, points 0–255).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CrsDevelop {
    pub attrs: Vec<(String, String)>,
    pub curves: Vec<(String, Vec<[i32; 2]>)>,
}

/// Every crs: colour field the app may write (so a rewrite leaves none of its old ones). The
/// crop fields are not here: [`crate::crop`] owns those.
const CRS_OURS: &[&str] = &[
    "Version", "ProcessVersion", "HasSettings", "WhiteBalance", "Temperature", "Tint", "IncrementalTemperature", "IncrementalTint", "Exposure2012", "Contrast2012", "Highlights2012",
    "Shadows2012", "Whites2012", "Blacks2012", "Texture", "Clarity2012", "Dehaze", "Vibrance", "Saturation", "ColorGradeBlending", "SplitToningBalance", "Sharpness",
    "PostCropVignetteAmount", "GrainAmount", "ToneCurveName2012",
];
const CRS_BANDS: [&str; 8] = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];
const CRS_CURVES: [&str; 4] = ["ToneCurvePV2012", "ToneCurvePV2012Red", "ToneCurvePV2012Green", "ToneCurvePV2012Blue"];

fn crs_ours(name: &str) -> bool {
    CRS_OURS.contains(&name)
        || CRS_BANDS.iter().any(|b| [format!("HueAdjustment{b}"), format!("SaturationAdjustment{b}"), format!("LuminanceAdjustment{b}")].iter().any(|n| n == name))
        || ["Shadow", "Midtone", "Highlight", "Global"].iter().any(|z| ["Hue", "Sat", "Lum"].iter().any(|k| name == format!("ColorGrade{z}{k}")))
        || CRS_CURVES.contains(&name)
}

/// Whether the sidecar holds a colour edit made in Lightroom / Camera Raw (crs: colour fields
/// without this app's mark): the app then leaves it alone.
pub fn has_lightroom_edit(x: &str) -> bool {
    let theirs = ["crs:ProcessVersion", "crs:Exposure2012", "crs:WhiteBalance", "crs:Temperature", "crs:Contrast2012", "crs:ToneCurvePV2012"].iter().any(|n| field(x, n).is_some() || x.contains(&format!("<{n}>")));
    theirs && field(x, "svm:Develop").is_none()
}

/// `existing` with the colour settings `d` written in (a new packet when there is none); None
/// when it holds Lightroom's own colour edit, which is never overwritten.
pub fn merge_develop(existing: Option<&str>, d: &CrsDevelop) -> Option<String> {
    let base = existing.filter(|x| x.contains("<rdf:Description")).map(str::to_string).unwrap_or_else(empty_packet);
    if has_lightroom_edit(&base) {
        return None;
    }
    let mut x = base;
    let mut names: Vec<String> = CRS_OURS.iter().map(|n| n.to_string()).collect();
    for b in CRS_BANDS {
        names.extend([format!("HueAdjustment{b}"), format!("SaturationAdjustment{b}"), format!("LuminanceAdjustment{b}")]);
    }
    for z in ["Shadow", "Midtone", "Highlight", "Global"] {
        for k in ["Hue", "Sat", "Lum"] {
            names.push(format!("ColorGrade{z}{k}"));
        }
    }
    for n in &names {
        x = remove_field(&x, &format!("crs:{n}"));
    }
    for c in CRS_CURVES {
        x = remove_element(&x, &format!("crs:{c}"));
    }
    x = remove_field(&x, "svm:Develop");
    for (k, v) in &d.attrs {
        if crs_ours(k) {
            x = add_attr(&x, &format!("crs:{k}"), v);
        }
    }
    x = add_attr(&x, "svm:Develop", "1");
    let mut children = String::new();
    for (name, pts) in &d.curves {
        if !CRS_CURVES.contains(&name.as_str()) {
            continue;
        }
        let lis: String = pts.iter().map(|p| format!("     <rdf:li>{}, {}</rdf:li>\n", p[0], p[1])).collect();
        children.push_str(&format!("\n   <crs:{name}>\n    <rdf:Seq>\n{lis}    </rdf:Seq>\n   </crs:{name}>"));
    }
    if !children.is_empty() {
        x = add_children(&x, &children);
    }
    for (p, ns) in [("crs", NS_CRS), ("svm", NS_SVM)] {
        if !x.contains(&format!("xmlns:{p}=")) {
            x = add_attr(&x, &format!("xmlns:{p}"), ns);
        }
    }
    Some(x)
}

/// Write `d` into the sidecar of `photo` (created when missing), atomically. False when the
/// sidecar holds Lightroom's own colour edit (left as it is).
pub fn write_develop(photo: &Path, d: &CrsDevelop) -> Result<bool> {
    let p = sidecar_for(photo);
    let existing = std::fs::read(&p).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    let Some(body) = merge_develop(existing.as_deref(), d) else { return Ok(false) };
    if existing.as_deref() == Some(body.as_str()) {
        return Ok(true);
    }
    let tmp = p.with_extension("xmp.tmp");
    std::fs::write(&tmp, body.as_bytes()).with_context(|| format!("ghi {}", tmp.display()))?;
    std::fs::rename(&tmp, &p).with_context(|| format!("ghi {}", p.display()))?;
    Ok(true)
}

fn empty_packet() -> String {
    "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Son Vu Media\">\n <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  <rdf:Description rdf:about=\"\"/>\n </rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>\n".into()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Value of `name` written as an attribute (`name="v"`) or an element (`<name>v</name>`).
fn field(x: &str, name: &str) -> Option<String> {
    let mut from = 0;
    while let Some(i) = x[from..].find(name).map(|i| i + from) {
        let before = x[..i].chars().last();
        let after = &x[i + name.len()..];
        from = i + name.len();
        if before.is_some_and(|c| c.is_alphanumeric() || c == ':' || c == '/') {
            continue;
        }
        let a = after.trim_start();
        if let Some(rest) = a.strip_prefix('=') {
            let rest = rest.trim_start();
            let q = rest.chars().next()?;
            if q == '"' || q == '\'' {
                let end = rest[1..].find(q)?;
                return Some(rest[1..1 + end].to_string());
            }
        } else if before == Some('<') && after.starts_with('>') {
            let end = after.find(&format!("</{name}>"))?;
            return Some(after[1..end].trim().to_string());
        }
    }
    None
}

/// Remove `name` in both forms.
fn remove_field(x: &str, name: &str) -> String {
    let mut out = x.to_string();
    // Attribute form.
    loop {
        let Some(i) = find_attr(&out, name) else { break };
        let rest = &out[i + name.len()..];
        let eq = rest.find('=').unwrap_or(0);
        let after = rest[eq + 1..].trim_start();
        let q = after.chars().next().unwrap_or('"');
        let vstart = i + name.len() + eq + 1 + (rest[eq + 1..].len() - after.len()) + 1;
        let Some(vend) = out[vstart..].find(q) else { break };
        let start = out[..i].trim_end().len();
        out.replace_range(start..vstart + vend + 1, "");
    }
    remove_element(&out, name)
}

fn find_attr(x: &str, name: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = x[from..].find(name).map(|i| i + from) {
        from = i + name.len();
        let before = x[..i].chars().last();
        if before.is_some_and(|c| c.is_whitespace()) && x[i + name.len()..].trim_start().starts_with('=') {
            return Some(i);
        }
    }
    None
}

/// Remove `<name>…</name>` (and a self-closed `<name/>`), with the line it sat on.
fn remove_element(x: &str, name: &str) -> String {
    let mut out = x.to_string();
    let open = format!("<{name}");
    loop {
        let Some(i) = out.find(&open).filter(|&i| out[i + open.len()..].starts_with(['>', ' ', '/', '\n', '\t', '\r'])) else { break };
        let tag_end = match out[i..].find('>') {
            Some(e) => i + e,
            None => break,
        };
        let end = if out[..tag_end].ends_with('/') {
            tag_end + 1
        } else {
            let close = format!("</{name}>");
            match out[tag_end..].find(&close) {
                Some(e) => tag_end + e + close.len(),
                None => break,
            }
        };
        let start = out[..i].trim_end_matches([' ', '\t']).len();
        let start = if out[..start].ends_with('\n') { start - 1 } else { start };
        out.replace_range(start..end, "");
    }
    out
}

/// Items of an `rdf:Bag`/`rdf:Seq` under `name`.
fn bag_items(x: &str, name: &str) -> Vec<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let Some(i) = x.find(&open) else { return vec![] };
    let Some(j) = x[i..].find(&close) else { return vec![] };
    let body = &x[i + open.len()..i + j];
    let mut out = vec![];
    let mut rest = body;
    while let Some(a) = rest.find("<rdf:li") {
        let Some(gt) = rest[a..].find('>') else { break };
        let from = a + gt + 1;
        let Some(e) = rest[from..].find("</rdf:li>") else { break };
        out.push(unescape(rest[from..from + e].trim()));
        rest = &rest[from + e..];
    }
    out
}

fn bag(name: &str, items: &[String]) -> String {
    let lis: String = items.iter().map(|k| format!("     <rdf:li>{}</rdf:li>\n", escape(k))).collect();
    format!("\n   <{name}>\n    <rdf:Bag>\n{lis}    </rdf:Bag>\n   </{name}>")
}

/// Start of the first `rdf:Description` tag and the end of that tag (index of its `>`).
fn description(x: &str) -> Option<(usize, usize)> {
    let i = x.find("<rdf:Description")?;
    let e = x[i..].find('>')? + i;
    Some((i, e))
}

fn add_attr(x: &str, name: &str, value: &str) -> String {
    let Some((_, e)) = description(x) else { return x.to_string() };
    let at = if x[..e].ends_with('/') { e - 1 } else { e };
    let mut out = x.to_string();
    out.insert_str(at, &format!(" {name}=\"{}\"", escape(value)));
    out
}

fn add_children(x: &str, children: &str) -> String {
    let Some((i, e)) = description(x) else { return x.to_string() };
    let mut out = x.to_string();
    if out[..e].ends_with('/') {
        // `<rdf:Description …/>` becomes `<rdf:Description …>children</rdf:Description>`.
        let indent: String = out[..i].rsplit('\n').next().unwrap_or("").chars().take_while(|c| c.is_whitespace()).collect();
        out.replace_range(e - 1..e + 1, &format!(">{children}\n{indent}</rdf:Description>"));
    } else {
        out.insert_str(e + 1, children);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LR: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Adobe XMP Core 7.0">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
    xmlns:dc="http://purl.org/dc/elements/1.1/"
    xmlns:lr="http://ns.adobe.com/lightroom/1.0/"
   xmp:Rating="2"
   xmp:Label="Red"
   crs:Exposure2012="+0.35"
   crs:HasCrop="True">
   <dc:subject>
    <rdf:Bag>
     <rdf:li>bride</rdf:li>
     <rdf:li>Đã chọn</rdf:li>
    </rdf:Bag>
   </dc:subject>
   <lr:hierarchicalSubject>
    <rdf:Bag>
     <rdf:li>People|bride</rdf:li>
     <rdf:li>SonVu Raw Pick|Đã chọn</rdf:li>
    </rdf:Bag>
   </lr:hierarchicalSubject>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>"#;

    fn sample_develop() -> CrsDevelop {
        CrsDevelop {
            attrs: vec![("WhiteBalance".into(), "Custom".into()), ("Temperature".into(), "4850".into()), ("Tint".into(), "+6".into()), ("Exposure2012".into(), "-0.70".into())],
            curves: vec![("ToneCurvePV2012".into(), vec![[0, 0], [128, 140], [255, 255]])],
        }
    }

    #[test]
    fn develop_goes_into_our_sidecar_and_keeps_stars() {
        let m = Meta { rating: Some(3), keywords: vec!["Đã chọn".into()], ..Default::default() };
        let x = merge(None, &m);
        let y = merge_develop(Some(&x), &sample_develop()).expect("ours");
        assert!(y.contains(r#"crs:Temperature="4850""#) && y.contains(r#"crs:Exposure2012="-0.70""#), "{y}");
        assert!(y.contains("<rdf:li>128, 140</rdf:li>") && y.contains("xmlns:crs=") && y.contains(r#"svm:Develop="1""#));
        assert_eq!(read(&y).rating, Some(3));
        // Again, with other numbers: no field twice, the old curve gone.
        let mut d2 = sample_develop();
        d2.attrs[3].1 = "+0.30".into();
        d2.curves.clear();
        let z = merge_develop(Some(&y), &d2).expect("still ours");
        assert_eq!(z.matches("crs:Exposure2012=").count(), 1);
        assert!(z.contains(r#"crs:Exposure2012="+0.30""#) && !z.contains("ToneCurvePV2012"), "{z}");
        assert_eq!(z.matches("xmlns:crs=").count(), 1);
    }

    #[test]
    fn lightroom_edit_is_never_overwritten() {
        assert!(has_lightroom_edit(LR));
        assert_eq!(merge_develop(Some(LR), &sample_develop()), None);
        // A crop written by the culling view alone is not a Lightroom colour edit.
        let crop_only = r#"<x:xmpmeta><rdf:RDF><rdf:Description rdf:about="" xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:HasCrop="True" crs:CropTop="0.1"/></rdf:RDF></x:xmpmeta>"#;
        let y = merge_develop(Some(crop_only), &sample_develop()).expect("ours");
        assert!(y.contains(r#"crs:HasCrop="True""#) && y.contains(r#"crs:Tint="+6""#), "{y}");
    }

    #[test]
    fn new_sidecar_has_every_field() {
        let m = Meta { rating: Some(4), label: Some("Green".into()), keywords: vec!["Đã chọn".into(), "Cảnh|Phát biểu".into()], ..Default::default() };
        let x = merge(None, &m);
        let r = read(&x);
        assert_eq!(r.rating, Some(4));
        assert_eq!(r.label.as_deref(), Some("Green"));
        assert_eq!(r.hierarchical, vec!["Son Vu Media|Đã chọn", "Son Vu Media|Cảnh|Phát biểu"]);
        assert_eq!(bag_items(&x, "dc:subject"), vec!["Đã chọn", "Phát biểu"]);
        for ns in ["xmlns:xmp=", "xmlns:lr=", "xmlns:dc="] {
            assert!(x.contains(ns), "{ns}\n{x}");
        }
        assert!(x.contains("</rdf:Description>"), "{x}");
    }

    #[test]
    fn lightroom_edits_and_own_keywords_survive() {
        let m = Meta { rating: Some(-1), label: Some(String::new()), keywords: vec!["Bị loại|Nhắm mắt".into()], ..Default::default() };
        let x = merge(Some(LR), &m);
        let r = read(&x);
        assert_eq!(r.rating, Some(-1));
        assert_eq!(r.label, None);
        assert!(x.contains(r#"crs:Exposure2012="+0.35""#) && x.contains(r#"crs:HasCrop="True""#));
        assert_eq!(r.hierarchical, vec!["People|bride", "Son Vu Media|Bị loại|Nhắm mắt"]);
        assert_eq!(bag_items(&x, "dc:subject"), vec!["bride", "Nhắm mắt"]);
        assert_eq!(x.matches("xmlns:xmp=").count(), 1);
        // Writing again changes nothing.
        assert_eq!(merge(Some(&x), &m), x);
    }

    #[test]
    fn leaves_fields_alone_when_not_given() {
        let x = merge(Some(LR), &Meta::default());
        let r = read(&x);
        assert_eq!(r.rating, Some(2));
        assert_eq!(r.label.as_deref(), Some("Red"));
        assert_eq!(r.hierarchical, vec!["People|bride"]);
    }

    #[test]
    fn rewriting_clears_what_the_app_gave_before() {
        // Rejected first (−1, red), then chosen with no stars and no label in the app.
        let first = Meta { rating: Some(-1), label: Some("Red".into()), keywords: vec!["Bị loại|Mờ".into()], replace_ours: true };
        let x = merge(None, &first);
        let again = Meta { rating: None, label: None, keywords: vec!["Đã chọn".into()], replace_ours: true };
        let r = read(&merge(Some(&x), &again));
        assert_eq!(r.rating, Some(0));
        assert_eq!(r.label, None);
        assert_eq!(r.hierarchical, vec!["Son Vu Media|Đã chọn"]);
        // A Lightroom sidecar the app never wrote keeps its stars and label.
        let lr = LR.replace("SonVu Raw Pick|Đã chọn", "Khách|VIP");
        let r = read(&merge(Some(&lr), &again));
        assert_eq!((r.rating, r.label.as_deref()), (Some(2), Some("Red")));
    }

    #[test]
    fn reads_element_form_and_writes_attribute() {
        let el = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/"><xmp:Rating>3</xmp:Rating><xmp:Label>Blue</xmp:Label></rdf:Description></rdf:RDF></x:xmpmeta>"#;
        assert_eq!(read(el).rating, Some(3));
        let x = merge(Some(el), &Meta { rating: Some(5), ..Default::default() });
        assert!(!x.contains("<xmp:Rating>"), "{x}");
        assert_eq!(read(&x).rating, Some(5));
        assert_eq!(read(&x).label.as_deref(), Some("Blue"));
    }

    #[test]
    fn keeps_crop_written_by_the_crop_tool() {
        let crop = crate::crop::xmp_with_crop(None, [0.1, 0.1, 0.5, 0.5], 1);
        let x = merge(Some(&crop), &Meta { rating: Some(3), ..Default::default() });
        assert!(x.contains("crs:HasCrop=\"True\""));
        assert_eq!(read(&x).rating, Some(3));
        assert!(x.trim_end().ends_with("<?xpacket end=\"w\"?>"));
    }

    #[test]
    fn meta_from_verdict() {
        use crate::cull::{Decision, Reason, Verdict};
        let mut v = Verdict { idx: 0, score: 8.7, rule_score: 8.7, learned: None, decision: Decision::Selected, ai_decision: Decision::Selected, overridden: false, notes: vec![], fixes: vec![], series: None, moment: 2, time: Some(52_320.0), scene: Default::default(), key_people: vec![], unsure: false, maybe_moment: false };
        let a = crate::analyze::Analysis::default();
        let m = meta_for(&v, Some(&a), Some(&Mark { stars: 4, label: Some("Green".into()) }), Some(52_000.0));
        assert_eq!(m.rating, Some(4));
        assert_eq!(m.label.as_deref(), Some("Green"));
        assert!(m.keywords.contains(&"Đã chọn".to_string()));
        assert!(m.keywords.contains(&"Điểm AI|8 điểm".to_string()));
        assert!(m.keywords.contains(&"Đoạn sự kiện|Đoạn 03 · 14:26".to_string()), "{:?}", m.keywords);
        v.decision = Decision::Rejected(Reason::ClosedEyes);
        let m = meta_for(&v, Some(&a), None, None);
        assert_eq!(m.rating, Some(-1));
        assert_eq!(m.label, None);
        assert!(m.keywords[0].starts_with("Bị loại|"));
    }

    #[test]
    fn writes_next_to_the_photo() {
        let d = tempfile::tempdir().unwrap();
        let raw = d.path().join("IMG_1.CR3");
        std::fs::write(&raw, b"raw").unwrap();
        let p = write_sidecar(&raw, &Meta { rating: Some(1), ..Default::default() }).unwrap();
        assert_eq!(p, d.path().join("IMG_1.xmp"));
        assert_eq!(read_file(&p).rating, Some(1));
        assert_eq!(std::fs::read(&raw).unwrap(), b"raw");
    }
}

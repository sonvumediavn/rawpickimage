//! Each photo's own edit in «Chỉnh ảnh» (Phase 4 «EditRecipe»): the settings it was last edited
//! or saved with, kept in the session's folder (JSON, like the rest of the session), so opening
//! the photo again shows its edit and a batch can be saved with each photo's own edit. The
//! original file is never touched; an edit stays only as these numbers until it is saved.
//!
//! The settings are kept as JSON values, not as `retouch::Settings`: a newer app's fields stay
//! when an older one rewrites the file, and an older file reads into the newer struct with
//! defaults for what it lacks.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const VERSION: u32 = 1;
/// The file, in the session's «retouch» folder.
pub const FILE: &str = "chinh-rieng.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditRecipe {
    pub version: u32,
    /// The photo's file name (for people reading the file; the key is its whole path).
    pub file: String,
    /// The photo when the edit was made: a recipe for a file changed since is not used.
    pub bytes: u64,
    pub modified: u64,
    /// `retouch::Settings` as JSON.
    pub settings: serde_json::Value,
    /// When it was last changed (seconds since 1970).
    pub at: u64,
}

/// Size and modification time of a file (0 when unreadable).
pub fn fingerprint(p: &Path) -> (u64, u64) {
    let m = std::fs::metadata(p).ok();
    let bytes = m.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified = m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    (bytes, modified)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// All the recipes of one session, by photo path.
#[derive(Debug, Default)]
pub struct RecipeBook {
    path: PathBuf,
    map: BTreeMap<String, EditRecipe>,
}

impl RecipeBook {
    /// The book in `dir` (empty when there is none yet, or it cannot be read).
    pub fn load(dir: &Path) -> RecipeBook {
        let path = dir.join(FILE);
        let map = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        RecipeBook { path, map }
    }

    /// The photo's own edit, if it has one and the file has not changed since.
    pub fn get(&self, photo: &Path) -> Option<&EditRecipe> {
        let r = self.map.get(&photo.display().to_string())?;
        let (bytes, modified) = fingerprint(photo);
        (r.bytes == bytes && r.modified == modified).then_some(r)
    }

    /// Give the photo this edit (`None`: it has none of its own any more). True when it changed.
    pub fn set(&mut self, photo: &Path, settings: Option<serde_json::Value>) -> bool {
        let key = photo.display().to_string();
        match settings {
            None => self.map.remove(&key).is_some(),
            Some(v) => {
                if self.get(photo).is_some_and(|r| r.settings == v) {
                    return false;
                }
                let (bytes, modified) = fingerprint(photo);
                let file = photo.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                self.map.insert(key, EditRecipe { version: VERSION, file, bytes, modified, settings: v, at: now() });
                true
            }
        }
    }

    /// Paths of the photos with an edit of their own (still matching their file).
    pub fn photos(&self) -> Vec<PathBuf> {
        self.map.keys().map(PathBuf::from).filter(|p| self.get(p).is_some()).collect()
    }

    /// Write the book (atomically: a crash leaves the old one).
    pub fn save(&self) -> Result<()> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.map)?).with_context(|| format!("ghi {}", tmp.display()))?;
        std::fs::rename(&tmp, &self.path).with_context(|| format!("ghi {}", self.path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_and_forgets() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("DSC_0001.NEF");
        std::fs::write(&photo, b"raw").unwrap();
        let mut b = RecipeBook::load(&dir.path().join("retouch"));
        assert!(b.get(&photo).is_none());
        let v = serde_json::json!({"smooth": 40, "dev": {"exposure": -0.5}});
        assert!(b.set(&photo, Some(v.clone())));
        assert!(!b.set(&photo, Some(v.clone())));
        b.save().unwrap();
        let b2 = RecipeBook::load(&dir.path().join("retouch"));
        assert_eq!(b2.get(&photo).map(|r| &r.settings), Some(&v));
        assert_eq!(b2.photos(), vec![photo.clone()]);
        // The file changed: its old edit no longer applies.
        std::fs::write(&photo, b"raw, edited elsewhere").unwrap();
        assert!(b2.get(&photo).is_none());
        let mut b3 = RecipeBook::load(&dir.path().join("retouch"));
        assert!(b3.set(&photo, None));
    }
}

//! User bookmarks stored as human-editable TOML in the config directory (`bookmarks.toml`).
//!
//! Kept in `config_dir` (unlike browsing history in `state_dir`) so bookmarks can be
//! edited by hand and synced across machines via git.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// A single saved bookmark entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct BookmarksFile {
    #[serde(default)]
    bookmarks: Vec<Bookmark>,
}

/// Manages the user's bookmark collection backed by `<config_dir>/bookmarks.toml`.
#[derive(Debug, Default)]
pub struct BookmarkStore {
    file_path: Option<PathBuf>,
    items: Vec<Bookmark>,
}

impl BookmarkStore {
    /// Creates an in-memory store with no file backing (for tests).
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Loads bookmarks from `<config_dir>/bookmarks.toml`.
    pub fn load(config_dir: &Path) -> Self {
        let file_path = config_dir.join("bookmarks.toml");
        let items = fs::read_to_string(&file_path)
            .ok()
            .and_then(|raw| toml::from_str::<BookmarksFile>(&raw).ok())
            .map(|parsed| parsed.bookmarks)
            .unwrap_or_default();

        Self {
            file_path: Some(file_path),
            items,
        }
    }

    /// Returns true if `url` is currently bookmarked.
    pub fn contains(&self, url: &str) -> bool {
        self.items.iter().any(|item| item.url == url)
    }

    /// Toggles a bookmark for `url`: adds it if missing, removes it if already present.
    /// Returns `true` if the bookmark is now present, `false` if removed.
    pub fn toggle(&mut self, url: &str, title: &str) -> Result<bool, String> {
        if let Some(pos) = self.items.iter().position(|item| item.url == url) {
            self.items.remove(pos);
            self.save()?;
            Ok(false)
        } else {
            let label = if title.trim().is_empty() { url } else { title };
            self.items.push(Bookmark {
                url: url.to_string(),
                title: label.to_string(),
                tags: Vec::new(),
            });
            self.save()?;
            Ok(true)
        }
    }

    /// Returns all bookmarks matching every term in `query`.
    pub fn search(&self, query: &str) -> Vec<Bookmark> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(str::to_ascii_lowercase)
            .collect();

        self.items
            .iter()
            .filter(|item| {
                if terms.is_empty() {
                    return true;
                }
                let url_lower = item.url.to_ascii_lowercase();
                let title_lower = item.title.to_ascii_lowercase();
                terms.iter().all(|term| {
                    url_lower.contains(term)
                        || title_lower.contains(term)
                        || item
                            .tags
                            .iter()
                            .any(|tag| tag.to_ascii_lowercase().contains(term))
                })
            })
            .cloned()
            .collect()
    }

    /// Returns all bookmarks in saved order.
    pub fn all(&self) -> &[Bookmark] {
        &self.items
    }

    fn save(&self) -> Result<(), String> {
        let Some(path) = &self.file_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("impossible de créer le dossier des favoris : {err}"))?;
        }
        let payload = BookmarksFile {
            bookmarks: self.items.clone(),
        };
        let content = toml::to_string_pretty(&payload)
            .map_err(|err| format!("impossible de sérialiser bookmarks.toml : {err}"))?;
        let part_path = path.with_extension("toml.part");
        fs::write(&part_path, content)
            .map_err(|err| format!("impossible d'écrire bookmarks.toml : {err}"))?;
        fs::rename(&part_path, path)
            .map_err(|err| format!("impossible de remplacer bookmarks.toml : {err}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::BookmarkStore;

    #[test]
    fn toggling_a_bookmark_adds_persists_and_removes_it() {
        let dir = std::env::temp_dir().join(format!("fjor-bookmarks-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let mut store = BookmarkStore::load(&dir);
        assert!(store.toggle("https://servo.org", "Servo").unwrap());
        assert!(store.contains("https://servo.org"));

        let reloaded = BookmarkStore::load(&dir);
        assert_eq!(reloaded.search("servo").len(), 1);

        assert!(!store.toggle("https://servo.org", "Servo").unwrap());
        assert!(!store.contains("https://servo.org"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

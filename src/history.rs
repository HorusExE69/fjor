//! Lightweight browsing history store backed by an append-only JSONL file in state_dir.
//!
//! Keeps an in-memory deduplicated map sorted by recency and visit count so palette
//! searches across 10,000 entries finish well under the 20 ms target without pulling
//! in a SQL database dependency.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// A single visited page aggregated by URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub last_visited_secs: u64,
    pub visit_count: u64,
}

/// In-memory history index persisted as append-only JSON lines.
#[derive(Debug, Default)]
pub struct HistoryStore {
    file_path: Option<PathBuf>,
    entries: HashMap<String, HistoryEntry>,
}

impl HistoryStore {
    /// Creates an in-memory history store with no backing file (for tests).
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Loads history from `<state_dir>/history.jsonl` if present.
    pub fn load(state_dir: &Path) -> Self {
        let file_path = state_dir.join("history.jsonl");
        let mut entries: HashMap<String, HistoryEntry> = HashMap::new();

        if let Ok(content) = fs::read_to_string(&file_path) {
            for line in content.lines() {
                if let Ok(record) = serde_json::from_str::<HistoryEntry>(line) {
                    entries
                        .entry(record.url.clone())
                        .and_modify(|existing| {
                            if !record.title.is_empty() {
                                existing.title = record.title.clone();
                            }
                            existing.last_visited_secs =
                                existing.last_visited_secs.max(record.last_visited_secs);
                            existing.visit_count = existing.visit_count.saturating_add(1);
                        })
                        .or_insert(record);
                }
            }
        }

        Self {
            file_path: Some(file_path),
            entries,
        }
    }

    /// Records a visit to `url` with `title`, ignoring internal `fjor://` URLs.
    pub fn record_visit(&mut self, url: &str, title: &str) {
        if url.is_empty() || url.starts_with("fjor://") || url.starts_with("about:") {
            return;
        }

        let now = unix_timestamp_secs();
        let entry = self
            .entries
            .entry(url.to_string())
            .and_modify(|existing| {
                if !title.is_empty() {
                    existing.title = title.to_string();
                }
                existing.last_visited_secs = now;
                existing.visit_count = existing.visit_count.saturating_add(1);
            })
            .or_insert_with(|| HistoryEntry {
                url: url.to_string(),
                title: title.to_string(),
                last_visited_secs: now,
                visit_count: 1,
            })
            .clone();

        if let Some(path) = &self.file_path {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path)
                && let Ok(line) = serde_json::to_string(&entry)
            {
                let _ = writeln!(file, "{line}");
            }
        }
    }

    /// Returns up to `limit` entries matching every whitespace-separated term in `query`,
    /// ranked by visit frequency and recency.
    pub fn search(&self, query: &str, limit: usize) -> Vec<HistoryEntry> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(str::to_ascii_lowercase)
            .collect();

        let mut matches: Vec<&HistoryEntry> = self
            .entries
            .values()
            .filter(|entry| {
                if terms.is_empty() {
                    return true;
                }
                let url_lower = entry.url.to_ascii_lowercase();
                let title_lower = entry.title.to_ascii_lowercase();
                terms
                    .iter()
                    .all(|term| url_lower.contains(term) || title_lower.contains(term))
            })
            .collect();

        matches.sort_by(|left, right| {
            right
                .last_visited_secs
                .cmp(&left.last_visited_secs)
                .then_with(|| right.visit_count.cmp(&left.visit_count))
                .then_with(|| left.url.cmp(&right.url))
        });

        matches.into_iter().take(limit).cloned().collect()
    }

    /// Returns total unique URLs tracked.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::HistoryStore;

    #[test]
    fn recording_visits_aggregates_counts_and_persists_to_disk() {
        let dir = std::env::temp_dir().join(format!("fjor-history-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let mut store = HistoryStore::load(&dir);
        store.record_visit("https://servo.org", "Servo Engine");
        store.record_visit("https://servo.org", "Servo Web Engine");
        store.record_visit("fjor://newtab", "Nouvel onglet");
        assert_eq!(store.len(), 1);

        let reloaded = HistoryStore::load(&dir);
        let hits = reloaded.search("servo", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Servo Web Engine");
        assert_eq!(hits[0].visit_count, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn searching_ten_thousand_history_entries_finishes_under_twenty_ms() {
        let mut store = HistoryStore::in_memory();
        for index in 0..10_000 {
            store.record_visit(
                &format!("https://docs.example.org/page/{index}"),
                &format!("Documentation article {index}"),
            );
        }
        store.record_visit("https://book.servo.org/embedding", "Servo Embedding Guide");

        let start = Instant::now();
        let hits = store.search("servo embedding", 20);
        let elapsed = start.elapsed();

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].url, "https://book.servo.org/embedding");
        assert!(
            elapsed.as_millis() < 20,
            "expected <20ms history search, got {elapsed:?}"
        );
    }
}

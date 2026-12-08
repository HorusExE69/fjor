//! Browser session persistence: split-pane tree, open tabs, sidebar state, and window size.
//!
//! Saves only when the serialized JSON text changes (compare-before-write) using atomic
//! `.part` rename into `state_dir/session.json`.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Split orientation between sibling panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitAxis {
    Horizontal,
    Vertical,
}

/// Serializable tab entry stored inside a pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTab {
    pub url: String,
    pub title: String,
}

/// Recursive tree of tab groups and splits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SplitNode {
    Tabs {
        tabs: Vec<SessionTab>,
        active_index: usize,
    },
    Split {
        axis: SplitAxis,
        children: Vec<SplitNode>,
    },
}

impl SplitNode {
    /// Removes empty tab groups and flattens single-child splits.
    pub fn prune(self) -> Option<Self> {
        match self {
            Self::Tabs { tabs, active_index } => {
                if tabs.is_empty() {
                    None
                } else {
                    let clamped = active_index.min(tabs.len() - 1);
                    Some(Self::Tabs {
                        tabs,
                        active_index: clamped,
                    })
                }
            }
            Self::Split { axis, children } => {
                let mut pruned: Vec<SplitNode> =
                    children.into_iter().filter_map(Self::prune).collect();
                match pruned.len() {
                    0 => None,
                    1 => pruned.pop(),
                    _ => Some(Self::Split {
                        axis,
                        children: pruned,
                    }),
                }
            }
        }
    }

    /// Counts total leaf panes in the split tree.
    pub fn pane_count(&self) -> usize {
        match self {
            Self::Tabs { .. } => 1,
            Self::Split { children, .. } => children.iter().map(Self::pane_count).sum(),
        }
    }
}

/// Full persisted browser session for a window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrowserSession {
    pub root: SplitNode,
    pub active_pane: usize,
    pub sidebar_open: bool,
    pub window_width: f32,
    pub window_height: f32,
}

impl BrowserSession {
    /// Loads `<state_dir>/session.json` if present and valid.
    pub fn load(state_dir: &Path) -> Option<Self> {
        let path = state_dir.join("session.json");
        let raw = fs::read_to_string(path).ok()?;
        let mut session: Self = serde_json::from_str(&raw).ok()?;
        session.root = session.root.prune()?;
        let max_pane = session.root.pane_count().saturating_sub(1);
        session.active_pane = session.active_pane.min(max_pane);
        Some(session)
    }

    /// Serializes and writes `<state_dir>/session.json` only when its content differs
    /// from `last_saved_json`, returning `Ok(true)` if disk was written.
    pub fn save_if_changed(
        &self,
        state_dir: &Path,
        last_saved_json: &mut String,
    ) -> Result<bool, String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|err| format!("impossible de sérialiser la session : {err}"))?;
        if json == *last_saved_json {
            return Ok(false);
        }

        fs::create_dir_all(state_dir)
            .map_err(|err| format!("impossible de créer le dossier d'état : {err}"))?;
        let path = state_dir.join("session.json");
        let part_path = state_dir.join("session.json.part");
        fs::write(&part_path, &json)
            .map_err(|err| format!("impossible d'écrire session.json : {err}"))?;
        fs::rename(&part_path, &path)
            .map_err(|err| format!("impossible de remplacer session.json : {err}"))?;
        *last_saved_json = json;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::{BrowserSession, SessionTab, SplitAxis, SplitNode};

    #[test]
    fn closing_last_tab_in_split_flattens_tree() {
        let tree = SplitNode::Split {
            axis: SplitAxis::Horizontal,
            children: vec![
                SplitNode::Tabs {
                    tabs: vec![],
                    active_index: 0,
                },
                SplitNode::Tabs {
                    tabs: vec![SessionTab {
                        url: "https://servo.org".into(),
                        title: "Servo".into(),
                    }],
                    active_index: 5,
                },
            ],
        };

        let pruned = tree.prune().expect("remaining tab survives");
        assert_eq!(
            pruned,
            SplitNode::Tabs {
                tabs: vec![SessionTab {
                    url: "https://servo.org".into(),
                    title: "Servo".into(),
                }],
                active_index: 0,
            }
        );
    }

    #[test]
    fn session_file_is_not_rewritten_when_unchanged() {
        let dir = std::env::temp_dir().join(format!("fjor-session-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let session = BrowserSession {
            root: SplitNode::Tabs {
                tabs: vec![SessionTab {
                    url: "https://example.com".into(),
                    title: "Example".into(),
                }],
                active_index: 0,
            },
            active_pane: 0,
            sidebar_open: false,
            window_width: 1280.0,
            window_height: 800.0,
        };

        let mut last = String::new();
        assert!(session.save_if_changed(&dir, &mut last).unwrap());
        assert!(!session.save_if_changed(&dir, &mut last).unwrap());

        let reloaded = BrowserSession::load(&dir).expect("reload session");
        assert_eq!(reloaded, session);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

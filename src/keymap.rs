//! Keymap catalog, platform `mod` translation, `keymap.toml` overrides, and WebView JS export.
//!
//! Every browser action lives in [`ACTION_CATALOG`] with its stable TOML key, French label,
//! and standard browser shortcut. User bindings in `keymap.toml` always override defaults,
//! and [`Keymap::to_js_bindings_json`] pushes the exact active bindings into native WebViews
//! so shortcuts work seamlessly even while a web page holds focus.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use toml_edit::Value;

use crate::config::write_setting_value;

/// Stable identifier and metadata for a remappable browser command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionSpec {
    pub id: &'static str,
    pub label_fr: &'static str,
    pub default_shortcut: &'static str,
}

/// Complete catalog of remappable Fjor browser shortcuts (GNOME-conflict-checked).
pub const ACTION_CATALOG: &[ActionSpec] = &[
    ActionSpec {
        id: "new_tab",
        label_fr: "Nouvel onglet",
        default_shortcut: "mod-t",
    },
    ActionSpec {
        id: "close_tab",
        label_fr: "Fermer l'onglet",
        default_shortcut: "mod-w",
    },
    ActionSpec {
        id: "reopen_tab",
        label_fr: "Rouvrir le dernier onglet fermé",
        default_shortcut: "mod-shift-t",
    },
    ActionSpec {
        id: "next_tab",
        label_fr: "Onglet suivant",
        default_shortcut: "mod-tab",
    },
    ActionSpec {
        id: "prev_tab",
        label_fr: "Onglet précédent",
        default_shortcut: "mod-shift-tab",
    },
    ActionSpec {
        id: "open_url",
        label_fr: "Barre d'adresse / recherche",
        default_shortcut: "mod-l",
    },
    ActionSpec {
        id: "copy_url",
        label_fr: "Copier le lien de la page",
        default_shortcut: "mod-shift-c",
    },
    ActionSpec {
        id: "quick_switch",
        label_fr: "Recherche rapide (onglets, favoris, historique)",
        default_shortcut: "mod-p",
    },
    ActionSpec {
        id: "command_palette",
        label_fr: "Palette de commandes",
        default_shortcut: "mod-shift-p",
    },
    ActionSpec {
        id: "toggle_sidebar",
        label_fr: "Afficher ou masquer la barre",
        default_shortcut: "mod-b",
    },
    ActionSpec {
        id: "go_back",
        label_fr: "Page précédente",
        default_shortcut: "alt-left",
    },
    ActionSpec {
        id: "go_forward",
        label_fr: "Page suivante",
        default_shortcut: "alt-right",
    },
    ActionSpec {
        id: "reload",
        label_fr: "Recharger la page",
        default_shortcut: "mod-r",
    },
    ActionSpec {
        id: "find_in_page",
        label_fr: "Rechercher dans la page",
        default_shortcut: "mod-f",
    },
    ActionSpec {
        id: "toggle_bookmark",
        label_fr: "Ajouter ou retirer des favoris",
        default_shortcut: "mod-d",
    },
    ActionSpec {
        id: "split_right",
        label_fr: "Découper à droite",
        default_shortcut: "mod-\\",
    },
    ActionSpec {
        id: "split_down",
        label_fr: "Découper en dessous",
        default_shortcut: "mod-shift-\\",
    },
    ActionSpec {
        id: "tab_1",
        label_fr: "Aller à l'onglet 1",
        default_shortcut: "mod-1",
    },
    ActionSpec {
        id: "tab_2",
        label_fr: "Aller à l'onglet 2",
        default_shortcut: "mod-2",
    },
    ActionSpec {
        id: "tab_3",
        label_fr: "Aller à l'onglet 3",
        default_shortcut: "mod-3",
    },
    ActionSpec {
        id: "tab_4",
        label_fr: "Aller à l'onglet 4",
        default_shortcut: "mod-4",
    },
    ActionSpec {
        id: "tab_5",
        label_fr: "Aller à l'onglet 5",
        default_shortcut: "mod-5",
    },
    ActionSpec {
        id: "tab_6",
        label_fr: "Aller à l'onglet 6",
        default_shortcut: "mod-6",
    },
    ActionSpec {
        id: "tab_7",
        label_fr: "Aller à l'onglet 7",
        default_shortcut: "mod-7",
    },
    ActionSpec {
        id: "tab_8",
        label_fr: "Aller à l'onglet 8",
        default_shortcut: "mod-8",
    },
    ActionSpec {
        id: "tab_last",
        label_fr: "Aller au dernier onglet",
        default_shortcut: "mod-9",
    },
    ActionSpec {
        id: "cycle_layout",
        label_fr: "Changer de disposition (Zen / Feather / Classique)",
        default_shortcut: "mod-shift-l",
    },
    ActionSpec {
        id: "toggle_zen",
        label_fr: "Mode plein écran sans habillage",
        default_shortcut: "mod-shift-z",
    },
    ActionSpec {
        id: "toggle_adblock",
        label_fr: "Activer ou désactiver le bloqueur de publicités",
        default_shortcut: "mod-shift-b",
    },
    ActionSpec {
        id: "open_settings",
        label_fr: "Ouvrir les réglages",
        default_shortcut: "mod-,",
    },
    ActionSpec {
        id: "zoom_in",
        label_fr: "Agrandir la page",
        default_shortcut: "mod-=",
    },
    ActionSpec {
        id: "zoom_out",
        label_fr: "Réduire la page",
        default_shortcut: "mod--",
    },
    ActionSpec {
        id: "zoom_reset",
        label_fr: "Réinitialiser le zoom",
        default_shortcut: "mod-0",
    },
    ActionSpec {
        id: "quit",
        label_fr: "Quitter Fjor",
        default_shortcut: "mod-q",
    },
];

/// Active keymap built from [`ACTION_CATALOG`] overlaid with `<config_dir>/keymap.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    bindings: BTreeMap<String, String>,
}

#[derive(Deserialize, Default)]
struct RawKeymapFile {
    #[serde(default)]
    bindings: BTreeMap<String, String>,
}

impl Default for Keymap {
    fn default() -> Self {
        let mut bindings = BTreeMap::new();
        for spec in ACTION_CATALOG {
            bindings.insert(spec.id.to_string(), spec.default_shortcut.to_string());
        }
        Self { bindings }
    }
}

impl Keymap {
    /// Loads `<config_dir>/keymap.toml` on top of the default bindings.
    pub fn load(config_dir: &Path) -> Result<Self, String> {
        let path = config_dir.join("keymap.toml");
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path)
            .map_err(|err| format!("impossible de lire keymap.toml : {err}"))?;
        Self::parse_overlay(&raw)
    }

    /// Parses a `keymap.toml` string and overlays its `[bindings]` onto defaults.
    pub fn parse_overlay(raw: &str) -> Result<Self, String> {
        let mut keymap = Self::default();
        if raw.trim().is_empty() {
            return Ok(keymap);
        }
        let parsed: RawKeymapFile =
            toml::from_str(raw).map_err(|err| format!("keymap.toml : {}", err.message()))?;
        for (action_id, shortcut) in parsed.bindings {
            keymap.bindings.insert(action_id, shortcut);
        }
        Ok(keymap)
    }

    /// Returns the raw shortcut string (with `mod`) for `action_id`.
    pub fn shortcut(&self, action_id: &str) -> &str {
        self.bindings
            .get(action_id)
            .map(String::as_str)
            .unwrap_or("")
    }

    /// Updates a shortcut in memory (used alongside [`Self::save_binding`]).
    pub fn set_shortcut(&mut self, action_id: &str, shortcut: String) {
        self.bindings.insert(action_id.to_string(), shortcut);
    }

    /// Translates `mod` to GPUI's platform modifier (`cmd` on macOS, `ctrl` elsewhere).
    pub fn gpui_keystroke(&self, action_id: &str) -> String {
        expand_mod(self.shortcut(action_id))
    }

    /// Formats a shortcut for UI display (e.g. `Ctrl+L` or `Cmd+L`).
    pub fn display_shortcut(&self, action_id: &str) -> String {
        let expanded = expand_mod(self.shortcut(action_id));
        expanded
            .split('-')
            .filter(|part| !part.is_empty())
            .map(|part| match part {
                "ctrl" => "Ctrl".to_string(),
                "cmd" => "Cmd".to_string(),
                "alt" => "Alt".to_string(),
                "shift" => "Shift".to_string(),
                "left" => "←".to_string(),
                "right" => "→".to_string(),
                "tab" => "Tab".to_string(),
                other => other.to_ascii_uppercase(),
            })
            .collect::<Vec<_>>()
            .join("+")
    }

    /// Serializes a `{ normalized_combo: action_id }` JSON object consumed by the WebView
    /// `keydown` listener so user-configured shortcuts work even while a page has focus.
    pub fn to_js_bindings_json(&self) -> String {
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        for (action_id, raw) in &self.bindings {
            if let Some(combo) = normalize_for_js(raw) {
                map.insert(combo, action_id.clone());
            }
        }
        serde_json::to_string(&map).unwrap_or_else(|_| "{}".into())
    }

    /// Persists a remapped shortcut to `<config_dir>/keymap.toml` using `toml_edit`.
    pub fn save_binding(config_dir: &Path, action_id: &str, shortcut: &str) -> Result<(), String> {
        let path = config_dir.join("keymap.toml");
        write_setting_value(&path, "bindings", action_id, Value::from(shortcut))
    }
}

/// Replaces `mod-` with the current platform primary modifier.
pub fn expand_mod(shortcut: &str) -> String {
    let primary = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    shortcut.replace("mod-", &format!("{primary}-"))
}

/// Converts a GPUI `Keystroke` pressed during Settings shortcut capture into a `mod-...` token.
pub fn keystroke_to_portable_shortcut(
    key: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    platform: bool,
) -> Option<String> {
    let normalized_key = key.trim().to_ascii_lowercase();
    if normalized_key.is_empty()
        || matches!(
            normalized_key.as_str(),
            "control" | "shift" | "alt" | "meta" | "super" | "command"
        )
    {
        return None;
    }

    let is_mod = if cfg!(target_os = "macos") {
        platform
    } else {
        ctrl
    };

    let mut parts = Vec::new();
    if is_mod {
        parts.push("mod");
    } else if ctrl {
        parts.push("ctrl");
    }
    if alt {
        parts.push("alt");
    }
    if shift {
        parts.push("shift");
    }
    parts.push(normalized_key.as_str());
    Some(parts.join("-"))
}

/// Normalizes a shortcut string into canonical JS form (`ctrl+shift+t`, `alt+arrowleft`, etc.).
fn normalize_for_js(raw: &str) -> Option<String> {
    let expanded = expand_mod(raw).to_ascii_lowercase();
    let mut ctrl = false;
    let mut meta = false;
    let mut alt = false;
    let mut shift = false;
    let mut key: Option<String> = None;

    for token in expanded.split('-').filter(|t| !t.is_empty()) {
        match token {
            "ctrl" => ctrl = true,
            "cmd" | "meta" => meta = true,
            "alt" => alt = true,
            "shift" => shift = true,
            "left" => key = Some("arrowleft".into()),
            "right" => key = Some("arrowright".into()),
            "up" => key = Some("arrowup".into()),
            "down" => key = Some("arrowdown".into()),
            other => key = Some(other.to_string()),
        }
    }

    let final_key = key?;
    let mut parts = Vec::new();
    if ctrl {
        parts.push("ctrl");
    }
    if meta {
        parts.push("meta");
    }
    if alt {
        parts.push("alt");
    }
    if shift {
        parts.push("shift");
    }
    parts.push(&final_key);
    Some(parts.join("+"))
}

#[cfg(test)]
mod tests {
    use super::{Keymap, expand_mod, keystroke_to_portable_shortcut};

    #[test]
    fn keymap_toml_always_overrides_default_shortcuts() {
        let custom = r#"
[bindings]
new_tab = "mod-n"
open_url = "mod-o"
"#;
        let keymap = Keymap::parse_overlay(custom).expect("parse keymap");
        assert_eq!(keymap.shortcut("new_tab"), "mod-n");
        assert_eq!(keymap.shortcut("open_url"), "mod-o");
        assert_eq!(keymap.shortcut("close_tab"), "mod-w");
    }

    #[test]
    fn mod_token_expands_to_platform_modifier() {
        let expanded = expand_mod("mod-shift-p");
        if cfg!(target_os = "macos") {
            assert_eq!(expanded, "cmd-shift-p");
        } else {
            assert_eq!(expanded, "ctrl-shift-p");
        }
    }

    #[test]
    fn js_bindings_export_contains_configured_shortcuts() {
        let mut keymap = Keymap::default();
        keymap.set_shortcut("new_tab", "mod-n".into());
        let json = keymap.to_js_bindings_json();
        assert!(json.contains("\"new_tab\""));
        assert!(json.contains("\"toggle_sidebar\""));
    }

    #[test]
    fn keystroke_capture_formats_portable_mod_shortcut() {
        let formatted = if cfg!(target_os = "macos") {
            keystroke_to_portable_shortcut("k", false, false, true, true)
        } else {
            keystroke_to_portable_shortcut("k", true, false, true, false)
        };
        assert_eq!(formatted.as_deref(), Some("mod-shift-k"));
    }
}

//! Configuration, presets, themes, and hot-reload persistence for Fjor.
//!
//! Files on disk (`settings.toml`, `keymap.toml`, `themes/*.toml`, `presets/*.toml`)
//! are the single source of truth. UI edits write back through `toml_edit` so user
//! comments and formatting are never lost.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table, Value};

use crate::bangs::SearchConfig;
use crate::extensions::ExtensionRegistry;
use crate::i18n::Language;
use crate::opsec::{NetworkConfig, OpsecConfig};

/// Top-level browser interface layout mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutMode {
    /// Zen-inspired vertical sidebar rail (`Ctrl+B` toggles it cleanly), VSCode/Zed styling.
    #[default]
    #[serde(alias = "zen")]
    Sidebar,
    /// Feather-style: single thin top tab bar + URL/command palette (`mod-l`), split panes.
    Feather,
    /// Classic minimal: thin tab bar + always-visible compact address/navigation bar.
    Classic,
}

impl LayoutMode {
    /// Serialized TOML identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sidebar => "zen",
            Self::Feather => "feather",
            Self::Classic => "classic",
        }
    }

    /// Cycles to the next layout mode for quick keyboard toggling.
    pub fn next(self) -> Self {
        match self {
            Self::Sidebar => Self::Feather,
            Self::Feather => Self::Classic,
            Self::Classic => Self::Sidebar,
        }
    }
}

/// How the address bar is presented in `feather` and `sidebar` layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AddressBarMode {
    #[default]
    Palette,
    Bar,
}

impl AddressBarMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Palette => "palette",
            Self::Bar => "bar",
        }
    }
}

/// Which edge hosts the vertical tab rail in `sidebar` layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SidebarSide {
    #[default]
    Left,
    Right,
}

impl SidebarSide {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

/// Tab strip presentation matching Feather's tab modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabMode {
    #[default]
    Normal,
    Compact,
    Collapsed,
}

impl TabMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Compact => "compact",
            Self::Collapsed => "collapsed",
        }
    }

    pub fn label_fr(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Compact => "Compact (barres 10 px)",
            Self::Collapsed => "Replié (bandeau latéral)",
        }
    }
}

/// Window backdrop / transparency style (`[ui] backdrop`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowBackdrop {
    #[default]
    Opaque,
    Transparent,
    Acrylic,
    Frosted,
    Mica,
}

impl WindowBackdrop {
    /// All selectable backdrop modes in UI display order.
    pub const ALL: [Self; 5] = [
        Self::Opaque,
        Self::Transparent,
        Self::Acrylic,
        Self::Frosted,
        Self::Mica,
    ];

    /// Serialized TOML identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Opaque => "opaque",
            Self::Transparent => "transparent",
            Self::Acrylic => "acrylic",
            Self::Frosted => "frosted",
            Self::Mica => "mica",
        }
    }

    /// Returns true if the window uses alpha transparency or compositor blur.
    pub fn is_translucent(self) -> bool {
        !matches!(self, Self::Opaque)
    }

    /// Maps this backdrop mode to GPUI's native `WindowBackgroundAppearance`.
    pub fn to_gpui_appearance(self) -> gpui_kit::WindowBackgroundAppearance {
        match self {
            Self::Opaque => gpui_kit::WindowBackgroundAppearance::Opaque,
            Self::Transparent => gpui_kit::WindowBackgroundAppearance::Transparent,
            Self::Acrylic | Self::Frosted => gpui_kit::WindowBackgroundAppearance::Blurred,
            Self::Mica => gpui_kit::WindowBackgroundAppearance::MicaBackdrop,
        }
    }
}

/// `[ui]` section of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub layout: LayoutMode,
    #[serde(default)]
    pub address_bar: AddressBarMode,
    #[serde(default)]
    pub sidebar_side: SidebarSide,
    /// When `false` (Feather suite default), hides the OS/GNOME system titlebar.
    #[serde(default)]
    pub system_titlebar: bool,
    /// Renders minimize/maximize/close window controls directly inside the Fjor window.
    #[serde(default = "default_true")]
    pub window_controls: bool,
    /// Window backdrop mode (`opaque`, `transparent`, `acrylic`, `frosted`, `mica`).
    #[serde(default)]
    pub backdrop: WindowBackdrop,
    /// Chrome surface opacity (`0.35..=1.0`) used when `backdrop` is translucent.
    #[serde(default = "default_backdrop_opacity")]
    pub backdrop_opacity: f32,
    /// Syncs WebView page CSS variables, color-scheme, scrollbars, and selection with Fjor's theme.
    #[serde(default = "default_true")]
    pub theme_webview: bool,
    /// Enables blinking text cursor in URL/search/command/find inputs.
    #[serde(default = "default_true")]
    pub cursor_blink: bool,
    /// Cursor blink interval in milliseconds (`200..=1500`).
    #[serde(default = "default_cursor_blink_ms")]
    pub cursor_blink_ms: u64,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_true")]
    pub animations: bool,
    #[serde(default)]
    pub zoom: i32,
    #[serde(default = "default_homepage")]
    pub homepage: String,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            language: Language::default(),
            layout: LayoutMode::default(),
            address_bar: AddressBarMode::default(),
            sidebar_side: SidebarSide::default(),
            system_titlebar: false,
            window_controls: true,
            backdrop: WindowBackdrop::Opaque,
            backdrop_opacity: default_backdrop_opacity(),
            theme_webview: true,
            cursor_blink: true,
            cursor_blink_ms: default_cursor_blink_ms(),
            theme: default_theme(),
            animations: true,
            zoom: 0,
            homepage: default_homepage(),
            sidebar_width: default_sidebar_width(),
        }
    }
}

/// `[tabs]` section of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TabsConfig {
    #[serde(default)]
    pub mode: TabMode,
}

/// `[adblock]` section of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdblockConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub allowlist: Vec<String>,
    #[serde(default)]
    pub list_urls: Vec<String>,
}

impl Default for AdblockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            allowlist: Vec::new(),
            list_urls: Vec::new(),
        }
    }
}

/// `[extensions]` section of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExtensionsConfig {
    #[serde(default)]
    pub disabled: Vec<String>,
}

/// `[sync]` section of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncConfig {
    #[serde(default)]
    pub repo: Option<String>,
}

/// Selectable web rendering engine backend (`[engine] backend`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineBackendKind {
    /// Native system WebView via `gpui-webview` / `wry` (WebKitGTK, WKWebView, WebView2).
    #[default]
    System,
    /// Dedicated Gecko runtime backed by installed Firefox / LibreWolf / Waterfox.
    Gecko,
    /// Optional crash-isolated Servo 0.8.0 child process (`fjor-renderer`).
    Servo,
}

impl EngineBackendKind {
    /// Serialized TOML value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Gecko => "gecko",
            Self::Servo => "servo",
        }
    }
}

/// `[engine]` section of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EngineConfig {
    #[serde(default)]
    pub backend: EngineBackendKind,
    #[serde(default)]
    pub gecko_binary: Option<String>,
}

/// Root Fjor configuration loaded from `settings.toml` + optional active preset.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub engine: EngineConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub tabs: TabsConfig,
    #[serde(default)]
    pub search: SearchConfig,
    #[serde(default)]
    pub adblock: AdblockConfig,
    #[serde(default)]
    pub opsec: OpsecConfig,
    #[serde(default)]
    pub network: NetworkConfig,
    #[serde(default)]
    pub extensions: ExtensionsConfig,
    #[serde(default)]
    pub sync: SyncConfig,
}

impl Config {
    /// Converts integer `[ui] zoom` steps into a Servo page zoom factor (10% per step).
    pub fn page_zoom_factor(&self) -> f32 {
        (1.0 + (self.ui.zoom as f32 * 0.1)).clamp(0.3, 3.0)
    }

    /// Clamped backdrop alpha (`0.35..=1.0`, or `1.0` when `backdrop == Opaque`).
    pub fn effective_opacity(&self) -> f32 {
        if !self.ui.backdrop.is_translucent() {
            1.0
        } else {
            self.ui.backdrop_opacity.clamp(0.35, 1.0)
        }
    }

    /// Returns whether an always-visible address bar should be drawn for the current layout.
    pub fn shows_address_bar(&self) -> bool {
        matches!(self.ui.layout, LayoutMode::Classic)
            || matches!(self.ui.address_bar, AddressBarMode::Bar)
    }
}

fn default_theme() -> String {
    "Dark".to_string()
}

fn default_homepage() -> String {
    "fjor://newtab".to_string()
}

fn default_true() -> bool {
    true
}

fn default_sidebar_width() -> f32 {
    220.0
}

fn default_backdrop_opacity() -> f32 {
    0.85
}

fn default_cursor_blink_ms() -> u64 {
    530
}

/// Generates CSS injected into WebViews so page scrollbars, caret, selection, color-scheme,
/// and root background follow Fjor's active theme and backdrop transparency.
pub fn build_webview_theme_css(
    palette: &ThemePalette,
    transparent_bg: bool,
    opacity: f32,
) -> String {
    let hex = |rgb: u32| format!("#{:06x}", rgb & 0x00ff_ffff);
    let scheme = if palette.is_dark { "dark" } else { "light" };
    let r = (palette.background >> 16) & 0xff;
    let g = (palette.background >> 8) & 0xff;
    let b = palette.background & 0xff;
    let clamped_alpha = opacity.clamp(0.25, 1.0);
    let root_bg = if transparent_bg {
        "transparent".to_string()
    } else if (clamped_alpha - 1.0).abs() > 0.01 {
        format!("rgba({r}, {g}, {b}, {clamped_alpha:.2})")
    } else {
        hex(palette.background)
    };

    format!(
        ":root {{\n\
         color-scheme: {scheme};\n\
         --fjor-bg: {root_bg};\n\
         --fjor-fg: {fg};\n\
         --fjor-muted: {muted};\n\
         --fjor-border: {border};\n\
         --fjor-accent: {accent};\n\
         accent-color: {accent};\n\
         caret-color: {accent};\n\
         scrollbar-color: {border} transparent;\n\
         scrollbar-width: thin;\n\
         }}\n\
         html {{ background-color: {root_bg}; }}\n\
         ::selection {{ background: {accent}; color: {accent_fg}; }}\n\
         input, textarea {{ caret-color: {accent}; }}\n\
         ::-webkit-scrollbar {{ width: 8px; height: 8px; }}\n\
         ::-webkit-scrollbar-track {{ background: transparent; }}\n\
         ::-webkit-scrollbar-thumb {{ background: {border}; border-radius: 4px; }}\n\
         ::-webkit-scrollbar-thumb:hover {{ background: {accent}; }}\n",
        fg = hex(palette.foreground),
        muted = hex(palette.muted),
        border = hex(palette.border),
        accent = hex(palette.accent),
        accent_fg = hex(palette.accent_foreground),
    )
}

/// Resolved platform directories with test/experiment environment variable overrides.
#[derive(Debug, Clone)]
pub struct AppDirs {
    pub config: PathBuf,
    pub state: PathBuf,
    pub data: PathBuf,
}

impl AppDirs {
    /// Resolves `FJOR_CONFIG_DIR`, `FJOR_STATE_DIR`, and `FJOR_DATA_DIR` or platform defaults.
    pub fn resolve() -> Self {
        let config = std::env::var_os("FJOR_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::config_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("fjor")
            });
        let state = std::env::var_os("FJOR_STATE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::state_dir()
                    .or_else(dirs::data_local_dir)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("fjor")
            });
        let data = std::env::var_os("FJOR_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::data_local_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("fjor")
            });
        Self {
            config,
            state,
            data,
        }
    }

    /// Path to `settings.toml` (or `presets/<name>.toml` when a preset is active).
    pub fn active_settings_file(&self, preset: Option<&str>) -> PathBuf {
        match preset {
            Some(name) => self.config.join("presets").join(format!("{name}.toml")),
            None => self.config.join("settings.toml"),
        }
    }

    /// Ensures the config directory exists and writes commented French defaults on first launch.
    pub fn ensure_defaults(&self) -> Result<(), String> {
        fs::create_dir_all(&self.config)
            .map_err(|err| format!("impossible de créer le dossier de configuration : {err}"))?;
        fs::create_dir_all(self.config.join("themes"))
            .map_err(|err| format!("impossible de créer le dossier des thèmes : {err}"))?;
        fs::create_dir_all(self.config.join("presets"))
            .map_err(|err| format!("impossible de créer le dossier des presets : {err}"))?;
        fs::create_dir_all(&self.state)
            .map_err(|err| format!("impossible de créer le dossier d'état : {err}"))?;
        fs::create_dir_all(self.data.join("blocklists"))
            .map_err(|err| format!("impossible de créer le dossier de données : {err}"))?;

        let settings_path = self.config.join("settings.toml");
        if !settings_path.exists() {
            fs::write(&settings_path, DEFAULT_SETTINGS_TOML)
                .map_err(|err| format!("impossible d'écrire settings.toml : {err}"))?;
        }

        let keymap_path = self.config.join("keymap.toml");
        if !keymap_path.exists() {
            fs::write(&keymap_path, DEFAULT_KEYMAP_TOML)
                .map_err(|err| format!("impossible d'écrire keymap.toml : {err}"))?;
        }

        let verdant_path = self.config.join("themes").join("verdant.toml");
        let outdated = fs::read_to_string(&verdant_path).is_ok_and(|t| t == OLD_VERDANT_THEME_TOML);
        if !verdant_path.exists() || outdated {
            fs::write(&verdant_path, VERDANT_THEME_TOML)
                .map_err(|err| format!("impossible d'écrire themes/verdant.toml : {err}"))?;
        }

        ExtensionRegistry::ensure_default_files(&self.config.join("extensions"))?;

        Ok(())
    }
}

/// Commented French default `settings.toml` written on first launch.
pub const DEFAULT_SETTINGS_TOML: &str = r#"# Configuration de Fjor — rechargée automatiquement à l'enregistrement.
# Toutes les clés sont facultatives ; les valeurs ci-dessous sont les défauts.

[engine]
# Moteur de rendu web : "system" (WebView natif), "gecko" (Firefox/Gecko) ou "servo"
backend = "system"
# Chemin explicite vers le binaire Gecko (facultatif, détection automatique sinon)
# gecko_binary = "/usr/bin/firefox"

[ui]
# Langue de l'interface (suite Feather) : "fr", "en", "es" ou "de"
language = "fr"
# Disposition de l'interface : "zen" (barre latérale), "feather" ou "classic"
layout = "zen"
# Barre d'adresse (pour feather et zen) : "palette" ou "bar"
address_bar = "palette"
# Côté de la barre latérale (en mode zen) : "left" ou "right"
sidebar_side = "left"
# Masquer la barre de titre système (GNOME) : false = sans bordure système (style Feather)
system_titlebar = false
# Afficher les boutons de fenêtre (− □ ×) directement dans Fjor
window_controls = true
# Fond de fenêtre : "opaque", "transparent", "acrylic", "frosted" ou "mica"
backdrop = "opaque"
# Opacité de l'interface lorsque backdrop != "opaque" (0.35..1.0)
backdrop_opacity = 0.85
# Synchroniser les WebViews (couleurs, scrollbars, curseur, sélection) avec le thème Fjor
theme_webview = true
# Curseur clignotant dans les champs de saisie
cursor_blink = true
cursor_blink_ms = 530
# Thème : "Dark", "Light", "Verdant" ou le nom d'un fichier dans themes/
theme = "Dark"
# Animations fluides (60 images/s)
animations = true
# Zoom de page en crans (+10 % par cran)
zoom = 0
# Page ouverte dans un nouvel onglet
homepage = "fjor://newtab"

[tabs]
# Mode d'onglets : "normal", "compact" (barres 10 px) ou "collapsed" (bandeau replié)
mode = "normal"

[search]
# Moteur de recherche par défaut ({} est remplacé par la requête)
default = "https://duckduckgo.com/?q={}"

[search.bangs]
g = "https://www.google.com/search?q={}"
gh = "https://github.com/search?q={}"
mdn = "https://developer.mozilla.org/fr/search?q={}"
yt = "https://www.youtube.com/results?search_query={}"
w = "https://fr.wikipedia.org/w/index.php?search={}"
rs = "https://docs.rs/releases/search?query={}"
crates = "https://crates.io/search?q={}"

[adblock]
# Bloqueur de publicités et de traqueurs intégré
enabled = true
# Sites sur lesquels le bloqueur est désactivé (ex : ["exemple.fr"])
allowlist = []

[opsec]
# Session éphémère (incognito WebView, aucun cookie persistant)
incognito = false
# Mettre à niveau automatiquement http:// vers https:// (hors localhost)
https_only = false
# Supprimer les paramètres de suivi (utm_*, fbclid, gclid…)
strip_tracking_params = true
# Bloquer les fuites IP WebRTC
block_webrtc = false
# Durcissement anti-empreinte (GPC, DNT, sendBeacon, hardwareConcurrency)
fingerprint_hardening = false
# Bloquer la lecture automatique des médias
block_autoplay = true
# Profil User-Agent : "standard", "firefoxlinux", "minimal" ou "custom"
user_agent = "standard"

[network]
# Proxy : "none", "http", "socks5" ou "tor" (127.0.0.1:9050)
proxy_mode = "none"
proxy_host = "127.0.0.1"
proxy_port = 9050
# DNS chiffré (DoH) : "system", "cloudflare", "quad9", "mullvad", "nextdns" ou "custom"
dns_provider = "system"
dns_custom_url = ""
# Afficher un indicateur VPN dans la barre latérale
vpn_guard = false

[extensions]
# Extensions Lua désactivées par identifiant (dans extensions/*.lua)
disabled = []
"#;

/// Commented French default `keymap.toml` written on first launch.
pub const DEFAULT_KEYMAP_TOML: &str = r#"# Raccourcis de Fjor — "mod" vaut Cmd sur macOS et Ctrl ailleurs.
# Ce fichier a toujours le dernier mot sur les défauts et les extensions.
#
# Exemple :
# [bindings]
# new_tab = "mod-t"
# close_tab = "mod-w"
# reopen_tab = "mod-shift-t"
# open_url = "mod-l"
# toggle_sidebar = "mod-b"
# command_palette = "mod-shift-p"
# split_right = "mod-\\"
# open_settings = "mod-,"

[bindings]
"#;

/// Verdant, the Feather suite's theme: the very file Feather ships, in
/// gpui-kit's theme format (so a Feather theme works in Fjor, and back).
pub const VERDANT_THEME_TOML: &str = include_str!("../assets/themes/verdant.toml");

/// The Verdant copy earlier versions wrote into `themes/`, in Fjor's former
/// 15-color format: left untouched, it is replaced by the current one.
const OLD_VERDANT_THEME_TOML: &str = r##"# Verdant (Feather suite — sakura, mint, lavender, peach on deep plum)
name = "Verdant"
mode = "dark"

[colors]
background = "#1b1720"
foreground = "#f2e6ee"
muted = "#252029"
muted_foreground = "#9b91a5"
border = "#2e2833"
accent = "#a8dcc5"
accent_foreground = "#1b1720"
tab_bar = "#17141b"
tab_active = "#2f2836"
status_bar = "#17141b"
danger = "#e58aa8"
warning = "#f5d6a5"
info = "#a8d8e8"
""##;

/// Resolved UI color tokens — never hard-coded in views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub background: u32,
    pub foreground: u32,
    pub muted: u32,
    pub muted_foreground: u32,
    pub border: u32,
    pub accent: u32,
    pub accent_foreground: u32,
    pub tab_bar: u32,
    pub tab_active: u32,
    pub status_bar: u32,
    /// A list's active row (Feather's open file in the explorer).
    pub list_active: u32,
    /// A list row under the mouse.
    pub list_hover: u32,
    /// Floating panels: the palette, menus.
    pub popover: u32,
    /// The highlighted row of the palette and of menus.
    pub selection: u32,
    pub danger: u32,
    pub warning: u32,
    pub info: u32,
}

impl ThemePalette {
    /// Sober VSCode/Zed-inspired dark theme (default).
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            background: 0x181a1f,
            foreground: 0xdce0e8,
            muted: 0x21242b,
            muted_foreground: 0x828997,
            border: 0x282c34,
            accent: 0x61afef,
            accent_foreground: 0x111317,
            tab_bar: 0x131519,
            tab_active: 0x262a33,
            status_bar: 0x131519,
            list_active: 0x262a33,
            list_hover: 0x21242b,
            popover: 0x1f2228,
            selection: 0x2c313a,
            danger: 0xe06c75,
            warning: 0xe5c07b,
            info: 0x61afef,
        }
    }

    /// Sober built-in light theme (the chrome reads gpui-kit's theme; kept
    /// for tests of the page CSS).
    #[cfg(test)]
    pub fn light() -> Self {
        Self {
            is_dark: false,
            background: 0xf7f8fa,
            foreground: 0x1b1f27,
            muted: 0xeaeef3,
            muted_foreground: 0x5c6678,
            border: 0xd4dbe4,
            accent: 0x247a68,
            accent_foreground: 0xffffff,
            tab_bar: 0xedf0f5,
            tab_active: 0xffffff,
            status_bar: 0xedf0f5,
            list_active: 0xffffff,
            list_hover: 0xeaeef3,
            popover: 0xffffff,
            selection: 0xe2e8f0,
            danger: 0xc93b47,
            warning: 0xb07219,
            info: 0x2b6cb0,
        }
    }

    /// The chrome's colors, read from gpui-kit's active theme: Fjor and the
    /// gpui-kit widgets it uses (inputs, buttons, menus) then share the very
    /// same colors, as in Feather.
    pub fn from_theme(theme: &gpui_kit::component::Theme) -> Self {
        let hex = |color: gpui_kit::Hsla| {
            let c = gpui_kit::Rgba::from(color);
            let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
            (channel(c.r) << 16) | (channel(c.g) << 8) | channel(c.b)
        };
        Self {
            is_dark: theme.mode.is_dark(),
            background: hex(theme.background),
            foreground: hex(theme.foreground),
            muted: hex(theme.muted),
            muted_foreground: hex(theme.muted_foreground),
            border: hex(theme.border),
            accent: hex(theme.primary),
            accent_foreground: hex(theme.primary_foreground),
            tab_bar: hex(theme.tab_bar),
            tab_active: hex(theme.tab_active),
            // Like Feather's status bar, which paints no background of its own.
            status_bar: hex(theme.background),
            list_active: hex(theme.list_active),
            list_hover: hex(theme.list_hover),
            popover: hex(theme.popover),
            selection: hex(theme.accent),
            danger: hex(theme.danger),
            warning: hex(theme.warning),
            info: hex(theme.info),
        }
    }
}

/// A theme chosen by name: gpui-kit's own dark or light theme (Feather's
/// `dark` and `light`), or a theme file (`themes/<name>.toml`, then the
/// bundled Verdant). The warning, in French, says why the dark theme is used
/// instead.
pub fn resolve_theme(
    name: &str,
    config_dir: &Path,
) -> (Option<gpui_kit::component::ThemeConfig>, Option<String>) {
    match name.to_ascii_lowercase().as_str() {
        "dark" | "sombre" | "light" | "clair" => return (None, None),
        _ => {}
    }
    // A user copy (themes/verdant.toml included) wins over the bundled one.
    let themes_dir = config_dir.join("themes");
    let file = [
        themes_dir.join(format!("{name}.toml")),
        themes_dir.join(format!("{}.toml", name.to_ascii_lowercase())),
    ]
    .into_iter()
    .find(|p| p.exists());
    if let Some(path) = file {
        return match fs::read_to_string(&path) {
            Ok(raw) => match parse_theme_toml(&raw) {
                Ok(theme) => (Some(theme), None),
                Err(err) => (None, Some(format!("thème « {name} » invalide : {err}"))),
            },
            Err(err) => (
                None,
                Some(format!("impossible de lire le thème « {name} » : {err}")),
            ),
        };
    }
    if name.eq_ignore_ascii_case("verdant") {
        return (parse_theme_toml(VERDANT_THEME_TOML).ok(), None);
    }
    (
        None,
        Some(format!("thème inconnu « {name} », retour au thème sombre")),
    )
}

/// Applies the theme `name` to gpui-kit (the whole interface follows it) and
/// returns the chrome's colors, with a warning when it fell back to dark.
pub fn apply_theme(
    name: &str,
    config_dir: &Path,
    cx: &mut gpui_kit::App,
) -> (ThemePalette, Option<String>) {
    use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
    let (custom, warning) = resolve_theme(name, config_dir);
    let (default_dark, default_light) = {
        let registry = ThemeRegistry::global(cx);
        (
            registry.default_dark_theme().clone(),
            registry.default_light_theme().clone(),
        )
    };
    let mode = {
        let theme = Theme::global_mut(cx);
        // Back to the defaults, then the chosen theme on top.
        theme.dark_theme = default_dark;
        theme.light_theme = default_light;
        match custom {
            Some(config) => {
                let mode = config.mode;
                if mode.is_dark() {
                    theme.dark_theme = std::rc::Rc::new(config);
                } else {
                    theme.light_theme = std::rc::Rc::new(config);
                }
                mode
            }
            None if matches!(name.to_ascii_lowercase().as_str(), "light" | "clair") => {
                ThemeMode::Light
            }
            None => ThemeMode::Dark,
        }
    };
    Theme::change(mode, None, cx);
    (ThemePalette::from_theme(Theme::global(cx)), warning)
}

/// Parses a theme file: gpui-kit's theme format in TOML, exactly Feather's
/// (every key optional, `name` required).
pub fn parse_theme_toml(raw: &str) -> Result<gpui_kit::component::ThemeConfig, String> {
    let theme: gpui_kit::component::ThemeConfig =
        toml::from_str(raw).map_err(|err| format_toml_error("thème", err))?;
    if theme.name.is_empty() {
        return Err("il manque name = \"…\"".into());
    }
    Ok(theme)
}

/// Loads `settings.toml`, optionally overlaying `presets/<preset>.toml` one level deep.
pub fn load_config(dirs: &AppDirs, preset: Option<&str>) -> Result<Config, String> {
    let base_path = dirs.config.join("settings.toml");
    let base_raw = if base_path.exists() {
        fs::read_to_string(&base_path)
            .map_err(|err| format!("impossible de lire settings.toml : {err}"))?
    } else {
        String::new()
    };

    let preset_raw = if let Some(name) = preset {
        let preset_path = dirs.config.join("presets").join(format!("{name}.toml"));
        Some((
            format!("presets/{name}.toml"),
            fs::read_to_string(&preset_path)
                .map_err(|err| format!("impossible de lire presets/{name}.toml : {err}"))?,
        ))
    } else {
        None
    };

    parse_config_with_preset(
        &base_raw,
        preset_raw.as_ref().map(|(n, r)| (n.as_str(), r.as_str())),
    )
}

/// Pure function merging base TOML and an optional partial preset TOML one level deep.
pub fn parse_config_with_preset(
    base_raw: &str,
    preset: Option<(&str, &str)>,
) -> Result<Config, String> {
    let mut base_value: toml::Value = if base_raw.trim().is_empty() {
        toml::Value::Table(toml::map::Map::new())
    } else {
        toml::from_str(base_raw).map_err(|err| format_toml_error("settings.toml", err))?
    };

    if let Some((preset_name, preset_raw)) = preset
        && !preset_raw.trim().is_empty()
    {
        let overlay: toml::Value =
            toml::from_str(preset_raw).map_err(|err| format_toml_error(preset_name, err))?;
        merge_toml_one_level(&mut base_value, overlay);
    }

    base_value
        .try_into::<Config>()
        .map_err(|err| format_toml_error("settings.toml", err))
}

/// Merges `overlay` onto `base` so each section key in `overlay` replaces only that key in `base`.
fn merge_toml_one_level(base: &mut toml::Value, overlay: toml::Value) {
    let (toml::Value::Table(base_map), toml::Value::Table(overlay_map)) = (base, overlay) else {
        return;
    };

    for (section_key, overlay_val) in overlay_map {
        match (base_map.get_mut(&section_key), overlay_val) {
            (Some(toml::Value::Table(base_section)), toml::Value::Table(overlay_section)) => {
                for (key, value) in overlay_section {
                    base_section.insert(key, value);
                }
            }
            (_, other) => {
                base_map.insert(section_key, other);
            }
        }
    }
}

/// Writes a single `[section] key = value` into a TOML file using `toml_edit`, preserving comments.
pub fn write_setting_value(
    path: &Path,
    section: &str,
    key: &str,
    value: Value,
) -> Result<(), String> {
    let existing = fs::read_to_string(path).unwrap_or_default();
    let mut doc: DocumentMut = existing
        .parse()
        .map_err(|err| format!("fichier TOML invalide ({}) : {err}", path.display()))?;

    if !doc.contains_key(section) {
        doc[section] = Item::Table(Table::new());
    }
    if let Some(table) = doc[section].as_table_mut() {
        table[key] = Item::Value(value);
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("impossible de créer le dossier : {err}"))?;
    }
    let part_path = path.with_extension("toml.part");
    fs::write(&part_path, doc.to_string())
        .map_err(|err| format!("impossible d'écrire {} : {err}", path.display()))?;
    fs::rename(&part_path, path)
        .map_err(|err| format!("impossible de remplacer {} : {err}", path.display()))?;
    Ok(())
}

/// Lists valid preset names available in `<config_dir>/presets/*.toml`.
pub fn list_presets(config_dir: &Path) -> Vec<String> {
    let presets_dir = config_dir.join("presets");
    let Ok(entries) = fs::read_dir(presets_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("toml"))
        .filter_map(|path| {
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .map(ToOwned::to_owned)
        })
        .filter(|name| is_valid_preset_name(name))
        .collect();
    names.sort();
    names
}

/// Returns true for valid CLI preset identifiers (lowercase, digits, `-`, `_`, not reserved).
pub fn is_valid_preset_name(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "version",
        "bench",
        "help",
        "preset",
        "check",
        "dump-api",
        "new-window",
    ];
    !name.is_empty()
        && !RESERVED.contains(&name)
        && name
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

fn format_toml_error(file_name: &str, err: toml::de::Error) -> String {
    if let Some(span) = err.span() {
        format!("{file_name} (octet {}) : {}", span.start, err.message())
    } else {
        format!("{file_name} : {}", err.message())
    }
}

/// Computes a deterministic 64-bit FNV-1a hash (used for socket names and file change detection).
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use std::fs;

    use toml_edit::Value;

    use super::{
        EngineBackendKind, LayoutMode, TabMode, ThemePalette, VERDANT_THEME_TOML,
        parse_config_with_preset, parse_theme_toml, write_setting_value,
    };

    #[test]
    fn engine_backend_defaults_to_system_and_accepts_gecko_preset() {
        let default_cfg = parse_config_with_preset("", None).expect("parse default");
        assert_eq!(default_cfg.engine.backend, EngineBackendKind::System);

        let gecko_cfg = parse_config_with_preset(
            "[engine]\nbackend = \"system\"\n",
            Some(("presets/gecko.toml", "[engine]\nbackend = \"gecko\"\n")),
        )
        .expect("merge gecko preset");
        assert_eq!(gecko_cfg.engine.backend, EngineBackendKind::Gecko);
    }

    #[test]
    fn a_preset_replaces_only_the_keys_it_sets() {
        let base = r#"
[ui]
layout = "feather"
theme = "Dark"
zoom = 2

[tabs]
mode = "compact"
"#;
        let preset = r#"
[ui]
layout = "sidebar"
"#;
        let merged = parse_config_with_preset(base, Some(("presets/sidebar.toml", preset)))
            .expect("merge preset");
        assert_eq!(merged.ui.layout, LayoutMode::Sidebar);
        assert_eq!(merged.ui.theme, "Dark");
        assert_eq!(merged.ui.zoom, 2);
        assert_eq!(merged.tabs.mode, TabMode::Compact);
    }

    #[test]
    fn invalid_toml_returns_error_mentioning_filename() {
        let err = parse_config_with_preset("[ui\nlayout = 123", None).unwrap_err();
        assert!(err.contains("settings.toml"));
    }

    #[test]
    fn editing_a_setting_preserves_user_comments() {
        let path =
            std::env::temp_dir().join(format!("fjor-config-edit-{}.toml", std::process::id()));
        let initial =
            "# Mon commentaire important\n[ui]\n# Choix de disposition\nlayout = \"feather\"\n";
        fs::write(&path, initial).unwrap();

        write_setting_value(&path, "ui", "layout", Value::from("classic")).unwrap();
        let updated = fs::read_to_string(&path).unwrap();
        assert!(updated.contains("# Mon commentaire important"));
        assert!(updated.contains("# Choix de disposition"));
        assert!(updated.contains("layout = \"classic\""));

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn bundled_verdant_theme_is_feathers_and_parses() {
        assert_eq!(
            VERDANT_THEME_TOML,
            include_str!("../assets/themes/verdant.toml")
        );
        let theme = parse_theme_toml(VERDANT_THEME_TOML).expect("parse verdant");
        assert_eq!(theme.name.as_ref(), "Verdant");
        assert!(theme.mode.is_dark());
        assert!(
            parse_theme_toml("mode = \"dark\"").is_err(),
            "a theme needs a name"
        );
    }

    #[test]
    fn themes_resolve_like_feathers() {
        let dir = std::env::temp_dir().join(format!("fjor-themes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("themes")).unwrap();
        // gpui-kit's own dark and light themes: no file, no warning.
        assert!(matches!(super::resolve_theme("Dark", &dir), (None, None)));
        assert!(matches!(super::resolve_theme("light", &dir), (None, None)));
        let (verdant, warning) = super::resolve_theme("Verdant", &dir);
        assert!(verdant.is_some() && warning.is_none());
        // A user file wins, a broken one says why, an unknown name too.
        fs::write(
            dir.join("themes/mine.toml"),
            "name = \"Mine\"\nmode = \"light\"\n",
        )
        .unwrap();
        let (mine, _) = super::resolve_theme("mine", &dir);
        assert!(!mine.expect("user theme").mode.is_dark());
        fs::write(dir.join("themes/broken.toml"), "name = [").unwrap();
        assert!(super::resolve_theme("broken", &dir).1.is_some());
        assert!(super::resolve_theme("nope", &dir).1.is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn webview_theme_css_syncs_variables_and_transparency() {
        let css_solid = super::build_webview_theme_css(&ThemePalette::dark(), false, 1.0);
        assert!(css_solid.contains("--fjor-accent: #61afef"));
        assert!(css_solid.contains("color-scheme: dark"));

        let css_transp = super::build_webview_theme_css(&ThemePalette::light(), true, 0.8);
        assert!(css_transp.contains("background-color: transparent"));
        assert!(css_transp.contains("color-scheme: light"));
    }
}

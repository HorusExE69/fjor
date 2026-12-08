//! Sandboxed Lua 5.4 extension runtime for Fjor (matching Feather's extension architecture).
//!
//! Extensions live as `*.lua` files in `<config_dir>/extensions/`, hot-reload when modified,
//! and declare metadata, CSS/JS injections, custom new-tab pages (`bonjourr.lua`), URL hooks,
//! and palette commands through the global `fjor` Lua API (`LUA_API_VERSION`).

use std::cell::RefCell;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Function, Lua, LuaOptions, RegistryKey, StdLib, Table, Value};

use crate::config::ThemePalette;

/// Version of the `fjor` Lua extension API.
pub const LUA_API_VERSION: u32 = 1;

/// Maximum per-extension JSON storage payload size (512 KiB).
pub const MAX_EXTENSION_STORAGE_BYTES: usize = 512 * 1024;

/// Sanitizes an extension storage ID into lowercase ASCII `[a-z0-9_-]{1,64}` to prevent path traversal.
pub fn sanitize_extension_storage_id(id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// Returns `<extensions_dir>/data/<safe_id>.json` if `id` is valid.
pub fn extension_storage_path(extensions_dir: &Path, id: &str) -> Option<PathBuf> {
    let safe = sanitize_extension_storage_id(id)?;
    Some(extensions_dir.join("data").join(format!("{safe}.json")))
}

/// Reads and validates persisted extension JSON storage (`<= MAX_EXTENSION_STORAGE_BYTES`).
pub fn read_extension_storage(extensions_dir: &Path, id: &str) -> Option<String> {
    let path = extension_storage_path(extensions_dir, id)?;
    let meta = fs::metadata(&path).ok()?;
    if meta.len() as usize > MAX_EXTENSION_STORAGE_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    Some(raw)
}

/// Validates and atomically writes persisted extension JSON storage to `<extensions_dir>/data/<id>.json`.
pub fn write_extension_storage(
    extensions_dir: &Path,
    id: &str,
    json: &str,
) -> Result<PathBuf, String> {
    let path = extension_storage_path(extensions_dir, id)
        .ok_or_else(|| format!("identifiant de stockage d'extension invalide : {id:?}"))?;
    if json.len() > MAX_EXTENSION_STORAGE_BYTES {
        return Err(format!(
            "données d'extension trop volumineuses ({} > {} octets)",
            json.len(),
            MAX_EXTENSION_STORAGE_BYTES
        ));
    }
    serde_json::from_str::<serde_json::Value>(json)
        .map_err(|err| format!("JSON d'extension invalide pour {id} : {err}"))?;
    let data_dir = path
        .parent()
        .ok_or_else(|| "dossier data d'extension introuvable".to_string())?;
    fs::create_dir_all(data_dir)
        .map_err(|err| format!("impossible de créer {} : {err}", data_dir.display()))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json)
        .map_err(|err| format!("impossible d'écrire {} : {err}", tmp_path.display()))?;
    fs::rename(&tmp_path, &path)
        .map_err(|err| format!("impossible de renommer {} : {err}", path.display()))?;
    Ok(path)
}

/// Metadata registered by a Lua extension via `fjor.register_extension(...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionMeta {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub file_path: PathBuf,
    pub enabled: bool,
}

/// CSS injection rule declared via `fjor.inject_css({ matches = {...}, css = "..." })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InjectedCssRule {
    pub extension_id: String,
    pub matches: Vec<String>,
    pub css: String,
}

/// JS injection rule declared via `fjor.inject_js({ matches = {...}, js = "..." })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InjectedJsRule {
    pub extension_id: String,
    pub matches: Vec<String>,
    pub js: String,
}

/// Custom palette command declared via `fjor.register_command({ id, label, shortcut?, action })`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaCommandSpec {
    pub extension_id: String,
    pub id: String,
    pub label: String,
    pub shortcut: Option<String>,
    /// Action payload: `"navigate:<url>"`, `"open_url:<raw>"`, `"js:<script>"`, or built-in action ID.
    pub action: String,
}

/// Snapshot of Fjor's active theme, backdrop, and language exposed as `fjor.*` in Lua.
#[derive(Debug, Clone)]
pub struct ExtensionRuntimeContext {
    pub theme_name: String,
    pub is_dark: bool,
    pub palette: ThemePalette,
    pub backdrop_mode: String,
    pub backdrop_opacity: f32,
    pub language: String,
}

impl Default for ExtensionRuntimeContext {
    fn default() -> Self {
        Self {
            theme_name: "Dark".into(),
            is_dark: true,
            palette: ThemePalette::dark(),
            backdrop_mode: "opaque".into(),
            backdrop_opacity: 1.0,
            language: "fr".into(),
        }
    }
}

#[derive(Default)]
struct ExtensionCollector {
    meta: Option<ExtensionMeta>,
    css_rules: Vec<InjectedCssRule>,
    js_rules: Vec<InjectedJsRule>,
    newtab_html: Option<String>,
    commands: Vec<LuaCommandSpec>,
    navigate_hooks: Vec<RegistryKey>,
}

/// Loaded Lua extension catalog and compiled runtime hooks.
#[derive(Default)]
pub struct ExtensionRegistry {
    pub extensions: Vec<ExtensionMeta>,
    pub css_rules: Vec<InjectedCssRule>,
    pub js_rules: Vec<InjectedJsRule>,
    pub newtab_html: Option<String>,
    pub commands: Vec<LuaCommandSpec>,
    pub load_errors: Vec<String>,
    lua: Option<Lua>,
    navigate_hooks: Vec<(String, RegistryKey)>,
}

impl fmt::Debug for ExtensionRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExtensionRegistry")
            .field("extensions", &self.extensions)
            .field("css_rules_len", &self.css_rules.len())
            .field("js_rules_len", &self.js_rules.len())
            .field("has_newtab_html", &self.newtab_html.is_some())
            .field("commands", &self.commands)
            .field("load_errors", &self.load_errors)
            .finish()
    }
}

fn is_legacy_builtin_bonjourr(content: &str) -> bool {
    content.starts_with("-- Bonjourr startpage extension for Fjor (default new tab)")
        && content.contains("version = \"1.0\"")
        && content.contains("id=\"bonjourr-search\"")
}

impl ExtensionRegistry {
    /// Writes default built-in Lua extensions (`bonjourr.lua`, `zen_transparent.lua`) if missing,
    /// and upgrades unmodified v1.0 `bonjourr.lua` to v2.0.
    pub fn ensure_default_files(extensions_dir: &Path) -> Result<(), String> {
        fs::create_dir_all(extensions_dir)
            .map_err(|err| format!("impossible de créer le dossier extensions : {err}"))?;

        let bonjourr_path = extensions_dir.join("bonjourr.lua");
        let should_write_bonjourr = !bonjourr_path.exists()
            || fs::read_to_string(&bonjourr_path)
                .ok()
                .is_some_and(|s| is_legacy_builtin_bonjourr(&s));
        if should_write_bonjourr {
            fs::write(&bonjourr_path, DEFAULT_BONJOURR_LUA)
                .map_err(|err| format!("impossible d'écrire bonjourr.lua : {err}"))?;
        }

        let zen_path = extensions_dir.join("zen_transparent.lua");
        if !zen_path.exists() {
            fs::write(&zen_path, DEFAULT_ZEN_TRANSPARENT_LUA)
                .map_err(|err| format!("impossible d'écrire zen_transparent.lua : {err}"))?;
        }

        Ok(())
    }

    /// Discovers and executes all `*.lua` files in `extensions_dir`.
    /// Extensions whose ID or file stem appears in `disabled_ids` are listed as disabled and not run.
    pub fn load(
        extensions_dir: &Path,
        disabled_ids: &[String],
        ctx: &ExtensionRuntimeContext,
    ) -> Self {
        let mut registry = Self::default();
        let Ok(entries) = fs::read_dir(extensions_dir) else {
            return registry;
        };

        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("lua"))
            .collect();
        paths.sort();

        let Ok(lua) = create_sandboxed_lua() else {
            registry
                .load_errors
                .push("impossible d'initialiser le moteur Lua".into());
            return registry;
        };

        for path in paths {
            let file_stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("extension")
                .to_string();
            let raw = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(err) => {
                    registry
                        .load_errors
                        .push(format!("{} : {err}", path.display()));
                    continue;
                }
            };

            let collector = Rc::new(RefCell::new(ExtensionCollector::default()));
            if install_fjor_api(
                &lua,
                ctx,
                &file_stem,
                &path,
                Some(extensions_dir),
                &collector,
            )
            .is_err()
            {
                registry
                    .load_errors
                    .push(format!("{file_stem}.lua : erreur d'initialisation API"));
                continue;
            }

            if let Err(err) = lua.load(&raw).set_name(file_stem.clone()).exec() {
                registry
                    .load_errors
                    .push(format!("{file_stem}.lua : {err}"));
                continue;
            }

            let mut collected = collector.borrow_mut();
            let mut meta = collected.meta.take().unwrap_or_else(|| ExtensionMeta {
                id: file_stem.clone(),
                name: file_stem.clone(),
                description: String::new(),
                version: "1.0".into(),
                file_path: path.clone(),
                enabled: true,
            });
            meta.file_path = path.clone();

            let is_disabled = disabled_ids
                .iter()
                .any(|d| d.eq_ignore_ascii_case(&meta.id) || d.eq_ignore_ascii_case(&file_stem));
            meta.enabled = !is_disabled;
            let ext_id = meta.id.clone();
            registry.extensions.push(meta);

            if is_disabled {
                for key in collected.navigate_hooks.drain(..) {
                    let _ = lua.remove_registry_value(key);
                }
                continue;
            }

            for mut rule in collected.css_rules.drain(..) {
                rule.extension_id = ext_id.clone();
                registry.css_rules.push(rule);
            }
            for mut rule in collected.js_rules.drain(..) {
                rule.extension_id = ext_id.clone();
                registry.js_rules.push(rule);
            }
            if let Some(html) = collected.newtab_html.take() {
                registry.newtab_html = Some(html);
            }
            for mut cmd in collected.commands.drain(..) {
                cmd.extension_id = ext_id.clone();
                registry.commands.push(cmd);
            }
            for key in collected.navigate_hooks.drain(..) {
                registry.navigate_hooks.push((ext_id.clone(), key));
            }
        }

        registry.lua = Some(lua);
        registry
    }

    /// Combines all CSS injections matching `url` in registration order.
    pub fn css_for_url(&self, url: &str) -> String {
        let mut combined = String::new();
        for rule in &self.css_rules {
            if rule
                .matches
                .iter()
                .any(|pattern| url_matches_pattern(url, pattern))
            {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(&rule.css);
            }
        }
        combined
    }

    /// Combines all JS injections matching `url` in registration order.
    pub fn js_for_url(&self, url: &str) -> String {
        let mut combined = String::new();
        for rule in &self.js_rules {
            if rule
                .matches
                .iter()
                .any(|pattern| url_matches_pattern(url, pattern))
            {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(&rule.js);
            }
        }
        combined
    }

    /// Runs registered Lua `on_navigate(url)` hooks sequentially and returns the final URL.
    pub fn rewrite_navigation_url(&self, initial_url: &str) -> String {
        let Some(lua) = &self.lua else {
            return initial_url.to_string();
        };
        let mut current = initial_url.to_string();
        for (_, key) in &self.navigate_hooks {
            if let Ok(func) = lua.registry_value::<Function>(key)
                && let Ok(Value::String(rewritten)) = func.call::<Value>(current.as_str())
                && let Ok(text) = rewritten.to_str()
            {
                current = text.to_string();
            }
        }
        current
    }
}

/// Validates a standalone Lua extension file (`fjor --check <file.lua>`).
pub fn validate_lua_file(path: &Path) -> Result<ExtensionMeta, String> {
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("impossible de lire {} : {err}", path.display()))?;
    let file_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("extension")
        .to_string();
    let lua =
        create_sandboxed_lua().map_err(|err| format!("erreur d'initialisation Lua : {err}"))?;
    let collector = Rc::new(RefCell::new(ExtensionCollector::default()));
    let ctx = ExtensionRuntimeContext::default();
    install_fjor_api(&lua, &ctx, &file_stem, path, path.parent(), &collector)
        .map_err(|err| format!("erreur d'API Lua : {err}"))?;
    lua.load(&raw)
        .set_name(&file_stem)
        .exec()
        .map_err(|err| format!("{} : {err}", path.display()))?;

    let mut meta = collector.borrow_mut().meta.take().unwrap_or(ExtensionMeta {
        id: file_stem.clone(),
        name: file_stem,
        description: String::new(),
        version: "1.0".into(),
        file_path: path.to_path_buf(),
        enabled: true,
    });
    meta.file_path = path.to_path_buf();
    Ok(meta)
}

/// Generates LuaLS (`---@meta`) API documentation printed by `fjor --dump-api`.
pub fn dump_lua_api() -> String {
    format!(
        r#"---@meta
--- Fjor Lua Extension API v{LUA_API_VERSION} (compatible with the Feather suite)

---@class FjorTheme
---@field name string
---@field is_dark boolean
---@field background string # Hex color (#rrggbb)
---@field foreground string # Hex color (#rrggbb)
---@field muted string # Hex color (#rrggbb)
---@field border string # Hex color (#rrggbb)
---@field accent string # Hex color (#rrggbb)
---@field tab_bar string # Hex color (#rrggbb)

---@class FjorBackdrop
---@field mode "opaque"|"transparent"|"acrylic"|"frosted"|"mica"
---@field opacity number # 0.35..=1.0

---@class FjorStorage
---@field read_json fun(id?: string): string? # Read persisted JSON from extensions/data/<id>.json

---@class FjorExtensionMeta
---@field id string
---@field name string
---@field description? string
---@field version? string

---@class FjorCssRule
---@field matches string[] # URL patterns: "*", "*.example.com", "https://duckduckgo.com/*"
---@field css string

---@class FjorJsRule
---@field matches string[]
---@field js string

---@class FjorCommandSpec
---@field id string
---@field label string
---@field shortcut? string
---@field action string # "navigate:<url>", "js:<script>", or built-in action id

---@class fjor
---@field api_version integer
---@field theme FjorTheme
---@field backdrop FjorBackdrop
---@field storage FjorStorage
---@field language "fr"|"en"|"es"|"de"
fjor = {{}}

---@param meta FjorExtensionMeta
function fjor.register_extension(meta) end

---@param rule FjorCssRule
function fjor.inject_css(rule) end

---@param rule FjorJsRule
function fjor.inject_js(rule) end

---@param html string
function fjor.register_newtab_html(html) end

---@param spec FjorCommandSpec
function fjor.register_command(spec) end

---@param callback fun(url: string): string?
function fjor.on_navigate(callback) end
"#
    )
}

/// Checks whether `url` matches a simplified extension pattern (`*`, `*.domain.com`, `prefix*`, substring).
pub fn url_matches_pattern(url: &str, pattern: &str) -> bool {
    let pat = pattern.trim();
    if pat.is_empty() {
        return false;
    }
    if pat == "*" || pat == "<all_urls>" {
        return !url.starts_with("fjor://");
    }
    if let Some(domain) = pat.strip_prefix("*.") {
        if let Ok(parsed) = url::Url::parse(url)
            && let Some(host) = parsed.host_str()
        {
            return host.eq_ignore_ascii_case(domain)
                || host
                    .to_ascii_lowercase()
                    .ends_with(&format!(".{}", domain.to_ascii_lowercase()));
        }
        return false;
    }
    if let Some(prefix) = pat.strip_suffix('*') {
        return url.starts_with(prefix);
    }
    url.contains(pat)
}

fn create_sandboxed_lua() -> mlua::Result<Lua> {
    let stdlib = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
    Lua::new_with(stdlib, LuaOptions::default())
}

fn hex_color(rgb: u32) -> String {
    format!("#{:06x}", rgb & 0x00ff_ffff)
}

fn install_fjor_api(
    lua: &Lua,
    ctx: &ExtensionRuntimeContext,
    default_id: &str,
    path: &Path,
    extensions_dir: Option<&Path>,
    collector: &Rc<RefCell<ExtensionCollector>>,
) -> mlua::Result<()> {
    let fjor_tbl = lua.create_table()?;
    fjor_tbl.set("api_version", LUA_API_VERSION)?;
    fjor_tbl.set("language", ctx.language.as_str())?;

    let theme_tbl = lua.create_table()?;
    theme_tbl.set("name", ctx.theme_name.as_str())?;
    theme_tbl.set("is_dark", ctx.is_dark)?;
    theme_tbl.set("background", hex_color(ctx.palette.background))?;
    theme_tbl.set("foreground", hex_color(ctx.palette.foreground))?;
    theme_tbl.set("muted", hex_color(ctx.palette.muted))?;
    theme_tbl.set("muted_foreground", hex_color(ctx.palette.muted_foreground))?;
    theme_tbl.set("border", hex_color(ctx.palette.border))?;
    theme_tbl.set("accent", hex_color(ctx.palette.accent))?;
    theme_tbl.set(
        "accent_foreground",
        hex_color(ctx.palette.accent_foreground),
    )?;
    theme_tbl.set("tab_bar", hex_color(ctx.palette.tab_bar))?;
    fjor_tbl.set("theme", theme_tbl)?;

    let backdrop_tbl = lua.create_table()?;
    backdrop_tbl.set("mode", ctx.backdrop_mode.as_str())?;
    backdrop_tbl.set("opacity", f64::from(ctx.backdrop_opacity))?;
    fjor_tbl.set("backdrop", backdrop_tbl)?;

    let storage_dir = extensions_dir.map(Path::to_path_buf);
    let storage_default_id = default_id.to_string();
    let storage_tbl = lua.create_table()?;
    let read_json = lua.create_function(move |_, id: Option<String>| {
        let target_id = id.unwrap_or_else(|| storage_default_id.clone());
        Ok(storage_dir
            .as_deref()
            .and_then(|dir| read_extension_storage(dir, &target_id)))
    })?;
    storage_tbl.set("read_json", read_json)?;
    fjor_tbl.set("storage", storage_tbl)?;

    let default_id_str = default_id.to_string();
    let path_buf = path.to_path_buf();
    let col_meta = collector.clone();
    let register_ext = lua.create_function(move |_, tbl: Table| {
        let id: String = tbl
            .get::<Option<String>>("id")?
            .unwrap_or_else(|| default_id_str.clone());
        let name: String = tbl
            .get::<Option<String>>("name")?
            .unwrap_or_else(|| id.clone());
        let description: String = tbl
            .get::<Option<String>>("description")?
            .unwrap_or_default();
        let version: String = tbl
            .get::<Option<String>>("version")?
            .unwrap_or_else(|| "1.0".into());
        col_meta.borrow_mut().meta = Some(ExtensionMeta {
            id,
            name,
            description,
            version,
            file_path: path_buf.clone(),
            enabled: true,
        });
        Ok(())
    })?;
    fjor_tbl.set("register_extension", register_ext)?;

    let col_css = collector.clone();
    let inject_css = lua.create_function(move |_, tbl: Table| {
        let matches = extract_matches(&tbl)?;
        let css: String = tbl.get("css")?;
        col_css.borrow_mut().css_rules.push(InjectedCssRule {
            extension_id: String::new(),
            matches,
            css,
        });
        Ok(())
    })?;
    fjor_tbl.set("inject_css", inject_css)?;

    let col_js = collector.clone();
    let inject_js = lua.create_function(move |_, tbl: Table| {
        let matches = extract_matches(&tbl)?;
        let js: String = tbl.get("js")?;
        col_js.borrow_mut().js_rules.push(InjectedJsRule {
            extension_id: String::new(),
            matches,
            js,
        });
        Ok(())
    })?;
    fjor_tbl.set("inject_js", inject_js)?;

    let col_newtab = collector.clone();
    let register_newtab = lua.create_function(move |_, html: String| {
        col_newtab.borrow_mut().newtab_html = Some(html);
        Ok(())
    })?;
    fjor_tbl.set("register_newtab_html", register_newtab)?;

    let col_cmd = collector.clone();
    let register_cmd = lua.create_function(move |_, tbl: Table| {
        let id: String = tbl.get("id")?;
        let label: String = tbl.get("label")?;
        let shortcut: Option<String> = tbl.get("shortcut")?;
        let action: String = tbl.get("action")?;
        col_cmd.borrow_mut().commands.push(LuaCommandSpec {
            extension_id: String::new(),
            id,
            label,
            shortcut,
            action,
        });
        Ok(())
    })?;
    fjor_tbl.set("register_command", register_cmd)?;

    let col_nav = collector.clone();
    let on_navigate = lua.create_function(move |lua, func: Function| {
        let key = lua.create_registry_value(func)?;
        col_nav.borrow_mut().navigate_hooks.push(key);
        Ok(())
    })?;
    fjor_tbl.set("on_navigate", on_navigate)?;

    lua.globals().set("fjor", fjor_tbl)?;
    Ok(())
}

fn extract_matches(tbl: &Table) -> mlua::Result<Vec<String>> {
    let matches_tbl: Option<Table> = tbl.get("matches")?;
    let Some(list) = matches_tbl else {
        return Ok(vec!["*".into()]);
    };
    let mut out = Vec::new();
    for pair in list.sequence_values::<String>() {
        out.push(pair?);
    }
    if out.is_empty() {
        out.push("*".into());
    }
    Ok(out)
}

/// Built-in Bonjourr v2.0 minimalist startpage extension shipped & enabled by default.
pub const DEFAULT_BONJOURR_LUA: &str = include_str!("../assets/extensions/bonjourr.lua");

/// Built-in Zen Browser-inspired transparent backdrop extension shipped & enabled by default.
pub const DEFAULT_ZEN_TRANSPARENT_LUA: &str = r#"-- Zen Transparent extension for Fjor (active when backdrop ~= "opaque")
fjor.register_extension({
  id = "zen_transparent",
  name = "Zen Transparent",
  description = "Transparent web page background matching Zen Browser",
  version = "1.0",
})

if fjor.backdrop.mode ~= "opaque" then
  local surface = fjor.theme.is_dark and "rgba(18, 16, 22, 0.55)" or "rgba(255, 255, 255, 0.58)"
  fjor.inject_css({
    matches = { "*" },
    css = [[
      html, body, #root, #app, .site-wrapper, .body-wrapper, main {
        background: transparent !important;
        background-color: transparent !important;
      }
      article, section, pre, code, .card, [role="main"] {
        background-color: ]] .. surface .. [[ !important;
        backdrop-filter: blur(12px);
        -webkit-backdrop-filter: blur(12px);
      }
    ]],
  })
end
"#;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{
        ExtensionRegistry, ExtensionRuntimeContext, MAX_EXTENSION_STORAGE_BYTES,
        read_extension_storage, sanitize_extension_storage_id, validate_lua_file,
        write_extension_storage,
    };

    fn temp_ext_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fjor-ext-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        ExtensionRegistry::ensure_default_files(&dir).expect("create default lua files");
        dir
    }

    #[test]
    fn bonjourr_lua_registers_extension_and_generates_themed_newtab_html() {
        let dir = temp_ext_dir("bonjourr");
        let reg = ExtensionRegistry::load(&dir, &[], &ExtensionRuntimeContext::default());
        assert!(reg.load_errors.is_empty(), "{:?}", reg.load_errors);
        assert!(
            reg.extensions
                .iter()
                .any(|e| e.id == "bonjourr" && e.enabled && e.version == "2.0")
        );
        let html = reg.newtab_html.expect("bonjourr html");
        assert!(html.contains("bonjourr-search"));
        assert!(html.contains("navigate:"));
        assert!(html.contains("open_tab:"));
        assert!(html.contains("ext_storage:bonjourr:"));
        assert!(html.contains("settings-drawer"));
        assert!(html.contains("analog-clock"));
        assert!(html.contains("notes-section"));
        assert!(html.contains("quotes-section"));
        assert!(html.contains("pomodoro-section"));
        assert!(html.contains("bonjourr-custom-css"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_storage_id_rejects_traversal_and_accepts_valid_ids() {
        assert_eq!(
            sanitize_extension_storage_id("Bonjourr"),
            Some("bonjourr".into())
        );
        assert_eq!(
            sanitize_extension_storage_id("my_ext-2"),
            Some("my_ext-2".into())
        );
        assert_eq!(sanitize_extension_storage_id(""), None);
        assert_eq!(sanitize_extension_storage_id("../escape"), None);
        assert_eq!(sanitize_extension_storage_id("a/b"), None);
        assert_eq!(sanitize_extension_storage_id("a\\b"), None);
        assert_eq!(sanitize_extension_storage_id("has space"), None);
        let too_long = "a".repeat(65);
        assert_eq!(sanitize_extension_storage_id(&too_long), None);
    }

    #[test]
    fn extension_storage_roundtrips_and_enforces_json_and_size_limits() {
        let dir = temp_ext_dir("storage-rt");
        let payload = r#"{"greeting":{"name":"Horus"}}"#;
        let path = write_extension_storage(&dir, "bonjourr", payload).expect("write storage");
        assert!(path.ends_with("data/bonjourr.json"));
        assert_eq!(
            read_extension_storage(&dir, "bonjourr").as_deref(),
            Some(payload)
        );

        let bad_json = write_extension_storage(&dir, "bonjourr", "{not valid json");
        assert!(bad_json.is_err());

        let huge = format!("\"{}\"", "x".repeat(MAX_EXTENSION_STORAGE_BYTES));
        let too_big = write_extension_storage(&dir, "bonjourr", &huge);
        assert!(too_big.is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ensure_default_files_upgrades_unmodified_v1_bonjourr_and_preserves_custom_edits() {
        let dir = std::env::temp_dir().join(format!("fjor-ext-upgrade-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let legacy = "-- Bonjourr startpage extension for Fjor (default new tab)\n\
fjor.register_extension({ id = \"bonjourr\", version = \"1.0\" })\n\
local html = '<input id=\"bonjourr-search\" />'";
        fs::write(dir.join("bonjourr.lua"), legacy).unwrap();

        ExtensionRegistry::ensure_default_files(&dir).unwrap();
        let upgraded = fs::read_to_string(dir.join("bonjourr.lua")).unwrap();
        assert!(upgraded.contains("version = \"2.0\""));

        let custom = "-- User custom bonjourr\nfjor.register_extension({ id = \"bonjourr\", version = \"1.0\" })\nfjor.register_newtab_html(\"<h1>Custom</h1>\")";
        fs::write(dir.join("bonjourr.lua"), custom).unwrap();
        ExtensionRegistry::ensure_default_files(&dir).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("bonjourr.lua")).unwrap(),
            custom
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persisted_bonjourr_storage_is_loaded_and_script_escaped() {
        let dir = temp_ext_dir("storage-load");
        let payload = r#"{"greeting":{"name":"Horus"},"customCss":"/* </script> */"}"#;
        write_extension_storage(&dir, "bonjourr", payload).unwrap();

        let reg = ExtensionRegistry::load(&dir, &[], &ExtensionRuntimeContext::default());
        assert!(reg.load_errors.is_empty(), "{:?}", reg.load_errors);
        let html = reg.newtab_html.expect("bonjourr html");
        assert!(html.contains(r#""name":"Horus""#));
        assert!(html.contains(r#"<\/script>"#));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn zen_transparent_lua_injects_css_only_when_backdrop_is_translucent() {
        let dir = temp_ext_dir("zen-transp");
        let opaque_reg = ExtensionRegistry::load(&dir, &[], &ExtensionRuntimeContext::default());
        assert!(
            opaque_reg.css_for_url("https://duckduckgo.com").is_empty(),
            "opaque backdrop must not force transparent CSS"
        );

        let acrylic_ctx = ExtensionRuntimeContext {
            backdrop_mode: "acrylic".into(),
            backdrop_opacity: 0.85,
            ..ExtensionRuntimeContext::default()
        };
        let acrylic_reg = ExtensionRegistry::load(&dir, &[], &acrylic_ctx);
        let css = acrylic_reg.css_for_url("https://duckduckgo.com");
        assert!(css.contains("background: transparent !important"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn disabled_extension_is_listed_but_does_not_inject_css_or_newtab() {
        let dir = temp_ext_dir("disabled");
        let reg = ExtensionRegistry::load(
            &dir,
            &["bonjourr".into()],
            &ExtensionRuntimeContext::default(),
        );
        let bonjourr = reg.extensions.iter().find(|e| e.id == "bonjourr").unwrap();
        assert!(!bonjourr.enabled);
        assert!(reg.newtab_html.is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_lua_extension_returns_actionable_error_without_panicking() {
        let dir = temp_ext_dir("invalid");
        let bad_file = dir.join("broken.lua");
        fs::write(&bad_file, "this is not valid lua ((").unwrap();
        let err = validate_lua_file(&bad_file).unwrap_err();
        assert!(err.contains("broken.lua"));
        let reg = ExtensionRegistry::load(&dir, &[], &ExtensionRuntimeContext::default());
        assert!(reg.load_errors.iter().any(|e| e.contains("broken.lua")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_lua_extension_can_register_command_and_rewrite_url() {
        let dir = temp_ext_dir("custom");
        fs::write(
            dir.join("redirect_old.lua"),
            r#"
fjor.register_extension({ id = "redirect_old", name = "Old Reddit" })
fjor.register_command({ id = "open_docs", label = "Open Docs", action = "navigate:https://docs.rs" })
fjor.on_navigate(function(url)
  if url == "https://reddit.com" then return "https://old.reddit.com" end
end)
"#,
        )
        .unwrap();
        let reg = ExtensionRegistry::load(&dir, &[], &ExtensionRuntimeContext::default());
        assert_eq!(reg.commands.len(), 1);
        assert_eq!(
            reg.rewrite_navigation_url("https://reddit.com"),
            "https://old.reddit.com"
        );
        assert_eq!(
            reg.rewrite_navigation_url("https://github.com"),
            "https://github.com"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

//! URL and search-bang resolution for the address bar and command palette.
//!
//! Pure functions turning raw user input (direct URLs, hostnames, `!bang` queries,
//! or plain search terms) into a normalized navigation target without touching the UI.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use url::Url;

/// Search engine and custom bang configuration loaded from `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchConfig {
    /// Template URL containing `{}` where the percent-encoded query is inserted.
    #[serde(default = "default_search_engine")]
    pub default: String,
    /// Map of bang triggers (without leading `!`, e.g. `"gh"`) to URL templates.
    #[serde(default = "default_bangs")]
    pub bangs: BTreeMap<String, String>,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            default: default_search_engine(),
            bangs: default_bangs(),
        }
    }
}

/// Default search engine template when `[search] default` is omitted.
pub fn default_search_engine() -> String {
    "https://duckduckgo.com/?q={}".to_string()
}

/// Built-in search engine presets selectable from Settings → Search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchEnginePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub template: &'static str,
}

/// Curated privacy-friendly and mainstream search engine presets.
pub const SEARCH_ENGINE_PRESETS: &[SearchEnginePreset] = &[
    SearchEnginePreset {
        id: "ddg",
        name: "DuckDuckGo",
        template: "https://duckduckgo.com/?q={}",
    },
    SearchEnginePreset {
        id: "startpage",
        name: "Startpage",
        template: "https://www.startpage.com/sp/search?query={}",
    },
    SearchEnginePreset {
        id: "brave",
        name: "Brave Search",
        template: "https://search.brave.com/search?q={}",
    },
    SearchEnginePreset {
        id: "qwant",
        name: "Qwant",
        template: "https://www.qwant.com/?q={}",
    },
    SearchEnginePreset {
        id: "kagi",
        name: "Kagi",
        template: "https://kagi.com/search?q={}",
    },
    SearchEnginePreset {
        id: "google",
        name: "Google",
        template: "https://www.google.com/search?q={}",
    },
    SearchEnginePreset {
        id: "searxng",
        name: "SearXNG (local)",
        template: "http://localhost:8888/search?q={}",
    },
];

/// Built-in search bangs shipped out of the box.
pub fn default_bangs() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("g".into(), "https://www.google.com/search?q={}".into()),
        ("gh".into(), "https://github.com/search?q={}".into()),
        (
            "mdn".into(),
            "https://developer.mozilla.org/fr/search?q={}".into(),
        ),
        (
            "yt".into(),
            "https://www.youtube.com/results?search_query={}".into(),
        ),
        (
            "w".into(),
            "https://fr.wikipedia.org/w/index.php?search={}".into(),
        ),
        (
            "rs".into(),
            "https://docs.rs/releases/search?query={}".into(),
        ),
        ("crates".into(), "https://crates.io/search?q={}".into()),
    ])
}

/// Classified navigation target returned by [`resolve_input`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationTarget {
    /// An internal Fjør page such as `fjor://newtab` or `fjor://settings`.
    Internal(String),
    /// A direct web or file URL entered by the user.
    DirectUrl(String),
    /// A query routed through a matching `!bang`.
    BangSearch {
        bang: String,
        query: String,
        url: String,
    },
    /// A plain query routed through the configured default search engine.
    DefaultSearch { query: String, url: String },
}

impl NavigationTarget {
    /// Returns the destination URL string for any variant.
    pub fn url(&self) -> &str {
        match self {
            Self::Internal(url)
            | Self::DirectUrl(url)
            | Self::BangSearch { url, .. }
            | Self::DefaultSearch { url, .. } => url,
        }
    }
}

/// Resolves raw address-bar or palette text into a normalized [`NavigationTarget`].
///
/// Resolution order:
/// 1. Empty input maps to `fjor://newtab`.
/// 2. `fjor://` internal schemes stay internal.
/// 3. Leading or trailing `!bang` tokens match configured bangs (case-insensitive).
/// 4. Explicit valid URLs (`https://`, `http://`, `file://`, `about:`) pass through.
/// 5. Bare hosts (`example.com`, `localhost:3000`, `127.0.0.1:8080/api`) get `http://`
///    for loopback/IP addresses and `https://` for public domains.
/// 6. Anything else becomes a default search query.
pub fn resolve_input(raw_input: &str, config: &SearchConfig) -> NavigationTarget {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return NavigationTarget::Internal("fjor://newtab".into());
    }

    if trimmed.starts_with("fjor://") {
        return NavigationTarget::Internal(trimmed.to_string());
    }

    if let Some((bang, query, template)) = extract_bang(trimmed, &config.bangs) {
        let url = expand_template(template, &query);
        return NavigationTarget::BangSearch { bang, query, url };
    }

    if has_explicit_scheme(trimmed) && Url::parse(trimmed).is_ok() {
        return NavigationTarget::DirectUrl(trimmed.to_string());
    }

    if let Some(url) = try_bare_host_url(trimmed) {
        return NavigationTarget::DirectUrl(url);
    }

    let url = expand_template(&config.default, trimmed);
    NavigationTarget::DefaultSearch {
        query: trimmed.to_string(),
        url,
    }
}

/// Checks if raw input starts or ends with a known `!bang` and extracts the remaining query.
fn extract_bang<'a>(
    input: &str,
    bangs: &'a BTreeMap<String, String>,
) -> Option<(String, String, &'a str)> {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    // Leading bang: `!gh servo`
    if let Some(candidate) = tokens[0].strip_prefix('!') {
        let key = candidate.to_ascii_lowercase();
        if let Some(template) = bangs.get(&key) {
            let query = tokens[1..].join(" ");
            return Some((key, query, template.as_str()));
        }
    }

    // Trailing bang: `servo !gh`
    if tokens.len() >= 2
        && let Some(candidate) = tokens[tokens.len() - 1].strip_prefix('!')
    {
        let key = candidate.to_ascii_lowercase();
        if let Some(template) = bangs.get(&key) {
            let query = tokens[..tokens.len() - 1].join(" ");
            return Some((key, query, template.as_str()));
        }
    }

    None
}

/// Returns true for common browser schemes so `localhost:3000` is not misparsed as a scheme.
fn has_explicit_scheme(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("about:")
        || lower.starts_with("data:")
}

/// Recognizes bare domains and loopback addresses without whitespace.
fn try_bare_host_url(input: &str) -> Option<String> {
    if input.chars().any(char::is_whitespace) {
        return None;
    }

    let host_part = input.split('/').next().unwrap_or("");
    let host_without_port = host_part.split(':').next().unwrap_or("");
    let is_localhost = host_without_port.eq_ignore_ascii_case("localhost")
        || host_without_port == "127.0.0.1"
        || host_without_port == "[::1]";

    let looks_like_domain = host_without_port.contains('.')
        && !host_without_port.starts_with('.')
        && !host_without_port.ends_with('.')
        && host_without_port
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-');

    if !is_localhost && !looks_like_domain {
        return None;
    }

    let scheme = if is_localhost { "http" } else { "https" };
    let candidate = format!("{scheme}://{input}");
    Url::parse(&candidate).ok().map(|parsed| parsed.to_string())
}

/// Inserts a percent-encoded query into a URL template containing `{}`.
pub fn expand_template(template: &str, query: &str) -> String {
    let encoded = percent_encode_query(query);
    if template.contains("{}") {
        template.replace("{}", &encoded)
    } else {
        format!("{template}{encoded}")
    }
}

/// Percent-encodes a query string for inclusion in a URL query parameter (RFC 3986 unreserved).
pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            other => {
                use std::fmt::Write;
                let _ = write!(out, "%{other:02X}");
            }
        }
    }
    out
}

/// Returns matching bangs for live autocomplete when the user types `!` in the palette.
pub fn matching_bangs<'a>(prefix: &str, config: &'a SearchConfig) -> Vec<(&'a str, &'a str)> {
    let needle = prefix.trim().trim_start_matches('!').to_ascii_lowercase();
    config
        .bangs
        .iter()
        .filter(|(key, _)| needle.is_empty() || key.starts_with(&needle))
        .map(|(key, url)| (key.as_str(), url.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{NavigationTarget, SearchConfig, matching_bangs, resolve_input};

    #[test]
    fn a_leading_bang_rewrites_query_to_target_engine() {
        let config = SearchConfig::default();
        let target = resolve_input("!gh servo browser", &config);
        assert_eq!(
            target,
            NavigationTarget::BangSearch {
                bang: "gh".into(),
                query: "servo browser".into(),
                url: "https://github.com/search?q=servo+browser".into(),
            }
        );
    }

    #[test]
    fn a_trailing_bang_rewrites_query_to_target_engine() {
        let config = SearchConfig::default();
        let target = resolve_input("flexbox grid !mdn", &config);
        assert_eq!(
            target,
            NavigationTarget::BangSearch {
                bang: "mdn".into(),
                query: "flexbox grid".into(),
                url: "https://developer.mozilla.org/fr/search?q=flexbox+grid".into(),
            }
        );
    }

    #[test]
    fn unknown_bang_falls_back_to_default_search() {
        let config = SearchConfig::default();
        let target = resolve_input("!nope rust gpui", &config);
        assert_eq!(
            target,
            NavigationTarget::DefaultSearch {
                query: "!nope rust gpui".into(),
                url: "https://duckduckgo.com/?q=%21nope+rust+gpui".into(),
            }
        );
    }

    #[test]
    fn bare_domain_resolves_to_https() {
        let config = SearchConfig::default();
        let target = resolve_input("servo.org/docs", &config);
        assert_eq!(
            target,
            NavigationTarget::DirectUrl("https://servo.org/docs".into())
        );
    }

    #[test]
    fn localhost_with_port_resolves_to_http() {
        let config = SearchConfig::default();
        let target = resolve_input("localhost:8080/test", &config);
        assert_eq!(
            target,
            NavigationTarget::DirectUrl("http://localhost:8080/test".into())
        );
    }

    #[test]
    fn empty_input_opens_internal_newtab() {
        let config = SearchConfig::default();
        assert_eq!(
            resolve_input("   ", &config),
            NavigationTarget::Internal("fjor://newtab".into())
        );
    }

    #[test]
    fn bang_prefix_autocomplete_returns_matching_entries() {
        let config = SearchConfig::default();
        let matches = matching_bangs("!g", &config);
        let keys: Vec<&str> = matches.into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, vec!["g", "gh"]);
    }
}

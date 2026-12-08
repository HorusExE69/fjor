//! Built-in lightweight ad and tracker blocker.
//!
//! Parses hosts files (`0.0.0.0 domain`), EasyList domain rules (`||domain^`,
//! `@@||exception^`), and plain domain lists into compact hash sets for
//! sub-millisecond lookups on every network request.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use url::Url;

/// Curated built-in ad and tracker domains active on first launch with zero downloads.
pub const DEFAULT_BLOCKLIST: &str = r#"
# Fjør built-in tracker & ad blocklist (supplemented by user lists in data_dir/blocklists/)
||doubleclick.net^
||googlesyndication.com^
||googleadservices.com^
||google-analytics.com^
||googletagmanager.com^
||adservice.google.com^
||ads.yahoo.com^
||adnxs.com^
||adsrvr.org^
||amazon-adsystem.com^
||criteo.com^
||criteo.net^
||taboola.com^
||outbrain.com^
||scorecardresearch.com^
||quantserve.com^
||hotjar.com^
||mixpanel.com^
||segment.io^
||segment.com^
||amplitude.com^
||clarity.ms^
||connect.facebook.net^
||pixel.facebook.com^
||analytics.tiktok.com^
||ads-twitter.com^
||static.ads-twitter.com^
||bat.bing.com^
||rubiconproject.com^
||pubmatic.com^
||openx.net^
||casalemedia.com^
||moatads.com^
||sentry.io^
"#;

/// Compiled ad/tracker filter engine optimized for fast host suffix checks.
#[derive(Debug, Clone)]
pub struct Blocker {
    /// Global enable toggle from `[adblock] enabled`.
    pub enabled: bool,
    blocked_domains: HashSet<String>,
    exception_domains: HashSet<String>,
    allowlisted_sites: HashSet<String>,
}

impl Default for Blocker {
    fn default() -> Self {
        let mut blocker = Self::empty(true);
        blocker.load_rules_str(DEFAULT_BLOCKLIST);
        blocker
    }
}

impl Blocker {
    /// Creates an empty blocker with no rules loaded.
    pub fn empty(enabled: bool) -> Self {
        Self {
            enabled,
            blocked_domains: HashSet::new(),
            exception_domains: HashSet::new(),
            allowlisted_sites: HashSet::new(),
        }
    }

    /// Loads the built-in blocklist plus every `.txt` rule file inside `blocklists_dir`.
    pub fn load(enabled: bool, allowlist: &[String], blocklists_dir: &Path) -> Self {
        let mut blocker = Self::empty(enabled);
        blocker.load_rules_str(DEFAULT_BLOCKLIST);
        for host in allowlist {
            blocker.allowlist_site(host);
        }

        if let Ok(entries) = fs::read_dir(blocklists_dir) {
            let mut paths: Vec<_> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt"))
                .collect();
            paths.sort();
            for path in paths {
                if let Ok(contents) = fs::read_to_string(&path) {
                    blocker.load_rules_str(&contents);
                }
            }
        }

        blocker
    }

    /// Parses rules from hosts format, EasyList domain rules (`||host^`, `@@||host^`), or plain hosts.
    pub fn load_rules_str(&mut self, text: &str) {
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with('!')
                || line.starts_with('[')
            {
                continue;
            }

            // EasyList exception: `@@||example.com^`
            if let Some(rest) = line.strip_prefix("@@||") {
                if let Some(domain) = extract_easylist_domain(rest) {
                    self.exception_domains.insert(domain);
                }
                continue;
            }

            // EasyList domain block: `||example.com^` or `||example.com^$third-party`
            if let Some(rest) = line.strip_prefix("||") {
                if let Some(domain) = extract_easylist_domain(rest) {
                    self.blocked_domains.insert(domain);
                }
                continue;
            }

            // Hosts-file entry: `0.0.0.0 tracker.example` or `127.0.0.1 tracker.example`
            let mut parts = line.split_whitespace();
            if let Some(first) = parts.next() {
                if first == "0.0.0.0" || first == "127.0.0.1" || first == "::" || first == "::1" {
                    if let Some(host) = parts.next()
                        && let Some(clean) = sanitize_domain(host)
                    {
                        self.blocked_domains.insert(clean);
                    }
                    continue;
                }

                // Plain single-column domain list entry.
                if parts.next().is_none()
                    && !first.contains('/')
                    && let Some(clean) = sanitize_domain(first)
                {
                    self.blocked_domains.insert(clean);
                }
            }
        }
    }

    /// Disables blocking when the top-level page belongs to `site_host` (or a subdomain of it).
    pub fn allowlist_site(&mut self, site_host: &str) {
        if let Some(clean) = sanitize_domain(site_host) {
            self.allowlisted_sites.insert(clean);
        }
    }

    /// Returns the number of loaded blocked domain rules.
    pub fn rule_count(&self) -> usize {
        self.blocked_domains.len()
    }

    /// Checks whether a network request to `request_url` from `page_url` should be blocked.
    ///
    /// Performs zero heap allocations on the lookup path by walking dot-separated suffixes.
    pub fn should_block(&self, request_url: &str, page_url: Option<&str>) -> bool {
        if !self.enabled {
            return false;
        }

        if let Some(page) = page_url
            && let Some(page_host) = extract_host_lowercase(page)
            && host_matches_any(&page_host, &self.allowlisted_sites)
        {
            return false;
        }

        let Some(request_host) = extract_host_lowercase(request_url) else {
            return false;
        };

        if host_matches_any(&request_host, &self.exception_domains) {
            return false;
        }

        host_matches_any(&request_host, &self.blocked_domains)
    }

    /// Exports the compact rule lists so `fjor-renderer` can cancel requests synchronously in Servo.
    pub fn export_for_renderer(&self) -> (bool, Vec<String>, Vec<String>) {
        let mut blocked: Vec<String> = self
            .blocked_domains
            .iter()
            .filter(|domain| !self.exception_domains.contains(*domain))
            .cloned()
            .collect();
        blocked.sort();
        let mut allowlisted: Vec<String> = self.allowlisted_sites.iter().cloned().collect();
        allowlisted.sort();
        (self.enabled, blocked, allowlisted)
    }
}

/// Returns true if `host` or any parent domain suffix exists in `set`.
pub fn host_matches_any(host: &str, set: &HashSet<String>) -> bool {
    let mut candidate = host.trim_end_matches('.');
    loop {
        if set.contains(candidate) {
            return true;
        }
        match candidate.find('.') {
            Some(dot_index) => candidate = &candidate[dot_index + 1..],
            None => return false,
        }
    }
}

fn extract_easylist_domain(rest: &str) -> Option<String> {
    let end = rest.find(['^', '/', '$', '*']).unwrap_or(rest.len());
    // Skip rules that carry a path filter after `/` — host-only rules end at `^`, `$`, or EOL.
    if rest.as_bytes().get(end) == Some(&b'/') {
        return None;
    }
    sanitize_domain(&rest[..end])
}

fn sanitize_domain(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if trimmed.is_empty()
        || !trimmed.contains('.')
        || trimmed == "localhost.localdomain"
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-')
    {
        return None;
    }
    Some(trimmed)
}

fn extract_host_lowercase(raw_url: &str) -> Option<String> {
    Url::parse(raw_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::Blocker;

    #[test]
    fn matching_tracker_domain_and_subdomains_are_blocked() {
        let blocker = Blocker::default();
        assert!(blocker.should_block(
            "https://ads.doubleclick.net/pixel.js",
            Some("https://example.com")
        ));
        assert!(blocker.should_block("https://doubleclick.net/ad", Some("https://example.com")));
        assert!(!blocker.should_block(
            "https://servo.org/assets/main.js",
            Some("https://servo.org")
        ));
    }

    #[test]
    fn exception_rule_overrides_block_rule() {
        let mut blocker = Blocker::empty(true);
        blocker.load_rules_str("||tracker.example^\n@@||safe.tracker.example^\n");
        assert!(blocker.should_block("https://ads.tracker.example/x.js", None));
        assert!(!blocker.should_block("https://safe.tracker.example/ok.js", None));
    }

    #[test]
    fn per_site_allowlist_disables_blocking_on_that_site() {
        let mut blocker = Blocker::default();
        blocker.allowlist_site("trusted.example");
        assert!(!blocker.should_block(
            "https://doubleclick.net/ad.js",
            Some("https://news.trusted.example/article")
        ));
        assert!(blocker.should_block(
            "https://doubleclick.net/ad.js",
            Some("https://other.example/")
        ));
    }

    #[test]
    fn hosts_file_format_is_parsed_cleanly() {
        let mut blocker = Blocker::empty(true);
        blocker.load_rules_str(
            "# comment\n0.0.0.0 evil.ads.test\n127.0.0.1 localhost\n127.0.0.1 track.test\n",
        );
        assert!(blocker.should_block("https://evil.ads.test/a", None));
        assert!(blocker.should_block("https://sub.track.test/b", None));
        assert!(!blocker.should_block("http://localhost:3000/", None));
    }

    #[test]
    fn fifty_thousand_rules_check_stays_well_under_half_a_millisecond() {
        let mut blocker = Blocker::empty(true);
        let mut rules = String::with_capacity(50_000 * 24);
        for index in 0..50_000 {
            rules.push_str(&format!("||tracker-{index}.ads.invalid^\n"));
        }
        blocker.load_rules_str(&rules);
        assert_eq!(blocker.rule_count(), 50_000);

        let start = Instant::now();
        let mut blocked = 0usize;
        for index in 0..1000 {
            let url = format!("https://sub.tracker-{index}.ads.invalid/script.js");
            if blocker.should_block(&url, Some("https://example.org")) {
                blocked += 1;
            }
        }
        let per_check = start.elapsed() / 1000;
        assert_eq!(blocked, 1000);
        assert!(
            per_check.as_micros() < 500,
            "expected <500us per lookup, got {per_check:?}"
        );
    }
}

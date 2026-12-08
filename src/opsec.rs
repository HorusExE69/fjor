//! OpSec hardening, URL sanitization, proxy/DoH network configuration, and Linux VPN detection.
//!
//! Pure window-free logic shared by the System WebView (`wry`), Gecko (`user.js`),
//! and Servo navigation paths.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use url::Url;

/// Known query parameter keys stripped when `[opsec] strip_tracking_params = true`.
const TRACKING_PARAMS: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "igshid",
    "mc_eid",
    "mc_cid",
    "ref_src",
    "ref_url",
    "si",
    "spm",
    "_hsenc",
    "_hsmi",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
];

/// User-Agent spoofing preset for `[opsec] user_agent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserAgentProfile {
    #[default]
    Standard,
    FirefoxLinux,
    Minimal,
    Custom,
}

impl UserAgentProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::FirefoxLinux => "firefoxlinux",
            Self::Minimal => "minimal",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::FirefoxLinux => "Firefox Linux",
            Self::Minimal => "Minimal",
            Self::Custom => "Custom",
        }
    }

    /// Returns an explicit User-Agent override string, or `None` to keep engine default.
    pub fn resolved_header(self, custom: &str) -> Option<&str> {
        match self {
            Self::Standard => None,
            Self::FirefoxLinux => {
                Some("Mozilla/5.0 (X11; Linux x86_64; rv:136.0) Gecko/20100101 Firefox/136.0")
            }
            Self::Minimal => Some("Mozilla/5.0 (X11; Linux x86_64) Gecko/20100101 Firefox/128.0"),
            Self::Custom => {
                let trimmed = custom.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            }
        }
    }
}

/// `[opsec]` section of `settings.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpsecConfig {
    /// Run WebViews in ephemeral / incognito storage (no persistent cookies or cache).
    #[serde(default)]
    pub incognito: bool,
    /// Upgrade non-loopback `http://` navigations to `https://`.
    #[serde(default)]
    pub https_only: bool,
    /// Strip common marketing/tracking query parameters (`utm_*`, `fbclid`, `gclid`, ...).
    #[serde(default = "default_true")]
    pub strip_tracking_params: bool,
    /// Neutralize WebRTC `RTCPeerConnection` APIs to prevent local/VPN IP leaks.
    #[serde(default)]
    pub block_webrtc: bool,
    /// Enable GPC/DNT headers, disable `navigator.sendBeacon`, and reduce JS fingerprint surface.
    #[serde(default)]
    pub fingerprint_hardening: bool,
    /// Block media autoplay inside WebViews.
    #[serde(default = "default_true")]
    pub block_autoplay: bool,
    /// User-Agent profile.
    #[serde(default)]
    pub user_agent: UserAgentProfile,
    /// Custom User-Agent string used when `user_agent = "custom"`.
    #[serde(default)]
    pub custom_user_agent: String,
}

impl Default for OpsecConfig {
    fn default() -> Self {
        Self {
            incognito: false,
            https_only: false,
            strip_tracking_params: true,
            block_webrtc: false,
            fingerprint_hardening: false,
            block_autoplay: true,
            user_agent: UserAgentProfile::Standard,
            custom_user_agent: String::new(),
        }
    }
}

/// Proxy routing mode (`[network] proxy_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    #[default]
    None,
    Http,
    Socks5,
    Tor,
}

impl ProxyMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Http => "http",
            Self::Socks5 => "socks5",
            Self::Tor => "tor",
        }
    }
}

/// Encrypted DNS-over-HTTPS provider (`[network] dns_provider`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DnsProvider {
    #[default]
    System,
    Cloudflare,
    Quad9,
    Mullvad,
    NextDns,
    Custom,
}

impl DnsProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Cloudflare => "cloudflare",
            Self::Quad9 => "quad9",
            Self::Mullvad => "mullvad",
            Self::NextDns => "nextdns",
            Self::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Cloudflare => "Cloudflare 1.1.1.1",
            Self::Quad9 => "Quad9 9.9.9.9",
            Self::Mullvad => "Mullvad DoH",
            Self::NextDns => "NextDNS",
            Self::Custom => "Custom DoH",
        }
    }

    /// Returns the DoH resolver URL for Gecko TRR / diagnostics, or `None` for system DNS.
    pub fn doh_url(self, custom_url: &str) -> Option<&str> {
        match self {
            Self::System => None,
            Self::Cloudflare => Some("https://cloudflare-dns.com/dns-query"),
            Self::Quad9 => Some("https://dns.quad9.net/dns-query"),
            Self::Mullvad => Some("https://dns.mullvad.net/dns-query"),
            Self::NextDns => Some("https://dns.nextdns.io"),
            Self::Custom => {
                let trimmed = custom_url.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            }
        }
    }
}

/// `[network]` section of `settings.toml` (proxy, DoH DNS, VPN guard).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkConfig {
    #[serde(default)]
    pub proxy_mode: ProxyMode,
    #[serde(default = "default_proxy_host")]
    pub proxy_host: String,
    #[serde(default = "default_proxy_port")]
    pub proxy_port: u16,
    #[serde(default)]
    pub dns_provider: DnsProvider,
    #[serde(default)]
    pub dns_custom_url: String,
    #[serde(default)]
    pub vpn_guard: bool,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            proxy_mode: ProxyMode::None,
            proxy_host: default_proxy_host(),
            proxy_port: default_proxy_port(),
            dns_provider: DnsProvider::System,
            dns_custom_url: String::new(),
            vpn_guard: false,
        }
    }
}

impl NetworkConfig {
    /// Returns `(is_socks5, host, port)` when a proxy is active, or `None` for direct traffic.
    pub fn effective_proxy(&self) -> Option<(bool, String, u16)> {
        match self.proxy_mode {
            ProxyMode::None => None,
            ProxyMode::Tor => {
                let host = if self.proxy_host.trim().is_empty() {
                    "127.0.0.1".to_string()
                } else {
                    self.proxy_host.trim().to_string()
                };
                let port = if self.proxy_port == 0 {
                    9050
                } else {
                    self.proxy_port
                };
                Some((true, host, port))
            }
            ProxyMode::Http => {
                let host = self.proxy_host.trim();
                if host.is_empty() || self.proxy_port == 0 {
                    None
                } else {
                    Some((false, host.to_string(), self.proxy_port))
                }
            }
            ProxyMode::Socks5 => {
                let host = self.proxy_host.trim();
                if host.is_empty() || self.proxy_port == 0 {
                    None
                } else {
                    Some((true, host.to_string(), self.proxy_port))
                }
            }
        }
    }

    /// Short human-readable proxy summary (`127.0.0.1:9050`, etc.).
    pub fn proxy_summary(&self) -> String {
        match self.effective_proxy() {
            None => "direct".into(),
            Some((true, host, port)) => format!("socks5://{host}:{port}"),
            Some((false, host, port)) => format!("http://{host}:{port}"),
        }
    }
}

/// Applies OpSec URL sanitization (HTTPS-only upgrade + tracking parameter stripping).
pub fn sanitize_navigation_url(raw_url: &str, opsec: &OpsecConfig) -> String {
    if raw_url.starts_with("fjor://") || raw_url.starts_with("about:") {
        return raw_url.to_string();
    }
    let Ok(mut parsed) = Url::parse(raw_url) else {
        return raw_url.to_string();
    };

    if opsec.https_only
        && parsed.scheme() == "http"
        && let Some(host) = parsed.host_str()
        && !is_loopback_or_local(host)
    {
        let _ = parsed.set_scheme("https");
    }

    if opsec.strip_tracking_params && parsed.query().is_some() {
        let kept: Vec<(String, String)> = parsed
            .query_pairs()
            .filter(|(k, _)| !is_tracking_param(k))
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if kept.is_empty() {
            parsed.set_query(None);
        } else {
            let mut serializer = url::form_urlencoded::Serializer::new(String::new());
            for (k, v) in kept {
                serializer.append_pair(&k, &v);
            }
            parsed.set_query(Some(&serializer.finish()));
        }
    }

    parsed.to_string()
}

fn is_loopback_or_local(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "localhost"
        || lower == "127.0.0.1"
        || lower == "[::1]"
        || lower == "::1"
        || lower.ends_with(".local")
        || lower.ends_with(".localhost")
}

fn is_tracking_param(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.starts_with("utm_") || TRACKING_PARAMS.contains(&lower.as_str())
}

/// Generates an optional JavaScript OpSec hardening snippet injected at document start.
pub fn build_opsec_init_script(opsec: &OpsecConfig) -> String {
    let mut script = String::new();
    if opsec.block_webrtc {
        script.push_str(
            r#"
(function() {
  const blocked = function() { throw new DOMException("WebRTC disabled by Fjor OpSec", "NotAllowedError"); };
  try {
    Object.defineProperty(window, "RTCPeerConnection", { value: blocked, configurable: false });
    Object.defineProperty(window, "webkitRTCPeerConnection", { value: blocked, configurable: false });
    Object.defineProperty(window, "mozRTCPeerConnection", { value: blocked, configurable: false });
  } catch (_) {}
})();
"#,
        );
    }

    if opsec.fingerprint_hardening {
        script.push_str(
            r#"
(function() {
  try { Object.defineProperty(navigator, "doNotTrack", { get: () => "1" }); } catch (_) {}
  try { Object.defineProperty(navigator, "globalPrivacyControl", { get: () => true }); } catch (_) {}
  try { Object.defineProperty(navigator, "hardwareConcurrency", { get: () => 4 }); } catch (_) {}
  try { Object.defineProperty(navigator, "deviceMemory", { get: () => 4 }); } catch (_) {}
  try { navigator.sendBeacon = function() { return false; }; } catch (_) {}
})();
"#,
        );
    }
    script
}

/// Detects active VPN network interfaces on Linux by inspecting `/sys/class/net`.
pub fn detect_active_vpn_interfaces() -> Vec<String> {
    detect_vpn_in_sysfs(Path::new("/sys/class/net"))
}

fn detect_vpn_in_sysfs(sys_net: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(sys_net) else {
        return Vec::new();
    };
    let mut observed = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_string();
        let state = fs::read_to_string(entry.path().join("operstate"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        observed.push((name, state));
    }
    filter_active_vpn_interfaces(&observed)
}

/// Pure classifier returning sorted active VPN tunnel names (`wg0`, `tun0`, `tailscale0`, ...).
pub fn filter_active_vpn_interfaces(interfaces: &[(String, String)]) -> Vec<String> {
    const VPN_PREFIXES: &[&str] = &[
        "wg",
        "tun",
        "tap",
        "tailscale",
        "mullvad",
        "proton",
        "nordlynx",
        "azire",
        "ivpn",
        "ppp",
    ];
    let mut active: Vec<String> = interfaces
        .iter()
        .filter(|(name, state)| {
            let lower = name.to_ascii_lowercase();
            let is_vpn_name = VPN_PREFIXES.iter().any(|p| lower.starts_with(p));
            // WireGuard & TUN interfaces report `unknown` or `up` in Linux sysfs while active.
            let is_active = state == "up" || state == "unknown";
            is_vpn_name && is_active
        })
        .map(|(name, _)| name.clone())
        .collect();
    active.sort();
    active
}

fn default_true() -> bool {
    true
}

fn default_proxy_host() -> String {
    "127.0.0.1".to_string()
}

fn default_proxy_port() -> u16 {
    9050
}

#[cfg(test)]
mod tests {
    use super::{
        DnsProvider, NetworkConfig, OpsecConfig, ProxyMode, build_opsec_init_script,
        filter_active_vpn_interfaces, sanitize_navigation_url,
    };

    #[test]
    fn sanitize_url_strips_tracking_params_and_preserves_real_query() {
        let opsec = OpsecConfig::default();
        let cleaned = sanitize_navigation_url(
            "https://example.com/article?id=42&utm_source=x&fbclid=abc&page=2",
            &opsec,
        );
        assert_eq!(cleaned, "https://example.com/article?id=42&page=2");
    }

    #[test]
    fn https_only_upgrades_public_http_but_leaves_localhost_alone() {
        let opsec = OpsecConfig {
            https_only: true,
            ..OpsecConfig::default()
        };
        assert_eq!(
            sanitize_navigation_url("http://example.org/docs", &opsec),
            "https://example.org/docs"
        );
        assert_eq!(
            sanitize_navigation_url("http://localhost:3000/api", &opsec),
            "http://localhost:3000/api"
        );
    }

    #[test]
    fn tor_proxy_mode_resolves_to_local_socks5_endpoint() {
        let net = NetworkConfig {
            proxy_mode: ProxyMode::Tor,
            proxy_host: "127.0.0.1".into(),
            proxy_port: 9050,
            ..NetworkConfig::default()
        };
        assert_eq!(
            net.effective_proxy(),
            Some((true, "127.0.0.1".into(), 9050))
        );
        assert_eq!(net.proxy_summary(), "socks5://127.0.0.1:9050");
        assert_eq!(
            DnsProvider::Mullvad.doh_url(""),
            Some("https://dns.mullvad.net/dns-query")
        );
    }

    #[test]
    fn vpn_detector_filters_active_tunnel_interfaces_only() {
        let interfaces = vec![
            ("lo".into(), "unknown".into()),
            ("enp3s0".into(), "up".into()),
            ("wg0".into(), "unknown".into()),
            ("tun0".into(), "up".into()),
            ("proton0".into(), "down".into()),
            ("tailscale0".into(), "up".into()),
        ];
        assert_eq!(
            filter_active_vpn_interfaces(&interfaces),
            vec!["tailscale0", "tun0", "wg0"]
        );
    }

    #[test]
    fn opsec_init_script_emits_webrtc_and_fingerprint_guards_when_enabled() {
        let opsec = OpsecConfig {
            block_webrtc: true,
            fingerprint_hardening: true,
            ..OpsecConfig::default()
        };
        let js = build_opsec_init_script(&opsec);
        assert!(js.contains("RTCPeerConnection"));
        assert!(js.contains("globalPrivacyControl"));
    }
}

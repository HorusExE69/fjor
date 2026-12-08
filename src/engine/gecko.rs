//! Gecko engine integration backed by the system Firefox / Gecko runtime.
//!
//! Mozilla does not ship a standalone embeddable desktop `libxul` crate on Linux,
//! macOS, or Windows, so when the user selects `[engine] backend = "gecko"`, Fjor
//! prepares an isolated Gecko profile (`<data_dir>/fjor/gecko-profile`) styled to
//! match Fjor's dark/light theme and routes URLs (after bang expansion and ad-block
//! checks) into that dedicated Gecko instance.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::opsec::{NetworkConfig, OpsecConfig};

/// Detected system Gecko browser binary and version string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeckoRuntime {
    pub binary: PathBuf,
    pub version: String,
}

/// Manages the isolated Fjør Gecko profile and URL handoff.
#[derive(Debug, Clone)]
pub struct GeckoLauncher {
    profile_dir: PathBuf,
    runtime: Option<GeckoRuntime>,
    launched_once: bool,
}

impl GeckoLauncher {
    /// Probes for a Gecko runtime (`explicit_binary`, `FJOR_GECKO_BIN`, or common binaries in `PATH`).
    pub fn discover(data_dir: &Path, explicit_binary: Option<&str>) -> Self {
        let profile_dir = data_dir.join("gecko-profile");
        let runtime = find_gecko_binary(explicit_binary).map(|binary| {
            let version = probe_version(&binary).unwrap_or_else(|| "Gecko".into());
            GeckoRuntime { binary, version }
        });
        Self {
            profile_dir,
            runtime,
            launched_once: false,
        }
    }

    /// Human-readable status label for the status bar.
    pub fn label(&self) -> String {
        match &self.runtime {
            Some(rt) => format!("Gecko ({})", rt.version),
            None => "Gecko (Firefox introuvable)".into(),
        }
    }

    /// Ensures the isolated Fjor Gecko profile exists with theme, OpSec, proxy, and DoH preferences.
    pub fn ensure_profile(
        &self,
        dark_mode: bool,
        opsec: &OpsecConfig,
        network: &NetworkConfig,
    ) -> Result<(), String> {
        let chrome_dir = self.profile_dir.join("chrome");
        fs::create_dir_all(&chrome_dir)
            .map_err(|err| format!("impossible de créer le profil Gecko : {err}"))?;

        let dark_val = if dark_mode { 1 } else { 0 };
        let webrtc_enabled = !opsec.block_webrtc;
        let https_only = opsec.https_only;
        let fp_hardening = opsec.fingerprint_hardening;
        let autoplay_pref = if opsec.block_autoplay { 5 } else { 0 };

        let mut user_js = format!(
            "// Profil Gecko géré par Fjor\n\
             user_pref(\"toolkit.legacyUserProfileCustomizations.stylesheets\", true);\n\
             user_pref(\"ui.systemUsesDarkTheme\", {dark_val});\n\
             user_pref(\"browser.shell.checkDefaultBrowser\", false);\n\
             user_pref(\"browser.tabs.warnOnClose\", false);\n\
             user_pref(\"browser.aboutwelcome.enabled\", false);\n\
             user_pref(\"datareporting.healthreport.uploadEnabled\", false);\n\
             user_pref(\"media.peerconnection.enabled\", {webrtc_enabled});\n\
             user_pref(\"dom.security.https_only_mode\", {https_only});\n\
             user_pref(\"privacy.globalprivacycontrol.enabled\", {fp_hardening});\n\
             user_pref(\"privacy.donottrackheader.enabled\", {fp_hardening});\n\
             user_pref(\"privacy.resistFingerprinting\", {fp_hardening});\n\
             user_pref(\"media.autoplay.default\", {autoplay_pref});\n"
        );

        if let Some(doh_url) = network.dns_provider.doh_url(&network.dns_custom_url) {
            user_js.push_str(&format!(
                "user_pref(\"network.trr.mode\", 3);\n\
                 user_pref(\"network.trr.uri\", \"{}\");\n",
                doh_url.replace('"', "")
            ));
        } else {
            user_js.push_str("user_pref(\"network.trr.mode\", 0);\n");
        }

        match network.effective_proxy() {
            Some((true, host, port)) => {
                let safe_host = host.replace('"', "");
                user_js.push_str(&format!(
                    "user_pref(\"network.proxy.type\", 1);\n\
                     user_pref(\"network.proxy.socks\", \"{safe_host}\");\n\
                     user_pref(\"network.proxy.socks_port\", {port});\n\
                     user_pref(\"network.proxy.socks_version\", 5);\n\
                     user_pref(\"network.proxy.socks_remote_dns\", true);\n"
                ));
            }
            Some((false, host, port)) => {
                let safe_host = host.replace('"', "");
                user_js.push_str(&format!(
                    "user_pref(\"network.proxy.type\", 1);\n\
                     user_pref(\"network.proxy.http\", \"{safe_host}\");\n\
                     user_pref(\"network.proxy.http_port\", {port});\n\
                     user_pref(\"network.proxy.ssl\", \"{safe_host}\");\n\
                     user_pref(\"network.proxy.ssl_port\", {port});\n"
                ));
            }
            None => {
                user_js.push_str("user_pref(\"network.proxy.type\", 0);\n");
            }
        }

        fs::write(self.profile_dir.join("user.js"), user_js)
            .map_err(|err| format!("impossible d'écrire user.js pour Gecko : {err}"))?;

        let user_chrome = "\
/* Habillage minimal Fjor pour le moteur Gecko */\n\
#PersonalToolbar { visibility: collapse !important; }\n\
";
        let chrome_path = chrome_dir.join("userChrome.css");
        if !chrome_path.exists() {
            fs::write(&chrome_path, user_chrome)
                .map_err(|err| format!("impossible d'écrire userChrome.css : {err}"))?;
        }
        Ok(())
    }

    /// Opens `url` inside the dedicated Fjor Gecko instance without blocking the UI thread.
    pub fn open_url(
        &mut self,
        url: &str,
        dark_mode: bool,
        opsec: &OpsecConfig,
        network: &NetworkConfig,
    ) -> Result<(), String> {
        let Some(runtime) = self.runtime.clone() else {
            return Err(
                "aucun moteur Gecko (firefox, librewolf, waterfox) trouvé dans le PATH".into(),
            );
        };
        self.ensure_profile(dark_mode, opsec, network)?;

        let mut cmd = Command::new(&runtime.binary);
        cmd.arg("--profile").arg(&self.profile_dir);
        if opsec.incognito {
            cmd.arg("--private-window").arg(url);
            self.launched_once = true;
        } else if !self.launched_once {
            cmd.arg("--new-window").arg(url);
            self.launched_once = true;
        } else {
            cmd.arg("--new-tab").arg(url);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| {
                format!(
                    "impossible de lancer Gecko ({}) : {err}",
                    runtime.binary.display()
                )
            })?;
        Ok(())
    }
}

/// Locates an installed Gecko binary by explicit setting, env var, or `PATH` lookup.
pub fn find_gecko_binary(explicit: Option<&str>) -> Option<PathBuf> {
    if let Some(path_str) = explicit.filter(|s| !s.trim().is_empty()) {
        let candidate = PathBuf::from(path_str.trim());
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Ok(env_path) = std::env::var("FJOR_GECKO_BIN") {
        let candidate = PathBuf::from(env_path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let names = ["firefox", "librewolf", "waterfox", "zen-browser"];
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn probe_version(binary: &Path) -> Option<String> {
    let output = Command::new(binary)
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(test)]
mod tests {
    use super::GeckoLauncher;
    use crate::opsec::{DnsProvider, NetworkConfig, OpsecConfig, ProxyMode};

    #[test]
    fn gecko_profile_creation_writes_theme_opsec_doh_and_proxy_prefs() {
        let dir = std::env::temp_dir().join(format!("fjor-gecko-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let launcher = GeckoLauncher::discover(&dir, Some("/nonexistent/gecko"));
        let opsec = OpsecConfig {
            block_webrtc: true,
            https_only: true,
            ..OpsecConfig::default()
        };
        let network = NetworkConfig {
            proxy_mode: ProxyMode::Tor,
            dns_provider: DnsProvider::Mullvad,
            ..NetworkConfig::default()
        };
        launcher
            .ensure_profile(true, &opsec, &network)
            .expect("create gecko profile");

        let user_js = std::fs::read_to_string(dir.join("gecko-profile/user.js")).unwrap();
        assert!(user_js.contains("ui.systemUsesDarkTheme\", 1"));
        assert!(user_js.contains("media.peerconnection.enabled\", false"));
        assert!(user_js.contains("dom.security.https_only_mode\", true"));
        assert!(user_js.contains("network.trr.mode\", 3"));
        assert!(user_js.contains("network.proxy.socks_port\", 9050"));
        assert!(dir.join("gecko-profile/chrome/userChrome.css").is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Single-instance IPC over a per-config Unix domain socket.
//!
//! When launching `fjor https://...`, a second process tries connecting to the
//! existing socket keyed by `(config_dir, preset)`. If a running instance answers
//! `"ok"`, the URLs are handed off in milliseconds and the second process exits.
//! Stale sockets left behind by crashes are detected and replaced cleanly.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::fnv1a_64;

/// Single-line JSON handoff request sent from a secondary launch to the primary instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRequest {
    pub urls: Vec<String>,
    #[serde(default)]
    pub new_window: bool,
}

/// Computes the Unix socket path scoped to `(config_dir, preset)` so test runs or
/// separate presets never intercept the user's primary browser instance.
pub fn socket_path(config_dir: &Path, preset: Option<&str>) -> PathBuf {
    let key = format!(
        "{}|{}",
        config_dir.to_string_lossy(),
        preset.unwrap_or("default")
    );
    let hash = fnv1a_64(key.as_bytes());
    runtime_dir().join(format!("instance-{hash:016x}.sock"))
}

/// Returns a private per-user runtime directory (`$XDG_RUNTIME_DIR/fjor` or `$TMPDIR/fjor-<uid>`).
pub fn runtime_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("fjor");
    }
    let tmp = std::env::temp_dir();
    #[cfg(unix)]
    {
        let uid = current_uid();
        tmp.join(format!("fjor-{uid}"))
    }
    #[cfg(not(unix))]
    {
        tmp.join("fjor")
    }
}

/// Returns a fast in-RAM frame directory for `fjor-renderer` BGRA frame handoff.
pub fn frames_dir() -> PathBuf {
    let dir = runtime_dir().join(format!("frames-{}", std::process::id()));
    let _ = ensure_private_dir(&dir);
    dir
}

#[cfg(unix)]
fn current_uid() -> u32 {
    std::fs::metadata("/proc/self")
        .map(|meta| {
            use std::os::unix::fs::MetadataExt;
            meta.uid()
        })
        .unwrap_or(0)
}

fn ensure_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Attempts to forward `request` to an already running Fjør instance.
/// Returns `true` if a running instance accepted the handoff.
#[cfg(unix)]
pub fn try_forward(path: &Path, request: &OpenRequest) -> bool {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let Ok(mut stream) = UnixStream::connect(path) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let Ok(line) = serde_json::to_string(request) else {
        return false;
    };
    if writeln!(stream, "{line}").is_err() || stream.flush().is_err() {
        return false;
    }

    let mut response = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut response).is_ok() && response.trim() == "ok"
}

/// On non-Unix platforms (Windows), single-instance Unix sockets are not yet active.
#[cfg(not(unix))]
pub fn try_forward(_path: &Path, _request: &OpenRequest) -> bool {
    false
}

/// Active single-instance listener; removes its own socket path on drop.
pub struct InstanceServer {
    path: PathBuf,
}

impl InstanceServer {
    /// Starts listening on `path` in a background thread, forwarding incoming requests
    /// through `on_request`. Replaces stale sockets left by crashed processes.
    #[cfg(unix)]
    pub fn bind(
        path: PathBuf,
        on_request: impl Fn(OpenRequest) + Send + 'static,
    ) -> Result<Self, String> {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;

        if let Some(parent) = path.parent() {
            ensure_private_dir(parent)
                .map_err(|err| format!("impossible de créer le dossier socket : {err}"))?;
        }
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }

        let listener = UnixListener::bind(&path)
            .map_err(|err| format!("impossible d'écouter sur la socket d'instance : {err}"))?;

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_ok()
                    && let Ok(request) = serde_json::from_str::<OpenRequest>(line.trim())
                {
                    on_request(request);
                    let mut stream = reader.into_inner();
                    let _ = writeln!(stream, "ok");
                    let _ = stream.flush();
                }
            }
        });

        Ok(Self { path })
    }

    #[cfg(not(unix))]
    pub fn bind(
        path: PathBuf,
        _on_request: impl Fn(OpenRequest) + Send + 'static,
    ) -> Result<Self, String> {
        Ok(Self { path })
    }
}

impl Drop for InstanceServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn second_instance_forwards_urls_to_running_server() {
        use std::sync::mpsc;
        use std::time::Duration;

        use super::{InstanceServer, OpenRequest, try_forward};

        let sock = std::env::temp_dir().join(format!("fjor-ipc-test-{}.sock", std::process::id()));
        let (tx, rx) = mpsc::channel();
        let _server = InstanceServer::bind(sock.clone(), move |req| {
            let _ = tx.send(req);
        })
        .expect("bind instance server");

        let sent = OpenRequest {
            urls: vec!["https://servo.org".into()],
            new_window: false,
        };
        assert!(try_forward(&sock, &sent));
        let received = rx.recv_timeout(Duration::from_secs(1)).expect("received");
        assert_eq!(received, sent);
    }
}

//! IPC client managing the isolated `fjor-renderer` (Servo 0.8.0) child process.
//!
//! Spawns `fjor-renderer` with piped stdin/stdout, writes `RendererCommand` JSON lines
//! on a non-blocking background writer thread, reads `RendererEvent` JSON lines on a
//! background reader thread, and loads BGRA frame buffers from tmpfs files.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use fjor_protocol::{PageId, RendererCommand, RendererEvent};

use crate::engine::{BgraFrame, EngineBackend};
use crate::instance::frames_dir;

/// Live Servo engine backed by the `fjor-renderer` child process.
pub struct IpcServoEngine {
    child: Option<Child>,
    cmd_tx: Option<Sender<RendererCommand>>,
    event_rx: Receiver<RendererEvent>,
    frames_root: PathBuf,
    startup_error: Option<String>,
}

impl IpcServoEngine {
    /// Creates an idle Servo engine handle that spawns `fjor-renderer` only if Servo is selected.
    pub fn dormant() -> Self {
        let (_tx, event_rx) = mpsc::channel();
        Self {
            child: None,
            cmd_tx: None,
            event_rx,
            frames_root: frames_dir(),
            startup_error: None,
        }
    }

    /// Spawns `fjor-renderer` if available; on failure keeps the browser usable with a
    /// clear French status message rather than crashing the window.
    pub fn spawn(on_event: Arc<dyn Fn() + Send + Sync>) -> Self {
        let frames_root = frames_dir();
        let (event_tx, event_rx) = mpsc::channel::<RendererEvent>();

        let Some(binary_path) = locate_renderer_binary() else {
            return Self {
                child: None,
                cmd_tx: None,
                event_rx,
                frames_root,
                startup_error: Some(
                    "moteur fjor-renderer introuvable à côté de fjor — lancez le build complet"
                        .into(),
                ),
            };
        };

        let mut child = match Command::new(&binary_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) => {
                return Self {
                    child: None,
                    cmd_tx: None,
                    event_rx,
                    frames_root,
                    startup_error: Some(format!(
                        "impossible de lancer {} : {err}",
                        binary_path.display()
                    )),
                };
            }
        };

        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            return Self {
                child: None,
                cmd_tx: None,
                event_rx,
                frames_root,
                startup_error: Some("impossible d'ouvrir stdin vers fjor-renderer".into()),
            };
        };

        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            return Self {
                child: None,
                cmd_tx: None,
                event_rx,
                frames_root,
                startup_error: Some("impossible d'ouvrir stdout depuis fjor-renderer".into()),
            };
        };

        // Dedicated writer thread so UI thread never blocks on pipe backpressure.
        let (cmd_tx, cmd_rx) = mpsc::channel::<RendererCommand>();
        thread::spawn(move || {
            while let Ok(command) = cmd_rx.recv() {
                if let Ok(line) = serde_json::to_string(&command)
                    && (writeln!(stdin, "{line}").is_err() || stdin.flush().is_err())
                {
                    break;
                }
                if matches!(command, RendererCommand::Shutdown) {
                    break;
                }
            }
        });

        // Dedicated reader thread forwarding RendererEvents and waking GPUI immediately.
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line_result in reader.lines() {
                let Ok(line) = line_result else {
                    break;
                };
                if let Ok(event) = serde_json::from_str::<RendererEvent>(&line) {
                    if event_tx.send(event).is_err() {
                        break;
                    }
                    on_event();
                }
            }
        });

        Self {
            child: Some(child),
            cmd_tx: Some(cmd_tx),
            event_rx,
            frames_root,
            startup_error: None,
        }
    }
}

impl EngineBackend for IpcServoEngine {
    fn send(&mut self, command: RendererCommand) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(command);
        }
    }

    fn drain_events(&mut self) -> Vec<RendererEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.event_rx.try_recv() {
            events.push(event);
        }
        events
    }

    fn read_frame(&self, page_id: PageId, width: u32, height: u32) -> Option<BgraFrame> {
        let expected_len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        let bytes = fs::read(self.frame_path_for(page_id)).ok()?;
        if bytes.len() != expected_len {
            return None;
        }
        Some(BgraFrame {
            width,
            height,
            bytes,
        })
    }

    fn frame_path_for(&self, page_id: PageId) -> PathBuf {
        self.frames_root.join(format!("page-{page_id}.bgra"))
    }

    fn startup_error(&self) -> Option<&str> {
        self.startup_error.as_deref()
    }
}

impl Drop for IpcServoEngine {
    fn drop(&mut self) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(RendererCommand::Shutdown);
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.frames_root);
    }
}

/// Locates `fjor-renderer` via `FJOR_RENDERER_BIN`, next to `current_exe()`, or in common dev paths.
pub fn locate_renderer_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("FJOR_RENDERER_BIN") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }

    let bin_name = if cfg!(windows) {
        "fjor-renderer.exe"
    } else {
        "fjor-renderer"
    };

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(bin_name);
        if sibling.is_file() {
            return Some(sibling);
        }
    }

    [
        PathBuf::from("target/release-42").join(bin_name),
        PathBuf::from("renderer/target/release").join(bin_name),
        PathBuf::from("renderer/target/debug").join(bin_name),
    ]
    .into_iter()
    .find(|candidate| candidate.is_file())
}

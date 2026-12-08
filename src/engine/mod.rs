//! Engine abstraction boundary between Fjør's GPUI workspace and the web engine.
//!
//! Concrete implementations live in [`ipc`] (spawning the crash-isolated `fjor-renderer`
//! Servo 0.8.0 child process) and [`fake`] (fast deterministic double for unit and
//! headless GPUI tests).

#[cfg(test)]
pub mod fake;
pub mod gecko;
pub mod ipc;

use std::path::PathBuf;

use fjor_protocol::{PageId, RendererCommand, RendererEvent};

/// Decoded BGRA pixel frame ready to wrap in a `gpui::RenderImage`.
#[derive(Debug, Clone)]
pub struct BgraFrame {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

/// Abstract web engine backend owned by a browser window.
pub trait EngineBackend: Send {
    /// Sends a command to the web engine without blocking the UI thread.
    fn send(&mut self, command: RendererCommand);

    /// Drains all engine events received since the previous call.
    fn drain_events(&mut self) -> Vec<RendererEvent>;

    /// Reads the latest rendered BGRA frame for `page_id` matching `(width, height)`.
    fn read_frame(&self, page_id: PageId, width: u32, height: u32) -> Option<BgraFrame>;

    /// Returns the filesystem path where the engine should write BGRA frames for `page_id`.
    fn frame_path_for(&self, page_id: PageId) -> PathBuf;

    /// Optional French error message if the engine failed to spawn.
    fn startup_error(&self) -> Option<&str> {
        None
    }
}

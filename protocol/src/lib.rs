//! Shared IPC protocol between the Fjør UI process (`fjor`) and the Servo engine
//! child process (`fjor-renderer`).
//!
//! Commands and events travel as newline-delimited JSON over stdin/stdout, while
//! rendered BGRA frames are written to per-page shared memory files so large 4K
//! buffers never pass through JSON serialization.

use serde::{Deserialize, Serialize};

/// Unique identifier for a browser tab/webview shared across both processes.
pub type PageId = u64;

/// Mouse button identifiers forwarded from GPUI to the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerButton {
    Left,
    Middle,
    Right,
}

/// Page loading lifecycle reported by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadPhase {
    Started,
    HeadParsed,
    Complete,
}

/// Commands sent from the UI process (`fjor`) to the renderer process (`fjor-renderer`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum RendererCommand {
    /// Create a new webview backed by a shared-memory BGRA frame file.
    CreatePage {
        page_id: PageId,
        url: String,
        width: u32,
        height: u32,
        scale_factor: f32,
        dark_mode: bool,
        frame_path: String,
    },
    /// Close and destroy an existing webview.
    ClosePage { page_id: PageId },
    /// Navigate a page to a new URL.
    Navigate { page_id: PageId, url: String },
    /// Reload the current document.
    Reload { page_id: PageId },
    /// Navigate back one entry in session history.
    GoBack { page_id: PageId },
    /// Navigate forward one entry in session history.
    GoForward { page_id: PageId },
    /// Resize the page viewport in physical pixels and update HiDPI scale.
    Resize {
        page_id: PageId,
        width: u32,
        height: u32,
        scale_factor: f32,
    },
    /// Set the page zoom multiplier (1.0 = 100%).
    SetZoom { page_id: PageId, zoom: f32 },
    /// Notify the engine whether dark theme preference is active.
    SetTheme { page_id: PageId, dark_mode: bool },
    /// Update focus state for cursor blinking and keyboard input.
    SetFocused { page_id: PageId, focused: bool },
    /// Forward a mouse move in physical viewport coordinates.
    MouseMove { page_id: PageId, x: f32, y: f32 },
    /// Forward a mouse press or release in physical viewport coordinates.
    MouseButton {
        page_id: PageId,
        button: PointerButton,
        pressed: bool,
        x: f32,
        y: f32,
    },
    /// Forward a scroll wheel delta (positive `dy` scrolls up, matching GPUI/Servo conventions).
    Wheel {
        page_id: PageId,
        dx: f64,
        dy: f64,
        x: f32,
        y: f32,
    },
    /// Forward a keyboard event.
    Key {
        page_id: PageId,
        key: String,
        text: Option<String>,
        pressed: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    },
    /// Run an incremental find-in-page search via JavaScript.
    FindInPage {
        page_id: PageId,
        query: String,
        forward: bool,
    },
    /// Update the active ad-blocker rules pushed into the renderer for synchronous request filtering.
    UpdateAdblock {
        enabled: bool,
        blocked_domains: Vec<String>,
        allowlisted_hosts: Vec<String>,
    },
    /// Gracefully shut down the renderer process.
    Shutdown,
}

/// Events emitted by the renderer process (`fjor-renderer`) back to the UI process (`fjor`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum RendererEvent {
    /// Engine initialized and ready to accept `CreatePage` commands.
    Ready { engine_name: String },
    /// A new BGRA frame has been written to the page's shared-memory frame file.
    FrameReady {
        page_id: PageId,
        width: u32,
        height: u32,
        seq: u64,
    },
    /// The page's committed URL changed.
    UrlChanged { page_id: PageId, url: String },
    /// The document title changed.
    TitleChanged {
        page_id: PageId,
        title: Option<String>,
    },
    /// Hover link / status text changed.
    StatusTextChanged {
        page_id: PageId,
        text: Option<String>,
    },
    /// Load lifecycle phase changed.
    LoadChanged { page_id: PageId, phase: LoadPhase },
    /// History back/forward availability updated.
    HistoryChanged {
        page_id: PageId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// A sub-resource request was blocked by the built-in ad/tracker blocker.
    ResourceBlocked { page_id: PageId, url: String },
    /// A page requested opening a new tab (e.g. `target="_blank"`).
    OpenNewTab { parent_page_id: PageId, url: String },
    /// A page encountered a fatal crash inside the engine.
    PageCrashed { page_id: PageId, reason: String },
    /// Non-fatal diagnostic message surfaced for status bar / logs.
    Error {
        page_id: Option<PageId>,
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::{LoadPhase, PointerButton, RendererCommand, RendererEvent};

    #[test]
    fn renderer_commands_roundtrip_through_json_lines() {
        let commands = [
            RendererCommand::CreatePage {
                page_id: 1,
                url: "https://example.com".into(),
                width: 1280,
                height: 720,
                scale_factor: 2.0,
                dark_mode: true,
                frame_path: "/tmp/fjor-frame-1.bgra".into(),
            },
            RendererCommand::MouseButton {
                page_id: 1,
                button: PointerButton::Left,
                pressed: true,
                x: 42.5,
                y: 99.0,
            },
            RendererCommand::UpdateAdblock {
                enabled: true,
                blocked_domains: vec!["doubleclick.net".into()],
                allowlisted_hosts: vec!["example.com".into()],
            },
            RendererCommand::Shutdown,
        ];

        for cmd in commands {
            let line = serde_json::to_string(&cmd).expect("serialize command");
            assert!(!line.contains('\n'));
            let decoded: RendererCommand =
                serde_json::from_str(&line).expect("deserialize command");
            assert_eq!(cmd, decoded);
        }
    }

    #[test]
    fn renderer_events_roundtrip_through_json_lines() {
        let events = [
            RendererEvent::Ready {
                engine_name: "Servo 0.8.0".into(),
            },
            RendererEvent::FrameReady {
                page_id: 7,
                width: 800,
                height: 600,
                seq: 12,
            },
            RendererEvent::LoadChanged {
                page_id: 7,
                phase: LoadPhase::Complete,
            },
            RendererEvent::ResourceBlocked {
                page_id: 7,
                url: "https://ads.doubleclick.net/pixel.js".into(),
            },
        ];

        for event in events {
            let line = serde_json::to_string(&event).expect("serialize event");
            let decoded: RendererEvent = serde_json::from_str(&line).expect("deserialize event");
            assert_eq!(event, decoded);
        }
    }
}

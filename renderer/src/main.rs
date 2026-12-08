//! Isolated Servo rendering process (`fjor-renderer`).
//!
//! Runs Servo 0.8.0 inside a dedicated child process communicating with `fjor` over
//! newline-delimited JSON on stdin/stdout and per-page BGRA frame files in tmpfs/runtime
//! memory. Keeps Servo's `freetype-sys 0.23` graph isolated from GPUI's `freetype-sys 0.20`
//! and ensures page crashes never bring down the browser UI.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use dpi::PhysicalSize;
use euclid::Scale;
use fjor_protocol::{LoadPhase, PageId, PointerButton, RendererCommand, RendererEvent};
use keyboard_types::{Code, Key, KeyState, Location, Modifiers, NamedKey};
use servo::{
    CreateNewWebViewRequest, DeviceIntRect, DeviceIntSize, DevicePoint, EventLoopWaker, InputEvent,
    KeyboardEvent, LoadStatus, MouseButton, MouseButtonAction, MouseButtonEvent, MouseMoveEvent,
    NavigationRequest, RenderingContext, Servo, ServoBuilder, SoftwareRenderingContext, Theme,
    WebResourceLoad, WebResourceResponse, WebView, WebViewBuilder, WebViewDelegate, WebViewId,
    WheelDelta, WheelEvent, WheelMode,
};
use url::Url;

/// Internal message waking the main Servo event loop thread.
enum LoopMessage {
    Command(RendererCommand),
    Wake,
    StdinClosed,
}

/// EventLoopWaker bridging Servo's background threads onto our `mpsc` main loop.
#[derive(Clone)]
struct ChannelWaker {
    sender: Sender<LoopMessage>,
}

impl EventLoopWaker for ChannelWaker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        let _ = self.sender.send(LoopMessage::Wake);
    }
}

/// Synchronously queried ad-blocker rule snapshot pushed from the UI process.
#[derive(Default)]
struct RendererAdblock {
    enabled: bool,
    blocked_domains: HashSet<String>,
    allowlisted_hosts: HashSet<String>,
}

impl RendererAdblock {
    fn should_block(&self, request_url: &Url, page_url: Option<&Url>) -> bool {
        if !self.enabled {
            return false;
        }
        if let Some(page) = page_url
            && let Some(page_host) = page.host_str()
            && host_matches_any(&page_host.to_ascii_lowercase(), &self.allowlisted_hosts)
        {
            return false;
        }
        let Some(request_host) = request_url.host_str() else {
            return false;
        };
        host_matches_any(&request_host.to_ascii_lowercase(), &self.blocked_domains)
    }
}

fn host_matches_any(host: &str, set: &HashSet<String>) -> bool {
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

/// Per-page Servo handles and shared-memory output path.
struct PageEntry {
    page_id: PageId,
    webview: WebView,
    rendering_context: Rc<SoftwareRenderingContext>,
    frame_path: PathBuf,
    frame_seq: u64,
}

/// Shared state accessed by `WebViewDelegate` callbacks on the main Servo thread.
struct DelegateState {
    stdout: Arc<Mutex<io::Stdout>>,
    webview_to_page: RefCell<HashMap<WebViewId, PageId>>,
    dirty_pages: RefCell<HashSet<PageId>>,
    adblock: RefCell<RendererAdblock>,
    wake_sender: Sender<LoopMessage>,
}

impl DelegateState {
    fn emit(&self, event: &RendererEvent) {
        emit_event(&self.stdout, event);
    }

    fn page_id_for(&self, webview: &WebView) -> Option<PageId> {
        self.webview_to_page.borrow().get(&webview.id()).copied()
    }
}

impl WebViewDelegate for DelegateState {
    fn notify_new_frame_ready(&self, webview: WebView) {
        if let Some(page_id) = self.page_id_for(&webview) {
            self.dirty_pages.borrow_mut().insert(page_id);
            let _ = self.wake_sender.send(LoopMessage::Wake);
        }
    }

    fn notify_url_changed(&self, webview: WebView, url: Url) {
        if let Some(page_id) = self.page_id_for(&webview) {
            self.emit(&RendererEvent::UrlChanged {
                page_id,
                url: url.to_string(),
            });
        }
    }

    fn notify_page_title_changed(&self, webview: WebView, title: Option<String>) {
        if let Some(page_id) = self.page_id_for(&webview) {
            self.emit(&RendererEvent::TitleChanged { page_id, title });
        }
    }

    fn notify_status_text_changed(&self, webview: WebView, status: Option<String>) {
        if let Some(page_id) = self.page_id_for(&webview) {
            self.emit(&RendererEvent::StatusTextChanged {
                page_id,
                text: status,
            });
        }
    }

    fn notify_load_status_changed(&self, webview: WebView, status: LoadStatus) {
        if let Some(page_id) = self.page_id_for(&webview) {
            let phase = match status {
                LoadStatus::Started => LoadPhase::Started,
                LoadStatus::HeadParsed => LoadPhase::HeadParsed,
                LoadStatus::Complete | LoadStatus::Stopped => LoadPhase::Complete,
            };
            self.emit(&RendererEvent::LoadChanged { page_id, phase });
        }
    }

    fn notify_history_changed(&self, webview: WebView, _entries: Vec<Url>, _current: usize) {
        if let Some(page_id) = self.page_id_for(&webview) {
            self.emit(&RendererEvent::HistoryChanged {
                page_id,
                can_go_back: webview.can_go_back(),
                can_go_forward: webview.can_go_forward(),
            });
        }
    }

    fn notify_crashed(&self, webview: WebView, reason: String, _backtrace: Option<String>) {
        if let Some(page_id) = self.page_id_for(&webview) {
            self.emit(&RendererEvent::PageCrashed { page_id, reason });
        }
    }

    fn request_navigation(&self, _webview: WebView, navigation_request: NavigationRequest) {
        navigation_request.allow();
    }

    fn request_create_new(&self, parent_webview: WebView, request: CreateNewWebViewRequest) {
        let Some(parent_page_id) = self.page_id_for(&parent_webview) else {
            return;
        };
        let url = parent_webview
            .status_text()
            .filter(|text| text.starts_with("http://") || text.starts_with("https://"))
            .unwrap_or_else(|| "about:blank".into());
        // Drop the request so Servo does not create an unowned webview; the UI opens a real tab.
        drop(request);
        self.emit(&RendererEvent::OpenNewTab {
            parent_page_id,
            url,
        });
    }

    fn load_web_resource(&self, webview: WebView, load: WebResourceLoad) {
        let request_url = load.request().url.clone().into_url();
        let page_url = webview.url();
        let blocked = self
            .adblock
            .borrow()
            .should_block(&request_url, page_url.as_ref());

        if blocked {
            load.intercept(WebResourceResponse::new(request_url.clone()))
                .cancel();
            if let Some(page_id) = self.page_id_for(&webview) {
                self.emit(&RendererEvent::ResourceBlocked {
                    page_id,
                    url: request_url.to_string(),
                });
            }
        }
    }
}

fn emit_event(stdout: &Arc<Mutex<io::Stdout>>, event: &RendererEvent) {
    if let Ok(line) = serde_json::to_string(event)
        && let Ok(mut guard) = stdout.lock()
    {
        let _ = writeln!(guard, "{line}");
        let _ = guard.flush();
    }
}

fn main() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let stdout = Arc::new(Mutex::new(io::stdout()));
    let (tx, rx) = mpsc::channel::<LoopMessage>();

    // Read newline-delimited commands on a dedicated thread so main stays blocked on `rx.recv()`.
    let stdin_tx = tx.clone();
    thread::spawn(move || {
        let stdin = io::stdin();
        for line_result in stdin.lock().lines() {
            match line_result {
                Ok(line) if !line.trim().is_empty() => {
                    if let Ok(cmd) = serde_json::from_str::<RendererCommand>(&line)
                        && stdin_tx.send(LoopMessage::Command(cmd)).is_err()
                    {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = stdin_tx.send(LoopMessage::StdinClosed);
    });

    let servo = ServoBuilder::default()
        .event_loop_waker(Box::new(ChannelWaker { sender: tx.clone() }))
        .build();

    let delegate = Rc::new(DelegateState {
        stdout: stdout.clone(),
        webview_to_page: RefCell::new(HashMap::new()),
        dirty_pages: RefCell::new(HashSet::new()),
        adblock: RefCell::new(RendererAdblock::default()),
        wake_sender: tx,
    });

    let mut pages: HashMap<PageId, PageEntry> = HashMap::new();

    emit_event(
        &stdout,
        &RendererEvent::Ready {
            engine_name: "Servo 0.8.0".into(),
        },
    );

    while let Ok(first_message) = rx.recv() {
        let mut shutdown = false;
        let mut batch = vec![first_message];
        while let Ok(next_message) = rx.try_recv() {
            batch.push(next_message);
        }

        for message in batch {
            match message {
                LoopMessage::Wake => {}
                LoopMessage::StdinClosed => {
                    shutdown = true;
                    break;
                }
                LoopMessage::Command(RendererCommand::Shutdown) => {
                    shutdown = true;
                    break;
                }
                LoopMessage::Command(command) => {
                    handle_command(&servo, &delegate, &mut pages, command);
                }
            }
        }

        if shutdown {
            break;
        }

        servo.spin_event_loop();

        // Paint only pages whose WebViewDelegate signaled a fresh frame.
        let dirty: Vec<PageId> = delegate.dirty_pages.borrow_mut().drain().collect();
        for page_id in dirty {
            if let Some(entry) = pages.get_mut(&page_id) {
                paint_page_to_frame_file(entry, &stdout);
            }
        }
    }
}

fn handle_command(
    servo: &Servo,
    delegate: &Rc<DelegateState>,
    pages: &mut HashMap<PageId, PageEntry>,
    command: RendererCommand,
) {
    match command {
        RendererCommand::CreatePage {
            page_id,
            url,
            width,
            height,
            scale_factor,
            dark_mode,
            frame_path,
        } => {
            let safe_width = width.max(1);
            let safe_height = height.max(1);
            let rendering_context =
                match SoftwareRenderingContext::new(PhysicalSize::new(safe_width, safe_height)) {
                    Ok(ctx) => Rc::new(ctx),
                    Err(err) => {
                        delegate.emit(&RendererEvent::Error {
                            page_id: Some(page_id),
                            message: format!(
                                "impossible de créer le contexte de rendu Servo : {err:?}"
                            ),
                        });
                        return;
                    }
                };

            let _ = rendering_context.make_current();
            let parsed_url =
                Url::parse(&url).unwrap_or_else(|_| Url::parse("about:blank").expect("valid url"));

            let webview = WebViewBuilder::new(servo, rendering_context.clone())
                .url(parsed_url)
                .hidpi_scale_factor(Scale::new(scale_factor.max(0.5)))
                .delegate(delegate.clone())
                .build();

            webview.notify_theme_change(if dark_mode { Theme::Dark } else { Theme::Light });
            webview.show();
            webview.set_focused(true);

            delegate
                .webview_to_page
                .borrow_mut()
                .insert(webview.id(), page_id);
            pages.insert(
                page_id,
                PageEntry {
                    page_id,
                    webview,
                    rendering_context,
                    frame_path: PathBuf::from(frame_path),
                    frame_seq: 0,
                },
            );
        }
        RendererCommand::ClosePage { page_id } => {
            if let Some(entry) = pages.remove(&page_id) {
                delegate
                    .webview_to_page
                    .borrow_mut()
                    .remove(&entry.webview.id());
                let _ = fs::remove_file(&entry.frame_path);
            }
        }
        RendererCommand::Navigate { page_id, url } => {
            if let Some(entry) = pages.get(&page_id)
                && let Ok(parsed) = Url::parse(&url)
            {
                entry.webview.load(parsed);
            }
        }
        RendererCommand::Reload { page_id } => {
            if let Some(entry) = pages.get(&page_id) {
                entry.webview.reload();
            }
        }
        RendererCommand::GoBack { page_id } => {
            if let Some(entry) = pages.get(&page_id)
                && entry.webview.can_go_back()
            {
                entry.webview.go_back(1);
            }
        }
        RendererCommand::GoForward { page_id } => {
            if let Some(entry) = pages.get(&page_id)
                && entry.webview.can_go_forward()
            {
                entry.webview.go_forward(1);
            }
        }
        RendererCommand::Resize {
            page_id,
            width,
            height,
            scale_factor,
        } => {
            if let Some(entry) = pages.get(&page_id) {
                let size = PhysicalSize::new(width.max(1), height.max(1));
                entry
                    .webview
                    .set_hidpi_scale_factor(Scale::new(scale_factor.max(0.5)));
                entry.webview.resize(size);
            }
        }
        RendererCommand::SetZoom { page_id, zoom } => {
            if let Some(entry) = pages.get(&page_id) {
                entry.webview.set_page_zoom(zoom.clamp(0.25, 5.0));
            }
        }
        RendererCommand::SetTheme { page_id, dark_mode } => {
            if let Some(entry) = pages.get(&page_id) {
                entry.webview.notify_theme_change(if dark_mode {
                    Theme::Dark
                } else {
                    Theme::Light
                });
            }
        }
        RendererCommand::SetFocused { page_id, focused } => {
            if let Some(entry) = pages.get(&page_id) {
                entry.webview.set_focused(focused);
            }
        }
        RendererCommand::MouseMove { page_id, x, y } => {
            if let Some(entry) = pages.get(&page_id) {
                entry
                    .webview
                    .notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(
                        DevicePoint::new(x, y).into(),
                    )));
            }
        }
        RendererCommand::MouseButton {
            page_id,
            button,
            pressed,
            x,
            y,
        } => {
            if let Some(entry) = pages.get(&page_id) {
                let servo_button = match button {
                    PointerButton::Left => MouseButton::Primary,
                    PointerButton::Middle => MouseButton::Auxiliary,
                    PointerButton::Right => MouseButton::Secondary,
                };
                let action = if pressed {
                    MouseButtonAction::Down
                } else {
                    MouseButtonAction::Up
                };
                entry
                    .webview
                    .notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                        action,
                        servo_button,
                        DevicePoint::new(x, y).into(),
                    )));
            }
        }
        RendererCommand::Wheel {
            page_id,
            dx,
            dy,
            x,
            y,
        } => {
            if let Some(entry) = pages.get(&page_id) {
                entry
                    .webview
                    .notify_input_event(InputEvent::Wheel(WheelEvent::new(
                        WheelDelta {
                            x: dx,
                            y: dy,
                            z: 0.0,
                            mode: WheelMode::DeltaPixel,
                        },
                        DevicePoint::new(x, y).into(),
                    )));
            }
        }
        RendererCommand::Key {
            page_id,
            key,
            text,
            pressed,
            ctrl,
            alt,
            shift,
            meta,
        } => {
            if let Some(entry) = pages.get(&page_id) {
                let event =
                    build_keyboard_event(&key, text.as_deref(), pressed, ctrl, alt, shift, meta);
                entry
                    .webview
                    .notify_input_event(InputEvent::Keyboard(KeyboardEvent::new(event)));
            }
        }
        RendererCommand::FindInPage {
            page_id,
            query,
            forward,
        } => {
            if let Some(entry) = pages.get(&page_id)
                && let Ok(encoded) = serde_json::to_string(&query)
            {
                let backwards = if forward { "false" } else { "true" };
                let script = format!("window.find({encoded}, false, {backwards}, true);");
                entry.webview.evaluate_javascript(script, |_| {});
            }
        }
        RendererCommand::UpdateAdblock {
            enabled,
            blocked_domains,
            allowlisted_hosts,
        } => {
            let mut state = delegate.adblock.borrow_mut();
            state.enabled = enabled;
            state.blocked_domains = blocked_domains.into_iter().collect();
            state.allowlisted_hosts = allowlisted_hosts.into_iter().collect();
        }
        RendererCommand::Shutdown => {}
    }
}

/// Paints a Servo page, converts RGBA to GPUI's native BGRA in-place, and writes atomically
/// to the page's shared-memory frame path.
fn paint_page_to_frame_file(entry: &mut PageEntry, stdout: &Arc<Mutex<io::Stdout>>) {
    let _ = entry.rendering_context.make_current();
    entry.webview.paint();
    let size = entry.rendering_context.size();
    if size.width == 0 || size.height == 0 {
        return;
    }

    let rect = DeviceIntRect::from_size(DeviceIntSize::new(size.width as i32, size.height as i32));
    let Some(image) = entry.rendering_context.read_to_image(rect) else {
        return;
    };
    entry.rendering_context.present();

    let (width, height) = image.dimensions();
    let mut pixels = image.into_raw();
    // Convert RGBA -> BGRA here off the UI thread so GPUI uploads directly without swapping.
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }

    let part_path = entry.frame_path.with_extension("bgra.part");
    if let Some(parent) = entry.frame_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::write(&part_path, &pixels).is_ok() && fs::rename(&part_path, &entry.frame_path).is_ok() {
        entry.frame_seq = entry.frame_seq.saturating_add(1);
        emit_event(
            stdout,
            &RendererEvent::FrameReady {
                page_id: entry.page_id,
                width,
                height,
                seq: entry.frame_seq,
            },
        );
    }
}

/// Translates GPUI key strings into `keyboard_types::KeyboardEvent` for Servo.
fn build_keyboard_event(
    key: &str,
    text: Option<&str>,
    pressed: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    meta: bool,
) -> keyboard_types::KeyboardEvent {
    let mut modifiers = Modifiers::empty();
    if ctrl {
        modifiers |= Modifiers::CONTROL;
    }
    if alt {
        modifiers |= Modifiers::ALT;
    }
    if shift {
        modifiers |= Modifiers::SHIFT;
    }
    if meta {
        modifiers |= Modifiers::META;
    }

    let mapped_key = match key.to_ascii_lowercase().as_str() {
        "enter" => Key::Named(NamedKey::Enter),
        "backspace" => Key::Named(NamedKey::Backspace),
        "delete" => Key::Named(NamedKey::Delete),
        "tab" => Key::Named(NamedKey::Tab),
        "escape" => Key::Named(NamedKey::Escape),
        "left" => Key::Named(NamedKey::ArrowLeft),
        "right" => Key::Named(NamedKey::ArrowRight),
        "up" => Key::Named(NamedKey::ArrowUp),
        "down" => Key::Named(NamedKey::ArrowDown),
        "home" => Key::Named(NamedKey::Home),
        "end" => Key::Named(NamedKey::End),
        "pageup" => Key::Named(NamedKey::PageUp),
        "pagedown" => Key::Named(NamedKey::PageDown),
        "space" => Key::Character(" ".into()),
        _ => {
            if let Some(ch) = text.filter(|s| !s.is_empty()) {
                Key::Character(ch.to_string())
            } else {
                Key::Character(key.to_string())
            }
        }
    };

    keyboard_types::KeyboardEvent {
        state: if pressed {
            KeyState::Down
        } else {
            KeyState::Up
        },
        key: mapped_key,
        code: Code::Unidentified,
        location: Location::Standard,
        modifiers,
        repeat: false,
        is_composing: false,
    }
}

#[cfg(test)]
mod tests {
    use super::RendererAdblock;
    use url::Url;

    #[test]
    fn renderer_adblock_cancels_matching_subdomains_and_respects_allowlist() {
        let mut adblock = RendererAdblock {
            enabled: true,
            blocked_domains: ["doubleclick.net".into()].into_iter().collect(),
            allowlisted_hosts: ["trusted.org".into()].into_iter().collect(),
        };

        let ad_url = Url::parse("https://pub.doubleclick.net/banner.js").unwrap();
        let other_page = Url::parse("https://news.example.com").unwrap();
        let allowed_page = Url::parse("https://sub.trusted.org/read").unwrap();

        assert!(adblock.should_block(&ad_url, Some(&other_page)));
        assert!(!adblock.should_block(&ad_url, Some(&allowed_page)));

        adblock.enabled = false;
        assert!(!adblock.should_block(&ad_url, Some(&other_page)));
    }
}

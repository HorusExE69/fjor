//! GPUI browser workspace with Zen Browser + VSCode/Zed styling, favicons,
//! configurable shortcuts inside WebViews, and selectable System / Gecko / Servo engines.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

use fjor_protocol::{LoadPhase, PageId, PointerButton, RendererCommand, RendererEvent};
use gpui_kit::{
    Action, AnyElement, App, AppContext, Bounds, ClipboardItem, Context, ElementId, Entity,
    FocusHandle, Focusable, InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, KeyUpEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render,
    RenderImage, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Svg,
    Window, actions, assets::IconName, canvas, div, img, px, rgb, rgba, svg,
};
use gpui_webview::WebView as NativeWebView;
use image::{Frame, ImageBuffer, Rgba};
use toml_edit::Value;
use wry::{
    NewWindowResponse, PageLoadEvent, ProxyConfig, ProxyEndpoint, Theme as WryTheme, WebViewBuilder,
};

use crate::adblock::Blocker;
use crate::bangs::SEARCH_ENGINE_PRESETS;
use crate::config::{
    AddressBarMode, EngineBackendKind, LayoutMode, SidebarSide, TabMode, ThemePalette,
    WindowBackdrop, build_webview_theme_css, load_config, write_setting_value,
};
use crate::engine::EngineBackend;
use crate::engine::gecko::GeckoLauncher;
use crate::extensions::{ExtensionRegistry, ExtensionRuntimeContext};
use crate::favicons::FaviconCache;
use crate::i18n::{Language, action_label, tr};
use crate::instance::OpenRequest;
use crate::keymap::{ACTION_CATALOG, Keymap, keystroke_to_portable_shortcut};
use crate::opsec::{
    DnsProvider, ProxyMode, UserAgentProfile, build_opsec_init_script,
    detect_active_vpn_interfaces, sanitize_navigation_url,
};
use crate::session::SplitAxis;
use crate::state::{BrowserState, OverlayMode, PaletteAction, TabState};

/// Active tab inside the Settings overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Keymaps,
    Search,
    Opsec,
    Network,
    Extensions,
}

/// Internal IPC events emitted by native WebView JavaScript hooks.
enum WebViewIpcEvent {
    Hover { page_id: PageId, href: String },
    Favicon { page_id: PageId, url: String },
    Action { action_id: String },
    Navigate { url: String },
    OpenTab { url: String },
    ExtensionStorageSave { id: String, json: String },
}

actions!(
    fjor,
    [
        NewTab,
        CloseTab,
        ReopenTab,
        NextTab,
        PrevTab,
        OpenUrl,
        CopyUrl,
        QuickSwitch,
        CommandPalette,
        SplitRight,
        SplitDown,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        TabLast,
        GoBack,
        GoForward,
        Reload,
        FindInPage,
        ToggleBookmark,
        ToggleSidebar,
        CycleLayout,
        ToggleZen,
        ToggleAdblock,
        OpenSettings,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        QuitApp,
    ]
);

/// Registers GPUI key bindings derived from `keymap` (with `mod` expanded per platform).
pub fn bind_keymap(cx: &mut App, keymap: &Keymap) {
    let entries: Vec<(&str, Box<dyn Action>)> = vec![
        ("new_tab", Box::new(NewTab)),
        ("close_tab", Box::new(CloseTab)),
        ("reopen_tab", Box::new(ReopenTab)),
        ("next_tab", Box::new(NextTab)),
        ("prev_tab", Box::new(PrevTab)),
        ("open_url", Box::new(OpenUrl)),
        ("copy_url", Box::new(CopyUrl)),
        ("quick_switch", Box::new(QuickSwitch)),
        ("command_palette", Box::new(CommandPalette)),
        ("split_right", Box::new(SplitRight)),
        ("split_down", Box::new(SplitDown)),
        ("tab_1", Box::new(Tab1)),
        ("tab_2", Box::new(Tab2)),
        ("tab_3", Box::new(Tab3)),
        ("tab_4", Box::new(Tab4)),
        ("tab_5", Box::new(Tab5)),
        ("tab_6", Box::new(Tab6)),
        ("tab_7", Box::new(Tab7)),
        ("tab_8", Box::new(Tab8)),
        ("tab_last", Box::new(TabLast)),
        ("go_back", Box::new(GoBack)),
        ("go_forward", Box::new(GoForward)),
        ("reload", Box::new(Reload)),
        ("find_in_page", Box::new(FindInPage)),
        ("toggle_bookmark", Box::new(ToggleBookmark)),
        ("toggle_sidebar", Box::new(ToggleSidebar)),
        ("cycle_layout", Box::new(CycleLayout)),
        ("toggle_zen", Box::new(ToggleZen)),
        ("toggle_adblock", Box::new(ToggleAdblock)),
        ("open_settings", Box::new(OpenSettings)),
        ("zoom_in", Box::new(ZoomIn)),
        ("zoom_out", Box::new(ZoomOut)),
        ("zoom_reset", Box::new(ZoomReset)),
        ("quit", Box::new(QuitApp)),
    ];

    let mut bindings = Vec::with_capacity(entries.len());
    for (action_id, action) in entries {
        let keystroke = keymap.gpui_keystroke(action_id);
        if let Ok(binding) = KeyBinding::load(&keystroke, action, None, false, None, cx) {
            bindings.push(binding);
        }
    }
    cx.bind_keys(bindings);
}

/// Builds the WebView initialization script that handles:
/// 1. Optional OpSec hardening (WebRTC block, GPC/DNT, beacon/fingerprint reduction)
/// 2. Live Fjor theme CSS sync (`#fjor-theme-sync`) and Lua extension CSS (`#fjor-ext-css`) + JS
/// 3. Hover-link status reporting (`hover:<href>`)
/// 4. Website favicon discovery (`favicon:<url>`)
/// 5. Configurable browser shortcut interception (`action:<id>`) even while the page has focus.
fn build_webview_init_script(
    bindings_json: &str,
    opsec_js: &str,
    theme_css: &str,
    ext_css: &str,
    ext_js: &str,
) -> String {
    let theme_json = serde_json::to_string(theme_css).unwrap_or_else(|_| "\"\"".into());
    let ext_css_json = serde_json::to_string(ext_css).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"{opsec_js}
(function() {{
  window.__fjorBindings = {bindings_json};

  function upsertStyle(id, cssText) {{
    let el = document.getElementById(id);
    if (!cssText) {{
      if (el && el.parentNode) el.parentNode.removeChild(el);
      return;
    }}
    if (!el) {{
      el = document.createElement("style");
      el.id = id;
      (document.head || document.documentElement).appendChild(el);
    }}
    el.textContent = cssText;
  }}
  window.__fjorApplyStyles = function(themeCss, extCss) {{
    upsertStyle("fjor-theme-sync", themeCss);
    upsertStyle("fjor-ext-css", extCss);
  }};
  function initStyles() {{
    window.__fjorApplyStyles({theme_json}, {ext_css_json});
  }}
  if (document.documentElement) {{
    initStyles();
  }} else {{
    document.addEventListener("DOMContentLoaded", initStyles, {{ once: true }});
  }}

  let lastHref = "";
  document.addEventListener("mouseover", function(e) {{
    const a = e.target && e.target.closest ? e.target.closest("a[href]") : null;
    const href = a ? a.href : "";
    if (href !== lastHref) {{
      lastHref = href;
      if (window.ipc && window.ipc.postMessage) {{
        window.ipc.postMessage("hover:" + href);
      }}
    }}
  }}, {{ passive: true }});

  let lastIcon = "";
  function reportFavicon() {{
    const selectors = [
      'link[rel="icon"]',
      'link[rel="shortcut icon"]',
      'link[rel~="icon"]',
      'link[rel="apple-touch-icon"]'
    ];
    let href = "";
    for (const sel of selectors) {{
      const el = document.querySelector(sel);
      if (el && el.href) {{ href = el.href; break; }}
    }}
    if (!href && location.origin && location.origin !== "null") {{
      href = location.origin + "/favicon.ico";
    }}
    if (href && href !== lastIcon && window.ipc && window.ipc.postMessage) {{
      lastIcon = href;
      window.ipc.postMessage("favicon:" + href);
    }}
  }}
  if (document.readyState === "loading") {{
    document.addEventListener("DOMContentLoaded", reportFavicon, {{ once: true }});
  }} else {{
    reportFavicon();
  }}
  window.addEventListener("load", reportFavicon, {{ once: true }});

  window.addEventListener("keydown", function(e) {{
    const bindings = window.__fjorBindings || {{}};
    let key = (e.key || "").toLowerCase();
    if (key === " ") key = "space";
    if (key === "+") key = "=";
    if (key === "_") key = "-";
    const modParts = [];
    if (e.ctrlKey) modParts.push("ctrl");
    if (e.metaKey) modParts.push("meta");
    if (e.altKey) modParts.push("alt");
    if (e.shiftKey) modParts.push("shift");
    let actionId = bindings[modParts.concat([key]).join("+")];
    if (!actionId && e.code) {{
      let codeKey = "";
      if (e.code.startsWith("Key")) codeKey = e.code.slice(3).toLowerCase();
      else if (e.code.startsWith("Digit")) codeKey = e.code.slice(5);
      if (codeKey) {{
        actionId = bindings[modParts.concat([codeKey]).join("+")];
      }}
    }}
    if (actionId && window.ipc && window.ipc.postMessage) {{
      e.preventDefault();
      e.stopPropagation();
      window.ipc.postMessage("action:" + actionId);
    }}
  }}, {{ capture: true }});
}})();
{ext_js}
"#
    )
}

#[cfg(target_os = "linux")]
fn prepare_linux_gtk() {
    use gtk::prelude::GtkSettingsExt as _;

    if !gtk::is_initialized_main_thread() {
        gtk::gdk::set_allowed_backends("x11");
        let _ = gtk::init();
    }
    if let Some(settings) = gtk::Settings::default() {
        settings.set_gtk_enable_event_sounds(false);
        settings.set_gtk_enable_input_feedback_sounds(false);
    }
}

#[cfg(not(target_os = "linux"))]
fn prepare_linux_gtk() {}

#[cfg(target_os = "linux")]
fn harden_linux_webview_gtk(raw: &wry::WebView) {
    use gtk::prelude::{ObjectExt as _, WidgetExt as _};
    use wry::WebViewExtUnix as _;

    if let Some(toplevel) = raw.webview().toplevel() {
        // SAFETY: stores a non-null marker under libcanberra's own qdata quark
        // (`gnome_disable_sound_events`), equivalent to `ca_gtk_widget_disable_sounds(w, TRUE)`.
        unsafe {
            toplevel.set_data("gnome_disable_sound_events", 1usize);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn harden_linux_webview_gtk(_raw: &wry::WebView) {}

#[cfg(target_os = "linux")]
fn teardown_linux_webview_gtk(raw: &wry::WebView) {
    use gtk::prelude::{ObjectExt as _, WidgetExt as _};
    use wry::WebViewExtUnix as _;

    if let Some(toplevel) = raw.webview().toplevel() {
        // SAFETY: stores a non-null marker under libcanberra's own qdata quark
        // (`gnome_disable_sound_events`), equivalent to `ca_gtk_widget_disable_sounds(w, TRUE)`.
        unsafe {
            toplevel.set_data("gnome_disable_sound_events", 1usize);
        }
        toplevel.hide();
        // Do not call `toplevel.unrealize()` here: lb-wry attaches its foreign GdkWindow via
        // `set_window` without `register_window`, which triggers a GTK assertion failure.
    }
}

#[cfg(not(target_os = "linux"))]
fn teardown_linux_webview_gtk(_raw: &wry::WebView) {}

/// Cached GPU texture state for an optional Servo page.
struct CachedPageFrame {
    seq: u64,
    image: Arc<RenderImage>,
}

/// Tracks modification times of watched config and extension files for 500 ms hot reload.
#[derive(Default, PartialEq, Eq)]
struct ConfigStamp {
    settings: Option<SystemTime>,
    preset: Option<SystemTime>,
    keymap: Option<SystemTime>,
    theme: Option<SystemTime>,
    extensions_hash: u64,
}

/// Root GPUI view for a Fjor browser window.
pub struct BrowserWorkspace {
    pub state: BrowserState,
    pub engine: Box<dyn EngineBackend>,
    pub palette: ThemePalette,
    pub extensions: ExtensionRegistry,
    gecko: GeckoLauncher,
    favicons: FaviconCache,
    brand_image: Option<Arc<RenderImage>>,
    native_webviews: HashMap<PageId, Entity<NativeWebView>>,
    native_events_tx: mpsc::Sender<RendererEvent>,
    native_events_rx: mpsc::Receiver<RendererEvent>,
    ipc_tx: mpsc::Sender<WebViewIpcEvent>,
    ipc_rx: mpsc::Receiver<WebViewIpcEvent>,
    shared_blocker: Arc<Mutex<Blocker>>,
    enable_native_webview: bool,
    focus_handle: FocusHandle,
    last_overlay: OverlayMode,
    settings_tab: SettingsTab,
    keymaps_page: usize,
    capturing_shortcut_for: Option<String>,
    copied_feedback_until: Option<Instant>,
    caret_visible: bool,
    last_caret_activity: Instant,
    vpn_interfaces: Vec<String>,
    page_frames: HashMap<PageId, CachedPageFrame>,
    pane_bounds: HashMap<usize, Bounds<Pixels>>,
    pending_drop_images: Vec<Arc<RenderImage>>,
    config_stamp: ConfigStamp,
    compact_hovered_tab: Option<(usize, usize)>,
    incoming_requests: Option<mpsc::Receiver<OpenRequest>>,
    save_session_enabled: bool,
}

impl Focusable for BrowserWorkspace {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl BrowserWorkspace {
    /// Creates a new browser workspace, discovers Gecko, initializes favicon caching,
    /// and starts background loops for engine events, 500 ms config hot-reload, and session saves.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mut state: BrowserState,
        mut engine: Box<dyn EngineBackend>,
        incoming_requests: Option<mpsc::Receiver<OpenRequest>>,
        save_session_enabled: bool,
        enable_background_loops: bool,
        enable_native_webview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (palette, theme_warning) =
            ThemePalette::load(&state.config.ui.theme, &state.dirs.config);
        if let Some(warning) = theme_warning {
            state.set_error(warning);
        }

        let extensions_ctx = ExtensionRuntimeContext {
            theme_name: state.config.ui.theme.clone(),
            is_dark: palette.is_dark,
            palette,
            backdrop_mode: state.config.ui.backdrop.as_str().into(),
            backdrop_opacity: state.config.effective_opacity(),
            language: state.config.ui.language.as_str().into(),
        };
        let extensions = ExtensionRegistry::load(
            &state.dirs.config.join("extensions"),
            &state.config.extensions.disabled,
            &extensions_ctx,
        );
        state.extra_commands = extensions.commands.clone();
        for err in &extensions.load_errors {
            state.set_error(err.clone());
        }

        let gecko = GeckoLauncher::discover(
            &state.dirs.data,
            state.config.engine.gecko_binary.as_deref(),
        );
        let shared_blocker = Arc::new(Mutex::new(state.blocker.clone()));
        let (native_events_tx, native_events_rx) = mpsc::channel();
        let (ipc_tx, ipc_rx) = mpsc::channel();
        let mut favicons = FaviconCache::new();

        // Schedule favicons for any initial non-internal tabs (skipped in unit tests).
        if enable_background_loops {
            for pane in &state.panes {
                for tab in &pane.tabs {
                    if let Some(icon_url) = tab.favicon_url.as_deref() {
                        favicons.request(icon_url);
                    }
                }
            }
        }

        if state.config.engine.backend == EngineBackendKind::Servo || !enable_native_webview {
            state.bootstrap_engine(engine.as_mut());
        }

        // Open Settings directly for `fjor://settings[/<tab>]`, or focus URL box when Bonjourr is inactive.
        let mut initial_settings_tab = SettingsTab::General;
        let uses_bonjourr = enable_native_webview
            && state.config.engine.backend == EngineBackendKind::System
            && extensions.newtab_html.is_some();
        if enable_background_loops && let Some(tab) = state.active_tab() {
            if let Some(sub) = tab.url.strip_prefix("fjor://settings") {
                initial_settings_tab = match sub.trim_start_matches('/') {
                    "keymaps" => SettingsTab::Keymaps,
                    "search" => SettingsTab::Search,
                    "opsec" => SettingsTab::Opsec,
                    "network" => SettingsTab::Network,
                    "extensions" => SettingsTab::Extensions,
                    _ => SettingsTab::General,
                };
                state.open_overlay(OverlayMode::Settings);
            } else if tab.is_internal() && !uses_bonjourr {
                state.open_overlay(OverlayMode::UrlPalette);
            }
        }

        window.set_background_appearance(state.config.ui.backdrop.to_gpui_appearance());

        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        let config_stamp = compute_config_stamp(&state);
        let initial_overlay = state.overlay;
        let now = Instant::now();

        if enable_background_loops {
            // Drain engine/WebView events, WebView shortcuts, favicons, and single-instance handoffs.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    let Ok(keep_going) = this.update(cx, |workspace, cx| {
                        let mut changed = workspace.drain_engine_events();
                        changed |= workspace.drain_webview_ipc(cx);
                        changed |= workspace.favicons.drain_ready();
                        changed |= workspace.drain_incoming_requests();
                        if changed {
                            cx.notify();
                        }
                        true
                    }) else {
                        break;
                    };
                    if !keep_going {
                        break;
                    }
                }
            })
            .detach();

            // Caret blinking for text input overlays (`UrlPalette`, `QuickSwitch`, `CommandPalette`, `FindInPage`).
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(260))
                        .await;
                    let Ok(()) = this.update(cx, |workspace, cx| {
                        let in_text_overlay = matches!(
                            workspace.state.overlay,
                            OverlayMode::UrlPalette
                                | OverlayMode::QuickSwitch
                                | OverlayMode::CommandPalette
                                | OverlayMode::FindInPage
                        );
                        if workspace.state.config.ui.cursor_blink && in_text_overlay {
                            let interval = Duration::from_millis(
                                workspace.state.config.ui.cursor_blink_ms.clamp(200, 1500),
                            );
                            if Instant::now().duration_since(workspace.last_caret_activity)
                                >= interval
                            {
                                workspace.caret_visible = !workspace.caret_visible;
                                workspace.last_caret_activity = Instant::now();
                                cx.notify();
                            }
                        } else if !workspace.caret_visible {
                            workspace.caret_visible = true;
                        }
                    }) else {
                        break;
                    };
                }
            })
            .detach();

            // Hot-reload settings.toml / preset / keymap.toml / themes / extensions every 500 ms.
            cx.spawn(async move |this, cx| {
                let mut tick_count: u64 = 0;
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    tick_count += 1;
                    let Ok(()) = this.update(cx, |workspace, cx| {
                        let changed = workspace.check_hot_reload(cx);
                        if tick_count.is_multiple_of(4) && workspace.save_session_enabled {
                            let session = workspace.state.to_session(1280.0, 800.0);
                            let _ = session.save_if_changed(
                                &workspace.state.dirs.state,
                                &mut workspace.state.last_saved_session_json,
                            );
                        }
                        if changed {
                            cx.notify();
                        }
                    }) else {
                        break;
                    };
                }
            })
            .detach();
        }

        Self {
            state,
            engine,
            palette,
            extensions,
            gecko,
            favicons,
            brand_image: crate::assets::load_brand_icon_image(),
            native_webviews: HashMap::new(),
            native_events_tx,
            native_events_rx,
            ipc_tx,
            ipc_rx,
            shared_blocker,
            enable_native_webview,
            focus_handle,
            last_overlay: initial_overlay,
            settings_tab: initial_settings_tab,
            keymaps_page: 0,
            capturing_shortcut_for: None,
            copied_feedback_until: None,
            caret_visible: true,
            last_caret_activity: now,
            vpn_interfaces: detect_active_vpn_interfaces(),
            page_frames: HashMap::new(),
            pane_bounds: HashMap::new(),
            pending_drop_images: Vec::new(),
            config_stamp,
            compact_hovered_tab: None,
            incoming_requests,
            save_session_enabled,
        }
    }

    fn uses_native_webview(&self) -> bool {
        self.enable_native_webview && self.state.config.engine.backend == EngineBackendKind::System
    }

    /// Drains pending native WebView and Servo events and updates cached textures.
    pub fn drain_engine_events(&mut self) -> bool {
        let mut events = self.engine.drain_events();
        while let Ok(ev) = self.native_events_rx.try_recv() {
            events.push(ev);
        }
        if events.is_empty() {
            return false;
        }
        let mut changed = false;
        for event in events {
            let new_favicon = if let RendererEvent::UrlChanged { ref url, .. } = event {
                crate::state::default_favicon_for_url(url)
            } else {
                None
            };
            if self.state.apply_renderer_event(event, self.engine.as_mut()) {
                changed = true;
                if let Some(icon_url) = new_favicon {
                    self.favicons.request(&icon_url);
                }
            }
        }

        if !self.uses_native_webview() {
            for pane in &self.state.panes {
                if let Some(tab) = pane.active()
                    && !tab.is_internal()
                    && tab.frame_seq > 0
                    && tab.frame_width > 0
                    && tab.frame_height > 0
                {
                    let needs_upload = self
                        .page_frames
                        .get(&tab.page_id)
                        .map(|cached| cached.seq != tab.frame_seq)
                        .unwrap_or(true);
                    if needs_upload
                        && let Some(bgra) =
                            self.engine
                                .read_frame(tab.page_id, tab.frame_width, tab.frame_height)
                        && let Some(buffer) = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(
                            bgra.width,
                            bgra.height,
                            bgra.bytes,
                        )
                    {
                        let render_image = Arc::new(RenderImage::new(vec![Frame::new(buffer)]));
                        if let Some(previous) = self.page_frames.insert(
                            tab.page_id,
                            CachedPageFrame {
                                seq: tab.frame_seq,
                                image: render_image,
                            },
                        ) {
                            self.pending_drop_images.push(previous.image);
                        }
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Processes hover, favicon, and shortcut action messages posted from WebView JS.
    fn drain_webview_ipc(&mut self, cx: &mut Context<Self>) -> bool {
        let mut events = Vec::new();
        while let Ok(ev) = self.ipc_rx.try_recv() {
            events.push(ev);
        }
        if events.is_empty() {
            return false;
        }

        let mut changed = false;
        for ev in events {
            match ev {
                WebViewIpcEvent::Hover { page_id, href } => {
                    let text = if href.is_empty() { None } else { Some(href) };
                    changed |= self.state.apply_renderer_event(
                        RendererEvent::StatusTextChanged { page_id, text },
                        self.engine.as_mut(),
                    );
                }
                WebViewIpcEvent::Favicon { page_id, url } => {
                    self.favicons.request(&url);
                    changed |= self.state.set_tab_favicon(page_id, url);
                }
                WebViewIpcEvent::Action { action_id } => {
                    self.run_command(&action_id, cx);
                    changed = true;
                }
                WebViewIpcEvent::Navigate { url } => {
                    self.navigate_active_tab(&url, cx);
                    changed = true;
                }
                WebViewIpcEvent::OpenTab { url } => {
                    let target = crate::bangs::resolve_input(&url, &self.state.config.search);
                    let hooked_url = self.extensions.rewrite_navigation_url(target.url());
                    let dest_url = sanitize_navigation_url(&hooked_url, &self.state.config.opsec);
                    if dest_url == "fjor://settings" {
                        self.state.open_overlay(OverlayMode::Settings);
                    } else {
                        self.state.new_tab(Some(&dest_url), self.engine.as_mut());
                        if let Some(icon) = self
                            .state
                            .active_tab()
                            .and_then(|t| t.favicon_url.as_deref())
                        {
                            self.favicons.request(icon);
                        }
                        if self.state.config.engine.backend == EngineBackendKind::Gecko
                            && let Some(tab) = self.state.active_tab()
                            && !tab.is_internal()
                        {
                            let gecko_target = tab.url.clone();
                            self.launch_in_gecko(&gecko_target);
                        }
                    }
                    changed = true;
                }
                WebViewIpcEvent::ExtensionStorageSave { id, json } => {
                    let ext_dir = self.state.dirs.config.join("extensions");
                    match crate::extensions::write_extension_storage(&ext_dir, &id, &json) {
                        Ok(_) => {
                            // Refresh in-memory extension HTML/commands for future new tabs without
                            // tearing down the currently open Bonjourr drawer WebView.
                            let ctx = self.extension_runtime_context();
                            let reg = ExtensionRegistry::load(
                                &ext_dir,
                                &self.state.config.extensions.disabled,
                                &ctx,
                            );
                            self.state.extra_commands = reg.commands.clone();
                            self.extensions = reg;
                        }
                        Err(err) => {
                            self.state.set_error(err);
                            changed = true;
                        }
                    }
                }
            }
        }
        changed
    }

    fn drain_incoming_requests(&mut self) -> bool {
        let Some(rx) = &self.incoming_requests else {
            return false;
        };
        let mut urls_to_open = Vec::new();
        while let Ok(request) = rx.try_recv() {
            urls_to_open.extend(request.urls);
        }
        if urls_to_open.is_empty() {
            return false;
        }
        for url in urls_to_open {
            self.state.new_tab(Some(&url), self.engine.as_mut());
            if let Some(icon) = self
                .state
                .active_tab()
                .and_then(|t| t.favicon_url.as_deref())
            {
                self.favicons.request(icon);
            }
            if self.state.config.engine.backend == EngineBackendKind::Gecko
                && let Some(tab) = self.state.active_tab()
                && !tab.is_internal()
            {
                let target = tab.url.clone();
                self.launch_in_gecko(&target);
            }
        }
        true
    }

    fn sync_shared_blocker(&self) {
        if let Ok(mut guard) = self.shared_blocker.lock() {
            *guard = self.state.blocker.clone();
        }
    }

    /// Pushes the updated JS shortcut bindings table into every live native WebView.
    fn push_keymap_to_webviews(&self, cx: &mut Context<Self>) {
        let script = format!(
            "window.__fjorBindings = {};",
            self.state.keymap.to_js_bindings_json()
        );
        for entity in self.native_webviews.values() {
            entity.update(cx, |wv, _| {
                let _ = wv.raw().evaluate_script(&script);
            });
        }
    }

    fn extension_runtime_context(&self) -> ExtensionRuntimeContext {
        ExtensionRuntimeContext {
            theme_name: self.state.config.ui.theme.clone(),
            is_dark: self.palette.is_dark,
            palette: self.palette,
            backdrop_mode: self.state.config.ui.backdrop.as_str().into(),
            backdrop_opacity: self.state.config.effective_opacity(),
            language: self.state.config.ui.language.as_str().into(),
        }
    }

    /// Reloads all Lua extensions in `<config_dir>/extensions` and syncs CSS + palette commands.
    pub fn reload_extensions(&mut self, cx: &mut Context<Self>) {
        let ctx = self.extension_runtime_context();
        let reg = ExtensionRegistry::load(
            &self.state.dirs.config.join("extensions"),
            &self.state.config.extensions.disabled,
            &ctx,
        );
        self.state.extra_commands = reg.commands.clone();
        if let Some(first_err) = reg.load_errors.first() {
            self.state.set_error(first_err.clone());
        }
        self.extensions = reg;
        self.drop_internal_newtab_webviews(cx);
        self.push_styles_to_webviews(cx);
    }

    fn retire_native_webview_entity(&self, entity: Entity<NativeWebView>, cx: &mut Context<Self>) {
        entity.update(cx, |wv, _| {
            wv.hide();
            teardown_linux_webview_gtk(wv.raw());
        });
    }

    fn retire_native_webview_id(&mut self, page_id: PageId, cx: &mut Context<Self>) {
        if let Some(entity) = self.native_webviews.remove(&page_id) {
            self.retire_native_webview_entity(entity, cx);
        }
    }

    fn retire_all_native_webviews(&mut self, cx: &mut Context<Self>) {
        let entities: Vec<_> = self
            .native_webviews
            .drain()
            .map(|(_, entity)| entity)
            .collect();
        for entity in entities {
            self.retire_native_webview_entity(entity, cx);
        }
    }

    fn drop_internal_newtab_webviews(&mut self, cx: &mut Context<Self>) {
        let mut newtab_ids = Vec::new();
        for pane in &self.state.panes {
            for tab in &pane.tabs {
                if tab.url == "fjor://newtab" {
                    newtab_ids.push(tab.page_id);
                }
            }
        }
        for page_id in newtab_ids {
            self.retire_native_webview_id(page_id, cx);
        }
    }

    fn webview_theme_css_for(&self, is_newtab: bool) -> String {
        if !self.state.config.ui.theme_webview {
            return String::new();
        }
        let translucent = self.state.config.ui.backdrop.is_translucent()
            && (is_newtab
                || self
                    .extensions
                    .extensions
                    .iter()
                    .any(|e| e.id == "zen_transparent" && e.enabled));
        build_webview_theme_css(
            &self.palette,
            translucent,
            self.state.config.effective_opacity(),
        )
    }

    /// Pushes updated theme CSS + extension CSS into every open native WebView live.
    fn push_styles_to_webviews(&self, cx: &mut Context<Self>) {
        for pane in &self.state.panes {
            for tab in &pane.tabs {
                if tab.url == "fjor://newtab" {
                    continue;
                }
                if let Some(entity) = self.native_webviews.get(&tab.page_id) {
                    let theme_css = self.webview_theme_css_for(false);
                    let ext_css = self.extensions.css_for_url(&tab.url);
                    let theme_json =
                        serde_json::to_string(&theme_css).unwrap_or_else(|_| "\"\"".into());
                    let ext_json =
                        serde_json::to_string(&ext_css).unwrap_or_else(|_| "\"\"".into());
                    let script = format!(
                        "if (window.__fjorApplyStyles) window.__fjorApplyStyles({theme_json}, {ext_json});"
                    );
                    entity.update(cx, |wv, _| {
                        let _ = wv.raw().evaluate_script(&script);
                    });
                }
            }
        }
    }

    /// Creates the native `gpui-webview::WebView` entity for `tab` if not yet created.
    fn ensure_native_webview(
        &mut self,
        tab: &TabState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<NativeWebView>> {
        let page_id = tab.page_id;
        if let Some(existing) = self.native_webviews.get(&page_id).cloned() {
            return Some(existing);
        }

        let url = tab.url.clone();
        let newtab_html = if url == "fjor://newtab" {
            self.extensions.newtab_html.clone()
        } else {
            None
        };
        let is_newtab = newtab_html.is_some();

        let tx_title = self.native_events_tx.clone();
        let tx_load = self.native_events_tx.clone();
        let tx_nav = self.native_events_tx.clone();
        let tx_new_win = self.native_events_tx.clone();
        let tx_ipc = self.ipc_tx.clone();
        let blocker = self.shared_blocker.clone();

        let translucent_backdrop = self.state.config.ui.backdrop.is_translucent();
        let ext_css = if is_newtab {
            String::new()
        } else {
            self.extensions.css_for_url(&url)
        };
        let ext_js = if is_newtab {
            String::new()
        } else {
            self.extensions.js_for_url(&url)
        };
        let use_transparent_webview =
            translucent_backdrop && (is_newtab || !ext_css.trim().is_empty());
        let bg_rgba = if use_transparent_webview {
            let (r, g, b, _) = rgb_to_rgba(self.palette.background);
            (r, g, b, 0)
        } else {
            rgb_to_rgba(self.palette.background)
        };

        let theme_css = if is_newtab {
            String::new()
        } else {
            self.webview_theme_css_for(false)
        };
        let opsec = self.state.config.opsec.clone();
        let network = self.state.config.network.clone();
        let opsec_js = build_opsec_init_script(&opsec);
        let init_script = build_webview_init_script(
            &self.state.keymap.to_js_bindings_json(),
            &opsec_js,
            &theme_css,
            &ext_css,
            &ext_js,
        );

        let mut builder = WebViewBuilder::new()
            .with_transparent(use_transparent_webview)
            // Keep the GTK/X11 child window hidden until GPUI's `WebViewElement::prepaint` sets
            // exact pane bounds, eliminating the top-left transparent square artifact on load.
            .with_visible(false)
            .with_background_color(bg_rgba)
            .with_incognito(opsec.incognito)
            .with_autoplay(!opsec.block_autoplay)
            .with_devtools(true)
            .with_initialization_script(&init_script);

        if let Some(html) = newtab_html.as_deref() {
            builder = builder.with_html(html);
        } else {
            builder = builder.with_url(&url);
        }

        if let Some(ua) = opsec.user_agent.resolved_header(&opsec.custom_user_agent) {
            builder = builder.with_user_agent(ua);
        }
        if let Some((is_socks5, host, port)) = network.effective_proxy() {
            let endpoint = ProxyEndpoint {
                host,
                port: port.to_string(),
            };
            let proxy_cfg = if is_socks5 {
                ProxyConfig::Socks5(endpoint)
            } else {
                ProxyConfig::Http(endpoint)
            };
            builder = builder.with_proxy_config(proxy_cfg);
        }

        let builder = builder
            .with_document_title_changed_handler(move |title| {
                let _ = tx_title.send(RendererEvent::TitleChanged {
                    page_id,
                    title: Some(title),
                });
            })
            .with_on_page_load_handler(move |event, loaded_url| {
                if is_newtab && loaded_url.starts_with("data:") {
                    return;
                }
                let phase = match event {
                    PageLoadEvent::Started => LoadPhase::Started,
                    PageLoadEvent::Finished => LoadPhase::Complete,
                };
                let _ = tx_load.send(RendererEvent::LoadChanged { page_id, phase });
                if !is_newtab {
                    let _ = tx_load.send(RendererEvent::UrlChanged {
                        page_id,
                        url: loaded_url,
                    });
                }
            })
            .with_navigation_handler(move |nav_url| {
                let blocked = blocker
                    .lock()
                    .map(|guard| guard.should_block(&nav_url, None))
                    .unwrap_or(false);
                if blocked {
                    let _ = tx_nav.send(RendererEvent::ResourceBlocked {
                        page_id,
                        url: nav_url,
                    });
                    return false;
                }
                true
            })
            .with_new_window_req_handler(move |new_url, _features| {
                let _ = tx_new_win.send(RendererEvent::OpenNewTab {
                    parent_page_id: page_id,
                    url: new_url,
                });
                NewWindowResponse::Deny
            })
            .with_ipc_handler(move |request| {
                let body = request.body();
                if let Some(href) = body.strip_prefix("hover:") {
                    let _ = tx_ipc.send(WebViewIpcEvent::Hover {
                        page_id,
                        href: href.to_string(),
                    });
                } else if let Some(icon_url) = body.strip_prefix("favicon:") {
                    let _ = tx_ipc.send(WebViewIpcEvent::Favicon {
                        page_id,
                        url: icon_url.to_string(),
                    });
                } else if let Some(action_id) = body.strip_prefix("action:") {
                    let _ = tx_ipc.send(WebViewIpcEvent::Action {
                        action_id: action_id.to_string(),
                    });
                } else if is_newtab && let Some(target_url) = body.strip_prefix("navigate:") {
                    let _ = tx_ipc.send(WebViewIpcEvent::Navigate {
                        url: target_url.to_string(),
                    });
                } else if is_newtab && let Some(target_url) = body.strip_prefix("open_tab:") {
                    let _ = tx_ipc.send(WebViewIpcEvent::OpenTab {
                        url: target_url.to_string(),
                    });
                } else if is_newtab
                    && let Some(rest) = body.strip_prefix("ext_storage:")
                    && let Some((id, json)) = rest.split_once(':')
                {
                    let _ = tx_ipc.send(WebViewIpcEvent::ExtensionStorageSave {
                        id: id.to_string(),
                        json: json.to_string(),
                    });
                }
            });

        prepare_linux_gtk();
        match NativeWebView::build(builder, window, cx) {
            Ok(mut webview) => {
                harden_linux_webview_gtk(webview.raw());
                let wry_theme = if self.palette.is_dark {
                    WryTheme::Dark
                } else {
                    WryTheme::Light
                };
                let _ = webview.set_theme(wry_theme);
                let _ = webview.set_zoom(f64::from(self.state.config.page_zoom_factor()));
                if self.is_modal_overlay_open() {
                    webview.hide();
                }
                let entity = cx.new(|_| webview);
                self.native_webviews.insert(page_id, entity.clone());
                Some(entity)
            }
            Err(err) => {
                self.state.set_error(format!(
                    "impossible d'initialiser la WebView système : {err}"
                ));
                None
            }
        }
    }

    fn is_modal_overlay_open(&self) -> bool {
        matches!(
            self.state.overlay,
            OverlayMode::UrlPalette
                | OverlayMode::QuickSwitch
                | OverlayMode::CommandPalette
                | OverlayMode::Settings
        )
    }

    /// Synchronizes native WebView visibility only when visibility actually changes.
    fn sync_native_webviews_visibility(&mut self, cx: &mut Context<Self>) {
        let bonjourr_active = self.extensions.newtab_html.is_some();
        let mut live_ids = HashSet::new();
        let mut visible_ids = HashSet::new();
        for pane in &self.state.panes {
            for (idx, tab) in pane.tabs.iter().enumerate() {
                live_ids.insert(tab.page_id);
                let renders_in_webview =
                    !tab.is_internal() || (tab.url == "fjor://newtab" && bonjourr_active);
                if idx == pane.active_tab && renders_in_webview {
                    visible_ids.insert(tab.page_id);
                }
            }
        }

        let dead_ids: Vec<PageId> = self
            .native_webviews
            .keys()
            .copied()
            .filter(|id| !live_ids.contains(id))
            .collect();
        for id in dead_ids {
            self.retire_native_webview_id(id, cx);
        }

        let native_active = self.uses_native_webview();
        let modal_open = self.is_modal_overlay_open();
        for (&page_id, entity) in &self.native_webviews {
            let should_show = native_active && !modal_open && visible_ids.contains(&page_id);
            entity.update(cx, |wv, _| {
                if wv.visible() != should_show {
                    if should_show {
                        wv.show();
                    } else {
                        wv.hide();
                    }
                }
            });
        }
    }

    fn launch_in_gecko(&mut self, url: &str) {
        if self.state.blocker.should_block(url, None) {
            self.state
                .set_status(format!("Bloqué par le bouclier : {url}"));
            return;
        }
        match self.gecko.open_url(
            url,
            self.palette.is_dark,
            &self.state.config.opsec,
            &self.state.config.network,
        ) {
            Ok(()) => self
                .state
                .set_status(format!("Ouvert dans {} : {url}", self.gecko.label())),
            Err(err) => self.state.set_error(err),
        }
    }

    fn check_hot_reload(&mut self, cx: &mut Context<Self>) -> bool {
        let stamp = compute_config_stamp(&self.state);
        if stamp == self.config_stamp {
            return false;
        }
        self.config_stamp = stamp;

        match load_config(&self.state.dirs, self.state.preset.as_deref()) {
            Ok(new_config) => {
                let (new_palette, warning) =
                    ThemePalette::load(&new_config.ui.theme, &self.state.dirs.config);
                self.palette = new_palette;
                self.state.sidebar_open = matches!(new_config.ui.layout, LayoutMode::Sidebar);
                self.state.blocker = Blocker::load(
                    new_config.adblock.enabled,
                    &new_config.adblock.allowlist,
                    &self.state.dirs.data.join("blocklists"),
                );
                self.sync_shared_blocker();
                self.gecko = GeckoLauncher::discover(
                    &self.state.dirs.data,
                    new_config.engine.gecko_binary.as_deref(),
                );
                self.state.config = new_config;
                self.state.push_adblock_to_engine(self.engine.as_mut());

                self.reload_extensions(cx);

                let dark = self.palette.is_dark;
                let zoom = self.state.config.page_zoom_factor();
                self.apply_theme_and_zoom_to_views(dark, zoom, cx);

                if let Some(warn) = warning {
                    self.state.set_error(warn);
                } else {
                    let lang = self.state.config.ui.language;
                    self.state.set_status(tr(lang, "config_reloaded"));
                }
            }
            Err(err) => {
                self.state.set_error(err);
            }
        }

        match Keymap::load(&self.state.dirs.config) {
            Ok(new_keymap) => {
                self.state.keymap = new_keymap.clone();
                bind_keymap(cx, &new_keymap);
                self.push_keymap_to_webviews(cx);
            }
            Err(err) => self.state.set_error(err),
        }

        true
    }

    fn apply_theme_and_zoom_to_views(&mut self, dark: bool, zoom: f32, cx: &mut Context<Self>) {
        let wry_theme = if dark {
            WryTheme::Dark
        } else {
            WryTheme::Light
        };
        let bg_rgba = rgb_to_rgba(self.palette.background);
        for entity in self.native_webviews.values() {
            entity.update(cx, |wv, _| {
                let _ = wv.set_theme(wry_theme);
                let _ = wv.raw().set_background_color(bg_rgba);
                let _ = wv.set_zoom(f64::from(zoom));
            });
        }
        self.push_styles_to_webviews(cx);
        for pane in &self.state.panes {
            for tab in &pane.tabs {
                if tab.engine_created {
                    self.engine.send(RendererCommand::SetTheme {
                        page_id: tab.page_id,
                        dark_mode: dark,
                    });
                    self.engine.send(RendererCommand::SetZoom {
                        page_id: tab.page_id,
                        zoom,
                    });
                }
            }
        }
    }

    fn navigate_active_tab(&mut self, raw_input: &str, cx: &mut Context<Self>) {
        let lang = self.state.config.ui.language;
        if self.uses_native_webview() {
            let target = crate::bangs::resolve_input(raw_input, &self.state.config.search);
            let hooked_url = self.extensions.rewrite_navigation_url(target.url());
            let dest_url = sanitize_navigation_url(&hooked_url, &self.state.config.opsec);
            if dest_url == "fjor://settings" {
                self.state.open_overlay(OverlayMode::Settings);
                return;
            }
            let favicon = crate::state::default_favicon_for_url(&dest_url);
            let mut drop_id = None;
            if let Some(tab) = self.state.active_tab_mut() {
                let page_id = tab.page_id;
                let was_newtab = tab.url == "fjor://newtab";
                tab.url = dest_url.clone();
                tab.favicon_url = favicon.clone();
                tab.crashed_reason = None;
                tab.blocked_count = 0;
                if tab.is_internal() {
                    tab.title = tr(lang, "new_tab_title").into();
                    tab.loading = false;
                    drop_id = Some(page_id);
                } else {
                    tab.loading = true;
                    if was_newtab {
                        drop_id = Some(page_id);
                    } else if let Some(entity) = self.native_webviews.get(&page_id).cloned() {
                        entity.update(cx, |wv, _| wv.load_url(&dest_url));
                    }
                }
            }
            if let Some(id) = drop_id {
                self.retire_native_webview_id(id, cx);
            }
            if let Some(icon) = favicon {
                self.favicons.request(&icon);
            }
            self.state.sync_classic_url_from_active();
        } else if self.state.config.engine.backend == EngineBackendKind::Gecko {
            let target = crate::bangs::resolve_input(raw_input, &self.state.config.search);
            let hooked_url = self.extensions.rewrite_navigation_url(target.url());
            let dest_url = sanitize_navigation_url(&hooked_url, &self.state.config.opsec);
            if dest_url == "fjor://settings" {
                self.state.open_overlay(OverlayMode::Settings);
                return;
            }
            if let Some(tab) = self.state.active_tab_mut() {
                tab.url = dest_url.clone();
                tab.title = dest_url.clone();
                tab.loading = false;
            }
            self.state.sync_classic_url_from_active();
            if !dest_url.starts_with("fjor://") {
                self.state.history.record_visit(&dest_url, &dest_url);
                self.launch_in_gecko(&dest_url);
            }
        } else {
            self.state.navigate_active(raw_input, self.engine.as_mut());
        }
    }

    /// Copies the active tab's URL into the system clipboard with brief visual feedback.
    pub fn copy_active_url(&mut self, cx: &mut Context<Self>) {
        let lang = self.state.config.ui.language;
        if let Some(url) = self
            .state
            .active_tab()
            .filter(|tab| !tab.is_internal())
            .map(|tab| tab.url.clone())
        {
            cx.write_to_clipboard(ClipboardItem::new_string(url));
            self.copied_feedback_until = Some(Instant::now() + Duration::from_millis(1600));
            self.state.set_status(tr(lang, "link_copied"));
            cx.notify();
        }
    }

    fn is_copied_feedback_active(&self) -> bool {
        self.copied_feedback_until
            .map(|until| Instant::now() < until)
            .unwrap_or(false)
    }

    /// Executes a command by its catalog action ID (from GPUI bindings, WebView JS, or palette).
    pub fn run_command(&mut self, action_id: &str, cx: &mut Context<Self>) {
        match action_id {
            "new_tab" => {
                self.state.new_tab(None, self.engine.as_mut());
                let uses_bonjourr =
                    self.uses_native_webview() && self.extensions.newtab_html.is_some();
                if !uses_bonjourr {
                    self.state.open_overlay(OverlayMode::UrlPalette);
                    self.state.overlay_clear_input();
                    self.reset_caret_blink();
                } else {
                    self.state.close_overlay();
                }
            }
            "close_tab" => {
                let pane_idx = self.state.active_pane;
                let tab_idx = self.state.panes[pane_idx].active_tab;
                self.state
                    .close_tab(pane_idx, tab_idx, self.engine.as_mut());
            }
            "reopen_tab" => {
                self.state.reopen_closed_tab(self.engine.as_mut());
            }
            "next_tab" => self.state.cycle_tab(1),
            "prev_tab" => self.state.cycle_tab(-1),
            "open_url" => {
                if self.state.overlay == OverlayMode::UrlPalette {
                    self.state.overlay_select_all_text();
                } else {
                    self.state.open_overlay(OverlayMode::UrlPalette);
                }
                self.reset_caret_blink();
            }
            "copy_url" => self.copy_active_url(cx),
            "quick_switch" => {
                self.state.open_overlay(OverlayMode::QuickSwitch);
                self.reset_caret_blink();
            }
            "command_palette" => {
                self.state.open_overlay(OverlayMode::CommandPalette);
                self.reset_caret_blink();
            }
            "split_right" => {
                self.state
                    .split_pane(SplitAxis::Horizontal, None, self.engine.as_mut());
                self.state.open_overlay(OverlayMode::UrlPalette);
                self.state.overlay_clear_input();
            }
            "split_down" => {
                self.state
                    .split_pane(SplitAxis::Vertical, None, self.engine.as_mut());
                self.state.open_overlay(OverlayMode::UrlPalette);
                self.state.overlay_clear_input();
            }
            "tab_1" => self.state.focus_tab_number(1),
            "tab_2" => self.state.focus_tab_number(2),
            "tab_3" => self.state.focus_tab_number(3),
            "tab_4" => self.state.focus_tab_number(4),
            "tab_5" => self.state.focus_tab_number(5),
            "tab_6" => self.state.focus_tab_number(6),
            "tab_7" => self.state.focus_tab_number(7),
            "tab_8" => self.state.focus_tab_number(8),
            "tab_last" => self.state.focus_tab_number(9),
            "go_back" => {
                if self.uses_native_webview() {
                    if let Some(tab) = self.state.active_tab()
                        && let Some(entity) = self.native_webviews.get(&tab.page_id).cloned()
                    {
                        entity.update(cx, |wv, _| {
                            let _ = wv.back();
                        });
                    }
                } else {
                    self.state.go_back(self.engine.as_mut());
                }
            }
            "go_forward" => {
                if self.uses_native_webview() {
                    if let Some(tab) = self.state.active_tab()
                        && let Some(entity) = self.native_webviews.get(&tab.page_id).cloned()
                    {
                        entity.update(cx, |wv, _| {
                            let _ = wv.forward();
                        });
                    }
                } else {
                    self.state.go_forward(self.engine.as_mut());
                }
            }
            "reload" => {
                if self.uses_native_webview() {
                    if let Some(tab) = self.state.active_tab()
                        && let Some(entity) = self.native_webviews.get(&tab.page_id).cloned()
                    {
                        entity.update(cx, |wv, _| {
                            let _ = wv.raw().evaluate_script("location.reload();");
                        });
                    }
                } else if self.state.config.engine.backend == EngineBackendKind::Gecko {
                    if let Some(url) = self
                        .state
                        .active_tab()
                        .filter(|t| !t.is_internal())
                        .map(|t| t.url.clone())
                    {
                        self.launch_in_gecko(&url);
                    }
                } else {
                    self.state.reload(self.engine.as_mut());
                }
            }
            "find_in_page" => {
                self.state.open_overlay(OverlayMode::FindInPage);
                self.reset_caret_blink();
            }
            "toggle_bookmark" => self.state.toggle_bookmark(),
            "toggle_sidebar" => {
                self.state.toggle_bar();
            }
            "cycle_layout" => {
                let next = self.state.config.ui.layout.next();
                self.apply_layout_change(next);
            }
            "toggle_zen" => {
                self.state.zen_mode = !self.state.zen_mode;
            }
            "toggle_adblock" => {
                let enabled = !self.state.config.adblock.enabled;
                self.apply_adblock_toggle(enabled);
            }
            "open_settings" => {
                self.capturing_shortcut_for = None;
                if self.state.overlay == OverlayMode::Settings {
                    self.state.close_overlay();
                } else {
                    self.state.open_overlay(OverlayMode::Settings);
                }
            }
            "zoom_in" => self.apply_zoom_change(1, false, cx),
            "zoom_out" => self.apply_zoom_change(-1, false, cx),
            "zoom_reset" => self.apply_zoom_change(0, true, cx),
            "quit" => {
                self.retire_all_native_webviews(cx);
                cx.quit();
            }
            _ => {}
        }
        cx.notify();
    }

    /// Persists an engine backend change (`system`, `gecko`, `servo`) via `toml_edit`.
    pub fn apply_engine_change(&mut self, backend: EngineBackendKind) {
        self.state.config.engine.backend = backend;
        if backend == EngineBackendKind::Servo {
            self.state.bootstrap_engine(self.engine.as_mut());
        } else if backend == EngineBackendKind::Gecko
            && let Some(url) = self
                .state
                .active_tab()
                .filter(|t| !t.is_internal())
                .map(|t| t.url.clone())
        {
            self.launch_in_gecko(&url);
        }

        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) =
            write_setting_value(&file, "engine", "backend", Value::from(backend.as_str()))
        {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    /// Persists a layout change via `toml_edit` and applies it immediately.
    pub fn apply_layout_change(&mut self, layout: LayoutMode) {
        self.state.set_layout(layout);
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) = write_setting_value(&file, "ui", "layout", Value::from(layout.as_str())) {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn apply_address_bar_change(&mut self, mode: AddressBarMode) {
        self.state.config.ui.address_bar = mode;
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) =
            write_setting_value(&file, "ui", "address_bar", Value::from(mode.as_str()))
        {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn apply_sidebar_side_change(&mut self, side: SidebarSide) {
        self.state.config.ui.sidebar_side = side;
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) =
            write_setting_value(&file, "ui", "sidebar_side", Value::from(side.as_str()))
        {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn apply_tab_mode_change(&mut self, mode: TabMode) {
        self.state.set_tab_mode(mode);
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) = write_setting_value(&file, "tabs", "mode", Value::from(mode.as_str())) {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn apply_theme_change(&mut self, theme_name: &str, cx: &mut Context<Self>) {
        self.state.config.ui.theme = theme_name.to_string();
        let (palette, warning) = ThemePalette::load(theme_name, &self.state.dirs.config);
        self.palette = palette;
        self.reload_extensions(cx);
        self.apply_theme_and_zoom_to_views(
            palette.is_dark,
            self.state.config.page_zoom_factor(),
            cx,
        );
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) = write_setting_value(&file, "ui", "theme", Value::from(theme_name)) {
            self.state.set_error(err);
        } else if let Some(warn) = warning {
            self.state.set_error(warn);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn apply_adblock_toggle(&mut self, enabled: bool) {
        self.state.config.adblock.enabled = enabled;
        self.state.blocker.enabled = enabled;
        self.sync_shared_blocker();
        self.state.push_adblock_to_engine(self.engine.as_mut());
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) = write_setting_value(&file, "adblock", "enabled", Value::from(enabled)) {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn apply_zoom_change(&mut self, delta: i32, reset: bool, cx: &mut Context<Self>) {
        self.state.adjust_zoom(delta, reset, self.engine.as_mut());
        let zoom = self.state.config.page_zoom_factor();
        for entity in self.native_webviews.values() {
            entity.update(cx, |wv, _| {
                let _ = wv.set_zoom(f64::from(zoom));
            });
        }
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) = write_setting_value(
            &file,
            "ui",
            "zoom",
            Value::from(i64::from(self.state.config.ui.zoom)),
        ) {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn apply_shortcut_rebind(
        &mut self,
        action_id: &str,
        new_shortcut: String,
        cx: &mut Context<Self>,
    ) {
        self.state
            .keymap
            .set_shortcut(action_id, new_shortcut.clone());
        if let Err(err) = Keymap::save_binding(&self.state.dirs.config, action_id, &new_shortcut) {
            self.state.set_error(err);
        } else {
            let km = self.state.keymap.clone();
            bind_keymap(cx, &km);
            self.push_keymap_to_webviews(cx);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    fn persist_setting(&mut self, section: &str, key: &str, value: Value) {
        let file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());
        if let Err(err) = write_setting_value(&file, section, key, value) {
            self.state.set_error(err);
        }
        self.config_stamp = compute_config_stamp(&self.state);
    }

    pub fn apply_language_change(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.state.config.ui.language = lang;
        self.persist_setting("ui", "language", Value::from(lang.as_str()));
        self.reload_extensions(cx);
    }

    pub fn apply_backdrop_change(
        &mut self,
        backdrop: WindowBackdrop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.state.config.ui.backdrop = backdrop;
        window.set_background_appearance(backdrop.to_gpui_appearance());
        self.persist_setting("ui", "backdrop", Value::from(backdrop.as_str()));
        self.reload_extensions(cx);
        self.retire_all_native_webviews(cx);
    }

    fn apply_backdrop_opacity_delta(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.state.config.ui.backdrop_opacity + delta).clamp(0.35, 1.0);
        let rounded = (next * 20.0).round() / 20.0;
        self.state.config.ui.backdrop_opacity = rounded;
        self.persist_setting("ui", "backdrop_opacity", Value::from(f64::from(rounded)));
        self.reload_extensions(cx);
    }

    fn apply_theme_webview_toggle(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.state.config.ui.theme_webview = enabled;
        self.persist_setting("ui", "theme_webview", Value::from(enabled));
        self.push_styles_to_webviews(cx);
    }

    fn apply_cursor_blink_toggle(&mut self, enabled: bool) {
        self.state.config.ui.cursor_blink = enabled;
        self.caret_visible = true;
        self.last_caret_activity = Instant::now();
        self.persist_setting("ui", "cursor_blink", Value::from(enabled));
    }

    pub fn toggle_extension_enabled(&mut self, ext_id: &str, cx: &mut Context<Self>) {
        if let Some(pos) = self
            .state
            .config
            .extensions
            .disabled
            .iter()
            .position(|id| id.eq_ignore_ascii_case(ext_id))
        {
            self.state.config.extensions.disabled.remove(pos);
        } else {
            self.state
                .config
                .extensions
                .disabled
                .push(ext_id.to_string());
        }
        let mut arr = toml_edit::Array::new();
        for id in &self.state.config.extensions.disabled {
            arr.push(id.as_str());
        }
        self.persist_setting("extensions", "disabled", Value::Array(arr));
        self.reload_extensions(cx);
        self.retire_all_native_webviews(cx);
    }

    fn reset_caret_blink(&mut self) {
        self.caret_visible = true;
        self.last_caret_activity = Instant::now();
    }

    fn apply_system_titlebar_change(&mut self, enabled: bool) {
        self.state.config.ui.system_titlebar = enabled;
        self.persist_setting("ui", "system_titlebar", Value::from(enabled));
        let lang = self.state.config.ui.language;
        self.state.set_status(tr(lang, "restart_for_window_bar"));
    }

    fn apply_window_controls_change(&mut self, enabled: bool) {
        self.state.config.ui.window_controls = enabled;
        self.persist_setting("ui", "window_controls", Value::from(enabled));
    }

    pub fn apply_search_engine_change(&mut self, template: &str) {
        self.state.config.search.default = template.to_string();
        self.persist_setting("search", "default", Value::from(template));
    }

    fn apply_opsec_flag(&mut self, key: &str, enabled: bool) {
        match key {
            "incognito" => self.state.config.opsec.incognito = enabled,
            "https_only" => self.state.config.opsec.https_only = enabled,
            "strip_tracking_params" => self.state.config.opsec.strip_tracking_params = enabled,
            "block_webrtc" => self.state.config.opsec.block_webrtc = enabled,
            "fingerprint_hardening" => self.state.config.opsec.fingerprint_hardening = enabled,
            "block_autoplay" => self.state.config.opsec.block_autoplay = enabled,
            _ => return,
        }
        self.persist_setting("opsec", key, Value::from(enabled));
        let lang = self.state.config.ui.language;
        self.state.set_status(tr(lang, "webview_reapplied"));
    }

    fn apply_user_agent_change(&mut self, profile: UserAgentProfile) {
        self.state.config.opsec.user_agent = profile;
        self.persist_setting("opsec", "user_agent", Value::from(profile.as_str()));
        let lang = self.state.config.ui.language;
        self.state.set_status(tr(lang, "webview_reapplied"));
    }

    fn apply_proxy_mode_change(&mut self, mode: ProxyMode) {
        self.state.config.network.proxy_mode = mode;
        if mode == ProxyMode::Tor && self.state.config.network.proxy_port == 0 {
            self.state.config.network.proxy_port = 9050;
        }
        self.persist_setting("network", "proxy_mode", Value::from(mode.as_str()));
        let lang = self.state.config.ui.language;
        self.state.set_status(tr(lang, "webview_reapplied"));
    }

    fn apply_proxy_endpoint_preset(&mut self, mode: ProxyMode, host: &str, port: u16) {
        self.state.config.network.proxy_mode = mode;
        self.state.config.network.proxy_host = host.to_string();
        self.state.config.network.proxy_port = port;
        self.persist_setting("network", "proxy_mode", Value::from(mode.as_str()));
        self.persist_setting("network", "proxy_host", Value::from(host));
        self.persist_setting("network", "proxy_port", Value::from(i64::from(port)));
        let lang = self.state.config.ui.language;
        self.state.set_status(tr(lang, "webview_reapplied"));
    }

    fn apply_dns_provider_change(&mut self, provider: DnsProvider) {
        self.state.config.network.dns_provider = provider;
        self.persist_setting("network", "dns_provider", Value::from(provider.as_str()));
    }

    fn apply_vpn_guard_change(&mut self, enabled: bool) {
        self.state.config.network.vpn_guard = enabled;
        self.vpn_interfaces = detect_active_vpn_interfaces();
        self.persist_setting("network", "vpn_guard", Value::from(enabled));
    }

    /// Drops cached native WebView instances so active tabs recreate with fresh OpSec/Proxy settings.
    fn rebuild_native_webviews(&mut self, cx: &mut Context<Self>) {
        self.retire_all_native_webviews(cx);
        let lang = self.state.config.ui.language;
        self.state.set_status(tr(lang, "webview_reapplied"));
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        self.reset_caret_blink();

        // Interactive shortcut capture inside Settings (`mod-,`).
        if let Some(action_id) = self.capturing_shortcut_for.clone() {
            if key == "escape" {
                self.capturing_shortcut_for = None;
                cx.notify();
                return;
            }
            if let Some(portable) = keystroke_to_portable_shortcut(
                key,
                mods.control,
                mods.alt,
                mods.shift,
                mods.platform,
            ) {
                self.capturing_shortcut_for = None;
                self.apply_shortcut_rebind(&action_id, portable, cx);
                cx.notify();
            }
            return;
        }

        // Rock-solid fallback for `Ctrl+Shift+P` (Command Palette) & `Ctrl+Shift+C` (Copy URL)
        // on Linux X11 where shifted uppercase keysyms (`P`, `C`) may bypass lowercase keymaps.
        if (mods.control || mods.platform) && mods.shift && !mods.alt {
            if key.eq_ignore_ascii_case("p") {
                self.run_command("command_palette", cx);
                return;
            }
            if key.eq_ignore_ascii_case("c") && self.state.overlay == OverlayMode::None {
                self.run_command("copy_url", cx);
                return;
            }
        }

        if self.state.overlay != OverlayMode::None {
            if self.state.overlay != OverlayMode::Settings
                && (mods.control || mods.platform)
                && !mods.alt
                && !mods.shift
            {
                match key {
                    "a" => {
                        self.state.overlay_select_all_text();
                        cx.notify();
                        return;
                    }
                    "c" => {
                        if !self.state.overlay_input.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                self.state.overlay_input.clone(),
                            ));
                        }
                        return;
                    }
                    "x" => {
                        if !self.state.overlay_input.is_empty() {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                self.state.overlay_input.clone(),
                            ));
                            self.state.overlay_clear_input();
                            if self.state.overlay == OverlayMode::FindInPage {
                                self.dispatch_find_in_page(true, cx);
                            }
                            cx.notify();
                        }
                        return;
                    }
                    "v" => {
                        if let Some(text) =
                            cx.read_from_clipboard().and_then(|item| item.text())
                        {
                            self.state.overlay_insert_text(&text);
                            if self.state.overlay == OverlayMode::FindInPage {
                                self.dispatch_find_in_page(true, cx);
                            }
                            cx.notify();
                        }
                        return;
                    }
                    "u" => {
                        self.state.overlay_clear_input();
                        if self.state.overlay == OverlayMode::FindInPage {
                            self.dispatch_find_in_page(true, cx);
                        }
                        cx.notify();
                        return;
                    }
                    "backspace" => {
                        self.state.overlay_delete_word_back();
                        if self.state.overlay == OverlayMode::FindInPage {
                            self.dispatch_find_in_page(true, cx);
                        }
                        cx.notify();
                        return;
                    }
                    _ => {}
                }
            }

            match key {
                "escape" => {
                    self.state.close_overlay();
                    cx.notify();
                    return;
                }
                "enter" => {
                    self.confirm_overlay(cx);
                    return;
                }
                "backspace" => {
                    if self.state.overlay != OverlayMode::Settings {
                        self.state.overlay_backspace();
                        if self.state.overlay == OverlayMode::FindInPage {
                            self.dispatch_find_in_page(true, cx);
                        }
                        cx.notify();
                    }
                    return;
                }
                "delete" => {
                    if self.state.overlay != OverlayMode::Settings {
                        self.state.overlay_delete_forward();
                        if self.state.overlay == OverlayMode::FindInPage {
                            self.dispatch_find_in_page(true, cx);
                        }
                        cx.notify();
                    }
                    return;
                }
                "left" => {
                    if self.state.overlay != OverlayMode::Settings {
                        self.state.overlay_move_cursor_left();
                        cx.notify();
                    }
                    return;
                }
                "right" => {
                    if self.state.overlay != OverlayMode::Settings {
                        self.state.overlay_move_cursor_right();
                        cx.notify();
                    }
                    return;
                }
                "home" => {
                    if self.state.overlay != OverlayMode::Settings {
                        self.state.overlay_move_cursor_home();
                        cx.notify();
                    }
                    return;
                }
                "end" => {
                    if self.state.overlay != OverlayMode::Settings {
                        self.state.overlay_move_cursor_end();
                        cx.notify();
                    }
                    return;
                }
                "tab" => {
                    if self.state.overlay != OverlayMode::Settings {
                        let count = self.state.palette_items().len();
                        if count > 0 {
                            self.state.overlay_selected = if mods.shift {
                                (self.state.overlay_selected + count - 1) % count
                            } else {
                                (self.state.overlay_selected + 1) % count
                            };
                        }
                        cx.notify();
                    }
                    return;
                }
                "up" => {
                    self.state.overlay_selected = self.state.overlay_selected.saturating_sub(1);
                    cx.notify();
                    return;
                }
                "down" => {
                    let count = self.state.palette_items().len();
                    if count > 0 {
                        self.state.overlay_selected =
                            (self.state.overlay_selected + 1).min(count - 1);
                    }
                    cx.notify();
                    return;
                }
                _ => {
                    if self.state.overlay != OverlayMode::Settings
                        && !mods.control
                        && !mods.platform
                        && !mods.alt
                    {
                        let inserted = if let Some(ch) = event.keystroke.key_char.as_deref() {
                            Some(ch)
                        } else if key.len() == 1 {
                            Some(key)
                        } else if key == "space" {
                            Some(" ")
                        } else {
                            None
                        };
                        if let Some(text) = inserted {
                            self.state.overlay_insert_text(text);
                            if self.state.overlay == OverlayMode::FindInPage {
                                self.dispatch_find_in_page(true, cx);
                            }
                            cx.notify();
                            return;
                        }
                    }
                }
            }
            return;
        }

        if !self.uses_native_webview()
            && let Some(tab) = self.state.active_tab()
            && tab.engine_created
        {
            self.engine.send(RendererCommand::Key {
                page_id: tab.page_id,
                key: key.to_string(),
                text: event.keystroke.key_char.clone(),
                pressed: true,
                ctrl: mods.control,
                alt: mods.alt,
                shift: mods.shift,
                meta: mods.platform,
            });
        }
    }

    fn handle_key_up(&mut self, event: &KeyUpEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        if self.state.overlay != OverlayMode::None || self.uses_native_webview() {
            return;
        }
        let mods = event.keystroke.modifiers;
        if let Some(tab) = self.state.active_tab()
            && tab.engine_created
        {
            self.engine.send(RendererCommand::Key {
                page_id: tab.page_id,
                key: event.keystroke.key.clone(),
                text: event.keystroke.key_char.clone(),
                pressed: false,
                ctrl: mods.control,
                alt: mods.alt,
                shift: mods.shift,
                meta: mods.platform,
            });
        }
    }

    fn confirm_overlay(&mut self, cx: &mut Context<Self>) {
        match self.state.overlay {
            OverlayMode::FindInPage => {
                self.dispatch_find_in_page(true, cx);
                cx.notify();
            }
            OverlayMode::UrlPalette | OverlayMode::QuickSwitch | OverlayMode::CommandPalette => {
                let items = self.state.palette_items();
                if let Some(item) = items.get(self.state.overlay_selected).cloned() {
                    self.execute_palette_action(item.action, cx);
                } else if self.state.overlay == OverlayMode::UrlPalette
                    && !self.state.overlay_input.trim().is_empty()
                {
                    let query = self.state.overlay_input.clone();
                    self.state.close_overlay();
                    self.navigate_active_tab(&query, cx);
                    cx.notify();
                } else {
                    self.state.close_overlay();
                    cx.notify();
                }
            }
            OverlayMode::Settings | OverlayMode::None => {
                self.state.close_overlay();
                cx.notify();
            }
        }
    }

    fn execute_palette_action(&mut self, action: PaletteAction, cx: &mut Context<Self>) {
        match action {
            PaletteAction::Navigate(raw) => {
                self.state.close_overlay();
                self.navigate_active_tab(&raw, cx);
                cx.notify();
            }
            PaletteAction::FocusTab {
                pane_index,
                tab_index,
            } => {
                self.state.close_overlay();
                self.state.focus_tab(pane_index, tab_index);
                cx.notify();
            }
            PaletteAction::RunCommand(cmd) => {
                self.state.close_overlay();
                self.run_command(&cmd, cx);
            }
            PaletteAction::RunLuaCommand(action_payload) => {
                self.state.close_overlay();
                if let Some(url) = action_payload.strip_prefix("navigate:") {
                    self.navigate_active_tab(url, cx);
                } else if let Some(script) = action_payload.strip_prefix("js:") {
                    if let Some(tab) = self.state.active_tab()
                        && let Some(entity) = self.native_webviews.get(&tab.page_id).cloned()
                    {
                        entity.update(cx, |wv, _| {
                            let _ = wv.raw().evaluate_script(script);
                        });
                    }
                } else {
                    self.run_command(&action_payload, cx);
                }
            }
            PaletteAction::InsertBang(prefix) => {
                self.state.overlay_input = prefix;
                self.state.overlay_cursor = self.state.overlay_char_len();
                self.state.overlay_select_all = false;
                self.state.overlay_selected = 0;
                cx.notify();
            }
        }
    }

    fn dispatch_find_in_page(&mut self, forward: bool, cx: &mut Context<Self>) {
        let query = self.state.overlay_input.clone();
        if query.is_empty() {
            return;
        }
        if self.uses_native_webview() {
            if let Some(tab) = self.state.active_tab()
                && let Some(entity) = self.native_webviews.get(&tab.page_id).cloned()
                && let Ok(encoded) = serde_json::to_string(&query)
            {
                let backwards = if forward { "false" } else { "true" };
                let script = format!("window.find({encoded}, false, {backwards}, true);");
                entity.update(cx, |wv, _| {
                    let _ = wv.raw().evaluate_script(&script);
                });
            }
        } else if let Some(tab) = self.state.active_tab()
            && tab.engine_created
        {
            self.engine.send(RendererCommand::FindInPage {
                page_id: tab.page_id,
                query,
                forward,
            });
        }
    }

    /// Resolves a chrome surface color honoring active window backdrop & opacity.
    fn surface_bg(&self, color: u32, boost: f32) -> gpui_kit::Rgba {
        if !self.state.config.ui.backdrop.is_translucent() {
            return rgb(color);
        }
        let style_factor = match self.state.config.ui.backdrop {
            WindowBackdrop::Opaque => 1.0,
            WindowBackdrop::Transparent => 0.70,
            WindowBackdrop::Acrylic => 0.80,
            WindowBackdrop::Frosted => 0.75,
            WindowBackdrop::Mica => 0.88,
        };
        let alpha =
            (self.state.config.effective_opacity() * style_factor + boost).clamp(0.28, 0.98);
        let a = (alpha * 255.0).round() as u32;
        rgba(((color & 0x00ff_ffff) << 8) | a)
    }

    fn render_caret_bar(&self) -> AnyElement {
        let p = self.palette;
        let visible = !self.state.config.ui.cursor_blink || self.caret_visible;
        div()
            .w(px(1.5))
            .h(px(15.0))
            .flex_shrink_0()
            .rounded(px(1.0))
            .bg(if visible {
                rgb(p.accent)
            } else {
                rgba(0x00000000)
            })
            .into_any_element()
    }

    fn lucide_icon(&self, name: IconName, px_size: f32, color: u32) -> Svg {
        svg()
            .path(name.path())
            .flex_shrink_0()
            .size(px(px_size))
            .text_color(rgb(color))
    }

    fn brand_icon(&self, px_size: f32) -> AnyElement {
        if let Some(icon) = &self.brand_image {
            return img(icon.clone())
                .w(px(px_size))
                .h(px(px_size))
                .rounded(px(4.0))
                .into_any_element();
        }
        self.lucide_icon(IconName::Compass, px_size, self.palette.accent)
            .into_any_element()
    }

    /// Renders a 16×16 web favicon (or crisp monochrome Lucide globe/sparkles fallback).
    fn render_favicon(&self, tab: &TabState) -> AnyElement {
        let p = self.palette;
        if let Some(url) = tab.favicon_url.as_deref()
            && let Some(icon) = self.favicons.get(url)
        {
            return img(icon)
                .w(px(14.0))
                .h(px(14.0))
                .rounded(px(2.0))
                .into_any_element();
        }
        let icon = if tab.is_internal() {
            IconName::Sparkles
        } else {
            IconName::Globe
        };
        let color = if tab.loading {
            p.accent
        } else {
            p.muted_foreground
        };
        div()
            .w(px(14.0))
            .h(px(14.0))
            .flex()
            .items_center()
            .justify_center()
            .child(self.lucide_icon(icon, 13.0, color))
            .into_any_element()
    }

    /// Subtle VSCode/Zed/Feather-style monochrome Lucide icon button.
    fn icon_button(
        &self,
        id: &'static str,
        icon: IconName,
        accent: bool,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = self.palette;
        div()
            .id(id)
            .w(px(24.0))
            .h(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .text_color(rgb(if accent { p.accent } else { p.muted_foreground }))
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(p.muted)).text_color(rgb(p.foreground)))
            .child(self.lucide_icon(
                icon,
                14.0,
                if accent { p.accent } else { p.muted_foreground },
            ))
    }

    /// Feather-suite in-window controls (minimize, zoom, close) operating directly on GPUI window.
    fn render_window_controls(
        &self,
        id_prefix: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        div()
            .flex()
            .items_center()
            .gap(px(2.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "{id_prefix}-win-min"
                    ))))
                    .w(px(24.0))
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(p.muted)))
                    .on_click(cx.listener(|_, _, window, _| {
                        window.minimize_window();
                    }))
                    .child(self.lucide_icon(IconName::Minus, 13.0, p.muted_foreground)),
            )
            .child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "{id_prefix}-win-max"
                    ))))
                    .w(px(24.0))
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(p.muted)))
                    .on_click(cx.listener(|_, _, window, _| {
                        window.zoom_window();
                    }))
                    .child(self.lucide_icon(IconName::Square, 12.0, p.muted_foreground)),
            )
            .child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "{id_prefix}-win-close"
                    ))))
                    .w(px(24.0))
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(p.danger)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.retire_all_native_webviews(cx);
                        window.remove_window();
                    }))
                    .child(self.lucide_icon(IconName::X, 13.0, p.muted_foreground)),
            )
            .into_any_element()
    }

    /// Slim Feather-style drag strip shown only when sidebar & top bar are hidden in borderless mode.
    fn render_slim_window_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        div()
            .h(px(28.0))
            .w_full()
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .bg(self.surface_bg(p.tab_bar, 0.05))
            .border_b_1()
            .border_color(rgb(p.border))
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        self.icon_button("slim-sidebar-btn", IconName::PanelLeft, false)
                            .on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.run_command("toggle_sidebar", cx)
                                }),
                            ),
                    )
                    .child(
                        self.icon_button("slim-settings-btn", IconName::Settings, false)
                            .on_click(
                                cx.listener(|this, _, _, cx| this.run_command("open_settings", cx)),
                            ),
                    ),
            )
            .child(self.render_window_controls("slim", cx))
            .into_any_element()
    }

    /// VSCode/Zed-inspired top bar (used only in `feather` and `classic` layouts; Zen uses sidebar only).
    fn render_top_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let tab_mode = self.state.config.tabs.mode;
        let active_pane = self.state.active_pane;

        let mut bar = div()
            .h(px(34.0))
            .w_full()
            .min_w_0()
            .px(px(8.0))
            .gap(px(4.0))
            .flex()
            .items_center()
            .bg(self.surface_bg(p.tab_bar, 0.05))
            .border_b_1()
            .border_color(rgb(p.border))
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                window.start_window_move();
            });

        if tab_mode != TabMode::Collapsed {
            let mut strip = div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(3.0))
                .overflow_hidden();

            if let Some(pane) = self.state.panes.get(active_pane) {
                for (tab_idx, tab) in pane.tabs.iter().enumerate() {
                    let is_active = tab_idx == pane.active_tab;
                    let is_compact_inactive = tab_mode == TabMode::Compact && !is_active;
                    let is_hovered = self.compact_hovered_tab == Some((active_pane, tab_idx));

                    let tab_bg = if is_active { p.tab_active } else { p.tab_bar };
                    let tab_fg = if is_active {
                        p.foreground
                    } else {
                        p.muted_foreground
                    };

                    let mut pill = div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "top-tab-{active_pane}-{tab_idx}"
                        ))))
                        .h(px(26.0))
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .rounded(px(5.0))
                        .bg(rgb(tab_bg))
                        .text_color(rgb(tab_fg))
                        .text_xs()
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgb(p.muted)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.state.focus_tab(active_pane, tab_idx);
                            cx.notify();
                        }));

                    if is_compact_inactive && !is_hovered {
                        pill = pill.w(px(10.0)).px(px(0.0)).bg(rgb(p.muted));
                    } else {
                        pill = pill
                            .px(px(8.0))
                            .max_w(px(200.0))
                            .child(self.render_favicon(tab))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .child(truncate_label(&tab.title, 22)),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(SharedString::from(format!(
                                        "top-tab-close-{active_pane}-{tab_idx}"
                                    ))))
                                    .px(px(2.0))
                                    .text_color(rgb(p.muted_foreground))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.state.close_tab(
                                            active_pane,
                                            tab_idx,
                                            this.engine.as_mut(),
                                        );
                                        cx.notify();
                                    }))
                                    .child(self.lucide_icon(IconName::X, 12.0, p.muted_foreground)),
                            );
                    }

                    strip = strip.child(pill);
                }
            }

            strip = strip.child(
                self.icon_button("top-new-tab-btn", IconName::Plus, false)
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("new_tab", cx))),
            );
            bar = bar.child(strip);
        } else {
            let active_title = self
                .state
                .active_tab()
                .map(|tab| tab.title.clone())
                .unwrap_or_else(|| "Fjor".into());
            bar = bar.child(
                div()
                    .id("top-url-trigger")
                    .flex_1()
                    .min_w_0()
                    .px(px(8.0))
                    .text_xs()
                    .text_color(rgb(p.muted_foreground))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("open_url", cx)))
                    .child(active_title),
            );
        }

        // Right-aligned minimal VSCode/Zed/Feather icon-only controls + optional window buttons.
        let mut right_controls = div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                self.icon_button("top-split-btn", IconName::Columns2, false)
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("split_right", cx))),
            )
            .child(
                self.icon_button("top-settings-btn", IconName::Settings, false)
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("open_settings", cx))),
            );
        if self.state.config.ui.window_controls {
            right_controls = right_controls.child(self.render_window_controls("top", cx));
        }
        bar = bar.child(right_controls);

        bar.into_any_element()
    }

    fn render_address_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let active = self.state.active_tab();
        let has_web_url = active.map(|tab| !tab.is_internal()).unwrap_or(false);
        let url_display = active
            .filter(|tab| !tab.is_internal())
            .map(|tab| tab.url.clone())
            .unwrap_or_else(|| tr(lang, "address_placeholder").into());
        let is_bookmarked = active
            .map(|tab| self.state.bookmarks.contains(&tab.url))
            .unwrap_or(false);
        let blocked = active.map(|tab| tab.blocked_count).unwrap_or(0);
        let copied = self.is_copied_feedback_active();

        let mut url_pill = div()
            .flex_1()
            .min_w_0()
            .h(px(26.0))
            .pr(px(4.0))
            .gap(px(6.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(5.0))
            .bg(self.surface_bg(p.muted, 0.04))
            .border_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .id("classic-address-field")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(10.0))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_xs()
                    .text_color(rgb(if has_web_url {
                        p.foreground
                    } else {
                        p.muted_foreground
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("open_url", cx)))
                    .child(truncate_label(&url_display, 84)),
            );

        if has_web_url {
            url_pill = url_pill.child(
                div()
                    .id("classic-copy-url-btn")
                    .w(px(20.0))
                    .h(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(p.tab_active)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.run_command("copy_url", cx);
                    }))
                    .child(self.lucide_icon(
                        if copied {
                            IconName::Check
                        } else {
                            IconName::Copy
                        },
                        12.0,
                        if copied { p.accent } else { p.muted_foreground },
                    )),
            );
        }

        div()
            .h(px(34.0))
            .w_full()
            .min_w_0()
            .px(px(8.0))
            .gap(px(4.0))
            .flex()
            .items_center()
            .bg(self.surface_bg(p.background, 0.02))
            .border_b_1()
            .border_color(rgb(p.border))
            .child(
                self.icon_button("nav-back", IconName::ArrowLeft, false)
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("go_back", cx))),
            )
            .child(
                self.icon_button("nav-forward", IconName::ArrowRight, false)
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("go_forward", cx))),
            )
            .child(
                self.icon_button("nav-reload", IconName::RotateCw, false)
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("reload", cx))),
            )
            .child(url_pill)
            .child(
                self.icon_button(
                    "nav-adblock-shield",
                    IconName::Shield,
                    self.state.config.adblock.enabled && blocked > 0,
                )
                .on_click(cx.listener(|this, _, _, cx| this.run_command("toggle_adblock", cx))),
            )
            .child(
                self.icon_button("nav-bookmark", IconName::Star, is_bookmarked)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.run_command("toggle_bookmark", cx)),
                    ),
            )
            .into_any_element()
    }

    /// Zen Browser-inspired vertical sidebar with Feather/VSCode/Zed styling (`Ctrl+B` toggles it).
    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let width = self.state.config.ui.sidebar_width.clamp(170.0, 320.0);
        let active = self.state.active_tab();
        let has_web_url = active.map(|tab| !tab.is_internal()).unwrap_or(false);
        let url_label = active
            .filter(|tab| !tab.is_internal())
            .map(|tab| short_domain(&tab.url))
            .unwrap_or_else(|| tr(lang, "search_short").into());
        let is_bookmarked = active
            .map(|tab| self.state.bookmarks.contains(&tab.url))
            .unwrap_or(false);
        let sidebar_right = self.state.config.ui.sidebar_side == SidebarSide::Right;
        let copied = self.is_copied_feedback_active();

        let mut rail = div()
            .w(px(width))
            .h_full()
            .p(px(8.0))
            .gap(px(8.0))
            .flex()
            .flex_col()
            .bg(self.surface_bg(p.tab_bar, 0.06))
            .border_color(rgb(p.border));
        rail = if sidebar_right {
            rail.border_l_1()
        } else {
            rail.border_r_1()
        };

        // Feather-suite in-window drag handle + brand emblem + window controls at top of sidebar.
        if self.state.config.ui.window_controls {
            rail = rail.child(
                div()
                    .w_full()
                    .h(px(24.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .on_mouse_down(MouseButton::Left, |_, window, _| {
                        window.start_window_move();
                    })
                    .child(
                        div()
                            .px(px(4.0))
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(self.brand_icon(15.0))
                            .child("Fjor"),
                    )
                    .child(self.render_window_controls("side", cx)),
            );
        }

        // Top nav icon row (Zen Browser style: back/forward/reload on left, bookmark/split on right).
        rail = rail.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            self.icon_button("side-back", IconName::ArrowLeft, false)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.run_command("go_back", cx)),
                                ),
                        )
                        .child(
                            self.icon_button("side-fwd", IconName::ArrowRight, false)
                                .on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.run_command("go_forward", cx)
                                    }),
                                ),
                        )
                        .child(
                            self.icon_button("side-reload", IconName::RotateCw, false)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.run_command("reload", cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            self.icon_button("side-bookmark", IconName::Star, is_bookmarked)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.run_command("toggle_bookmark", cx)
                                })),
                        )
                        .child(
                            self.icon_button("side-split", IconName::Columns2, false)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.run_command("split_right", cx)
                                })),
                        ),
                ),
        );

        // Compact Zen-style URL bar pill inside the sidebar with embedded Copy Link button.
        let mut url_pill = div()
            .w_full()
            .h(px(28.0))
            .pr(px(4.0))
            .gap(px(4.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(6.0))
            .bg(self.surface_bg(p.muted, 0.04))
            .border_1()
            .border_color(rgb(p.border))
            .child(
                div()
                    .id("sidebar-url-btn")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(9.0))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .text_xs()
                    .text_color(rgb(p.muted_foreground))
                    .cursor_pointer()
                    .hover(move |style| style.text_color(rgb(p.foreground)))
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("open_url", cx)))
                    .child(truncate_label(&url_label, 19)),
            );

        if has_web_url {
            url_pill = url_pill.child(
                div()
                    .id("sidebar-copy-url-btn")
                    .w(px(20.0))
                    .h(px(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(p.tab_active)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.run_command("copy_url", cx);
                    }))
                    .child(self.lucide_icon(
                        if copied {
                            IconName::Check
                        } else {
                            IconName::Copy
                        },
                        12.0,
                        if copied { p.accent } else { p.muted_foreground },
                    )),
            );
        }
        rail = rail.child(url_pill);

        // Vertical tabs with real web favicons.
        let mut tab_list = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .overflow_hidden();
        for (pane_idx, pane) in self.state.panes.iter().enumerate() {
            if self.state.panes.len() > 1 {
                tab_list = tab_list.child(
                    div()
                        .pt(px(4.0))
                        .px(px(4.0))
                        .text_xs()
                        .text_color(rgb(p.muted_foreground))
                        .child(format!("{} {}", tr(lang, "pane_prefix"), pane_idx + 1)),
                );
            }
            for (tab_idx, tab) in pane.tabs.iter().enumerate() {
                let is_active = pane_idx == self.state.active_pane && tab_idx == pane.active_tab;
                tab_list = tab_list.child(
                    div()
                        .id(ElementId::Name(SharedString::from(format!(
                            "side-tab-{pane_idx}-{tab_idx}"
                        ))))
                        .w_full()
                        .h(px(28.0))
                        .px(px(7.0))
                        .gap(px(7.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(px(6.0))
                        .bg(rgb(if is_active { p.tab_active } else { p.tab_bar }))
                        .text_xs()
                        .text_color(rgb(if is_active {
                            p.foreground
                        } else {
                            p.muted_foreground
                        }))
                        .cursor_pointer()
                        .hover(move |style| style.bg(rgb(p.muted)).text_color(rgb(p.foreground)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.state.focus_tab(pane_idx, tab_idx);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(7.0))
                                .overflow_hidden()
                                .child(self.render_favicon(tab))
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .child(truncate_label(&tab.title, 20)),
                                ),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "side-close-{pane_idx}-{tab_idx}"
                                ))))
                                .px(px(3.0))
                                .text_color(rgb(p.muted_foreground))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.state
                                        .close_tab(pane_idx, tab_idx, this.engine.as_mut());
                                    cx.notify();
                                }))
                                .child(self.lucide_icon(IconName::X, 12.0, p.muted_foreground)),
                        ),
                );
            }
        }

        // `+ New tab` directly beneath the tabs (Zen Browser ergonomics).
        tab_list = tab_list.child(
            div()
                .id("sidebar-new-tab")
                .mt(px(4.0))
                .h(px(28.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .rounded(px(6.0))
                .text_xs()
                .text_color(rgb(p.muted_foreground))
                .cursor_pointer()
                .hover(move |style| style.bg(rgb(p.muted)).text_color(rgb(p.foreground)))
                .on_click(cx.listener(|this, _, _, cx| this.run_command("new_tab", cx)))
                .child(self.lucide_icon(IconName::Plus, 13.0, p.muted_foreground))
                .child(tr(lang, "new_tab_title")),
        );

        rail = rail.child(tab_list);

        // Clean icon-only footer (settings gear + optional VPN pill + collapse bar icon) with
        // transient status/hover line housed inside the sidebar so hovers never resize the WebView.
        let transient_status = self
            .state
            .status_message
            .clone()
            .or_else(|| self.state.active_tab().and_then(|t| t.status_text.clone()))
            .or_else(|| {
                self.state
                    .preset
                    .as_deref()
                    .map(|name| format!("preset {name}"))
            });

        let mut footer = div()
            .w_full()
            .pt(px(6.0))
            .border_t_1()
            .border_color(rgb(p.border))
            .flex()
            .flex_col()
            .gap(px(4.0));

        if let Some(text) = transient_status {
            footer = footer.child(
                div()
                    .w_full()
                    .overflow_hidden()
                    .text_xs()
                    .text_color(rgb(if self.state.status_is_error {
                        p.danger
                    } else {
                        p.muted_foreground
                    }))
                    .child(truncate_label(&text, 28)),
            );
        }

        let mut footer_row = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(
                self.icon_button("side-settings-btn", IconName::Settings, false)
                    .on_click(cx.listener(|this, _, _, cx| this.run_command("open_settings", cx))),
            );

        if self.state.config.network.vpn_guard {
            let vpn_up = !self.vpn_interfaces.is_empty();
            let vpn_label = if let Some(first) = self.vpn_interfaces.first() {
                format!("VPN {first}")
            } else {
                "VPN off".into()
            };
            footer_row = footer_row.child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(rgb(p.muted))
                    .text_xs()
                    .text_color(rgb(if vpn_up { p.accent } else { p.danger }))
                    .child(vpn_label),
            );
        }

        footer_row = footer_row.child(
            self.icon_button("side-collapse-btn", IconName::PanelLeft, false)
                .on_click(cx.listener(|this, _, _, cx| this.run_command("toggle_sidebar", cx))),
        );

        footer = footer.child(footer_row);
        rail = rail.child(footer);

        rail.into_any_element()
    }

    fn render_pane_viewport(
        &mut self,
        pane_index: usize,
        tab: &TabState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        let is_active_pane = pane_index == self.state.active_pane;
        let has_splits = self.state.panes.len() > 1;

        let use_bonjourr_webview = tab.url == "fjor://newtab"
            && self.uses_native_webview()
            && self.extensions.newtab_html.is_some();

        if tab.is_internal() && !use_bonjourr_webview {
            return self.render_newtab_page(pane_index, is_active_pane, cx);
        }

        // Backend 1: Native System WebView (`gpui-webview`).
        if self.uses_native_webview() {
            let webview_entity = self.ensure_native_webview(tab, window, cx);
            let mut frame = div()
                .id(ElementId::Name(SharedString::from(format!(
                    "native-viewport-pane-{pane_index}"
                ))))
                .relative()
                .flex_1()
                .min_w_0()
                .size_full()
                .overflow_hidden();

            if has_splits {
                frame = frame
                    .border_1()
                    .border_color(rgb(if is_active_pane { p.accent } else { p.border }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if this.state.active_pane != pane_index {
                                this.state.active_pane = pane_index;
                                this.state.sync_classic_url_from_active();
                                cx.notify();
                            }
                        }),
                    );
            }

            if let Some(entity) = webview_entity {
                frame = frame.child(entity);
            } else {
                let lang = self.state.config.ui.language;
                frame = frame.child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(rgb(p.background))
                        .text_color(rgb(p.danger))
                        .text_sm()
                        .child(tr(lang, "webview_unavailable")),
                );
            }
            return frame.into_any_element();
        }

        // Backend 2: Gecko (Firefox runtime with isolated Fjor profile).
        if self.state.config.engine.backend == EngineBackendKind::Gecko {
            let lang = self.state.config.ui.language;
            let url = tab.url.clone();
            let reopen_url = url.clone();
            return div()
                .id(ElementId::Name(SharedString::from(format!(
                    "gecko-pane-{pane_index}"
                ))))
                .flex_1()
                .min_w_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.0))
                .bg(rgb(p.background))
                .child(
                    div()
                        .text_base()
                        .text_color(rgb(p.accent))
                        .child(self.gecko.label()),
                )
                .child(div().text_sm().text_color(rgb(p.foreground)).child(url))
                .child(
                    div()
                        .max_w(px(480.0))
                        .text_xs()
                        .text_color(rgb(p.muted_foreground))
                        .child(tr(lang, "gecko_note")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "gecko-open-{pane_index}"
                                ))))
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(5.0))
                                .bg(rgb(p.accent))
                                .text_xs()
                                .text_color(rgb(p.accent_foreground))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.launch_in_gecko(&reopen_url);
                                    cx.notify();
                                }))
                                .child(tr(lang, "open_in_gecko")),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "gecko-switch-sys-{pane_index}"
                                ))))
                                .px(px(12.0))
                                .py(px(6.0))
                                .rounded(px(5.0))
                                .bg(rgb(p.muted))
                                .text_xs()
                                .text_color(rgb(p.foreground))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.apply_engine_change(EngineBackendKind::System);
                                    cx.notify();
                                }))
                                .child(tr(lang, "switch_to_system_webview")),
                        ),
                )
                .into_any_element();
        }

        // Backend 3: Optional Servo / FakeEngine offscreen BGRA viewport.
        if let Some(reason) = &tab.crashed_reason {
            let lang = self.state.config.ui.language;
            return div()
                .flex_1()
                .min_w_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.0))
                .bg(rgb(p.background))
                .text_color(rgb(p.danger))
                .child(tr(lang, "servo_crashed"))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(p.muted_foreground))
                        .child(reason.clone()),
                )
                .child(
                    div()
                        .id("crash-reload-btn")
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(4.0))
                        .bg(rgb(p.accent))
                        .text_color(rgb(p.accent_foreground))
                        .text_xs()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.run_command("reload", cx)))
                        .child(tr(lang, "reload_page")),
                )
                .into_any_element();
        }

        let page_id = tab.page_id;
        let cached_image = self.page_frames.get(&page_id).map(|c| c.image.clone());
        let view_entity = cx.entity().clone();

        let resize_tracker = canvas(
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                let width = (f32::from(bounds.size.width) * scale).round().max(1.0) as u32;
                let height = (f32::from(bounds.size.height) * scale).round().max(1.0) as u32;
                view_entity.update(cx, |this, _| {
                    this.pane_bounds.insert(pane_index, bounds);
                    let prev = this.state.viewport_sizes.get(&page_id).copied();
                    if prev != Some((width, height)) {
                        this.state.viewport_sizes.insert(page_id, (width, height));
                        this.engine.send(RendererCommand::Resize {
                            page_id,
                            width,
                            height,
                            scale_factor: scale,
                        });
                    }
                });
            },
            |_, _, _, _| {},
        )
        .size_full()
        .absolute()
        .top_0()
        .left_0();

        let content = if let Some(image) = cached_image {
            img(image).size_full().into_any_element()
        } else {
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .bg(rgb(p.background))
                .text_color(rgb(p.muted_foreground))
                .text_sm()
                .child(format!("Chargement de {}…", tab.url))
                .into_any_element()
        };

        div()
            .id(ElementId::Name(SharedString::from(format!(
                "viewport-pane-{pane_index}"
            ))))
            .relative()
            .flex_1()
            .min_w_0()
            .size_full()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.state.active_pane = pane_index;
                    this.state.sync_classic_url_from_active();
                    if let Some((x, y)) = this.local_device_pos(pane_index, event.position, window)
                    {
                        this.engine.send(RendererCommand::MouseButton {
                            page_id,
                            button: PointerButton::Left,
                            pressed: true,
                            x,
                            y,
                        });
                    }
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseUpEvent, window, _cx| {
                    if let Some((x, y)) = this.local_device_pos(pane_index, event.position, window)
                    {
                        this.engine.send(RendererCommand::MouseButton {
                            page_id,
                            button: PointerButton::Left,
                            pressed: false,
                            x,
                            y,
                        });
                    }
                }),
            )
            .on_mouse_move(
                cx.listener(move |this, event: &MouseMoveEvent, window, _cx| {
                    if let Some((x, y)) = this.local_device_pos(pane_index, event.position, window)
                    {
                        this.engine
                            .send(RendererCommand::MouseMove { page_id, x, y });
                    }
                }),
            )
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, window, _cx| {
                if let Some((x, y)) = this.local_device_pos(pane_index, event.position, window) {
                    let (dx, dy) = match event.delta {
                        ScrollDelta::Pixels(pt) => (f32::from(pt.x) as f64, f32::from(pt.y) as f64),
                        ScrollDelta::Lines(pt) => ((pt.x * 48.0) as f64, (pt.y * 48.0) as f64),
                    };
                    this.engine.send(RendererCommand::Wheel {
                        page_id,
                        dx,
                        dy,
                        x,
                        y,
                    });
                }
            }))
            .child(content)
            .child(resize_tracker)
            .into_any_element()
    }

    fn local_device_pos(
        &self,
        pane_index: usize,
        window_pos: gpui_kit::Point<Pixels>,
        window: &Window,
    ) -> Option<(f32, f32)> {
        let bounds = self.pane_bounds.get(&pane_index)?;
        let scale = window.scale_factor();
        let x = (f32::from(window_pos.x) - f32::from(bounds.origin.x)).max(0.0) * scale;
        let y = (f32::from(window_pos.y) - f32::from(bounds.origin.y)).max(0.0) * scale;
        Some((x, y))
    }

    fn render_newtab_page(
        &self,
        pane_index: usize,
        is_active_pane: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette;
        let bookmarks = self
            .state
            .bookmarks
            .all()
            .iter()
            .take(6)
            .cloned()
            .collect::<Vec<_>>();
        let recent = self.state.history.search("", 6);

        let mut container = div()
            .id(ElementId::Name(SharedString::from(format!(
                "newtab-pane-{pane_index}"
            ))))
            .flex_1()
            .min_w_0()
            .size_full()
            .p(px(24.0))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.0))
            .bg(rgb(p.background))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.state.active_pane != pane_index {
                    this.state.active_pane = pane_index;
                    cx.notify();
                }
            }));

        if is_active_pane && self.state.panes.len() > 1 {
            container = container.border_1().border_color(rgb(p.accent));
        }

        let lang = self.state.config.ui.language;
        container = container
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(self.brand_icon(28.0))
                    .child(div().text_xl().text_color(rgb(p.accent)).child("Fjor")),
            )
            .child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "newtab-search-{pane_index}"
                    ))))
                    .w_full()
                    .max_w(px(460.0))
                    .px(px(14.0))
                    .py(px(10.0))
                    .rounded(px(8.0))
                    .bg(rgb(p.muted))
                    .border_1()
                    .border_color(rgb(p.border))
                    .text_sm()
                    .text_color(rgb(p.muted_foreground))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state.active_pane = pane_index;
                        this.run_command("open_url", cx);
                    }))
                    .child(tr(lang, "newtab_search_placeholder")),
            );

        let mut quick_links: Vec<(String, String)> =
            bookmarks.into_iter().map(|b| (b.title, b.url)).collect();
        if quick_links.is_empty() {
            quick_links = recent.into_iter().map(|h| (h.title, h.url)).collect();
        }
        if quick_links.is_empty() {
            quick_links = vec![
                ("DuckDuckGo".into(), "https://duckduckgo.com".into()),
                ("GitHub".into(), "https://github.com".into()),
                ("Rust Docs".into(), "https://doc.rust-lang.org".into()),
                ("Example".into(), "https://example.com".into()),
            ];
        }

        let mut links_row = div().flex().flex_wrap().justify_center().gap(px(8.0));
        for (idx, (title, url)) in quick_links.into_iter().enumerate() {
            let nav_url = url.clone();
            links_row = links_row.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "newtab-link-{pane_index}-{idx}"
                    ))))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(6.0))
                    .bg(rgb(p.muted))
                    .border_1()
                    .border_color(rgb(p.border))
                    .text_xs()
                    .text_color(rgb(p.foreground))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.state.active_pane = pane_index;
                        this.navigate_active_tab(&nav_url, cx);
                        cx.notify();
                    }))
                    .child(truncate_label(&title, 22)),
            );
        }
        container = container.child(links_row);

        container.into_any_element()
    }

    fn render_overlay(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        match self.state.overlay {
            OverlayMode::None | OverlayMode::FindInPage => None,
            OverlayMode::Settings => Some(self.render_settings_overlay(cx)),
            OverlayMode::UrlPalette | OverlayMode::QuickSwitch | OverlayMode::CommandPalette => {
                Some(self.render_palette_overlay(cx))
            }
        }
    }

    fn render_palette_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let (placeholder, leading_icon) = match self.state.overlay {
            OverlayMode::UrlPalette => (tr(lang, "palette_url_placeholder"), IconName::Search),
            OverlayMode::QuickSwitch => (tr(lang, "palette_quick_placeholder"), IconName::Search),
            OverlayMode::CommandPalette => (tr(lang, "palette_cmd_placeholder"), IconName::Terminal),
            _ => ("", IconName::Search),
        };
        let items = self.state.palette_items();

        let mut modal = div()
            .w_full()
            .max_w(px(560.0))
            .max_h(px(420.0))
            .flex()
            .flex_col()
            .rounded(px(8.0))
            .bg(self.surface_bg(p.background, 0.14))
            .border_1()
            .border_color(rgb(p.accent))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        let mut input_area = div()
            .id("palette-input-area")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .flex()
            .items_center()
            .text_sm()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.state.overlay_move_cursor_end();
                this.reset_caret_blink();
                cx.notify();
            }));

        if self.state.overlay_input.is_empty() {
            input_area = input_area
                .text_color(rgb(p.muted_foreground))
                .child(self.render_caret_bar())
                .child(div().pl(px(2.0)).child(placeholder.to_string()));
        } else if self.state.overlay_select_all {
            input_area = input_area.child(
                div()
                    .px(px(4.0))
                    .py(px(1.0))
                    .rounded(px(3.0))
                    .bg(rgb(p.accent))
                    .text_color(rgb(p.accent_foreground))
                    .child(truncate_label(&self.state.overlay_input, 56)),
            );
        } else {
            let (before, after) = self.state.overlay_split_at_cursor();
            let (vis_before, vis_after) = visible_input_window(before, after, 56);
            input_area = input_area
                .text_color(rgb(p.foreground))
                .child(vis_before)
                .child(self.render_caret_bar())
                .child(vis_after);
        }

        let mut input_row = div()
            .w_full()
            .h(px(44.0))
            .px(px(12.0))
            .gap(px(8.0))
            .border_b_1()
            .border_color(rgb(p.border))
            .flex()
            .items_center()
            .overflow_hidden()
            .child(self.lucide_icon(leading_icon, 15.0, p.accent))
            .child(input_area);

        if !self.state.overlay_input.is_empty() {
            input_row = input_row.child(
                div()
                    .id("palette-clear-btn")
                    .w(px(22.0))
                    .h(px(22.0))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(rgb(p.muted)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.state.overlay_clear_input();
                        this.reset_caret_blink();
                        cx.notify();
                    }))
                    .child(self.lucide_icon(IconName::X, 13.0, p.muted_foreground)),
            );
        }

        modal = modal.child(input_row);

        let start = self.state.overlay_selected.saturating_sub(9);
        let mut list = div().flex_1().flex().flex_col().p(px(6.0)).gap(px(2.0));
        for (idx, item) in items.into_iter().enumerate().skip(start).take(10) {
            let selected = idx == self.state.overlay_selected;
            let action = item.action.clone();
            let mut row = div()
                .id(ElementId::Name(SharedString::from(format!(
                    "palette-item-{idx}"
                ))))
                .w_full()
                .px(px(10.0))
                .py(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(5.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.execute_palette_action(action.clone(), cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .bg(rgb(p.muted))
                                .text_xs()
                                .text_color(rgb(p.accent))
                                .child(item.badge),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(p.foreground))
                                .child(truncate_label(&item.title, 42)),
                        ),
                )
                .child(div().text_xs().text_color(rgb(p.muted_foreground)).child(
                    if !item.shortcut.is_empty() {
                        item.shortcut
                    } else {
                        truncate_label(&item.subtitle, 26)
                    },
                ));

            row = if selected {
                row.bg(rgb(p.tab_active))
            } else {
                row.hover(move |style| style.bg(rgb(p.muted)))
            };
            list = list.child(row);
        }
        modal = modal.child(list);

        div()
            .id("palette-backdrop")
            .absolute()
            .inset_0()
            .pt(px(48.0))
            .px(px(16.0))
            .bg(rgba(0x0d0b1066))
            .flex()
            .items_start()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.state.close_overlay();
                    cx.notify();
                }),
            )
            .child(modal)
            .into_any_element()
    }

    fn render_find_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let query_node = if self.state.overlay_input.is_empty() {
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .text_color(rgb(p.muted_foreground))
                .child(self.render_caret_bar())
                .child(tr(lang, "find_placeholder").to_string())
                .into_any_element()
        } else if self.state.overlay_select_all {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(format!("{}:", tr(lang, "find_prefix")))
                .child(
                    div()
                        .px(px(3.0))
                        .rounded(px(3.0))
                        .bg(rgb(p.accent))
                        .text_color(rgb(p.accent_foreground))
                        .child(truncate_label(&self.state.overlay_input, 50)),
                )
                .into_any_element()
        } else {
            let (before, after) = self.state.overlay_split_at_cursor();
            let (vis_before, vis_after) = visible_input_window(before, after, 50);
            div()
                .flex()
                .items_center()
                .child(format!("{}: ", tr(lang, "find_prefix")))
                .child(vis_before)
                .child(self.render_caret_bar())
                .child(vis_after)
                .into_any_element()
        };

        div()
            .h(px(32.0))
            .w_full()
            .px(px(12.0))
            .gap(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .bg(self.surface_bg(p.muted, 0.06))
            .border_b_1()
            .border_color(rgb(p.accent))
            .text_xs()
            .text_color(rgb(p.foreground))
            .child(query_node)
            .child(
                div()
                    .flex()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("find-next")
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .bg(rgb(p.tab_active))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dispatch_find_in_page(true, cx);
                                cx.notify();
                            }))
                            .child(tr(lang, "find_next")),
                    )
                    .child(
                        div()
                            .id("find-close")
                            .px(px(6.0))
                            .py(px(3.0))
                            .rounded(px(3.0))
                            .bg(rgb(p.tab_active))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.close_overlay();
                                cx.notify();
                            }))
                            .child(self.lucide_icon(IconName::X, 12.0, p.muted_foreground)),
                    ),
            )
            .into_any_element()
    }

    fn render_settings_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let active_tab = self.settings_tab;
        let active_file = self
            .state
            .dirs
            .active_settings_file(self.state.preset.as_deref());

        let tab_btn = |id: &'static str, icon: IconName, label: &'static str, tab: SettingsTab| {
            let selected = active_tab == tab;
            let fg = if selected {
                p.accent_foreground
            } else {
                p.foreground
            };
            div()
                .id(id)
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .bg(rgb(if selected { p.accent } else { p.muted }))
                .text_xs()
                .text_color(rgb(fg))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings_tab = tab;
                    this.capturing_shortcut_for = None;
                    if tab == SettingsTab::Network {
                        this.vpn_interfaces = detect_active_vpn_interfaces();
                    }
                    cx.notify();
                }))
                .child(self.lucide_icon(icon, 13.0, fg))
                .child(label)
        };

        let mut panel = div()
            .w_full()
            .max_w(px(740.0))
            .p(px(18.0))
            .gap(px(12.0))
            .flex()
            .flex_col()
            .rounded(px(8.0))
            .bg(self.surface_bg(p.background, 0.12))
            .border_1()
            .border_color(rgb(p.border))
            .text_color(rgb(p.foreground))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());

        panel = panel
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(self.brand_icon(20.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .text_base()
                                            .text_color(rgb(p.accent))
                                            .child(tr(lang, "settings_title")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgb(p.muted_foreground))
                                            .child(format!("{}", active_file.display())),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("settings-close")
                            .px(px(7.0))
                            .py(px(5.0))
                            .rounded(px(4.0))
                            .bg(rgb(p.muted))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.capturing_shortcut_for = None;
                                this.state.close_overlay();
                                cx.notify();
                            }))
                            .child(self.lucide_icon(IconName::X, 13.0, p.foreground)),
                    ),
            )
            // Settings navigation tabs
            .child(
                div()
                    .w_full()
                    .pb(px(8.0))
                    .border_b_1()
                    .border_color(rgb(p.border))
                    .flex()
                    .flex_wrap()
                    .gap(px(6.0))
                    .child(tab_btn(
                        "settings-tab-general",
                        IconName::SlidersHorizontal,
                        tr(lang, "tab_general"),
                        SettingsTab::General,
                    ))
                    .child(tab_btn(
                        "settings-tab-keymaps",
                        IconName::Keyboard,
                        tr(lang, "tab_keymaps"),
                        SettingsTab::Keymaps,
                    ))
                    .child(tab_btn(
                        "settings-tab-search",
                        IconName::Search,
                        tr(lang, "tab_search"),
                        SettingsTab::Search,
                    ))
                    .child(tab_btn(
                        "settings-tab-opsec",
                        IconName::Shield,
                        tr(lang, "tab_opsec"),
                        SettingsTab::Opsec,
                    ))
                    .child(tab_btn(
                        "settings-tab-network",
                        IconName::Network,
                        tr(lang, "tab_network"),
                        SettingsTab::Network,
                    ))
                    .child(tab_btn(
                        "settings-tab-extensions",
                        IconName::Puzzle,
                        tr(lang, "tab_extensions"),
                        SettingsTab::Extensions,
                    )),
            );

        let body = match active_tab {
            SettingsTab::General => self.render_settings_general_tab(cx),
            SettingsTab::Keymaps => self.render_settings_keymaps_tab(cx),
            SettingsTab::Search => self.render_settings_search_tab(cx),
            SettingsTab::Opsec => self.render_settings_opsec_tab(cx),
            SettingsTab::Network => self.render_settings_network_tab(cx),
            SettingsTab::Extensions => self.render_settings_extensions_tab(cx),
        };
        panel = panel.child(body);

        div()
            .id("settings-backdrop")
            .absolute()
            .inset_0()
            .pt(px(28.0))
            .px(px(16.0))
            .bg(rgba(0x0d0b1099))
            .flex()
            .items_start()
            .justify_center()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.capturing_shortcut_for = None;
                    this.state.close_overlay();
                    cx.notify();
                }),
            )
            .child(panel)
            .into_any_element()
    }

    fn settings_option_pill(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        active: bool,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = self.palette;
        div()
            .id(id)
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(5.0))
            .bg(rgb(if active { p.accent } else { p.muted }))
            .text_xs()
            .text_color(rgb(if active {
                p.accent_foreground
            } else {
                p.foreground
            }))
            .cursor_pointer()
            .child(label.into())
    }

    fn render_settings_general_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let current_engine = self.state.config.engine.backend;
        let current_layout = self.state.config.ui.layout;
        let current_addr = self.state.config.ui.address_bar;
        let current_side = self.state.config.ui.sidebar_side;
        let current_tab_mode = self.state.config.tabs.mode;
        let current_theme = self.state.config.ui.theme.clone();
        let sys_titlebar = self.state.config.ui.system_titlebar;
        let win_controls = self.state.config.ui.window_controls;

        let mut lang_row = div().flex().flex_wrap().gap(px(6.0));
        for candidate in Language::ALL {
            let id = match candidate {
                Language::Fr => "set-lang-fr",
                Language::En => "set-lang-en",
                Language::Es => "set-lang-es",
                Language::De => "set-lang-de",
            };
            lang_row = lang_row.child(
                self.settings_option_pill(id, candidate.label(), lang == candidate)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_language_change(candidate, cx);
                        cx.notify();
                    })),
            );
        }

        let current_backdrop = self.state.config.ui.backdrop;
        let opacity_pct = (self.state.config.ui.backdrop_opacity * 100.0).round() as i32;
        let theme_webview = self.state.config.ui.theme_webview;
        let cursor_blink = self.state.config.ui.cursor_blink;

        let mut backdrop_row = div().flex().flex_wrap().gap(px(6.0));
        for mode in WindowBackdrop::ALL {
            let (id, label_key) = match mode {
                WindowBackdrop::Opaque => ("set-bg-opaque", "backdrop_opaque"),
                WindowBackdrop::Transparent => ("set-bg-transparent", "backdrop_transparent"),
                WindowBackdrop::Acrylic => ("set-bg-acrylic", "backdrop_acrylic"),
                WindowBackdrop::Frosted => ("set-bg-frosted", "backdrop_frosted"),
                WindowBackdrop::Mica => ("set-bg-mica", "backdrop_mica"),
            };
            backdrop_row = backdrop_row.child(
                self.settings_option_pill(id, tr(lang, label_key), current_backdrop == mode)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_backdrop_change(mode, window, cx);
                        cx.notify();
                    })),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            // Language selector (Feather suite multi-language)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "language")),
                    )
                    .child(lang_row),
            )
            // Engine + Layout
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "render_engine")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill(
                                            "set-engine-system",
                                            tr(lang, "engine_system"),
                                            current_engine == EngineBackendKind::System,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_engine_change(EngineBackendKind::System);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-engine-gecko",
                                            "Gecko (Firefox)",
                                            current_engine == EngineBackendKind::Gecko,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_engine_change(EngineBackendKind::Gecko);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-engine-servo",
                                            "Servo",
                                            current_engine == EngineBackendKind::Servo,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_engine_change(EngineBackendKind::Servo);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "layout")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill(
                                            "set-layout-sidebar",
                                            tr(lang, "layout_zen"),
                                            current_layout == LayoutMode::Sidebar,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_layout_change(LayoutMode::Sidebar);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-layout-feather",
                                            "Feather",
                                            current_layout == LayoutMode::Feather,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_layout_change(LayoutMode::Feather);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-layout-classic",
                                            tr(lang, "layout_classic"),
                                            current_layout == LayoutMode::Classic,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_layout_change(LayoutMode::Classic);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    ),
            )
            // Window decorations (hide GNOME bar + in-window controls)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "window_chrome")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(
                                self.settings_option_pill(
                                    "set-titlebar-hidden",
                                    tr(lang, "hide_system_bar"),
                                    !sys_titlebar,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_system_titlebar_change(false);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                self.settings_option_pill(
                                    "set-titlebar-system",
                                    tr(lang, "show_system_bar"),
                                    sys_titlebar,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_system_titlebar_change(true);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                self.settings_option_pill(
                                    "set-win-controls",
                                    format!(
                                        "{}: {}",
                                        tr(lang, "in_window_controls"),
                                        if win_controls {
                                            tr(lang, "enabled")
                                        } else {
                                            tr(lang, "disabled")
                                        }
                                    ),
                                    win_controls,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.apply_window_controls_change(!win_controls);
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            // Address bar, Sidebar side, Tab mode
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "address_bar")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill(
                                            "set-addr-palette",
                                            tr(lang, "addr_palette"),
                                            current_addr == AddressBarMode::Palette,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_address_bar_change(
                                                    AddressBarMode::Palette,
                                                );
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-addr-bar",
                                            tr(lang, "addr_permanent"),
                                            current_addr == AddressBarMode::Bar,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_address_bar_change(AddressBarMode::Bar);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "sidebar_side")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill(
                                            "set-side-left",
                                            tr(lang, "side_left"),
                                            current_side == SidebarSide::Left,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_sidebar_side_change(SidebarSide::Left);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-side-right",
                                            tr(lang, "side_right"),
                                            current_side == SidebarSide::Right,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_sidebar_side_change(SidebarSide::Right);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "tabs_label")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill(
                                            "set-tab-normal",
                                            "Normal",
                                            current_tab_mode == TabMode::Normal,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_tab_mode_change(TabMode::Normal);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-tab-compact",
                                            "Compact",
                                            current_tab_mode == TabMode::Compact,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_tab_mode_change(TabMode::Compact);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-tab-collapsed",
                                            tr(lang, "tab_collapsed"),
                                            current_tab_mode == TabMode::Collapsed,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_tab_mode_change(TabMode::Collapsed);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    ),
            )
            // Backdrop / Transparency + Opacity
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "backdrop_label")),
                            )
                            .child(backdrop_row),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(format!(
                                        "{} ({opacity_pct} %)",
                                        tr(lang, "opacity_label")
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill("set-opacity-down", "−", false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.apply_backdrop_opacity_delta(-0.05, cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        self.settings_option_pill("set-opacity-up", "+", false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.apply_backdrop_opacity_delta(0.05, cx);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    ),
            )
            // Theme, WebView Theme Sync, Cursor Blink, Zoom
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(16.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "theme")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill(
                                            "set-theme-dark",
                                            "Dark",
                                            current_theme.eq_ignore_ascii_case("Dark"),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_theme_change("Dark", cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-theme-light",
                                            "Light",
                                            current_theme.eq_ignore_ascii_case("Light"),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_theme_change("Light", cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "set-theme-verdant",
                                            "Verdant",
                                            current_theme.eq_ignore_ascii_case("Verdant"),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.apply_theme_change("Verdant", cx);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "theme_webview_label")),
                            )
                            .child(
                                self.settings_option_pill(
                                    "set-webview-theme-sync",
                                    if theme_webview {
                                        tr(lang, "enabled")
                                    } else {
                                        tr(lang, "disabled")
                                    },
                                    theme_webview,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.apply_theme_webview_toggle(!theme_webview, cx);
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(p.muted_foreground))
                                    .child(tr(lang, "cursor_blink_label")),
                            )
                            .child(
                                self.settings_option_pill(
                                    "set-cursor-blink",
                                    if cursor_blink {
                                        tr(lang, "enabled")
                                    } else {
                                        tr(lang, "disabled")
                                    },
                                    cursor_blink,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.apply_cursor_blink_toggle(!cursor_blink);
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(div().text_xs().text_color(rgb(p.muted_foreground)).child(
                                format!(
                                    "{} ({} %)",
                                    tr(lang, "zoom"),
                                    (self.state.config.page_zoom_factor() * 100.0).round() as i32
                                ),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill("set-zoom-out", "−", false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.apply_zoom_change(-1, false, cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        self.settings_option_pill("set-zoom-reset", "100 %", false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.apply_zoom_change(0, true, cx);
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        self.settings_option_pill("set-zoom-in", "+", false)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.apply_zoom_change(1, false, cx);
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Dedicated Keymaps tab displaying every catalog shortcut with clean pagination (zero truncation).
    fn render_settings_keymaps_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        const PAGE_SIZE: usize = 11;
        let total_pages = ACTION_CATALOG.len().div_ceil(PAGE_SIZE).max(1);
        let page = self.keymaps_page.min(total_pages - 1);
        let start = page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(ACTION_CATALOG.len());

        let mut list = div().flex().flex_col().gap(px(5.0)).child(
            div()
                .text_xs()
                .text_color(rgb(p.muted_foreground))
                .child(tr(lang, "keymaps_hint")),
        );

        for spec in &ACTION_CATALOG[start..end] {
            let action_id = spec.id;
            let default_shortcut = spec.default_shortcut;
            let is_capturing = self.capturing_shortcut_for.as_deref() == Some(action_id);
            let current_display = self.state.keymap.display_shortcut(action_id);
            let localized = action_label(lang, action_id);
            let label = if localized.is_empty() {
                spec.label_fr
            } else {
                localized
            };

            list = list.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(5.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(5.0))
                    .bg(rgb(p.muted))
                    .text_xs()
                    .child(div().text_color(rgb(p.foreground)).child(label))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(rgb(if is_capturing { p.accent } else { p.tab_active }))
                                    .text_color(rgb(if is_capturing {
                                        p.accent_foreground
                                    } else {
                                        p.foreground
                                    }))
                                    .child(if is_capturing {
                                        tr(lang, "press_a_key").to_string()
                                    } else {
                                        current_display
                                    }),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(SharedString::from(format!(
                                        "rebind-{action_id}"
                                    ))))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(rgb(p.tab_active))
                                    .text_color(rgb(p.accent))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.capturing_shortcut_for = Some(action_id.to_string());
                                        cx.notify();
                                    }))
                                    .child(tr(lang, "edit_btn")),
                            )
                            .child(
                                div()
                                    .id(ElementId::Name(SharedString::from(format!(
                                        "reset-{action_id}"
                                    ))))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(rgb(p.tab_active))
                                    .text_color(rgb(p.muted_foreground))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.capturing_shortcut_for = None;
                                        this.apply_shortcut_rebind(
                                            action_id,
                                            default_shortcut.to_string(),
                                            cx,
                                        );
                                        cx.notify();
                                    }))
                                    .child(tr(lang, "default_btn")),
                            ),
                    ),
            );
        }

        // Pagination footer
        list = list.child(
            div()
                .pt(px(6.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    self.settings_option_pill("keymaps-prev-page", tr(lang, "prev_page"), false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.keymaps_page = this.keymaps_page.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(p.muted_foreground))
                        .child(format!("{} / {}", page + 1, total_pages)),
                )
                .child(
                    self.settings_option_pill("keymaps-next-page", tr(lang, "next_page"), false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.keymaps_page + 1 < total_pages {
                                this.keymaps_page += 1;
                            }
                            cx.notify();
                        })),
                ),
        );

        list.into_any_element()
    }

    /// Dedicated Search Engines & `!bang` shortcuts tab.
    fn render_settings_search_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let current_default = self.state.config.search.default.as_str();

        let mut presets_row = div().flex().flex_wrap().gap(px(6.0));
        for preset in SEARCH_ENGINE_PRESETS {
            let active = current_default == preset.template;
            let tpl = preset.template;
            presets_row = presets_row.child(
                div()
                    .id(ElementId::Name(SharedString::from(format!(
                        "set-search-{}",
                        preset.id
                    ))))
                    .px(px(10.0))
                    .py(px(5.0))
                    .rounded(px(5.0))
                    .bg(rgb(if active { p.accent } else { p.muted }))
                    .text_xs()
                    .text_color(rgb(if active {
                        p.accent_foreground
                    } else {
                        p.foreground
                    }))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_search_engine_change(tpl);
                        cx.notify();
                    }))
                    .child(preset.name),
            );
        }

        let mut bangs_list = div().flex().flex_col().gap(px(4.0));
        for (bang, template) in self.state.config.search.bangs.iter().take(9) {
            bangs_list = bangs_list.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(4.0))
                    .bg(rgb(p.muted))
                    .text_xs()
                    .child(div().text_color(rgb(p.accent)).child(format!("!{bang}")))
                    .child(
                        div()
                            .text_color(rgb(p.muted_foreground))
                            .child(truncate_label(template, 58)),
                    ),
            );
        }

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "default_search_engine")),
                    )
                    .child(presets_row),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "active_template")),
                    )
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(6.0))
                            .rounded(px(5.0))
                            .bg(rgb(p.muted))
                            .border_1()
                            .border_color(rgb(p.border))
                            .text_xs()
                            .text_color(rgb(p.foreground))
                            .child(current_default.to_string()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "configured_bangs")),
                    )
                    .child(bangs_list),
            )
            .into_any_element()
    }

    /// Dedicated OpSec hardening tab (adblock, incognito, HTTPS-only, WebRTC, fingerprint, UA).
    fn render_settings_opsec_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let opsec = &self.state.config.opsec;
        let adblock_on = self.state.config.adblock.enabled;

        type ToggleCallback = Box<dyn Fn(&mut BrowserWorkspace, &mut Context<BrowserWorkspace>)>;
        let toggle_row =
            |id: &'static str, label: String, enabled: bool, on_toggle: ToggleCallback| {
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(5.0))
                    .bg(rgb(p.muted))
                    .text_xs()
                    .child(div().text_color(rgb(p.foreground)).child(label))
                    .child(
                        div()
                            .id(id)
                            .px(px(10.0))
                            .py(px(3.0))
                            .rounded(px(4.0))
                            .bg(rgb(if enabled { p.accent } else { p.tab_active }))
                            .text_color(rgb(if enabled {
                                p.accent_foreground
                            } else {
                                p.muted_foreground
                            }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                on_toggle(this, cx);
                                cx.notify();
                            }))
                            .child(if enabled {
                                tr(lang, "enabled")
                            } else {
                                tr(lang, "disabled")
                            }),
                    )
            };

        let mut ua_row = div().flex().flex_wrap().gap(px(6.0));
        for profile in [
            UserAgentProfile::Standard,
            UserAgentProfile::FirefoxLinux,
            UserAgentProfile::Minimal,
            UserAgentProfile::Custom,
        ] {
            let id = match profile {
                UserAgentProfile::Standard => "set-ua-standard",
                UserAgentProfile::FirefoxLinux => "set-ua-ff",
                UserAgentProfile::Minimal => "set-ua-min",
                UserAgentProfile::Custom => "set-ua-custom",
            };
            ua_row = ua_row.child(
                self.settings_option_pill(id, profile.label(), opsec.user_agent == profile)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_user_agent_change(profile);
                        cx.notify();
                    })),
            );
        }

        let incognito = opsec.incognito;
        let https_only = opsec.https_only;
        let strip_tracking = opsec.strip_tracking_params;
        let block_webrtc = opsec.block_webrtc;
        let fp_hardening = opsec.fingerprint_hardening;
        let block_autoplay = opsec.block_autoplay;

        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(toggle_row(
                "opsec-adblock",
                format!(
                    "{} ({})",
                    tr(lang, "opsec_adblock"),
                    self.state.blocker.rule_count()
                ),
                adblock_on,
                Box::new(move |this, _| this.apply_adblock_toggle(!adblock_on)),
            ))
            .child(toggle_row(
                "opsec-incognito",
                tr(lang, "opsec_incognito").into(),
                incognito,
                Box::new(move |this, _| this.apply_opsec_flag("incognito", !incognito)),
            ))
            .child(toggle_row(
                "opsec-https-only",
                tr(lang, "opsec_https_only").into(),
                https_only,
                Box::new(move |this, _| this.apply_opsec_flag("https_only", !https_only)),
            ))
            .child(toggle_row(
                "opsec-strip-tracking",
                tr(lang, "opsec_strip_tracking").into(),
                strip_tracking,
                Box::new(move |this, _| {
                    this.apply_opsec_flag("strip_tracking_params", !strip_tracking)
                }),
            ))
            .child(toggle_row(
                "opsec-webrtc",
                tr(lang, "opsec_block_webrtc").into(),
                block_webrtc,
                Box::new(move |this, _| this.apply_opsec_flag("block_webrtc", !block_webrtc)),
            ))
            .child(toggle_row(
                "opsec-fingerprint",
                tr(lang, "opsec_fingerprint").into(),
                fp_hardening,
                Box::new(move |this, _| {
                    this.apply_opsec_flag("fingerprint_hardening", !fp_hardening)
                }),
            ))
            .child(toggle_row(
                "opsec-autoplay",
                tr(lang, "opsec_autoplay").into(),
                block_autoplay,
                Box::new(move |this, _| this.apply_opsec_flag("block_autoplay", !block_autoplay)),
            ))
            .child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "opsec_user_agent")),
                    )
                    .child(ua_row),
            )
            .child(
                div().pt(px(4.0)).child(
                    self.settings_option_pill(
                        "opsec-rebuild-views",
                        tr(lang, "apply_open_tabs"),
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.rebuild_native_webviews(cx);
                        cx.notify();
                    })),
                ),
            )
            .into_any_element()
    }

    /// Dedicated Network tab (live Linux VPN tunnel detector, HTTP/SOCKS5/Tor proxy, DoH DNS).
    fn render_settings_network_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let net = &self.state.config.network;
        let vpn_guard = net.vpn_guard;
        let vpn_up = !self.vpn_interfaces.is_empty();
        let vpn_text = if vpn_up {
            format!("VPN: {}", self.vpn_interfaces.join(", "))
        } else {
            tr(lang, "vpn_none_detected").to_string()
        };

        let mut dns_row = div().flex().flex_wrap().gap(px(6.0));
        for provider in [
            DnsProvider::System,
            DnsProvider::Cloudflare,
            DnsProvider::Quad9,
            DnsProvider::Mullvad,
            DnsProvider::NextDns,
            DnsProvider::Custom,
        ] {
            let id = match provider {
                DnsProvider::System => "set-dns-system",
                DnsProvider::Cloudflare => "set-dns-cf",
                DnsProvider::Quad9 => "set-dns-quad9",
                DnsProvider::Mullvad => "set-dns-mullvad",
                DnsProvider::NextDns => "set-dns-nextdns",
                DnsProvider::Custom => "set-dns-custom",
            };
            let label = if provider == DnsProvider::System {
                tr(lang, "dns_system")
            } else {
                provider.label()
            };
            dns_row = dns_row.child(
                self.settings_option_pill(id, label, net.dns_provider == provider)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.apply_dns_provider_change(provider);
                        cx.notify();
                    })),
            );
        }

        let doh_preview = net
            .dns_provider
            .doh_url(&net.dns_custom_url)
            .unwrap_or("system resolver (/etc/resolv.conf)");

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            // VPN detection & kill-switch badge
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "network_vpn_status")),
                    )
                    .child(
                        div()
                            .w_full()
                            .px(px(10.0))
                            .py(px(7.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .rounded(px(5.0))
                            .bg(rgb(p.muted))
                            .text_xs()
                            .child(
                                div()
                                    .text_color(rgb(if vpn_up { p.accent } else { p.warning }))
                                    .child(vpn_text),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        self.settings_option_pill(
                                            "net-vpn-refresh",
                                            tr(lang, "refresh_btn"),
                                            false,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.vpn_interfaces =
                                                    detect_active_vpn_interfaces();
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        self.settings_option_pill(
                                            "net-vpn-guard",
                                            tr(lang, "vpn_guard_label"),
                                            vpn_guard,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.apply_vpn_guard_change(!vpn_guard);
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            ),
                    ),
            )
            // Proxy mode
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(format!(
                                "{} — {}",
                                tr(lang, "network_proxy_mode"),
                                net.proxy_summary()
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(
                                self.settings_option_pill(
                                    "set-proxy-none",
                                    tr(lang, "proxy_direct"),
                                    net.proxy_mode == ProxyMode::None,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_proxy_mode_change(ProxyMode::None);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                self.settings_option_pill(
                                    "set-proxy-http",
                                    "HTTP",
                                    net.proxy_mode == ProxyMode::Http,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_proxy_mode_change(ProxyMode::Http);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                self.settings_option_pill(
                                    "set-proxy-socks5",
                                    "SOCKS5",
                                    net.proxy_mode == ProxyMode::Socks5,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_proxy_mode_change(ProxyMode::Socks5);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                self.settings_option_pill(
                                    "set-proxy-tor",
                                    "Tor (127.0.0.1:9050)",
                                    net.proxy_mode == ProxyMode::Tor,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_proxy_endpoint_preset(
                                            ProxyMode::Tor,
                                            "127.0.0.1",
                                            9050,
                                        );
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            // Quick proxy endpoint presets
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "network_proxy_endpoint")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(
                                self.settings_option_pill(
                                    "proxy-preset-burp",
                                    "HTTP 127.0.0.1:8080",
                                    net.proxy_mode == ProxyMode::Http && net.proxy_port == 8080,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_proxy_endpoint_preset(
                                            ProxyMode::Http,
                                            "127.0.0.1",
                                            8080,
                                        );
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                self.settings_option_pill(
                                    "proxy-preset-privoxy",
                                    "HTTP 127.0.0.1:8118",
                                    net.proxy_mode == ProxyMode::Http && net.proxy_port == 8118,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_proxy_endpoint_preset(
                                            ProxyMode::Http,
                                            "127.0.0.1",
                                            8118,
                                        );
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                self.settings_option_pill(
                                    "proxy-preset-socks",
                                    "SOCKS5 127.0.0.1:1080",
                                    net.proxy_mode == ProxyMode::Socks5 && net.proxy_port == 1080,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.apply_proxy_endpoint_preset(
                                            ProxyMode::Socks5,
                                            "127.0.0.1",
                                            1080,
                                        );
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            // Encrypted DNS (DoH)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(tr(lang, "network_dns")),
                    )
                    .child(dns_row)
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(rgb(p.muted))
                            .text_xs()
                            .text_color(rgb(p.muted_foreground))
                            .child(doh_preview.to_string()),
                    ),
            )
            .child(
                self.settings_option_pill("net-rebuild-views", tr(lang, "apply_open_tabs"), false)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.rebuild_native_webviews(cx);
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// Dedicated Lua Extensions tab (`extensions/*.lua`, including Bonjourr & Zen Transparent).
    fn render_settings_extensions_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let ext_dir = self.state.dirs.config.join("extensions");

        let mut list = div().flex().flex_col().gap(px(8.0)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(p.muted_foreground))
                        .child(format!("{}", ext_dir.display())),
                )
                .child(
                    self.settings_option_pill(
                        "ext-reload-all",
                        tr(lang, "reload_extensions"),
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reload_extensions(cx);
                        cx.notify();
                    })),
                ),
        );

        if self.extensions.extensions.is_empty() {
            list = list.child(
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(5.0))
                    .bg(rgb(p.muted))
                    .text_xs()
                    .text_color(rgb(p.muted_foreground))
                    .child(tr(lang, "extensions_dir_empty")),
            );
        } else {
            for ext in &self.extensions.extensions {
                let ext_id = ext.id.clone();
                let enabled = ext.enabled;
                let file_name = ext
                    .file_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("extension.lua")
                    .to_string();
                let subtitle = if ext.description.is_empty() {
                    format!("{file_name} · v{}", ext.version)
                } else {
                    format!("{} · v{}", ext.description, ext.version)
                };
                list = list.child(
                    div()
                        .w_full()
                        .px(px(10.0))
                        .py(px(7.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .rounded(px(5.0))
                        .bg(rgb(p.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(p.foreground))
                                        .child(ext.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(p.muted_foreground))
                                        .child(truncate_label(&subtitle, 68)),
                                ),
                        )
                        .child(
                            div()
                                .id(ElementId::Name(SharedString::from(format!(
                                    "ext-toggle-{ext_id}"
                                ))))
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(4.0))
                                .bg(rgb(if enabled { p.accent } else { p.tab_active }))
                                .text_xs()
                                .text_color(rgb(if enabled {
                                    p.accent_foreground
                                } else {
                                    p.muted_foreground
                                }))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_extension_enabled(&ext_id, cx);
                                    cx.notify();
                                }))
                                .child(if enabled {
                                    tr(lang, "enabled")
                                } else {
                                    tr(lang, "disabled")
                                }),
                        ),
                );
            }
        }

        for err in &self.extensions.load_errors {
            list = list.child(
                div()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(5.0))
                    .bg(rgb(p.muted))
                    .text_xs()
                    .text_color(rgb(p.danger))
                    .child(err.clone()),
            );
        }

        list.into_any_element()
    }

    /// Minimal bottom bar shown ONLY when there is a hovered URL, error, loading state, or preset.
    /// Never duplicates settings-configurable values (layout, adblock, zoom, engine).
    fn render_status_bar(&self) -> Option<AnyElement> {
        let p = self.palette;
        let lang = self.state.config.ui.language;
        let active = self.state.active_tab();
        let left_text = if let Some(msg) = &self.state.status_message {
            Some(msg.clone())
        } else if let Some(hover) = active.and_then(|t| t.status_text.as_deref()) {
            Some(hover.to_string())
        } else {
            active
                .filter(|t| t.loading)
                .map(|tab| format!("{} : {}", tr(lang, "loading_prefix"), tab.url))
        };

        let right_text = self
            .state
            .preset
            .as_deref()
            .map(|name| format!("preset {name}"));

        if left_text.is_none() && right_text.is_none() {
            return None;
        }

        Some(
            div()
                .h(px(20.0))
                .w_full()
                .px(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .bg(rgb(p.status_bar))
                .border_t_1()
                .border_color(rgb(p.border))
                .text_xs()
                .child(
                    div()
                        .overflow_hidden()
                        .text_color(rgb(if self.state.status_is_error {
                            p.danger
                        } else {
                            p.muted_foreground
                        }))
                        .child(truncate_label(left_text.as_deref().unwrap_or(""), 100)),
                )
                .child(
                    div()
                        .text_color(rgb(p.muted_foreground))
                        .child(right_text.unwrap_or_default()),
                )
                .into_any_element(),
        )
    }
}

impl Render for BrowserWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for old_image in self.pending_drop_images.drain(..) {
            let _ = window.drop_image(old_image);
        }

        // Only move keyboard focus to the workspace on the transition into an overlay
        // (avoids repeated focus/pointer grabs on every GPUI frame).
        if self.state.overlay != self.last_overlay {
            if self.state.overlay != OverlayMode::None {
                self.focus_handle.focus(window, cx);
            }
            self.last_overlay = self.state.overlay;
        }

        self.sync_native_webviews_visibility(cx);

        let p = self.palette;
        let is_zen_sidebar_layout = self.state.config.ui.layout == LayoutMode::Sidebar;
        let show_sidebar = !self.state.zen_mode && self.state.sidebar_open;
        let show_top_bar = !self.state.zen_mode && !is_zen_sidebar_layout && self.state.bar_visible;
        let show_slim_window_bar = !self.state.zen_mode
            && !show_top_bar
            && !show_sidebar
            && self.state.config.ui.window_controls
            && !self.state.config.ui.system_titlebar;
        let show_address_bar = !self.state.zen_mode
            && self.state.bar_visible
            && self.state.config.shows_address_bar()
            && (!is_zen_sidebar_layout || !show_sidebar);
        let sidebar_right = self.state.config.ui.sidebar_side == SidebarSide::Right;

        let active_tabs: Vec<(usize, TabState)> = self
            .state
            .panes
            .iter()
            .enumerate()
            .filter_map(|(idx, pane)| pane.active().cloned().map(|tab| (idx, tab)))
            .collect();

        let mut panes_area = div().flex_1().min_w_0().size_full().flex();
        panes_area = match self.state.split_axis {
            SplitAxis::Horizontal => panes_area.flex_row(),
            SplitAxis::Vertical => panes_area.flex_col(),
        };
        for (pane_idx, tab) in active_tabs {
            let viewport = self.render_pane_viewport(pane_idx, &tab, window, cx);
            panes_area = panes_area.child(viewport);
        }

        let mut body = div()
            .flex_1()
            .min_w_0()
            .size_full()
            .flex()
            .flex_row()
            .overflow_hidden();
        if show_sidebar && !sidebar_right {
            body = body.child(self.render_sidebar(cx));
        }
        body = body.child(panes_area);
        if show_sidebar && sidebar_right {
            body = body.child(self.render_sidebar(cx));
        }

        let mut root = div()
            .key_context("BrowserWorkspace")
            .track_focus(&self.focus_handle)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(self.surface_bg(p.background, 0.0))
            .text_color(rgb(p.foreground))
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_key_up(cx.listener(Self::handle_key_up))
            .on_action(cx.listener(|this, _: &NewTab, _, cx| this.run_command("new_tab", cx)))
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| this.run_command("close_tab", cx)))
            .on_action(cx.listener(|this, _: &ReopenTab, _, cx| this.run_command("reopen_tab", cx)))
            .on_action(cx.listener(|this, _: &NextTab, _, cx| this.run_command("next_tab", cx)))
            .on_action(cx.listener(|this, _: &PrevTab, _, cx| this.run_command("prev_tab", cx)))
            .on_action(cx.listener(|this, _: &OpenUrl, _, cx| this.run_command("open_url", cx)))
            .on_action(cx.listener(|this, _: &CopyUrl, _, cx| this.run_command("copy_url", cx)))
            .on_action(
                cx.listener(|this, _: &QuickSwitch, _, cx| this.run_command("quick_switch", cx)),
            )
            .on_action(cx.listener(|this, _: &CommandPalette, _, cx| {
                this.run_command("command_palette", cx)
            }))
            .on_action(
                cx.listener(|this, _: &SplitRight, _, cx| this.run_command("split_right", cx)),
            )
            .on_action(cx.listener(|this, _: &SplitDown, _, cx| this.run_command("split_down", cx)))
            .on_action(cx.listener(|this, _: &Tab1, _, cx| this.run_command("tab_1", cx)))
            .on_action(cx.listener(|this, _: &Tab2, _, cx| this.run_command("tab_2", cx)))
            .on_action(cx.listener(|this, _: &Tab3, _, cx| this.run_command("tab_3", cx)))
            .on_action(cx.listener(|this, _: &Tab4, _, cx| this.run_command("tab_4", cx)))
            .on_action(cx.listener(|this, _: &Tab5, _, cx| this.run_command("tab_5", cx)))
            .on_action(cx.listener(|this, _: &Tab6, _, cx| this.run_command("tab_6", cx)))
            .on_action(cx.listener(|this, _: &Tab7, _, cx| this.run_command("tab_7", cx)))
            .on_action(cx.listener(|this, _: &Tab8, _, cx| this.run_command("tab_8", cx)))
            .on_action(cx.listener(|this, _: &TabLast, _, cx| this.run_command("tab_last", cx)))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.run_command("go_back", cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.run_command("go_forward", cx)))
            .on_action(cx.listener(|this, _: &Reload, _, cx| this.run_command("reload", cx)))
            .on_action(
                cx.listener(|this, _: &FindInPage, _, cx| this.run_command("find_in_page", cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleBookmark, _, cx| {
                this.run_command("toggle_bookmark", cx)
            }))
            .on_action(
                cx.listener(|this, _: &ToggleSidebar, _, cx| {
                    this.run_command("toggle_sidebar", cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &CycleLayout, _, cx| this.run_command("cycle_layout", cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleZen, _, cx| this.run_command("toggle_zen", cx)))
            .on_action(
                cx.listener(|this, _: &ToggleAdblock, _, cx| {
                    this.run_command("toggle_adblock", cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &OpenSettings, _, cx| this.run_command("open_settings", cx)),
            )
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.run_command("zoom_in", cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.run_command("zoom_out", cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, _, cx| this.run_command("zoom_reset", cx)))
            .on_action(cx.listener(|this, _: &QuitApp, _, cx| this.run_command("quit", cx)));

        if show_top_bar {
            root = root.child(self.render_top_bar(cx));
        } else if show_slim_window_bar {
            root = root.child(self.render_slim_window_bar(cx));
        }
        if show_address_bar {
            root = root.child(self.render_address_bar(cx));
        }
        if self.state.overlay == OverlayMode::FindInPage {
            root = root.child(self.render_find_bar(cx));
        }

        root = root.child(body);

        // Only render a bottom error banner outside the sidebar so link hovers never resize the WebView.
        if !self.state.zen_mode
            && !show_sidebar
            && self.state.status_is_error
            && let Some(status_bar) = self.render_status_bar()
        {
            root = root.child(status_bar);
        }

        if let Some(overlay) = self.render_overlay(cx) {
            root = root.child(overlay);
        }

        root
    }
}

fn compute_config_stamp(state: &BrowserState) -> ConfigStamp {
    let mtime = |path: std::path::PathBuf| fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let mut ext_hash = 0u64;
    if let Ok(entries) = fs::read_dir(state.dirs.config.join("extensions")) {
        let mut items: Vec<(String, u128)> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let path = e.path();
                if path.extension().and_then(|x| x.to_str()) != Some("lua") {
                    return None;
                }
                let secs = fs::metadata(&path)
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                Some((path.to_string_lossy().to_string(), secs))
            })
            .collect();
        items.sort();
        for (p, ns) in items {
            ext_hash ^= crate::config::fnv1a_64(p.as_bytes()) ^ (ns as u64);
        }
    }
    ConfigStamp {
        settings: mtime(state.dirs.config.join("settings.toml")),
        preset: state.preset.as_deref().and_then(|name| {
            mtime(
                state
                    .dirs
                    .config
                    .join("presets")
                    .join(format!("{name}.toml")),
            )
        }),
        keymap: mtime(state.dirs.config.join("keymap.toml")),
        theme: mtime(state.dirs.config.join("themes").join(format!(
            "{}.toml",
            state.config.ui.theme.to_ascii_lowercase()
        ))),
        extensions_hash: ext_hash,
    }
}

fn rgb_to_rgba(color: u32) -> (u8, u8, u8, u8) {
    (
        ((color >> 16) & 0xff) as u8,
        ((color >> 8) & 0xff) as u8,
        (color & 0xff) as u8,
        0xff,
    )
}

fn short_domain(raw_url: &str) -> String {
    url::Url::parse(raw_url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned))
        .unwrap_or_else(|| raw_url.to_string())
}

fn truncate_label(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        input.to_string()
    } else {
        let mut out: String = input.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Keeps a long single-line input centered around the caret so typing at any position stays visible.
fn visible_input_window(before: &str, after: &str, max_chars: usize) -> (String, String) {
    let before_len = before.chars().count();
    let after_len = after.chars().count();
    if before_len + after_len <= max_chars {
        return (before.to_string(), after.to_string());
    }
    let after_budget = (max_chars / 3).min(after_len);
    let before_budget = max_chars.saturating_sub(after_budget);

    let vis_before = if before_len > before_budget {
        let skip = before_len - before_budget.saturating_sub(1);
        let tail: String = before.chars().skip(skip).collect();
        format!("…{tail}")
    } else {
        before.to_string()
    };

    let vis_after = if after_len > after_budget {
        let head: String = after.chars().take(after_budget.saturating_sub(1)).collect();
        format!("{head}…")
    } else {
        after.to_string()
    };

    (vis_before, vis_after)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{TestAppContext, VisualTestContext};

    use crate::config::{AppDirs, Config, EngineBackendKind, LayoutMode};
    use crate::engine::fake::FakeEngine;
    use crate::keymap::Keymap;
    use crate::state::{BrowserState, OverlayMode};
    use crate::workspace::{BrowserWorkspace, bind_keymap};

    fn isolated_dirs(name: &str) -> AppDirs {
        let root = std::env::temp_dir().join(format!("fjor-ui-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dirs = AppDirs {
            config: root.join("config"),
            state: root.join("state"),
            data: root.join("data"),
        };
        dirs.ensure_defaults().expect("create defaults");
        dirs
    }

    #[gpui_kit::test]
    fn switching_between_all_three_layouts_and_engines_persists_to_settings_toml(
        cx: &mut TestAppContext,
    ) {
        let dirs = isolated_dirs("layouts-engines");
        let config = Config::default();
        let keymap = Keymap::default();
        cx.update(|app| {
            gpui_kit::init(app);
            bind_keymap(app, &keymap);
        });

        let (view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let state = BrowserState::new(dirs.clone(), None, config, keymap, &[], false);
            BrowserWorkspace::new(
                state,
                Box::new(FakeEngine::new()),
                None,
                false,
                false,
                false,
                window,
                cx,
            )
        });

        view.update(cx, |workspace, cx| {
            assert_eq!(workspace.state.config.ui.layout, LayoutMode::Sidebar);
            assert!(workspace.state.sidebar_open);
            assert_eq!(
                workspace.state.config.engine.backend,
                EngineBackendKind::System
            );

            workspace.run_command("toggle_sidebar", cx);
            assert!(!workspace.state.sidebar_open);

            workspace.run_command("cycle_layout", cx);
            assert_eq!(workspace.state.config.ui.layout, LayoutMode::Feather);

            workspace.run_command("cycle_layout", cx);
            assert_eq!(workspace.state.config.ui.layout, LayoutMode::Classic);
            assert!(workspace.state.config.shows_address_bar());

            workspace.apply_engine_change(EngineBackendKind::Gecko);
            assert_eq!(
                workspace.state.config.engine.backend,
                EngineBackendKind::Gecko
            );
        });

        let settings_text =
            std::fs::read_to_string(dirs.config.join("settings.toml")).expect("read settings");
        assert!(settings_text.contains("layout = \"classic\""));
        assert!(settings_text.contains("backend = \"gecko\""));
    }

    #[gpui_kit::test]
    fn new_tab_automatically_focuses_empty_url_search_box(cx: &mut TestAppContext) {
        let dirs = isolated_dirs("newtab-focus");
        let config = Config::default();
        let keymap = Keymap::default();
        cx.update(|app| {
            gpui_kit::init(app);
            bind_keymap(app, &keymap);
        });

        let (view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let state = BrowserState::new(dirs.clone(), None, config, keymap, &[], false);
            BrowserWorkspace::new(
                state,
                Box::new(FakeEngine::new()),
                None,
                false,
                false,
                false,
                window,
                cx,
            )
        });

        view.update(cx, |workspace, cx| {
            workspace.run_command("new_tab", cx);
            assert_eq!(workspace.state.overlay, OverlayMode::UrlPalette);
            assert!(workspace.state.overlay_input.is_empty());
        });
    }

    #[gpui_kit::test]
    fn url_palette_navigation_updates_fake_engine_and_uploads_render_image(
        cx: &mut TestAppContext,
    ) {
        let dirs = isolated_dirs("palette-nav");
        let mut config = Config::default();
        config.engine.backend = EngineBackendKind::Servo;
        let keymap = Keymap::default();
        cx.update(|app| {
            gpui_kit::init(app);
            bind_keymap(app, &keymap);
        });

        let (view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let state = BrowserState::new(dirs.clone(), None, config, keymap, &[], false);
            BrowserWorkspace::new(
                state,
                Box::new(FakeEngine::new()),
                None,
                false,
                false,
                false,
                window,
                cx,
            )
        });

        view.update(cx, |workspace, cx| {
            workspace.run_command("open_url", cx);
            assert_eq!(workspace.state.overlay, OverlayMode::UrlPalette);
            workspace.state.overlay_input = "!gh servo".into();
            workspace.confirm_overlay(cx);
            workspace.drain_engine_events();

            let active = workspace.state.active_tab().expect("active tab");
            assert_eq!(active.url, "https://github.com/search?q=servo");
            assert!(workspace.page_frames.contains_key(&active.page_id));
        });
    }

    #[gpui_kit::test]
    fn open_url_while_palette_open_selects_text_instead_of_overwriting(cx: &mut TestAppContext) {
        let dirs = isolated_dirs("palette-reselect");
        let config = Config::default();
        let keymap = Keymap::default();
        cx.update(|app| {
            gpui_kit::init(app);
            bind_keymap(app, &keymap);
        });

        let (view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let state = BrowserState::new(
                dirs.clone(),
                None,
                config,
                keymap,
                &["https://example.com".into()],
                false,
            );
            BrowserWorkspace::new(
                state,
                Box::new(FakeEngine::new()),
                None,
                false,
                false,
                false,
                window,
                cx,
            )
        });

        view.update(cx, |workspace, cx| {
            workspace.run_command("open_url", cx);
            assert_eq!(workspace.state.overlay, OverlayMode::UrlPalette);
            assert_eq!(workspace.state.overlay_input, "https://example.com");
            assert!(workspace.state.overlay_select_all);

            workspace.state.overlay_insert_text("rust-lang.org");
            assert_eq!(workspace.state.overlay_input, "rust-lang.org");
            assert!(!workspace.state.overlay_select_all);

            // Pressing Ctrl+L again while open highlights existing text instead of resetting to tab URL.
            workspace.run_command("open_url", cx);
            assert_eq!(workspace.state.overlay_input, "rust-lang.org");
            assert!(workspace.state.overlay_select_all);

            workspace.state.overlay_clear_input();
            assert!(workspace.state.overlay_input.is_empty());
            workspace.state.close_overlay();
            assert_eq!(workspace.state.overlay, OverlayMode::None);
        });
    }

    #[gpui_kit::test]
    fn command_palette_copy_url_language_search_and_opsec_settings_persist(
        cx: &mut TestAppContext,
    ) {
        use crate::i18n::Language;
        use crate::opsec::{DnsProvider, ProxyMode};

        let dirs = isolated_dirs("palette-opsec-net");
        let config = Config::default();
        let keymap = Keymap::default();
        cx.update(|app| {
            gpui_kit::init(app);
            bind_keymap(app, &keymap);
        });

        let (view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let state = BrowserState::new(
                dirs.clone(),
                None,
                config,
                keymap,
                &["https://example.com".into()],
                false,
            );
            BrowserWorkspace::new(
                state,
                Box::new(FakeEngine::new()),
                None,
                false,
                false,
                false,
                window,
                cx,
            )
        });

        view.update(cx, |workspace, cx| {
            workspace.run_command("command_palette", cx);
            assert_eq!(workspace.state.overlay, OverlayMode::CommandPalette);
            assert!(!workspace.state.palette_items().is_empty());
            workspace.state.close_overlay();

            workspace.run_command("copy_url", cx);
            assert!(workspace.is_copied_feedback_active());

            workspace.apply_language_change(Language::En, cx);
            workspace.apply_search_engine_change("https://search.brave.com/search?q={}");
            workspace.apply_opsec_flag("block_webrtc", true);
            workspace.apply_proxy_endpoint_preset(ProxyMode::Tor, "127.0.0.1", 9050);
            workspace.apply_dns_provider_change(DnsProvider::Mullvad);
            workspace.apply_cursor_blink_toggle(false);
            workspace.toggle_extension_enabled("bonjourr", cx);
        });

        let settings_text =
            std::fs::read_to_string(dirs.config.join("settings.toml")).expect("read settings");
        assert!(settings_text.contains("language = \"en\""));
        assert!(settings_text.contains("search.brave.com"));
        assert!(settings_text.contains("block_webrtc = true"));
        assert!(settings_text.contains("proxy_mode = \"tor\""));
        assert!(settings_text.contains("dns_provider = \"mullvad\""));
        assert!(settings_text.contains("cursor_blink = false"));
        assert!(settings_text.contains("bonjourr"));
    }

    #[gpui_kit::test]
    fn backdrop_modes_and_lua_extensions_sync_with_workspace(cx: &mut TestAppContext) {
        use crate::config::WindowBackdrop;

        let dirs = isolated_dirs("backdrop-lua");
        let config = Config::default();
        let keymap = Keymap::default();
        cx.update(|app| {
            gpui_kit::init(app);
            bind_keymap(app, &keymap);
        });

        let (view, cx): (_, &mut VisualTestContext) = cx.add_window_view(|window, cx| {
            let state = BrowserState::new(dirs.clone(), None, config, keymap, &[], false);
            BrowserWorkspace::new(
                state,
                Box::new(FakeEngine::new()),
                None,
                false,
                false,
                false,
                window,
                cx,
            )
        });

        view.update_in(cx, |workspace, window, cx| {
            assert!(workspace.extensions.newtab_html.is_some());
            assert!(
                workspace
                    .extensions
                    .css_for_url("https://duckduckgo.com")
                    .is_empty()
            );

            workspace.apply_backdrop_change(WindowBackdrop::Acrylic, window, cx);
            assert!(
                workspace
                    .extensions
                    .css_for_url("https://duckduckgo.com")
                    .contains("background: transparent")
            );
        });
    }
}

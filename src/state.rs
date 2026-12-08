//! Window-free browser state machine: split panes, tabs, palette items, and engine sync.
//!
//! Keeps all browser logic in plain Rust structs and methods so every behavior
//! (splitting panes, opening/closing/reopening tabs, search bangs, adblock counters,
//! layout switching, palette filtering, session snapshots) is directly unit-testable
//! without opening a window.

use std::collections::HashMap;

use fjor_protocol::{LoadPhase, PageId, RendererCommand, RendererEvent};

use crate::adblock::Blocker;
use crate::bangs::{NavigationTarget, matching_bangs, resolve_input};
use crate::bookmarks::BookmarkStore;
use crate::config::{AppDirs, Config, LayoutMode, TabMode};
use crate::engine::EngineBackend;
use crate::extensions::LuaCommandSpec;
use crate::history::HistoryStore;
use crate::i18n::{action_label, tr};
use crate::keymap::{ACTION_CATALOG, Keymap};
use crate::opsec::sanitize_navigation_url;
use crate::session::{BrowserSession, SessionTab, SplitAxis, SplitNode};

/// Active overlay mode shown over the browser workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    None,
    UrlPalette,
    QuickSwitch,
    CommandPalette,
    FindInPage,
    Settings,
}

/// A single entry presented inside the unified URL / quick-switch / command palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteItem {
    pub badge: String,
    pub title: String,
    pub subtitle: String,
    pub shortcut: String,
    pub action: PaletteAction,
}

/// Concrete effect triggered when selecting a [`PaletteItem`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteAction {
    Navigate(String),
    FocusTab { pane_index: usize, tab_index: usize },
    RunCommand(String),
    RunLuaCommand(String),
    InsertBang(String),
}

/// Per-tab browser state mirrored from the engine.
#[derive(Debug, Clone)]
pub struct TabState {
    pub page_id: PageId,
    pub url: String,
    pub title: String,
    pub favicon_url: Option<String>,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub blocked_count: usize,
    pub status_text: Option<String>,
    pub crashed_reason: Option<String>,
    pub frame_width: u32,
    pub frame_height: u32,
    pub frame_seq: u64,
    pub engine_created: bool,
}

impl TabState {
    /// Creates a new tab targeting `url`.
    pub fn new(page_id: PageId, url: String) -> Self {
        let title = if url == "fjor://newtab" {
            "Nouvel onglet".to_string()
        } else {
            short_host_label(&url)
        };
        let favicon_url = default_favicon_for_url(&url);
        Self {
            page_id,
            url,
            title,
            favicon_url,
            loading: false,
            can_go_back: false,
            can_go_forward: false,
            blocked_count: 0,
            status_text: None,
            crashed_reason: None,
            frame_width: 0,
            frame_height: 0,
            frame_seq: 0,
            engine_created: false,
        }
    }

    /// Returns true if this tab renders a built-in Fjør page rather than a Servo viewport.
    pub fn is_internal(&self) -> bool {
        self.url.starts_with("fjor://")
    }
}

/// A pane holding a strip of tabs and an active tab index.
#[derive(Debug, Clone)]
pub struct PaneState {
    pub tabs: Vec<TabState>,
    pub active_tab: usize,
}

impl PaneState {
    /// Returns the currently active tab in this pane.
    pub fn active(&self) -> Option<&TabState> {
        self.tabs.get(self.active_tab)
    }

    /// Returns a mutable handle to the currently active tab in this pane.
    pub fn active_mut(&mut self) -> Option<&mut TabState> {
        self.tabs.get_mut(self.active_tab)
    }
}

/// Complete per-window browser state independent of GPUI.
pub struct BrowserState {
    pub dirs: AppDirs,
    pub preset: Option<String>,
    pub config: Config,
    pub keymap: Keymap,
    pub blocker: Blocker,
    pub history: HistoryStore,
    pub bookmarks: BookmarkStore,
    pub panes: Vec<PaneState>,
    pub split_axis: SplitAxis,
    pub active_pane: usize,
    pub closed_tabs: Vec<SessionTab>,
    pub sidebar_open: bool,
    pub bar_visible: bool,
    pub zen_mode: bool,
    pub overlay: OverlayMode,
    pub overlay_input: String,
    pub overlay_cursor: usize,
    pub overlay_select_all: bool,
    pub overlay_selected: usize,
    pub classic_url_input: String,
    pub classic_url_editing: bool,
    pub status_message: Option<String>,
    pub status_is_error: bool,
    pub last_saved_session_json: String,
    pub viewport_sizes: HashMap<PageId, (u32, u32)>,
    pub extra_commands: Vec<LuaCommandSpec>,
    next_page_id: PageId,
}

impl BrowserState {
    /// Constructs browser state from resolved directories, config, keymap, and optional initial URLs.
    pub fn new(
        dirs: AppDirs,
        preset: Option<String>,
        config: Config,
        keymap: Keymap,
        initial_urls: &[String],
        restore_session: bool,
    ) -> Self {
        let blocker = Blocker::load(
            config.adblock.enabled,
            &config.adblock.allowlist,
            &dirs.data.join("blocklists"),
        );
        let history = HistoryStore::load(&dirs.state);
        let bookmarks = BookmarkStore::load(&dirs.config);
        let sidebar_open = matches!(config.ui.layout, LayoutMode::Sidebar);

        let mut state = Self {
            dirs,
            preset,
            config,
            keymap,
            blocker,
            history,
            bookmarks,
            panes: Vec::new(),
            split_axis: SplitAxis::Horizontal,
            active_pane: 0,
            closed_tabs: Vec::new(),
            sidebar_open,
            bar_visible: true,
            zen_mode: false,
            overlay: OverlayMode::None,
            overlay_input: String::new(),
            overlay_cursor: 0,
            overlay_select_all: false,
            overlay_selected: 0,
            classic_url_input: String::new(),
            classic_url_editing: false,
            status_message: None,
            status_is_error: false,
            last_saved_session_json: String::new(),
            viewport_sizes: HashMap::new(),
            extra_commands: Vec::new(),
            next_page_id: 1,
        };

        if !initial_urls.is_empty() {
            let tabs = initial_urls
                .iter()
                .map(|raw| {
                    let target = resolve_input(raw, &state.config.search);
                    let id = state.alloc_page_id();
                    TabState::new(id, target.url().to_string())
                })
                .collect();
            state.panes.push(PaneState {
                tabs,
                active_tab: 0,
            });
        } else if restore_session && let Some(session) = BrowserSession::load(&state.dirs.state) {
            state.restore_from_session(session);
        }

        if state.panes.is_empty() {
            let homepage = state.config.ui.homepage.clone();
            let id = state.alloc_page_id();
            state.panes.push(PaneState {
                tabs: vec![TabState::new(id, homepage)],
                active_tab: 0,
            });
        }

        state.sync_classic_url_from_active();
        state
    }

    fn alloc_page_id(&mut self) -> PageId {
        let id = self.next_page_id;
        self.next_page_id += 1;
        id
    }

    /// Pushes ad-blocker rules and creates engine pages for all non-internal initial tabs.
    pub fn bootstrap_engine(&mut self, engine: &mut dyn EngineBackend) {
        self.push_adblock_to_engine(engine);
        let dark_mode = self.is_dark_theme();
        let zoom = self.config.page_zoom_factor();
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                if !tab.is_internal() && !tab.engine_created {
                    let frame_path = engine.frame_path_for(tab.page_id);
                    engine.send(RendererCommand::CreatePage {
                        page_id: tab.page_id,
                        url: tab.url.clone(),
                        width: 1200,
                        height: 800,
                        scale_factor: 1.0,
                        dark_mode,
                        frame_path: frame_path.to_string_lossy().to_string(),
                    });
                    if (zoom - 1.0).abs() > f32::EPSILON {
                        engine.send(RendererCommand::SetZoom {
                            page_id: tab.page_id,
                            zoom,
                        });
                    }
                    tab.engine_created = true;
                    tab.loading = true;
                }
            }
        }
        if let Some(err) = engine.startup_error() {
            self.set_error(err.to_string());
        }
    }

    /// Pushes the compiled ad-blocker rule list into the renderer process.
    pub fn push_adblock_to_engine(&self, engine: &mut dyn EngineBackend) {
        let (enabled, blocked_domains, allowlisted_hosts) = self.blocker.export_for_renderer();
        engine.send(RendererCommand::UpdateAdblock {
            enabled,
            blocked_domains,
            allowlisted_hosts,
        });
    }

    /// Returns the currently active tab in the active pane.
    pub fn active_tab(&self) -> Option<&TabState> {
        self.panes.get(self.active_pane)?.active()
    }

    /// Returns a mutable handle to the active tab in the active pane.
    pub fn active_tab_mut(&mut self) -> Option<&mut TabState> {
        self.panes.get_mut(self.active_pane)?.active_mut()
    }

    /// Opens a new tab in the active pane and navigates it if `raw_url` is not internal.
    pub fn new_tab(&mut self, raw_url: Option<&str>, engine: &mut dyn EngineBackend) -> PageId {
        let url = match raw_url {
            Some(raw) => resolve_input(raw, &self.config.search).url().to_string(),
            None => self.config.ui.homepage.clone(),
        };
        let page_id = self.alloc_page_id();
        let mut tab = TabState::new(page_id, url.clone());
        if !tab.is_internal() {
            self.spawn_engine_page(&mut tab, engine);
        }
        if let Some(pane) = self.panes.get_mut(self.active_pane) {
            pane.tabs.push(tab);
            pane.active_tab = pane.tabs.len() - 1;
        }
        self.sync_classic_url_from_active();
        page_id
    }

    /// Closes a specific tab; closes empty split panes or opens a fresh newtab if it was the last tab.
    pub fn close_tab(
        &mut self,
        pane_index: usize,
        tab_index: usize,
        engine: &mut dyn EngineBackend,
    ) {
        let Some(pane) = self.panes.get_mut(pane_index) else {
            return;
        };
        if tab_index >= pane.tabs.len() {
            return;
        }
        let removed = pane.tabs.remove(tab_index);
        if removed.engine_created {
            engine.send(RendererCommand::ClosePage {
                page_id: removed.page_id,
            });
        }
        self.viewport_sizes.remove(&removed.page_id);
        if !removed.is_internal() {
            self.closed_tabs.push(SessionTab {
                url: removed.url,
                title: removed.title,
            });
        }

        if pane.tabs.is_empty() {
            if self.panes.len() > 1 {
                self.panes.remove(pane_index);
                self.active_pane = self.active_pane.min(self.panes.len() - 1);
            } else {
                let page_id = self.alloc_page_id();
                let homepage = self.config.ui.homepage.clone();
                self.panes[0].tabs.push(TabState::new(page_id, homepage));
                self.panes[0].active_tab = 0;
            }
        } else {
            pane.active_tab = pane.active_tab.min(pane.tabs.len() - 1);
        }
        self.sync_classic_url_from_active();
    }

    /// Reopens the most recently closed web tab (`mod-shift-t`).
    pub fn reopen_closed_tab(&mut self, engine: &mut dyn EngineBackend) -> bool {
        let Some(entry) = self.closed_tabs.pop() else {
            self.set_status("Aucun onglet fermé à rouvrir");
            return false;
        };
        self.new_tab(Some(&entry.url), engine);
        true
    }

    /// Cycles the active tab forward (`+1`) or backward (`-1`) within the active pane.
    pub fn cycle_tab(&mut self, delta: isize) {
        if let Some(pane) = self.panes.get_mut(self.active_pane)
            && !pane.tabs.is_empty()
        {
            let count = pane.tabs.len() as isize;
            pane.active_tab = ((pane.active_tab as isize + delta).rem_euclid(count)) as usize;
        }
        self.sync_classic_url_from_active();
    }

    /// Focuses a specific tab in a specific pane.
    pub fn focus_tab(&mut self, pane_index: usize, tab_index: usize) {
        if let Some(pane) = self.panes.get_mut(pane_index)
            && tab_index < pane.tabs.len()
        {
            self.active_pane = pane_index;
            pane.active_tab = tab_index;
            self.sync_classic_url_from_active();
        }
    }

    /// Focuses tab by 1-based browser shortcut (`mod-1`..`mod-8`, or `mod-9` for last tab).
    pub fn focus_tab_number(&mut self, one_based: usize) {
        if let Some(pane) = self.panes.get_mut(self.active_pane)
            && !pane.tabs.is_empty()
        {
            let target = if one_based >= 9 {
                pane.tabs.len() - 1
            } else {
                (one_based.saturating_sub(1)).min(pane.tabs.len() - 1)
            };
            pane.active_tab = target;
            self.sync_classic_url_from_active();
        }
    }

    /// Updates a tab's discovered favicon URL and returns true if it changed.
    pub fn set_tab_favicon(&mut self, page_id: PageId, favicon_url: String) -> bool {
        if let Some(tab) = self.find_tab_mut(page_id)
            && tab.favicon_url.as_deref() != Some(favicon_url.as_str())
        {
            tab.favicon_url = Some(favicon_url);
            return true;
        }
        false
    }

    /// Creates a new split web pane alongside the current pane (`mod-\` or `mod-shift-\`).
    pub fn split_pane(
        &mut self,
        axis: SplitAxis,
        initial_url: Option<&str>,
        engine: &mut dyn EngineBackend,
    ) {
        if self.panes.len() >= 4 {
            self.set_status("Maximum de 4 panneaux simultanés atteint");
            return;
        }
        self.split_axis = axis;
        let url = match initial_url {
            Some(raw) => resolve_input(raw, &self.config.search).url().to_string(),
            None => self.config.ui.homepage.clone(),
        };
        let page_id = self.alloc_page_id();
        let mut tab = TabState::new(page_id, url);
        if !tab.is_internal() {
            self.spawn_engine_page(&mut tab, engine);
        }
        self.panes.push(PaneState {
            tabs: vec![tab],
            active_tab: 0,
        });
        self.active_pane = self.panes.len() - 1;
        self.sync_classic_url_from_active();
    }

    /// Navigates the active tab to raw user input (direct URL, bang query, or search).
    pub fn navigate_active(&mut self, raw_input: &str, engine: &mut dyn EngineBackend) {
        let target = resolve_input(raw_input, &self.config.search);
        let dest_url = sanitize_navigation_url(target.url(), &self.config.opsec);

        if let NavigationTarget::BangSearch { ref bang, .. } = target {
            self.set_status(format!("!{bang}"));
        }

        if dest_url == "fjor://settings" {
            self.open_overlay(OverlayMode::Settings);
            return;
        }

        let dark_mode = self.is_dark_theme();
        let zoom = self.config.page_zoom_factor();
        let lang = self.config.ui.language;

        let Some(tab) = self.active_tab_mut() else {
            return;
        };

        tab.url = dest_url.clone();
        tab.crashed_reason = None;
        tab.blocked_count = 0;

        if tab.is_internal() {
            tab.title = tr(lang, "new_tab_title").into();
            tab.loading = false;
        } else if tab.engine_created {
            tab.title = short_host_label(&dest_url);
            tab.loading = true;
            engine.send(RendererCommand::Navigate {
                page_id: tab.page_id,
                url: dest_url,
            });
        } else {
            tab.title = short_host_label(&dest_url);
            tab.loading = true;
            let frame_path = engine.frame_path_for(tab.page_id);
            engine.send(RendererCommand::CreatePage {
                page_id: tab.page_id,
                url: dest_url,
                width: 1200,
                height: 800,
                scale_factor: 1.0,
                dark_mode,
                frame_path: frame_path.to_string_lossy().to_string(),
            });
            if (zoom - 1.0).abs() > f32::EPSILON {
                engine.send(RendererCommand::SetZoom {
                    page_id: tab.page_id,
                    zoom,
                });
            }
            tab.engine_created = true;
        }
        self.sync_classic_url_from_active();
    }

    /// Triggers back navigation in the active tab.
    pub fn go_back(&mut self, engine: &mut dyn EngineBackend) {
        if let Some(tab) = self.active_tab()
            && tab.engine_created
            && tab.can_go_back
        {
            engine.send(RendererCommand::GoBack {
                page_id: tab.page_id,
            });
        }
    }

    /// Triggers forward navigation in the active tab.
    pub fn go_forward(&mut self, engine: &mut dyn EngineBackend) {
        if let Some(tab) = self.active_tab()
            && tab.engine_created
            && tab.can_go_forward
        {
            engine.send(RendererCommand::GoForward {
                page_id: tab.page_id,
            });
        }
    }

    /// Reloads the active tab.
    pub fn reload(&mut self, engine: &mut dyn EngineBackend) {
        if let Some(tab) = self.active_tab_mut()
            && tab.engine_created
        {
            tab.blocked_count = 0;
            tab.loading = true;
            engine.send(RendererCommand::Reload {
                page_id: tab.page_id,
            });
        }
    }

    /// Toggles bookmark status for the active tab's URL.
    pub fn toggle_bookmark(&mut self) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        if tab.is_internal() {
            return;
        }
        let url = tab.url.clone();
        let title = tab.title.clone();
        let lang = self.config.ui.language;
        match self.bookmarks.toggle(&url, &title) {
            Ok(true) => self.set_status(tr(lang, "bookmark_added")),
            Ok(false) => self.set_status(tr(lang, "bookmark_removed")),
            Err(err) => self.set_error(err),
        }
    }

    /// Adjusts `[ui] zoom` by `delta` steps (or resets to 0 when `reset` is true) and pushes to engine.
    pub fn adjust_zoom(&mut self, delta: i32, reset: bool, engine: &mut dyn EngineBackend) {
        self.config.ui.zoom = if reset {
            0
        } else {
            (self.config.ui.zoom + delta).clamp(-7, 20)
        };
        let zoom = self.config.page_zoom_factor();
        for pane in &self.panes {
            for tab in &pane.tabs {
                if tab.engine_created {
                    engine.send(RendererCommand::SetZoom {
                        page_id: tab.page_id,
                        zoom,
                    });
                }
            }
        }
        self.set_status(format!("Zoom : {} %", (zoom * 100.0).round() as i32));
    }

    /// Applies an event emitted by the web engine and returns true if the UI should repaint.
    pub fn apply_renderer_event(
        &mut self,
        event: RendererEvent,
        engine: &mut dyn EngineBackend,
    ) -> bool {
        match event {
            RendererEvent::Ready { engine_name } => {
                self.set_status(format!("Moteur prêt : {engine_name}"));
                true
            }
            RendererEvent::FrameReady {
                page_id,
                width,
                height,
                seq,
            } => {
                if let Some(tab) = self.find_tab_mut(page_id) {
                    tab.frame_width = width;
                    tab.frame_height = height;
                    tab.frame_seq = seq;
                    return true;
                }
                false
            }
            RendererEvent::UrlChanged { page_id, url } => {
                let mut changed = false;
                let mut is_active = false;
                let mut title_for_history = String::new();
                if let Some((p_idx, t_idx, tab)) = self.find_tab_with_pos_mut(page_id) {
                    if tab.url != url {
                        tab.url = url.clone();
                        if tab.favicon_url.is_none() {
                            tab.favicon_url = default_favicon_for_url(&url);
                        }
                        changed = true;
                    }
                    if tab.title.is_empty() || tab.title == "Nouvel onglet" {
                        tab.title = short_host_label(&url);
                        changed = true;
                    }
                    title_for_history = tab.title.clone();
                    is_active = p_idx == self.active_pane && t_idx == self.panes[p_idx].active_tab;
                }
                if changed {
                    self.history.record_visit(&url, &title_for_history);
                    if is_active {
                        self.sync_classic_url_from_active();
                    }
                }
                changed
            }
            RendererEvent::TitleChanged { page_id, title } => {
                if let Some(tab) = self.find_tab_mut(page_id)
                    && let Some(new_title) = title.filter(|t| !t.trim().is_empty())
                    && tab.title != new_title
                {
                    tab.title = new_title.clone();
                    let url = tab.url.clone();
                    self.history.record_visit(&url, &new_title);
                    return true;
                }
                false
            }
            RendererEvent::StatusTextChanged { page_id, text } => {
                if let Some(tab) = self.find_tab_mut(page_id)
                    && tab.status_text != text
                {
                    tab.status_text = text;
                    return true;
                }
                false
            }
            RendererEvent::LoadChanged { page_id, phase } => {
                let is_loading = !matches!(phase, LoadPhase::Complete);
                if let Some(tab) = self.find_tab_mut(page_id)
                    && tab.loading != is_loading
                {
                    tab.loading = is_loading;
                    return true;
                }
                false
            }
            RendererEvent::HistoryChanged {
                page_id,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(tab) = self.find_tab_mut(page_id)
                    && (tab.can_go_back != can_go_back || tab.can_go_forward != can_go_forward)
                {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                    return true;
                }
                false
            }
            RendererEvent::ResourceBlocked { page_id, .. } => {
                if let Some(tab) = self.find_tab_mut(page_id) {
                    tab.blocked_count = tab.blocked_count.saturating_add(1);
                    return true;
                }
                false
            }
            RendererEvent::OpenNewTab { url, .. } => {
                self.new_tab(Some(&url), engine);
                true
            }
            RendererEvent::PageCrashed { page_id, reason } => {
                if let Some(tab) = self.find_tab_mut(page_id) {
                    tab.crashed_reason = Some(reason);
                    tab.loading = false;
                    return true;
                }
                false
            }
            RendererEvent::Error { message, .. } => {
                self.set_error(message);
                true
            }
        }
    }

    /// Opens an overlay mode (URL palette, quick switch, command palette, find, settings).
    pub fn open_overlay(&mut self, mode: OverlayMode) {
        self.overlay = mode;
        self.overlay_selected = 0;
        self.overlay_input = match mode {
            OverlayMode::UrlPalette => self
                .active_tab()
                .filter(|tab| !tab.is_internal())
                .map(|tab| tab.url.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.overlay_cursor = self.overlay_char_len();
        self.overlay_select_all = mode == OverlayMode::UrlPalette && !self.overlay_input.is_empty();
    }

    /// Closes any active overlay.
    pub fn close_overlay(&mut self) {
        self.overlay = OverlayMode::None;
        self.overlay_input.clear();
        self.overlay_cursor = 0;
        self.overlay_select_all = false;
        self.overlay_selected = 0;
    }

    /// Returns the number of Unicode scalar values in `overlay_input`.
    pub fn overlay_char_len(&self) -> usize {
        self.overlay_input.chars().count()
    }

    fn overlay_byte_at_char(&self, char_idx: usize) -> usize {
        self.overlay_input
            .char_indices()
            .nth(char_idx)
            .map(|(byte_idx, _)| byte_idx)
            .unwrap_or(self.overlay_input.len())
    }

    /// Splits `overlay_input` cleanly into `(before_cursor, after_cursor)` at `overlay_cursor`.
    pub fn overlay_split_at_cursor(&self) -> (&str, &str) {
        let clamped = self.overlay_cursor.min(self.overlay_char_len());
        let byte_idx = self.overlay_byte_at_char(clamped);
        (
            &self.overlay_input[..byte_idx],
            &self.overlay_input[byte_idx..],
        )
    }

    /// Highlights all text in the active overlay input and moves the cursor to the end.
    pub fn overlay_select_all_text(&mut self) {
        self.overlay_cursor = self.overlay_char_len();
        self.overlay_select_all = !self.overlay_input.is_empty();
    }

    /// Clears the overlay input, resets cursor/selection, and resets the selected row.
    pub fn overlay_clear_input(&mut self) {
        self.overlay_input.clear();
        self.overlay_cursor = 0;
        self.overlay_select_all = false;
        self.overlay_selected = 0;
    }

    /// Inserts single-line text at `overlay_cursor` (replacing all text first when `overlay_select_all` is set).
    pub fn overlay_insert_text(&mut self, raw: &str) {
        let clean: String = raw.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() {
            return;
        }
        if self.overlay_select_all {
            self.overlay_input.clear();
            self.overlay_cursor = 0;
            self.overlay_select_all = false;
        }
        let cursor = self.overlay_cursor.min(self.overlay_char_len());
        let byte_idx = self.overlay_byte_at_char(cursor);
        self.overlay_input.insert_str(byte_idx, &clean);
        self.overlay_cursor = cursor + clean.chars().count();
        self.overlay_selected = 0;
    }

    /// Deletes the selection or the character before `overlay_cursor`.
    pub fn overlay_backspace(&mut self) {
        if self.overlay_select_all {
            self.overlay_clear_input();
            return;
        }
        let cursor = self.overlay_cursor.min(self.overlay_char_len());
        if cursor == 0 {
            self.overlay_cursor = 0;
            return;
        }
        let start = self.overlay_byte_at_char(cursor - 1);
        let end = self.overlay_byte_at_char(cursor);
        self.overlay_input.replace_range(start..end, "");
        self.overlay_cursor = cursor - 1;
        self.overlay_selected = 0;
    }

    /// Deletes the selection or the character at `overlay_cursor`.
    pub fn overlay_delete_forward(&mut self) {
        if self.overlay_select_all {
            self.overlay_clear_input();
            return;
        }
        let len = self.overlay_char_len();
        let cursor = self.overlay_cursor.min(len);
        if cursor >= len {
            self.overlay_cursor = len;
            return;
        }
        let start = self.overlay_byte_at_char(cursor);
        let end = self.overlay_byte_at_char(cursor + 1);
        self.overlay_input.replace_range(start..end, "");
        self.overlay_cursor = cursor;
        self.overlay_selected = 0;
    }

    /// Deletes the previous word/segment before `overlay_cursor` (or the entire selection).
    pub fn overlay_delete_word_back(&mut self) {
        if self.overlay_select_all {
            self.overlay_clear_input();
            return;
        }
        let cursor = self.overlay_cursor.min(self.overlay_char_len());
        if cursor == 0 {
            self.overlay_cursor = 0;
            return;
        }
        let chars: Vec<char> = self.overlay_input.chars().collect();
        let mut idx = cursor;
        let is_sep = |c: char| matches!(c, ' ' | '/' | '.' | '-' | '_' | '?' | '&' | '=' | ':');
        while idx > 0 && is_sep(chars[idx - 1]) {
            idx -= 1;
        }
        while idx > 0 && !is_sep(chars[idx - 1]) {
            idx -= 1;
        }
        let start = self.overlay_byte_at_char(idx);
        let end = self.overlay_byte_at_char(cursor);
        self.overlay_input.replace_range(start..end, "");
        self.overlay_cursor = idx;
        self.overlay_selected = 0;
    }

    /// Moves the overlay cursor one character left (collapsing select-all to start).
    pub fn overlay_move_cursor_left(&mut self) {
        if self.overlay_select_all {
            self.overlay_cursor = 0;
            self.overlay_select_all = false;
        } else {
            self.overlay_cursor = self
                .overlay_cursor
                .min(self.overlay_char_len())
                .saturating_sub(1);
        }
    }

    /// Moves the overlay cursor one character right (collapsing select-all to end).
    pub fn overlay_move_cursor_right(&mut self) {
        let len = self.overlay_char_len();
        if self.overlay_select_all {
            self.overlay_cursor = len;
            self.overlay_select_all = false;
        } else {
            self.overlay_cursor = (self.overlay_cursor + 1).min(len);
        }
    }

    /// Moves the overlay cursor to index 0 and clears select-all.
    pub fn overlay_move_cursor_home(&mut self) {
        self.overlay_cursor = 0;
        self.overlay_select_all = false;
    }

    /// Moves the overlay cursor to the end and clears select-all.
    pub fn overlay_move_cursor_end(&mut self) {
        self.overlay_cursor = self.overlay_char_len();
        self.overlay_select_all = false;
    }

    /// Builds ranked palette items for the current overlay mode and query text.
    pub fn palette_items(&self) -> Vec<PaletteItem> {
        let lang = self.config.ui.language;
        let query = self.overlay_input.trim();
        let query_lower = query.to_ascii_lowercase();
        let mut items = Vec::new();

        match self.overlay {
            OverlayMode::UrlPalette => {
                if !query.is_empty() {
                    let target = resolve_input(query, &self.config.search);
                    let search_verb = tr(lang, "search_verb");
                    let (badge, title) = match &target {
                        NavigationTarget::BangSearch { bang, query, .. } => {
                            (format!("!{bang}"), format!("{search_verb} « {query} »"))
                        }
                        NavigationTarget::DirectUrl(url) => ("URL".into(), url.clone()),
                        NavigationTarget::Internal(url) => ("Fjor".into(), url.clone()),
                        NavigationTarget::DefaultSearch { query, .. } => {
                            ("Web".into(), format!("{search_verb} « {query} »"))
                        }
                    };
                    items.push(PaletteItem {
                        badge,
                        title,
                        subtitle: sanitize_navigation_url(target.url(), &self.config.opsec),
                        shortcut: tr(lang, "badge_enter").into(),
                        action: PaletteAction::Navigate(query.to_string()),
                    });
                }

                // Suggest matching bangs when user types `!`
                if query.starts_with('!') && !query.contains(' ') {
                    for (bang, template) in matching_bangs(query, &self.config.search) {
                        items.push(PaletteItem {
                            badge: format!("!{bang}"),
                            title: format!("Bang !{bang}"),
                            subtitle: template.to_string(),
                            shortcut: String::new(),
                            action: PaletteAction::InsertBang(format!("!{bang} ")),
                        });
                    }
                }

                // Bookmarks & history matches
                for bookmark in self.bookmarks.search(query).into_iter().take(5) {
                    items.push(PaletteItem {
                        badge: tr(lang, "badge_bookmark").into(),
                        title: bookmark.title,
                        subtitle: bookmark.url.clone(),
                        shortcut: String::new(),
                        action: PaletteAction::Navigate(bookmark.url),
                    });
                }
                for entry in self.history.search(query, 6) {
                    items.push(PaletteItem {
                        badge: tr(lang, "badge_history").into(),
                        title: if entry.title.is_empty() {
                            entry.url.clone()
                        } else {
                            entry.title
                        },
                        subtitle: entry.url.clone(),
                        shortcut: String::new(),
                        action: PaletteAction::Navigate(entry.url),
                    });
                }
            }
            OverlayMode::QuickSwitch => {
                for (pane_index, pane) in self.panes.iter().enumerate() {
                    for (tab_index, tab) in pane.tabs.iter().enumerate() {
                        if query_lower.is_empty()
                            || tab.title.to_ascii_lowercase().contains(&query_lower)
                            || tab.url.to_ascii_lowercase().contains(&query_lower)
                        {
                            items.push(PaletteItem {
                                badge: format!("{} {}", tr(lang, "badge_tab"), pane_index + 1),
                                title: tab.title.clone(),
                                subtitle: tab.url.clone(),
                                shortcut: String::new(),
                                action: PaletteAction::FocusTab {
                                    pane_index,
                                    tab_index,
                                },
                            });
                        }
                    }
                }
                for bookmark in self.bookmarks.search(query).into_iter().take(6) {
                    items.push(PaletteItem {
                        badge: tr(lang, "badge_bookmark").into(),
                        title: bookmark.title,
                        subtitle: bookmark.url.clone(),
                        shortcut: String::new(),
                        action: PaletteAction::Navigate(bookmark.url),
                    });
                }
                for entry in self.history.search(query, 6) {
                    items.push(PaletteItem {
                        badge: tr(lang, "badge_history").into(),
                        title: entry.title,
                        subtitle: entry.url.clone(),
                        shortcut: String::new(),
                        action: PaletteAction::Navigate(entry.url),
                    });
                }
            }
            OverlayMode::CommandPalette => {
                for spec in ACTION_CATALOG {
                    let localized = action_label(lang, spec.id);
                    let display = if localized.is_empty() {
                        spec.label_fr
                    } else {
                        localized
                    };
                    if query_lower.is_empty()
                        || display.to_ascii_lowercase().contains(&query_lower)
                        || spec.label_fr.to_ascii_lowercase().contains(&query_lower)
                        || spec.id.contains(&query_lower)
                    {
                        items.push(PaletteItem {
                            badge: "Cmd".into(),
                            title: display.to_string(),
                            subtitle: spec.id.to_string(),
                            shortcut: self.keymap.display_shortcut(spec.id),
                            action: PaletteAction::RunCommand(spec.id.to_string()),
                        });
                    }
                }
                for cmd in &self.extra_commands {
                    if query_lower.is_empty()
                        || cmd.label.to_ascii_lowercase().contains(&query_lower)
                        || cmd.id.to_ascii_lowercase().contains(&query_lower)
                    {
                        items.push(PaletteItem {
                            badge: "Lua".into(),
                            title: cmd.label.clone(),
                            subtitle: cmd.extension_id.clone(),
                            shortcut: cmd.shortcut.clone().unwrap_or_default(),
                            action: PaletteAction::RunLuaCommand(cmd.action.clone()),
                        });
                    }
                }
            }
            OverlayMode::None | OverlayMode::FindInPage | OverlayMode::Settings => {}
        }

        items
    }

    /// Builds a serializable [`BrowserSession`] snapshot of the current window.
    pub fn to_session(&self, window_width: f32, window_height: f32) -> BrowserSession {
        let pane_nodes: Vec<SplitNode> = self
            .panes
            .iter()
            .map(|pane| SplitNode::Tabs {
                tabs: pane
                    .tabs
                    .iter()
                    .map(|tab| SessionTab {
                        url: tab.url.clone(),
                        title: tab.title.clone(),
                    })
                    .collect(),
                active_index: pane.active_tab,
            })
            .collect();

        let root = if pane_nodes.len() <= 1 {
            pane_nodes.into_iter().next().unwrap_or(SplitNode::Tabs {
                tabs: Vec::new(),
                active_index: 0,
            })
        } else {
            SplitNode::Split {
                axis: self.split_axis,
                children: pane_nodes,
            }
        };

        BrowserSession {
            root,
            active_pane: self.active_pane,
            sidebar_open: self.sidebar_open,
            window_width,
            window_height,
        }
    }

    /// Syncs the classic address bar text with the active tab's URL (when not actively typing).
    pub fn sync_classic_url_from_active(&mut self) {
        if self.classic_url_editing {
            return;
        }
        self.classic_url_input = self
            .active_tab()
            .filter(|tab| !tab.is_internal())
            .map(|tab| tab.url.clone())
            .unwrap_or_default();
    }

    /// Switches layout mode and updates sidebar/bar visibility accordingly.
    pub fn set_layout(&mut self, layout: LayoutMode) {
        self.config.ui.layout = layout;
        self.sidebar_open = matches!(layout, LayoutMode::Sidebar);
        self.bar_visible = true;
    }

    /// Toggles the main browser bar (`Ctrl+B`): sidebar in Zen layout, top bar in Feather/Classic.
    pub fn toggle_bar(&mut self) {
        if self.config.ui.layout == LayoutMode::Sidebar {
            self.sidebar_open = !self.sidebar_open;
        } else {
            self.bar_visible = !self.bar_visible;
        }
    }

    /// Switches tab display mode (`normal`, `compact`, `collapsed`).
    pub fn set_tab_mode(&mut self, mode: TabMode) {
        self.config.tabs.mode = mode;
        self.set_status(format!("Onglets : {}", mode.label_fr()));
    }

    /// Displays an informational French status message in the 22 px status bar.
    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some(msg.into());
        self.status_is_error = false;
    }

    /// Displays a French error message in the 22 px status bar.
    pub fn set_error(&mut self, msg: impl Into<String>) {
        self.status_message = Some(msg.into());
        self.status_is_error = true;
    }

    /// Returns whether the configured theme name is dark.
    pub fn is_dark_theme(&self) -> bool {
        !self.config.ui.theme.eq_ignore_ascii_case("light")
            && !self.config.ui.theme.eq_ignore_ascii_case("clair")
    }

    fn spawn_engine_page(&self, tab: &mut TabState, engine: &mut dyn EngineBackend) {
        let frame_path = engine.frame_path_for(tab.page_id);
        engine.send(RendererCommand::CreatePage {
            page_id: tab.page_id,
            url: tab.url.clone(),
            width: 1200,
            height: 800,
            scale_factor: 1.0,
            dark_mode: self.is_dark_theme(),
            frame_path: frame_path.to_string_lossy().to_string(),
        });
        tab.engine_created = true;
        tab.loading = true;
    }

    fn restore_from_session(&mut self, session: BrowserSession) {
        self.sidebar_open = session.sidebar_open;
        let mut flat_panes = Vec::new();
        collect_session_panes(session.root, &mut self.split_axis, &mut flat_panes);
        for (tabs, active_index) in flat_panes {
            let built_tabs: Vec<TabState> = tabs
                .into_iter()
                .map(|st| {
                    let id = self.alloc_page_id();
                    let mut tab = TabState::new(id, st.url);
                    if !st.title.is_empty() {
                        tab.title = st.title;
                    }
                    tab
                })
                .collect();
            if !built_tabs.is_empty() {
                let clamped = active_index.min(built_tabs.len() - 1);
                self.panes.push(PaneState {
                    tabs: built_tabs,
                    active_tab: clamped,
                });
            }
        }
        self.active_pane = session.active_pane.min(self.panes.len().saturating_sub(1));
    }

    fn find_tab_mut(&mut self, page_id: PageId) -> Option<&mut TabState> {
        for pane in &mut self.panes {
            for tab in &mut pane.tabs {
                if tab.page_id == page_id {
                    return Some(tab);
                }
            }
        }
        None
    }

    fn find_tab_with_pos_mut(&mut self, page_id: PageId) -> Option<(usize, usize, &mut TabState)> {
        for (p_idx, pane) in self.panes.iter_mut().enumerate() {
            for (t_idx, tab) in pane.tabs.iter_mut().enumerate() {
                if tab.page_id == page_id {
                    return Some((p_idx, t_idx, tab));
                }
            }
        }
        None
    }
}

fn collect_session_panes(
    node: SplitNode,
    axis_out: &mut SplitAxis,
    out: &mut Vec<(Vec<SessionTab>, usize)>,
) {
    match node {
        SplitNode::Tabs { tabs, active_index } => out.push((tabs, active_index)),
        SplitNode::Split { axis, children } => {
            *axis_out = axis;
            for child in children {
                collect_session_panes(child, axis_out, out);
            }
        }
    }
}

pub fn default_favicon_for_url(raw_url: &str) -> Option<String> {
    let parsed = url::Url::parse(raw_url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let host = parsed.host_str()?;
    let port = parsed.port().map(|p| format!(":{p}")).unwrap_or_default();
    Some(format!("{}://{host}{port}/favicon.ico", parsed.scheme()))
}

fn short_host_label(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(ToOwned::to_owned))
        .unwrap_or_else(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{BrowserState, OverlayMode, PaletteAction};
    use crate::config::{AppDirs, Config, LayoutMode};
    use crate::engine::EngineBackend;
    use crate::engine::fake::FakeEngine;
    use crate::keymap::Keymap;
    use crate::session::SplitAxis;

    fn test_dirs(label: &str) -> AppDirs {
        let base = std::env::temp_dir().join(format!("fjor-state-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        AppDirs {
            config: base.join("config"),
            state: base.join("state"),
            data: base.join("data"),
        }
    }

    #[test]
    fn navigating_with_bang_sends_expanded_url_and_records_history() {
        let dirs = test_dirs("bang");
        let mut engine = FakeEngine::new();
        let mut state =
            BrowserState::new(dirs, None, Config::default(), Keymap::default(), &[], false);
        state.bootstrap_engine(&mut engine);

        state.navigate_active("!gh servo", &mut engine);
        for event in engine.drain_events() {
            state.apply_renderer_event(event, &mut engine);
        }

        let active = state.active_tab().unwrap();
        assert_eq!(active.url, "https://github.com/search?q=servo");
        assert_eq!(state.history.search("github", 5).len(), 1);
    }

    #[test]
    fn splitting_panes_and_closing_last_tab_restores_single_pane() {
        let dirs = test_dirs("split");
        let mut engine = FakeEngine::new();
        let mut state =
            BrowserState::new(dirs, None, Config::default(), Keymap::default(), &[], false);
        state.bootstrap_engine(&mut engine);

        state.split_pane(
            SplitAxis::Horizontal,
            Some("https://servo.org"),
            &mut engine,
        );
        assert_eq!(state.panes.len(), 2);
        assert_eq!(state.active_pane, 1);

        state.close_tab(1, 0, &mut engine);
        assert_eq!(state.panes.len(), 1);
        assert_eq!(state.active_pane, 0);
        assert!(state.reopen_closed_tab(&mut engine));
        assert_eq!(state.active_tab().unwrap().url, "https://servo.org");
    }

    #[test]
    fn blocked_subresource_increments_tab_adblock_counter() {
        let dirs = test_dirs("adblock");
        let mut engine = FakeEngine::new();
        let mut state =
            BrowserState::new(dirs, None, Config::default(), Keymap::default(), &[], false);
        state.bootstrap_engine(&mut engine);
        state.navigate_active("https://example.com", &mut engine);
        let page_id = state.active_tab().unwrap().page_id;

        engine.simulate_subresource_request(page_id, "https://ads.doubleclick.net/banner.js");
        for event in engine.drain_events() {
            state.apply_renderer_event(event, &mut engine);
        }

        assert_eq!(state.active_tab().unwrap().blocked_count, 1);
    }

    #[test]
    fn switching_layouts_updates_sidebar_state_and_palette_lists_commands() {
        let dirs = AppDirs {
            config: PathBuf::from("/tmp/fjor-unused-cfg"),
            state: PathBuf::from("/tmp/fjor-unused-state"),
            data: PathBuf::from("/tmp/fjor-unused-data"),
        };
        let mut state =
            BrowserState::new(dirs, None, Config::default(), Keymap::default(), &[], false);
        assert_eq!(state.config.ui.layout, LayoutMode::Sidebar);
        assert!(state.sidebar_open);

        state.toggle_bar();
        assert!(!state.sidebar_open);

        state.set_layout(LayoutMode::Feather);
        assert!(!state.sidebar_open);
        assert!(state.bar_visible);
        state.toggle_bar();
        assert!(!state.bar_visible);

        state.open_overlay(OverlayMode::CommandPalette);
        state.overlay_input = "bloqueur".into();
        let items = state.palette_items();
        assert!(
            items
                .iter()
                .any(|item| item.action == PaletteAction::RunCommand("toggle_adblock".into()))
        );
    }

    #[test]
    fn duplicate_engine_events_do_not_request_redundant_redraws() {
        let dirs = test_dirs("dedup");
        let mut engine = FakeEngine::new();
        let mut state =
            BrowserState::new(dirs, None, Config::default(), Keymap::default(), &[], false);
        state.bootstrap_engine(&mut engine);
        let page_id = state.active_tab().unwrap().page_id;

        assert!(state.apply_renderer_event(
            fjor_protocol::RendererEvent::UrlChanged {
                page_id,
                url: "https://duckduckgo.com/".into(),
            },
            &mut engine,
        ));
        assert!(!state.apply_renderer_event(
            fjor_protocol::RendererEvent::UrlChanged {
                page_id,
                url: "https://duckduckgo.com/".into(),
            },
            &mut engine,
        ));
        assert!(state.apply_renderer_event(
            fjor_protocol::RendererEvent::TitleChanged {
                page_id,
                title: Some("DuckDuckGo".into()),
            },
            &mut engine,
        ));
        assert!(!state.apply_renderer_event(
            fjor_protocol::RendererEvent::TitleChanged {
                page_id,
                title: Some("DuckDuckGo".into()),
            },
            &mut engine,
        ));
    }

    #[test]
    fn url_palette_selects_active_url_and_supports_full_line_editing() {
        let dirs = test_dirs("palette-edit");
        let mut engine = FakeEngine::new();
        let mut state = BrowserState::new(
            dirs,
            None,
            Config::default(),
            Keymap::default(),
            &["https://duckduckgo.com/?q=test".into()],
            false,
        );
        state.bootstrap_engine(&mut engine);

        state.open_overlay(OverlayMode::UrlPalette);
        assert_eq!(state.overlay_input, "https://duckduckgo.com/?q=test");
        assert!(state.overlay_select_all);

        // First typed character replaces the selected URL instead of appending.
        state.overlay_insert_text("g");
        assert!(!state.overlay_select_all);
        assert_eq!(state.overlay_input, "g");
        assert_eq!(state.overlay_cursor, 1);

        // Pasting strips newlines/control chars and inserts at cursor.
        state.overlay_insert_text("ithub.com\r\n\t");
        assert_eq!(state.overlay_input, "github.com");
        assert_eq!(state.overlay_cursor, 10);

        // Mid-string cursor movement and insertion/deletion.
        state.overlay_move_cursor_home();
        assert_eq!(state.overlay_cursor, 0);
        state.overlay_insert_text("https://");
        assert_eq!(state.overlay_input, "https://github.com");
        assert_eq!(state.overlay_split_at_cursor(), ("https://", "github.com"));

        state.overlay_move_cursor_right();
        state.overlay_backspace();
        assert_eq!(state.overlay_input, "https://ithub.com");
        state.overlay_insert_text("g");
        state.overlay_move_cursor_end();
        assert_eq!(state.overlay_input, "https://github.com");

        // Ctrl+Backspace word deletion & forward delete & select-all.
        state.overlay_delete_word_back();
        assert_eq!(state.overlay_input, "https://github.");
        state.overlay_move_cursor_left();
        state.overlay_delete_forward();
        assert_eq!(state.overlay_input, "https://github");
        state.overlay_select_all_text();
        assert!(state.overlay_select_all);
        state.overlay_backspace();
        assert!(state.overlay_input.is_empty());
        assert!(!state.overlay_select_all);
    }
}

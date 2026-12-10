//! Fjor entry point: parses CLI flags, handles single-instance handoff, loads TOML config,
//! configures Linux WebKitGTK runtime paths, respects tiling WMs, and opens the GPUI window.

mod adblock;
mod assets;
mod bangs;
mod bench;
mod bookmarks;
mod cli;
mod config;
mod engine;
mod extensions;
mod favicons;
mod history;
mod i18n;
mod instance;
mod keymap;
mod opsec;
mod session;
mod state;
mod workspace;

use std::fs;
use std::path::Path;
use std::process;
use std::sync::{Arc, mpsc};

use gpui_kit::{App, AppContext, Bounds, WindowBounds, WindowDecorations, WindowOptions, px, size};

use crate::cli::CliAction;
use crate::config::{
    AppDirs, Config, EngineBackendKind, list_presets, load_config, parse_theme_toml,
};
use crate::engine::ipc::IpcServoEngine;
use crate::instance::{InstanceServer, OpenRequest, socket_path, try_forward};
use crate::keymap::Keymap;
use crate::session::BrowserSession;
use crate::state::BrowserState;
use crate::workspace::{BrowserWorkspace, bind_keymap};

fn main() {
    let dirs = AppDirs::resolve();
    if let Err(err) = dirs.ensure_defaults() {
        eprintln!("fjor : {err}");
    }

    let available_presets = list_presets(&dirs.config);
    let raw_args: Vec<String> = std::env::args().skip(1).collect();

    let launch_args = match cli::parse(&raw_args, &available_presets) {
        Ok(CliAction::ShowHelp) => {
            print!("{}", cli::help_text(&available_presets));
            return;
        }
        Ok(CliAction::ShowVersion) => {
            println!("fjor {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Ok(CliAction::DumpApi) => {
            print!("{}", extensions::dump_lua_api());
            return;
        }
        Ok(CliAction::CheckFile(path)) => {
            if let Err(err) = check_config_or_extension_file(&path) {
                eprintln!("fjor --check : {err}");
                process::exit(1);
            }
            println!("OK : {}", path.display());
            return;
        }
        Ok(CliAction::Launch(args)) => args,
        Err(err) => {
            eprintln!("fjor : {err}\n");
            eprint!("{}", cli::help_text(&available_presets));
            process::exit(2);
        }
    };

    if launch_args.bench {
        bench::run_bench();
        return;
    }

    configure_bundled_webkit_paths();

    // Single-instance handoff unless `-n`/`--new-window` was requested.
    let sock_path = socket_path(&dirs.config, launch_args.preset.as_deref());
    if !launch_args.new_window {
        let request = OpenRequest {
            urls: launch_args.urls.clone(),
            new_window: false,
        };
        if try_forward(&sock_path, &request) {
            return;
        }
    }

    let (config, config_error) = match load_config(&dirs, launch_args.preset.as_deref()) {
        Ok(cfg) => (cfg, None),
        Err(err) => (Config::default(), Some(err)),
    };

    let (keymap, keymap_error) = match Keymap::load(&dirs.config) {
        Ok(km) => (km, None),
        Err(err) => (Keymap::default(), Some(err)),
    };

    let (req_tx, req_rx) = mpsc::channel::<OpenRequest>();
    let _instance_server = if !launch_args.new_window {
        InstanceServer::bind(sock_path, move |req| {
            let _ = req_tx.send(req);
        })
        .ok()
    } else {
        None
    };

    let restore_session = !launch_args.new_window && launch_args.urls.is_empty();
    let initial_size = if restore_session {
        BrowserSession::load(&dirs.state)
            .map(|s| (s.window_width.max(640.0), s.window_height.max(480.0)))
            .unwrap_or((1280.0, 820.0))
    } else {
        (1280.0, 820.0)
    };

    let preset = launch_args.preset.clone();
    let initial_urls = launch_args.urls.clone();
    let save_session = !launch_args.new_window;
    let tiling_wm = is_tiling_wm();

    // On Linux, gpui-webview embeds WebKitGTK into an X11 child window (native X11 or XWayland).
    #[cfg(target_os = "linux")]
    let app =
        gpui_kit::platform::linux(gpui_kit::WindowingModes::X11).with_assets(assets::FjorAssets);
    #[cfg(not(target_os = "linux"))]
    let app = gpui_kit::application().with_assets(assets::FjorAssets);

    app.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        bind_keymap(cx, &keymap);

        // Under tiling WMs (Hyprland, i3, sway, bspwm), leave `window_bounds: None` and
        // server decorations so the WM tiles Fjor immediately without fighting geometry.
        let window_bounds = if tiling_wm {
            None
        } else {
            let bounds = Bounds::centered(None, size(px(initial_size.0), px(initial_size.1)), cx);
            Some(WindowBounds::Windowed(bounds))
        };

        let use_client_titlebar = !tiling_wm && !config.ui.system_titlebar;
        let window_background = config.ui.backdrop.to_gpui_appearance();
        let options = WindowOptions {
            window_bounds,
            titlebar: if use_client_titlebar {
                Some(gpui_kit::component::TitleBar::title_bar_options())
            } else {
                None
            },
            app_owns_titlebar_drag: use_client_titlebar,
            is_resizable: true,
            app_id: Some("fjor".into()),
            // The window's own icon, as Feather does: the dock and the
            // window switcher show the feather even without fjor.desktop.
            icon: crate::assets::window_icon(),
            window_min_size: Some(size(px(360.0), px(280.0))),
            window_background,
            window_decorations: if use_client_titlebar {
                Some(WindowDecorations::Client)
            } else {
                Some(WindowDecorations::Server)
            },
            ..WindowOptions::default()
        };

        let dirs = dirs.clone();
        let config = config.clone();
        let keymap = keymap.clone();
        let preset = preset.clone();
        let initial_urls = initial_urls.clone();
        let config_error = config_error.clone();
        let keymap_error = keymap_error.clone();

        let mut req_rx_slot = Some(req_rx);
        let _ = gpui_kit::open_window(options, cx, move |window, cx| {
            let use_servo = config.engine.backend == EngineBackendKind::Servo;
            let mut state =
                BrowserState::new(dirs, preset, config, keymap, &initial_urls, restore_session);
            if let Some(err) = config_error.or(keymap_error) {
                state.set_error(err);
            }
            let engine = if use_servo {
                IpcServoEngine::spawn(Arc::new(|| {}))
            } else {
                IpcServoEngine::dormant()
            };
            cx.new(|cx| {
                BrowserWorkspace::new(
                    state,
                    Box::new(engine),
                    req_rx_slot.take(),
                    save_session,
                    true,
                    true,
                    window,
                    cx,
                )
            })
        });
    });
}

/// Detects common Linux tiling window managers so Fjor lets the WM own placement and borders.
fn is_tiling_wm() -> bool {
    for env_key in [
        "HYPRLAND_INSTANCE_SIGNATURE",
        "SWAYSOCK",
        "I3SOCK",
        "BSPWM_SOCKET",
        "NIRI_SOCKET",
    ] {
        if std::env::var_os(env_key).is_some() {
            return true;
        }
    }
    if let Ok(desktop) = std::env::var("XDG_CURRENT_DESKTOP") {
        let lower = desktop.to_ascii_lowercase();
        for name in [
            "hyprland", "sway", "i3", "bspwm", "dwm", "awesome", "qtile", "niri",
        ] {
            if lower.contains(name) {
                return true;
            }
        }
    }
    false
}

/// On Linux:
/// 1. Disables WebKitGTK's DMA-BUF renderer by default when unset, preventing a solid black
///    viewport inside XWayland child windows (e.g. Hyprland/Arch/NVIDIA).
/// 2. Switches CWD to `<exe_dir>` when bundled `lib/webkit2gtk-4.1` helpers exist alongside
///    the binary (e.g. 42 Ubuntu 22.04 machines).
#[cfg(target_os = "linux")]
fn configure_bundled_webkit_paths() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: invoked in `main` before spawning background threads or initializing GTK.
        unsafe {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let helper_dir = dir.join("lib").join("webkit2gtk-4.1");
        if helper_dir.join("WebKitNetworkProcess").is_file() {
            let _ = std::env::set_current_dir(dir);
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn configure_bundled_webkit_paths() {}

/// Validates a user TOML file or Lua extension (`fjor --check <file>`).
fn check_config_or_extension_file(path: &Path) -> Result<(), String> {
    if path.extension().and_then(|e| e.to_str()) == Some("lua") {
        extensions::validate_lua_file(path)?;
        return Ok(());
    }
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("impossible de lire {} : {err}", path.display()))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("fichier.toml");

    if path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        == Some("themes")
    {
        parse_theme_toml(&raw)?;
    } else if file_name == "keymap.toml" {
        Keymap::parse_overlay(&raw)?;
    } else {
        config::parse_config_with_preset(&raw, None)?;
    }
    Ok(())
}

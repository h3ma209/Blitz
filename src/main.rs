//! ⚡ Blitz — local-first API client (Dioxus desktop).
//! Architecture mirrors design docs: requester workbench UI → runtime send pipeline.
//! CLI: `blitz run collection.json [--env env.json]`

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dioxus::desktop::{Config, WindowBuilder};
use dioxus::prelude::*;

mod brand;
mod core;
mod runtime;
mod secrets;
mod storage;
mod ui;

#[cfg(test)]
mod ui_flow_smoke;

use ui::Workbench;

fn load_app_icon() -> Option<dioxus::desktop::tao::window::Icon> {
    const RGBA: &[u8] = include_bytes!("../assets/icon-64.rgba");
    dioxus::desktop::tao::window::Icon::from_rgba(RGBA.to_vec(), 64, 64).ok()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(core::run_capture::CAPTURE_SUBCOMMAND) {
        let job = args.get(2).map(String::as_str).unwrap_or_default();
        std::process::exit(ui::capture_window::launch(job));
    }
    if let Some(code) = core::cli_runner::try_run_cli(&args) {
        std::process::exit(code);
    }

    // Optional `--session <name>` / `--session=<name>` opens an isolated Blitz window
    // with its own cookies, auth tokens, env current_values, and WS sessions.
    let mut i = 1usize;
    while i < args.len() {
        if args[i] == "--session" {
            if let Some(name) = args.get(i + 1) {
                if !name.trim().is_empty() {
                    std::env::set_var("BLITZ_SESSION", name.trim());
                }
                i += 2;
                continue;
            }
        } else if let Some(name) = args[i].strip_prefix("--session=") {
            if !name.trim().is_empty() {
                std::env::set_var("BLITZ_SESSION", name.trim());
            }
        }
        i += 1;
    }

    let window_title = match storage::JsonStore::active_session_name() {
        Some(sess) => format!("⚡ Blitz · {sess}"),
        None => "⚡ Blitz".to_string(),
    };

    let saved_geom = storage::JsonStore::open_default()
        .ok()
        .and_then(|s| s.load_window_geometry());

    let mut wb = WindowBuilder::new()
        .with_title(window_title)
        .with_min_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(840.0, 560.0));
    if let Some(icon) = load_app_icon() {
        wb = wb.with_window_icon(Some(icon.clone()));
        #[cfg(target_os = "windows")]
        {
            use dioxus::desktop::tao::platform::windows::WindowBuilderExtWindows;
            wb = wb.with_taskbar_icon(Some(icon));
        }
    }
    if let Some(geom) = saved_geom {
        #[cfg(target_os = "macos")]
        {
            wb = wb
                .with_position(dioxus::desktop::tao::dpi::LogicalPosition::new(
                    geom.x, geom.y,
                ))
                .with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(
                    geom.width,
                    geom.height,
                ));
        }
        #[cfg(not(target_os = "macos"))]
        {
            wb = wb
                .with_position(dioxus::desktop::tao::dpi::PhysicalPosition::new(
                    geom.x, geom.y,
                ))
                .with_inner_size(dioxus::desktop::tao::dpi::PhysicalSize::new(
                    geom.width,
                    geom.height,
                ));
        }
        if geom.maximized {
            wb = wb.with_maximized(true);
        }
    } else {
        wb = wb.with_inner_size(dioxus::desktop::tao::dpi::LogicalSize::new(1280.0, 820.0));
    }

    // Title + CSS must not rely on Dioxus.toml / `asset!` alone: those need `dx`
    // (or CARGO_MANIFEST_DIR). Plain cargo + Finder-launched .app gets "Dioxus App"
    // and broken stylesheet URLs otherwise.
    let cfg = Config::new()
        .with_background_color((30, 32, 33, 255))
        .with_window(wb)
        .with_custom_head(format!("<style>{}</style>", brand::STYLES_CSS.as_str()));

    #[cfg(not(target_os = "macos"))]
    let cfg = cfg.with_menu(None);

    dioxus::LaunchBuilder::desktop()
        .with_cfg(cfg)
        .launch(App);
}

#[component]
fn App() -> Element {
    let title = match storage::JsonStore::active_session_name() {
        Some(sess) => format!("⚡ Blitz · {sess}"),
        None => "⚡ Blitz".to_string(),
    };
    rsx! {
        document::Title { "{title}" }
        Workbench {}
    }
}

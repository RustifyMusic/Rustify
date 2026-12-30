#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod app;
mod auth;
mod config;
mod covers;
mod demo;
mod engine;
mod error;
mod home;
mod i18n;
mod logo;
mod lyrics;
mod model;
mod view;
mod widgets;
mod worker;

use eframe::egui;

fn main() -> eframe::Result {
    let demo = std::env::args().any(|a| a == "--demo");
    if let Some(path) = std::env::args().skip_while(|a| a != "--log").nth(1) {
        start_log(&path);
        log::debug!("started");
    }
    let config = config::Config::load();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_title("Rustify")
            .with_icon(window_icon())
            .with_inner_size(config.window.unwrap_or([1280.0, 800.0]))
            .with_maximized(config.maximized)
            .with_min_inner_size([820.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "rustify",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, demo)))),
    )
}

fn window_icon() -> egui::IconData {
    let side = 64;
    let image = logo::image(side, true);
    let rgba = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    egui::IconData { rgba, width: side as u32, height: side as u32 }
}

/// Writes a log for bug reports. The levels are chosen so that no tokens end up in it.
fn start_log(path: &str) {
    let Ok(file) = std::fs::File::create(path) else { return };
    env_logger::Builder::new()
        .format_timestamp_millis()
        .filter_level(log::LevelFilter::Warn)
        .filter_module("rustify", log::LevelFilter::Debug)
        .target(env_logger::Target::Pipe(Box::new(file)))
        .init();
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{info}");
        default(info);
    }));
}

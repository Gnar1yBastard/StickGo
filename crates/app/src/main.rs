//! Window of the sticker converter.

// No console window behind the app. Debug builds keep it for messages.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod demo;
mod format;
mod state;
mod tasks;
mod theme;
mod ui;
mod update;
#[cfg(windows)]
mod windows;

use std::sync::Arc;

use eframe::egui;

fn main() -> eframe::Result {
    if update::at_start() {
        return Ok(());
    }
    let flags = demo::Flags::parse(std::env::args().skip(1));
    let viewport = egui::ViewportBuilder::default()
        .with_title("StickGo")
        .with_app_id("stickgo")
        .with_inner_size([760.0, 620.0])
        .with_min_inner_size([640.0, 500.0])
        .with_drag_and_drop(true)
        // Empty icon data keeps the one of the .app bundle instead of egui's.
        .with_icon(Arc::new(egui::IconData::default()));
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(windows)]
    windows::configure(&mut options);
    let result = eframe::run_native(
        "stickgo",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, flags)))),
    );
    // Without a console the reason would be lost.
    #[cfg(windows)]
    if let Err(error) = &result {
        windows::report(error);
    }
    result
}

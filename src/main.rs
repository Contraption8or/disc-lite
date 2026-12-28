#![windows_subsystem = "windows"]
// egui 0.37 renamed a few things (Id::new, Ui::id, ...); the old names still work.
#![allow(deprecated)]

mod app;
mod audio;
mod claude_setup;
mod connector;
mod dragout;
mod folders;
mod eyedropper;
mod icons;
mod library;
mod mcp;
mod migrate;
mod model;
mod persist;
mod scroll;
mod search;
mod theme;
mod titlebar;
mod tags;
mod tree;
#[cfg(test)]
mod shots;
mod ui_player;
mod ui_settings;
mod ui_sidebar;
mod ui_tags;
mod ui_theme;
mod ui_tracks;
mod update;
mod waveform;
mod window;
mod widgets;

use eframe::egui;

fn main() -> eframe::Result {
    // Started by Claude as its connector: talk MCP over stdin/stdout, no window.
    if std::env::args().any(|a| a == "--mcp") {
        mcp::run();
        return Ok(());
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Disc Lite")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([760.0, 480.0])
        .with_drag_and_drop(true)
        // We draw our own title bar (see titlebar.rs).
        .with_decorations(false);
    // An empty icon keeps eframe from setting its own; titlebar.rs loads ours
    // from the exe, at the size the display needs.
    viewport = viewport.with_icon(std::sync::Arc::new(egui::IconData::default()));
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Disc Lite", options, Box::new(|cc| Ok(Box::new(app::DiscApp::new(cc)))))
}

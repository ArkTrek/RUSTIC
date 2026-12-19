#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod duplicates;
mod organizer;
mod scanner;

use app::FileManagerApp;

fn main() -> eframe::Result<()> {
    let icon = eframe::egui::IconData {
        rgba: include_bytes!("../assets/rustic.rgba").to_vec(),
        width: 64,
        height: 64,
    };

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([720.0, 480.0])
            .with_icon(icon)
            .with_title("RUSTIC"),
        ..Default::default()
    };

    eframe::run_native(
        "RUSTIC",
        options,
        Box::new(|cc| Ok(Box::new(FileManagerApp::new(cc)))),
    )
}

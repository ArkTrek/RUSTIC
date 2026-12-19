#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod mps;

use eframe::egui::{self, Color32, Margin};
use mps::MusicPlayer;

const BG_ROOT: Color32 = Color32::from_rgb(10, 10, 10);

struct MpsApp {
    player: MusicPlayer,
}

impl MpsApp {
    fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            player: MusicPlayer::new(),
        }
    }
}

impl eframe::App for MpsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.player.tick(ctx);
        self.player.handle_shortcuts(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_ROOT).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                let _ = self.player.draw(ui);
            });
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([920.0, 560.0])
            .with_min_inner_size([620.0, 420.0])
            .with_title("RUSTIC - MPS"),
        ..Default::default()
    };

    eframe::run_native(
        "RUSTIC - MPS",
        options,
        Box::new(|cc| Ok(Box::new(MpsApp::new(cc)))),
    )
}

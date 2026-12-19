#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../FMS/src/app.rs"]
mod app;
#[path = "../FMS/src/duplicates.rs"]
mod duplicates;
#[path = "../FMS/src/organizer.rs"]
mod organizer;
#[path = "../FMS/src/scanner.rs"]
mod scanner;
#[path = "../MPS/src/mps.rs"]
mod mps;

use app::FileManagerApp;
use eframe::egui::{self, Color32, Margin, RichText, Rounding, Stroke, Vec2};
use mps::MusicPlayer;

const BG_VOID: Color32 = Color32::from_rgb(5, 8, 12);
const BG_PANEL: Color32 = Color32::from_rgb(10, 14, 20);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 250, 255);
const TEXT_MUTED: Color32 = Color32::from_rgb(126, 152, 168);
const TRON_CYAN: Color32 = Color32::from_rgb(0, 229, 255);
const TRON_CYAN_SOFT: Color32 = Color32::from_rgb(90, 210, 235);
const BORDER_PANEL: Color32 = Color32::from_rgb(24, 48, 60);

#[derive(PartialEq, Clone, Copy)]
enum Screen {
    Launcher,
    Fms,
    Mps,
}

struct RusticApp {
    screen: Screen,
    fms: FileManagerApp,
    mps: MusicPlayer,
    hovered_slot: usize, // 0 = FMS, 1 = MPS
    lens_pos: f32,       // smooth animated 0.0 -> 1.0
}

impl RusticApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            screen: Screen::Launcher,
            fms: FileManagerApp::new(cc),
            mps: MusicPlayer::new(),
            hovered_slot: 0,
            lens_pos: 0.0,
        }
    }
}

impl eframe::App for RusticApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.mps.tick(ctx);

        match self.screen {
            Screen::Launcher => {
                let target = self.hovered_slot as f32;
                let diff = target - self.lens_pos;
                if diff.abs() > 0.004 {
                    self.lens_pos += diff * 0.22;
                    ctx.request_repaint();
                } else {
                    self.lens_pos = target;
                }

                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(BG_VOID))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        paint_tron_grid(ui.painter(), rect);

                        let center = rect.center();
                        // Ambient radial cyan glow behind the pill switcher
                        ui.painter().circle_filled(
                            center,
                            230.0,
                            Color32::from_rgba_unmultiplied(0, 229, 255, 14),
                        );
                        ui.painter().circle_filled(
                            center,
                            140.0,
                            Color32::from_rgba_unmultiplied(0, 229, 255, 18),
                        );

                        ui.vertical_centered(|ui| {
                            ui.add_space(((rect.height() - 260.0) * 0.44).max(32.0));
                            ui.label(
                                RichText::new("RUSTIC")
                                    .strong()
                                    .size(34.0)
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("SELECT WORKSPACE")
                                    .monospace()
                                    .size(11.5)
                                    .color(TRON_CYAN_SOFT),
                            );
                            ui.add_space(36.0);

                            // Glassmorphic pill switcher (inspired by reference)
                            let pill_w = 420.0;
                            let pill_h = 74.0;
                            let (track_rect, _) = ui.allocate_exact_size(
                                Vec2::new(pill_w, pill_h),
                                egui::Sense::hover(),
                            );

                            // Outer cyan halo on track
                            ui.painter().rect_stroke(
                                track_rect.expand(2.0),
                                Rounding::same(39.0),
                                Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(0, 229, 255, 40),
                                ),
                            );
                            // Track glass fill
                            ui.painter().rect_filled(
                                track_rect,
                                Rounding::same(37.0),
                                Color32::from_rgba_unmultiplied(14, 24, 34, 210),
                            );
                            ui.painter().rect_stroke(
                                track_rect,
                                Rounding::same(37.0),
                                Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(140, 235, 255, 70),
                                ),
                            );

                            // Sliding raised glass lens (larger than track vertically, like reference)
                            let slot_w = pill_w * 0.5;
                            let lens_w = slot_w + 18.0;
                            let lens_h = pill_h + 18.0;
                            let lens_x = track_rect.left() - 9.0 + self.lens_pos * (slot_w);
                            let lens_rect = egui::Rect::from_min_size(
                                egui::pos2(lens_x, track_rect.center().y - lens_h * 0.5),
                                Vec2::new(lens_w, lens_h),
                            );

                            // Soft cyan glow behind lens
                            ui.painter().rect_filled(
                                lens_rect.expand(4.0),
                                Rounding::same(48.0),
                                Color32::from_rgba_unmultiplied(0, 229, 255, 32),
                            );
                            // Frosted lens body
                            ui.painter().rect_filled(
                                lens_rect,
                                Rounding::same(44.0),
                                Color32::from_rgba_unmultiplied(24, 48, 64, 225),
                            );
                            // Top specular glass highlight
                            let spec_rect = egui::Rect::from_min_size(
                                egui::pos2(lens_rect.left() + 18.0, lens_rect.top() + 5.0),
                                Vec2::new(lens_rect.width() - 36.0, 12.0),
                            );
                            ui.painter().rect_filled(
                                spec_rect,
                                Rounding::same(6.0),
                                Color32::from_rgba_unmultiplied(200, 248, 255, 28),
                            );
                            // Crisp cyan glass rim
                            ui.painter().rect_stroke(
                                lens_rect,
                                Rounding::same(44.0),
                                Stroke::new(
                                    1.5_f32,
                                    Color32::from_rgba_unmultiplied(120, 240, 255, 190),
                                ),
                            );

                            // Two interactive halves: FMS | MPS
                            let fms_rect = egui::Rect::from_min_size(
                                track_rect.min,
                                Vec2::new(slot_w, pill_h),
                            );
                            let mps_rect = egui::Rect::from_min_size(
                                egui::pos2(track_rect.left() + slot_w, track_rect.top()),
                                Vec2::new(slot_w, pill_h),
                            );
                            let fms_resp = ui.interact(
                                fms_rect,
                                ui.id().with("launcher_fms"),
                                egui::Sense::click(),
                            );
                            let mps_resp = ui.interact(
                                mps_rect,
                                ui.id().with("launcher_mps"),
                                egui::Sense::click(),
                            );

                            if fms_resp.hovered() {
                                self.hovered_slot = 0;
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if mps_resp.hovered() {
                                self.hovered_slot = 1;
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }

                            let fms_color = if self.hovered_slot == 0 {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            };
                            let mps_color = if self.hovered_slot == 1 {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            };

                            ui.painter().text(
                                fms_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "FMS",
                                egui::FontId::monospace(18.0),
                                fms_color,
                            );
                            ui.painter().text(
                                mps_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "MPS",
                                egui::FontId::monospace(18.0),
                                mps_color,
                            );

                            if fms_resp.clicked() {
                                self.screen = Screen::Fms;
                            }
                            if mps_resp.clicked() {
                                self.screen = Screen::Mps;
                            }

                            ui.add_space(34.0);
                            let (title, desc) = if self.hovered_slot == 0 {
                                (
                                    "File Management System",
                                    "Browse drives  ·  Analyze storage  ·  Organize files",
                                )
                            } else {
                                (
                                    "Music Player System",
                                    "Play local audio  ·  Queue tracks  ·  Manage favorites",
                                )
                            };
                            ui.label(RichText::new(title).strong().size(15.0).color(TEXT_PRIMARY));
                            ui.add_space(4.0);
                            ui.label(RichText::new(desc).size(12.0).color(TEXT_MUTED));
                        });
                    });
            }
            Screen::Fms => {
                egui::TopBottomPanel::top("rustic_switcher_fms")
                    .frame(
                        egui::Frame::none()
                            .fill(BG_PANEL)
                            .stroke(Stroke::new(1.0_f32, BORDER_PANEL))
                            .inner_margin(Margin::symmetric(10.0, 4.0)),
                    )
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button("< RUSTIC").clicked() {
                                self.screen = Screen::Launcher;
                            }
                            ui.separator();
                            ui.label(RichText::new("FMS").monospace().size(11.5).color(TRON_CYAN));
                            if ui.small_button("Switch to MPS").clicked() {
                                self.screen = Screen::Mps;
                            }
                        });
                    });
                self.fms.update(ctx, frame);
            }
            Screen::Mps => {
                self.mps.handle_shortcuts(ctx);
                egui::TopBottomPanel::top("rustic_switcher_mps")
                    .frame(
                        egui::Frame::none()
                            .fill(BG_PANEL)
                            .stroke(Stroke::new(1.0_f32, BORDER_PANEL))
                            .inner_margin(Margin::symmetric(10.0, 4.0)),
                    )
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            if ui.small_button("< RUSTIC").clicked() {
                                self.screen = Screen::Launcher;
                            }
                            ui.separator();
                            ui.label(RichText::new("MPS").monospace().size(11.5).color(TRON_CYAN));
                            if ui.small_button("Switch to FMS").clicked() {
                                self.screen = Screen::Fms;
                            }
                        });
                    });
                egui::CentralPanel::default()
                    .frame(egui::Frame::none().fill(BG_VOID).inner_margin(Margin::same(16.0)))
                    .show(ctx, |ui| {
                        let _ = self.mps.draw(ui);
                    });
            }
        }
    }
}

fn paint_tron_grid(painter: &egui::Painter, rect: egui::Rect) {
    let step = 44.0;
    let grid_color = Color32::from_rgba_unmultiplied(0, 200, 235, 16);
    let mut x = rect.left();
    while x < rect.right() {
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.0_f32, grid_color),
        );
        x += step;
    }
    let mut y = rect.top();
    while y < rect.bottom() {
        painter.line_segment(
            [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
            Stroke::new(1.0_f32, grid_color),
        );
        y += step;
    }
}

fn main() -> eframe::Result<()> {
    let icon = eframe::egui::IconData {
        rgba: include_bytes!("../FMS/assets/rustic.rgba").to_vec(),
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
        Box::new(|cc| Ok(Box::new(RusticApp::new(cc)))),
    )
}

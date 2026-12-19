use eframe::egui::{self, Color32, Margin, RichText, Rounding, Stroke, Vec2};
use rodio::{Decoder, OutputStream, Sink, Source};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const BG_CARD: Color32 = Color32::from_rgb(20, 20, 22);
const BG_PILL: Color32 = Color32::from_rgb(16, 16, 18);
const BORDER_CARD: Color32 = Color32::from_rgb(44, 44, 48);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(245, 245, 245);
const TEXT_MUTED: Color32 = Color32::from_rgb(160, 160, 165);
const GLOW_WARM: Color32 = Color32::from_rgb(110, 42, 18);
const ACCENT: Color32 = Color32::from_rgb(125, 211, 252);

const AUDIO_EXTS: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a"];

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

#[derive(Clone, Debug)]
pub struct TrackInfo {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub folder_name: String,
    pub duration_secs: f32,
    pub waveform: Vec<f32>,
    pub accent: Color32,
}

#[derive(Serialize, Deserialize, Default)]
struct PersistedState {
    favorites: HashSet<String>,
    volume: f32,
    muted: bool,
    shuffle: bool,
    repeat: Option<RepeatMode>,
    last_folder: Option<String>,
}

enum PlayerCmd {
    Play(PathBuf),
    TogglePause,
    Seek(f32),
    SetVolume(f32),
    Stop,
}

enum PlayerEvent {
    Duration(f32),
    Finished,
    Error(String),
}

pub struct MusicPlayer {
    queue: Vec<TrackInfo>,
    current_index: Option<usize>,
    is_playing: bool,
    elapsed_secs: f32,
    last_tick: Instant,
    volume: f32,
    muted: bool,
    shuffle: bool,
    repeat: RepeatMode,
    favorites: HashSet<String>,
    last_folder: Option<PathBuf>,
    cmd_tx: Sender<PlayerCmd>,
    evt_rx: Receiver<PlayerEvent>,
    status: String,
    show_info: bool,
}

impl MusicPlayer {
    pub fn new() -> Self {
        let state = load_state();
        let (cmd_tx, cmd_rx) = mpsc::channel::<PlayerCmd>();
        let (evt_tx, evt_rx) = mpsc::channel::<PlayerEvent>();

        thread::spawn(move || audio_thread(cmd_rx, evt_tx));

        let vol = if state.volume > 0.0 && state.volume <= 1.0 {
            state.volume
        } else {
            0.75
        };
        let _ = cmd_tx.send(PlayerCmd::SetVolume(if state.muted { 0.0 } else { vol }));

        let mut player = Self {
            queue: Vec::new(),
            current_index: None,
            is_playing: false,
            elapsed_secs: 0.0,
            last_tick: Instant::now(),
            volume: vol,
            muted: state.muted,
            shuffle: state.shuffle,
            repeat: state.repeat.unwrap_or(RepeatMode::Off),
            favorites: state.favorites,
            last_folder: state.last_folder.map(PathBuf::from),
            cmd_tx,
            evt_rx,
            status: "Open a folder or double-click an audio file in FMS.".to_string(),
            show_info: false,
        };

        if let Some(folder) = player.last_folder.clone() {
            if folder.is_dir() {
                player.scan_folder_into_queue(&folder, None);
            }
        }
        player
    }

    pub fn is_audio_file(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str()))
            .unwrap_or(false)
    }

    #[allow(dead_code)]
    pub fn play_from_fms(&mut self, path: &Path) {
        if let Some(parent) = path.parent() {
            self.scan_folder_into_queue(parent, Some(path));
        } else {
            self.queue = vec![build_track(path)];
            self.play_index(0);
        }
    }

    pub fn open_folder_dialog(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.scan_folder_into_queue(&folder, None);
            self.save_state();
        }
    }

    fn scan_folder_into_queue(&mut self, folder: &Path, select: Option<&Path>) {
        let mut tracks = Vec::new();
        if let Ok(entries) = fs::read_dir(folder) {
            for e in entries.filter_map(|e| e.ok()) {
                let p = e.path();
                if p.is_file() && Self::is_audio_file(&p) {
                    tracks.push(build_track(&p));
                }
            }
        }
        tracks.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        self.last_folder = Some(folder.to_path_buf());
        self.queue = tracks;

        if self.queue.is_empty() {
            self.current_index = None;
            self.is_playing = false;
            self.status = "No supported audio files found in folder.".to_string();
            return;
        }

        if let Some(target) = select {
            if let Some(idx) = self.queue.iter().position(|t| t.path == target) {
                self.play_index(idx);
                return;
            }
        }
        self.current_index = Some(0);
        self.elapsed_secs = 0.0;
        self.status = format!("Loaded {} track(s).", self.queue.len());
    }

    fn play_index(&mut self, idx: usize) {
        if let Some(track) = self.queue.get(idx) {
            self.current_index = Some(idx);
            self.elapsed_secs = 0.0;
            self.last_tick = Instant::now();
            self.is_playing = true;
            let _ = self.cmd_tx.send(PlayerCmd::Play(track.path.clone()));
            self.status = format!("Playing {}", track.title);
        }
    }

    pub fn toggle_play_pause(&mut self) {
        if self.current_index.is_none() && !self.queue.is_empty() {
            self.play_index(0);
            return;
        }
        if !self.is_playing && self.elapsed_secs == 0.0 {
            if let Some(idx) = self.current_index {
                self.play_index(idx);
                return;
            }
        }
        self.is_playing = !self.is_playing;
        self.last_tick = Instant::now();
        let _ = self.cmd_tx.send(PlayerCmd::TogglePause);
    }

    pub fn next(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let len = self.queue.len();
        let next_idx = if self.shuffle && len > 1 {
            let cur = self.current_index.unwrap_or(0);
            (cur + 1 + (self.elapsed_secs as usize % (len - 1))) % len
        } else {
            match self.current_index {
                Some(i) if i + 1 < len => i + 1,
                _ => {
                    if self.repeat == RepeatMode::All {
                        0
                    } else {
                        self.is_playing = false;
                        let _ = self.cmd_tx.send(PlayerCmd::Stop);
                        return;
                    }
                }
            }
        };
        self.play_index(next_idx);
    }

    pub fn prev(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let prev_idx = match self.current_index {
            Some(i) if i > 0 => i - 1,
            _ => self.queue.len() - 1,
        };
        self.play_index(prev_idx);
    }

    pub fn seek_relative(&mut self, delta: f32) {
        if let Some(track) = self.current_index.and_then(|i| self.queue.get(i)) {
            let dur = track.duration_secs.max(1.0);
            self.elapsed_secs = (self.elapsed_secs + delta).clamp(0.0, dur);
            let _ = self.cmd_tx.send(PlayerCmd::Seek(self.elapsed_secs));
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        self.muted = false;
        let _ = self.cmd_tx.send(PlayerCmd::SetVolume(self.volume));
        self.save_state();
    }

    pub fn toggle_mute(&mut self) {
        self.muted = !self.muted;
        let _ = self
            .cmd_tx
            .send(PlayerCmd::SetVolume(if self.muted { 0.0 } else { self.volume }));
        self.save_state();
    }

    fn toggle_favorite(&mut self, path: &Path) {
        let key = path.to_string_lossy().to_string();
        if !self.favorites.remove(&key) {
            self.favorites.insert(key);
        }
        self.save_state();
    }

    pub fn tick(&mut self, ctx: &egui::Context) {
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                PlayerEvent::Duration(d) => {
                    if let Some(idx) = self.current_index {
                        if let Some(t) = self.queue.get_mut(idx) {
                            t.duration_secs = d;
                        }
                    }
                }
                PlayerEvent::Finished => {
                    if self.repeat == RepeatMode::One {
                        if let Some(idx) = self.current_index {
                            self.play_index(idx);
                        }
                    } else {
                        self.next();
                    }
                }
                PlayerEvent::Error(e) => {
                    self.status = format!("Audio error: {}", e);
                    self.is_playing = false;
                }
            }
        }

        if self.is_playing {
            let dt = self.last_tick.elapsed().as_secs_f32();
            self.last_tick = Instant::now();
            self.elapsed_secs += dt;
            if let Some(track) = self.current_index.and_then(|i| self.queue.get(i)) {
                if self.elapsed_secs > track.duration_secs {
                    self.elapsed_secs = track.duration_secs;
                }
            }
            ctx.request_repaint_after(Duration::from_millis(120));
        } else {
            self.last_tick = Instant::now();
        }
    }

    pub fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let mut toggle = false;
        let mut seek_back = false;
        let mut seek_fwd = false;
        let mut prev = false;
        let mut next = false;
        let mut mute = false;

        ctx.input(|i| {
            if i.key_pressed(egui::Key::Space) {
                toggle = true;
            }
            if i.key_pressed(egui::Key::ArrowLeft) {
                if i.modifiers.ctrl {
                    prev = true;
                } else {
                    seek_back = true;
                }
            }
            if i.key_pressed(egui::Key::ArrowRight) {
                if i.modifiers.ctrl {
                    next = true;
                } else {
                    seek_fwd = true;
                }
            }
            if i.key_pressed(egui::Key::M) {
                mute = true;
            }
        });

        if toggle {
            self.toggle_play_pause();
        }
        if seek_back {
            self.seek_relative(-5.0);
        }
        if seek_fwd {
            self.seek_relative(5.0);
        }
        if prev {
            self.prev();
        }
        if next {
            self.next();
        }
        if mute {
            self.toggle_mute();
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let mut show_in_fms: Option<PathBuf> = None;
        let avail = ui.available_size();
        let card_w = (avail.x - 40.0).clamp(560.0, 820.0);
        let card_h = 372.0;

        // Smooth multi-ring radial ambient glow behind the player card
        let center = ui.max_rect().center();
        let glow_color = self
            .current_index
            .and_then(|i| self.queue.get(i))
            .map(|t| t.accent)
            .unwrap_or(GLOW_WARM);
        for step in (1..=8).rev() {
            let t = step as f32 / 8.0;
            let radius = 120.0 + t * 220.0;
            let alpha = ((1.0 - t * 0.72) * 14.0).max(2.0) as u8;
            ui.painter().circle_filled(
                center,
                radius,
                Color32::from_rgba_unmultiplied(glow_color.r(), glow_color.g(), glow_color.b(), alpha),
            );
        }

        ui.vertical_centered(|ui| {
            ui.add_space(((avail.y - card_h) * 0.42).max(12.0));

            let card = egui::Frame::none()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_CARD))
                .rounding(Rounding::same(24.0))
                .inner_margin(Margin::same(24.0))
                .show(ui, |ui| {
                    ui.set_width(card_w - 48.0);

                    let active_track = self.current_index.and_then(|i| self.queue.get(i)).cloned();

                    // Upper two-column layout
                    ui.horizontal(|ui| {
                        // Left: Large square album art (18px radius)
                        let art_size = 204.0;
                        let (art_rect, _) =
                            ui.allocate_exact_size(Vec2::new(art_size, art_size), egui::Sense::hover());
                        draw_album_art(
                            ui,
                            art_rect,
                            active_track.as_ref().map(|t| t.accent).unwrap_or(GLOW_WARM),
                            active_track.as_ref().map(|t| t.title.as_str()).unwrap_or("RUSTIC"),
                        );

                        ui.add_space(24.0);

                        // Right: Metadata, waveform, transport, volume
                        ui.vertical(|ui| {
                            let right_w = (card_w - 48.0 - art_size - 24.0).max(260.0);
                            ui.set_width(right_w);

                            // Top metadata row
                            ui.horizontal(|ui| {
                                let folder = active_track
                                    .as_ref()
                                    .map(|t| t.folder_name.as_str())
                                    .unwrap_or("Library");
                                ui.label(
                                    RichText::new(format!("Now playing · {}", folder))
                                        .size(11.5)
                                        .color(TEXT_MUTED),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("···").on_hover_text("More").clicked() {
                                            self.show_info = !self.show_info;
                                        }
                                        if ui
                                            .small_button("Open Folder")
                                            .on_hover_text("Load music folder")
                                            .clicked()
                                        {
                                            self.open_folder_dialog();
                                        }
                                        if let Some(t) = &active_track {
                                            let is_fav = self
                                                .favorites
                                                .contains(&t.path.to_string_lossy().to_string());
                                            let heart = if is_fav { "♥" } else { "♡" };
                                            if ui
                                                .button(
                                                    RichText::new(heart).color(if is_fav {
                                                        Color32::from_rgb(248, 113, 113)
                                                    } else {
                                                        TEXT_MUTED
                                                    }),
                                                )
                                                .on_hover_text("Toggle favorite")
                                                .clicked()
                                            {
                                                self.toggle_favorite(&t.path);
                                            }
                                        }
                                    },
                                );
                            });

                            ui.add_space(6.0);
                            let title = active_track
                                .as_ref()
                                .map(|t| t.title.as_str())
                                .unwrap_or("No track loaded");
                            let artist = active_track
                                .as_ref()
                                .map(|t| t.artist.as_str())
                                .unwrap_or("Open a folder or double-click audio in FMS");
                            ui.label(RichText::new(title).strong().size(22.0).color(TEXT_PRIMARY));
                            ui.label(RichText::new(artist).size(13.0).color(TEXT_MUTED));

                            ui.add_space(16.0);

                            // Interactive Waveform Scrubber
                            let dur = active_track
                                .as_ref()
                                .map(|t| t.duration_secs.max(1.0))
                                .unwrap_or(180.0);
                            let progress = (self.elapsed_secs / dur).clamp(0.0, 1.0);
                            let bars = active_track
                                .as_ref()
                                .map(|t| t.waveform.as_slice())
                                .unwrap_or(&[]);
                            if let Some(seek_ratio) = draw_waveform(ui, right_w, 36.0, bars, progress) {
                                self.elapsed_secs = seek_ratio * dur;
                                let _ = self.cmd_tx.send(PlayerCmd::Seek(self.elapsed_secs));
                            }

                            // Timestamps
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(fmt_time(self.elapsed_secs))
                                        .monospace()
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let rem = (dur - self.elapsed_secs).max(0.0);
                                        ui.label(
                                            RichText::new(format!("-{}", fmt_time(rem)))
                                                .monospace()
                                                .size(11.0)
                                                .color(TEXT_MUTED),
                                        );
                                    },
                                );
                            });

                            ui.add_space(8.0);

                            // Transport controls row (vertically centered on one exact midline)
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, 58.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    let pad = ((right_w - 252.0) * 0.5).max(0.0);
                                    ui.add_space(pad);
                                    if ui
                                        .button(
                                            RichText::new("SHF")
                                                .monospace()
                                                .size(10.5)
                                                .color(if self.shuffle {
                                                    ACCENT
                                                } else {
                                                    TEXT_MUTED
                                                }),
                                        )
                                        .on_hover_text("Shuffle")
                                        .clicked()
                                    {
                                        self.shuffle = !self.shuffle;
                                        self.save_state();
                                    }
                                    ui.add_space(10.0);
                                    if ui
                                        .button(RichText::new("⏮").size(15.0).color(TEXT_PRIMARY))
                                        .on_hover_text("Previous (Ctrl+Left)")
                                        .clicked()
                                    {
                                        self.prev();
                                    }
                                    ui.add_space(12.0);
                                    if draw_play_button(ui, self.is_playing) {
                                        self.toggle_play_pause();
                                    }
                                    ui.add_space(12.0);
                                    if ui
                                        .button(RichText::new("⏭").size(15.0).color(TEXT_PRIMARY))
                                        .on_hover_text("Next (Ctrl+Right)")
                                        .clicked()
                                    {
                                        self.next();
                                    }
                                    ui.add_space(10.0);
                                    let rep_label = match self.repeat {
                                        RepeatMode::Off => "RPT",
                                        RepeatMode::All => "ALL",
                                        RepeatMode::One => "1X",
                                    };
                                    let rep_color = if self.repeat == RepeatMode::Off {
                                        TEXT_MUTED
                                    } else {
                                        ACCENT
                                    };
                                    if ui
                                        .button(
                                            RichText::new(rep_label)
                                                .monospace()
                                                .size(10.5)
                                                .color(rep_color),
                                        )
                                        .on_hover_text("Repeat mode")
                                        .clicked()
                                    {
                                        self.repeat = match self.repeat {
                                            RepeatMode::Off => RepeatMode::All,
                                            RepeatMode::All => RepeatMode::One,
                                            RepeatMode::One => RepeatMode::Off,
                                        };
                                        self.save_state();
                                    }
                                },
                            );

                            ui.add_space(8.0);

                            // Volume row spanning cleanly across right column
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, 22.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(if self.muted { "MUTE" } else { "VOL" })
                                        .on_hover_text("Mute (M)")
                                        .clicked()
                                    {
                                        self.toggle_mute();
                                    }
                                    ui.add_space(6.0);
                                    let mut v = if self.muted { 0.0 } else { self.volume };
                                    ui.spacing_mut().slider_width = (right_w - 92.0).max(100.0);
                                    let slider = egui::Slider::new(&mut v, 0.0..=1.0).show_value(false);
                                    if ui.add(slider).changed() {
                                        self.set_volume(v);
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(format!("{}%", (v * 100.0).round() as u32))
                                            .monospace()
                                            .size(10.5)
                                            .color(TEXT_MUTED),
                                    );
                                },
                            );
                        });
                    });

                    ui.add_space(18.0);

                    // Bottom Queue Bar ("Up next")
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Up next").size(12.0).color(TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let total_min = (self
                                .queue
                                .iter()
                                .map(|t| t.duration_secs)
                                .sum::<f32>()
                                / 60.0)
                                .round() as usize;
                            ui.label(
                                RichText::new(format!(
                                    "{} tracks · {} min",
                                    self.queue.len(),
                                    total_min
                                ))
                                .monospace()
                                .size(11.0)
                                .color(TEXT_MUTED),
                            );
                        });
                    });
                    ui.add_space(6.0);

                    let mut jump_to: Option<usize> = None;
                    egui::Frame::none()
                        .fill(BG_PILL)
                        .stroke(Stroke::new(1.0_f32, BORDER_CARD))
                        .rounding(Rounding::same(999.0))
                        .inner_margin(Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            egui::ScrollArea::horizontal()
                                .id_salt("mps_queue_strip")
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                                        for (idx, track) in self.queue.iter().enumerate() {
                                            let active = self.current_index == Some(idx);
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(46.0, 46.0),
                                                egui::Sense::click(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                Rounding::same(10.0),
                                                track.accent,
                                            );
                                            ui.painter().text(
                                                rect.center(),
                                                egui::Align2::CENTER_CENTER,
                                                &track.title.chars().take(2).collect::<String>(),
                                                egui::FontId::monospace(12.0),
                                                Color32::from_rgb(245, 245, 245),
                                            );
                                            if active {
                                                ui.painter().rect_stroke(
                                                    rect.expand(1.5),
                                                    Rounding::same(11.0),
                                                    Stroke::new(2.0_f32, TEXT_PRIMARY),
                                                );
                                            }
                                            if resp
                                                .on_hover_text(format!(
                                                    "{} — {}",
                                                    track.title, track.artist
                                                ))
                                                .clicked()
                                            {
                                                jump_to = Some(idx);
                                            }
                                        }
                                    });
                                });
                        });
                    if let Some(i) = jump_to {
                        self.play_index(i);
                    }

                    if self.show_info {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&self.status).size(11.0).color(TEXT_MUTED));
                            if let Some(t) = &active_track {
                                if ui.small_button("Show in FMS").clicked() {
                                    if let Some(p) = t.path.parent() {
                                        show_in_fms = Some(p.to_path_buf());
                                    }
                                }
                            }
                        });
                    }
                });
            let _ = card;
        });

        show_in_fms
    }

    fn save_state(&self) {
        let state = PersistedState {
            favorites: self.favorites.clone(),
            volume: self.volume,
            muted: self.muted,
            shuffle: self.shuffle,
            repeat: Some(self.repeat),
            last_folder: self
                .last_folder
                .as_ref()
                .map(|p| p.to_string_lossy().to_string()),
        };
        if let Ok(json) = serde_json::to_string_pretty(&state) {
            let _ = fs::write("mps_state.json", json);
        }
    }
}

fn load_state() -> PersistedState {
    fs::read_to_string("mps_state.json")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn audio_thread(cmd_rx: Receiver<PlayerCmd>, evt_tx: Sender<PlayerEvent>) {
    let (_stream, handle) = match OutputStream::try_default() {
        Ok(o) => o,
        Err(e) => {
            let _ = evt_tx.send(PlayerEvent::Error(e.to_string()));
            return;
        }
    };
    let mut sink = match Sink::try_new(&handle) {
        Ok(s) => s,
        Err(e) => {
            let _ = evt_tx.send(PlayerEvent::Error(e.to_string()));
            return;
        }
    };
    let mut active = false;
    let mut current_volume: f32 = 0.75;

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                PlayerCmd::Play(path) => {
                    sink.stop();
                    sink = match Sink::try_new(&handle) {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = evt_tx.send(PlayerEvent::Error(e.to_string()));
                            continue;
                        }
                    };
                    sink.set_volume(current_volume);
                    match File::open(&path).map(BufReader::new).and_then(|r| {
                        Decoder::new(r)
                            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
                    }) {
                        Ok(src) => {
                            if let Some(d) = src.total_duration() {
                                let _ = evt_tx.send(PlayerEvent::Duration(d.as_secs_f32()));
                            }
                            sink.append(src);
                            sink.play();
                            active = true;
                        }
                        Err(e) => {
                            let _ = evt_tx.send(PlayerEvent::Error(e.to_string()));
                            active = false;
                        }
                    }
                }
                PlayerCmd::TogglePause => {
                    if sink.is_paused() {
                        sink.play();
                    } else {
                        sink.pause();
                    }
                }
                PlayerCmd::Seek(secs) => {
                    let _ = sink.try_seek(Duration::from_secs_f32(secs.max(0.0)));
                }
                PlayerCmd::SetVolume(v) => {
                    current_volume = v;
                    sink.set_volume(v);
                }
                PlayerCmd::Stop => {
                    sink.stop();
                    active = false;
                }
            }
        }
        if active && sink.empty() {
            active = false;
            let _ = evt_tx.send(PlayerEvent::Finished);
        }
        thread::sleep(Duration::from_millis(60));
    }
}

fn build_track(path: &Path) -> TrackInfo {
    let raw_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string();
    let (artist, title) = if let Some((a, t)) = raw_name.split_once(" - ") {
        (a.trim().to_string(), t.trim().to_string())
    } else {
        ("Unknown Artist".to_string(), raw_name)
    };
    let folder_name = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("Library")
        .to_string();

    // Deterministic waveform & accent color from filename hash
    let mut hash: u64 = 14695981039346656037;
    for b in path.to_string_lossy().as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    let mut waveform = Vec::with_capacity(48);
    let mut s = hash;
    for _ in 0..48 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        let v = ((s >> 33) as f32 / (u32::MAX as f32)) * 0.8 + 0.2;
        waveform.push(v);
    }
    let palette = [
        Color32::from_rgb(138, 46, 20),
        Color32::from_rgb(38, 68, 108),
        Color32::from_rgb(56, 82, 64),
        Color32::from_rgb(92, 48, 86),
        Color32::from_rgb(96, 74, 34),
    ];
    let accent = palette[(hash as usize) % palette.len()];

    TrackInfo {
        path: path.to_path_buf(),
        title,
        artist,
        folder_name,
        duration_secs: 180.0,
        waveform,
        accent,
    }
}

fn draw_album_art(ui: &mut egui::Ui, rect: egui::Rect, accent: Color32, title: &str) {
    // Rich dark card background with subtle accent tint
    let base = Color32::from_rgb(
        (accent.r() as u16 / 2 + 12) as u8,
        (accent.g() as u16 / 2 + 12) as u8,
        (accent.b() as u16 / 2 + 14) as u8,
    );
    ui.painter().rect_filled(rect, Rounding::same(18.0), base);
    ui.painter().rect_stroke(
        rect,
        Rounding::same(18.0),
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 28)),
    );

    // Layered vinyl disc with concentric grooves
    let center = egui::pos2(rect.center().x, rect.center().y - 6.0);
    let r = rect.width() * 0.36;
    ui.painter().circle_filled(center, r, Color32::from_rgb(14, 14, 18));
    for g in [0.88, 0.74, 0.60, 0.46] {
        ui.painter().circle_stroke(
            center,
            r * g,
            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
        );
    }
    ui.painter().circle_filled(center, r * 0.30, accent);
    ui.painter().circle_filled(center, r * 0.08, Color32::from_rgb(14, 14, 18));

    ui.painter().text(
        egui::pos2(rect.center().x, rect.bottom() - 18.0),
        egui::Align2::CENTER_CENTER,
        title.chars().take(20).collect::<String>(),
        egui::FontId::proportional(11.5),
        Color32::from_rgb(235, 235, 240),
    );
}

fn draw_waveform(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    bars: &[f32],
    progress: f32,
) -> Option<f32> {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::click_and_drag());
    let count = if bars.is_empty() { 44 } else { bars.len() };
    let step = width / count as f32;
    let bar_w = (step * 0.56).max(2.0);
    let filled = (progress.clamp(0.0, 1.0) * count as f32) as usize;
    let dim = Color32::from_rgba_unmultiplied(255, 255, 255, 65);

    for i in 0..count {
        let amp = bars.get(i).copied().unwrap_or(0.5);
        let h = (amp * height).max(4.0);
        let x = rect.left() + i as f32 * step + (step - bar_w) * 0.5;
        let bar = egui::Rect::from_min_size(
            egui::pos2(x, rect.center().y - h * 0.5),
            Vec2::new(bar_w, h),
        );
        ui.painter().rect_filled(
            bar,
            Rounding::same(bar_w * 0.5),
            if i <= filled { TEXT_PRIMARY } else { dim },
        );
    }

    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            return Some(((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
        }
    }
    None
}

fn draw_play_button(ui: &mut egui::Ui, is_playing: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(50.0, 50.0), egui::Sense::click());
    let c = rect.center();
    // Subtle outer glow ring
    ui.painter().circle_filled(
        c,
        28.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, if resp.hovered() { 34 } else { 18 }),
    );
    ui.painter().circle_filled(c, 24.0, Color32::WHITE);

    let icon_color = Color32::from_rgb(10, 10, 12);
    if is_playing {
        // Vector Pause bars (never renders as missing glyph box)
        let left_bar = egui::Rect::from_min_size(egui::pos2(c.x - 6.5, c.y - 8.5), Vec2::new(4.5, 17.0));
        let right_bar = egui::Rect::from_min_size(egui::pos2(c.x + 2.0, c.y - 8.5), Vec2::new(4.5, 17.0));
        ui.painter().rect_filled(left_bar, Rounding::same(1.5), icon_color);
        ui.painter().rect_filled(right_bar, Rounding::same(1.5), icon_color);
    } else {
        // Vector Play triangle
        let pts = vec![
            egui::pos2(c.x - 5.5, c.y - 9.0),
            egui::pos2(c.x - 5.5, c.y + 9.0),
            egui::pos2(c.x + 9.5, c.y),
        ];
        ui.painter().add(egui::Shape::convex_polygon(pts, icon_color, Stroke::NONE));
    }

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn fmt_time(secs: f32) -> String {
    let s = secs.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

use crate::duplicates::{self, DuplicateGroup};
use crate::organizer::{self, MovePlan};
use crate::scanner::{self, DiskInfo, ScanProgress, StorageReport};
use eframe::egui::{self, Color32, Margin, RichText, Rounding, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

// Strict matte-black obsidian palette (solid RGB only — no invalid premultiplied alpha)
const BG_ROOT: Color32 = Color32::from_rgb(10, 10, 10);       // #0A0A0A
const BG_PANEL: Color32 = Color32::from_rgb(18, 18, 18);      // #121212
const BG_CARD: Color32 = Color32::from_rgb(24, 24, 24);       // #181818
const BG_CARD_HOVER: Color32 = Color32::from_rgb(32, 32, 34); // #202022
const BG_STRIPE: Color32 = Color32::from_rgb(20, 20, 22);     // #141416
const BG_ACTIVE: Color32 = Color32::from_rgb(26, 38, 50);     // subtle cool-blue tint
const BORDER: Color32 = Color32::from_rgb(38, 38, 38);        // #262626
const BORDER_HOVER: Color32 = Color32::from_rgb(64, 64, 68);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(245, 245, 245); // #F5F5F5
const TEXT_MUTED: Color32 = Color32::from_rgb(158, 158, 158);   // #9E9E9E
const ACCENT: Color32 = Color32::from_rgb(125, 211, 252);       // #7DD3FC
const ACCENT_WARN: Color32 = Color32::from_rgb(248, 113, 113);

#[derive(PartialEq, Clone, Copy)]
enum RailView {
    Home,
    Explorer,
    Transfers,
    Analytics,
}

#[derive(PartialEq, Clone, Copy)]
enum SidebarMode {
    Folders,
    Tags,
}

#[derive(PartialEq, Clone, Copy)]
enum ViewMode {
    Grid,
    Details,
}

#[derive(PartialEq, Clone, Copy)]
enum SortField {
    Name,
    Modified,
    Type,
    Size,
}

#[derive(PartialEq, Clone, Copy)]
enum AnalyticsTab {
    Storage,
    Duplicates,
    EmptyFolders,
    Organize,
}

#[derive(Clone, Debug)]
struct DirItem {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size_bytes: u64,
    modified_secs: u64,
    file_type: String,
    child_count: usize,
    ext_badges: Vec<String>,
}

#[derive(Clone, Debug)]
struct ClipboardOp {
    paths: Vec<PathBuf>,
    is_cut: bool,
}

#[derive(Clone, Debug)]
struct TransferLog {
    label: String,
    status: String,
}

#[derive(Clone, Debug)]
enum UndoAction {
    Rename { from: PathBuf, to: PathBuf },
    Move { from: PathBuf, to: PathBuf },
}

enum ScanResult {
    Progress(ScanProgress),
    Storage(StorageReport),
    Duplicates(Vec<DuplicateGroup>),
    EmptyFolders(Vec<PathBuf>),
}

pub struct FileManagerApp {
    // Shell state
    rail_view: RailView,
    sidebar_open: bool,
    sidebar_mode: SidebarMode,
    view_mode: ViewMode,
    sort_field: SortField,
    sort_asc: bool,
    analytics_tab: AnalyticsTab,

    // Navigation state
    current_path: String,
    path_input: String,
    history_back: Vec<String>,
    history_forward: Vec<String>,
    search_query: String,

    // Data
    disks: Vec<DiskInfo>,
    quick_access: Vec<(String, PathBuf)>,
    dir_items: Vec<DirItem>,
    selected_paths: HashSet<PathBuf>,
    last_selected: Option<PathBuf>,
    tags: HashMap<PathBuf, Vec<String>>,
    clipboard: Option<ClipboardOp>,
    transfer_logs: Vec<TransferLog>,
    undo_stack: Vec<UndoAction>,

    // Dialog / inline state
    show_new_folder: bool,
    new_folder_name: String,
    rename_target: Option<PathBuf>,
    rename_buffer: String,
    confirm_delete: Option<Vec<PathBuf>>,
    properties_target: Option<PathBuf>,
    properties_stats: Option<(PathBuf, u64, usize, usize, bool)>,

    // Analytics / scanner state
    storage_report: Option<StorageReport>,
    duplicates: Option<Vec<DuplicateGroup>>,
    empty_folders: Option<Vec<PathBuf>>,
    organize_plan: Vec<MovePlan>,
    show_extensions: bool,
    analytics_ext_filter: String,
    scanning: bool,
    scan_progress: Option<ScanProgress>,
    receiver: Option<Receiver<ScanResult>>,
    status_message: String,
}

impl FileManagerApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_matte_theme(&cc.egui_ctx);

        let disks = scanner::get_disks();
        let home = std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string());
        let quick_access = build_quick_access(&home);

        let mut app = Self {
            rail_view: RailView::Explorer,
            sidebar_open: true,
            sidebar_mode: SidebarMode::Folders,
            view_mode: ViewMode::Details,
            sort_field: SortField::Name,
            sort_asc: true,
            analytics_tab: AnalyticsTab::Storage,

            current_path: home.clone(),
            path_input: home,
            history_back: Vec::new(),
            history_forward: Vec::new(),
            search_query: String::new(),

            disks,
            quick_access,
            dir_items: Vec::new(),
            selected_paths: HashSet::new(),
            last_selected: None,
            tags: HashMap::new(),
            clipboard: None,
            transfer_logs: Vec::new(),
            undo_stack: Vec::new(),

            show_new_folder: false,
            new_folder_name: String::new(),
            rename_target: None,
            rename_buffer: String::new(),
            confirm_delete: None,
            properties_target: None,
            properties_stats: None,

            storage_report: None,
            duplicates: None,
            empty_folders: None,
            organize_plan: Vec::new(),
            show_extensions: false,
            analytics_ext_filter: String::new(),
            scanning: false,
            scan_progress: None,
            receiver: None,
            status_message: "Ready".to_string(),
        };
        app.reload_dir();
        app
    }

    fn reload_dir(&mut self) {
        let path = PathBuf::from(self.current_path.trim());
        self.dir_items = read_directory(&path);
        self.sort_items();
        self.selected_paths.clear();
        let count = self.dir_items.len();
        self.status_message = format!("{} item(s) in {}", count, path.display());
    }

    fn sort_items(&mut self) {
        let asc = self.sort_asc;
        let field = self.sort_field;
        self.dir_items.sort_by(|a, b| {
            // Folders always come first
            let dir_cmp = b.is_dir.cmp(&a.is_dir);
            if dir_cmp != std::cmp::Ordering::Equal {
                return dir_cmp;
            }
            let ord = match field {
                SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortField::Modified => a.modified_secs.cmp(&b.modified_secs),
                SortField::Type => a.file_type.to_lowercase().cmp(&b.file_type.to_lowercase()),
                SortField::Size => a.size_bytes.cmp(&b.size_bytes),
            };
            if asc { ord } else { ord.reverse() }
        });
    }

    fn navigate_to(&mut self, path: PathBuf, record_history: bool) {
        let next = path.to_string_lossy().to_string();
        if next.is_empty() {
            return;
        }
        if record_history && next != self.current_path {
            self.history_back.push(self.current_path.clone());
            self.history_forward.clear();
        }
        self.current_path = next.clone();
        self.path_input = next;
        self.search_query.clear();
        self.reload_dir();
        if self.rail_view == RailView::Analytics && self.analytics_tab == AnalyticsTab::Storage {
            self.start_scan(AnalyticsTab::Storage);
        }
    }

    fn go_back(&mut self) {
        if let Some(prev) = self.history_back.pop() {
            self.history_forward.push(self.current_path.clone());
            self.current_path = prev.clone();
            self.path_input = prev;
            self.reload_dir();
            if self.rail_view == RailView::Analytics && self.analytics_tab == AnalyticsTab::Storage
            {
                self.start_scan(AnalyticsTab::Storage);
            }
        }
    }

    fn go_forward(&mut self) {
        if let Some(next) = self.history_forward.pop() {
            self.history_back.push(self.current_path.clone());
            self.current_path = next.clone();
            self.path_input = next;
            self.reload_dir();
        }
    }

    fn go_up(&mut self) {
        let cur = PathBuf::from(&self.current_path);
        if let Some(parent) = cur.parent() {
            let p = parent.to_path_buf();
            if p != cur {
                self.navigate_to(p, true);
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let wants_text = ctx.wants_keyboard_input();
        if wants_text {
            return;
        }
        let mut go_back = false;
        let mut go_forward = false;
        let mut go_up = false;
        let mut do_undo = false;
        let mut do_rename = false;
        let mut do_copy = false;
        let mut do_cut = false;
        let mut do_paste = false;
        let mut do_delete = false;

        ctx.input(|i| {
            if i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft) {
                go_back = true;
            }
            if i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight) {
                go_forward = true;
            }
            if (i.modifiers.alt && i.key_pressed(egui::Key::ArrowUp))
                || i.key_pressed(egui::Key::Backspace)
            {
                go_up = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Z) {
                do_undo = true;
            }
            if i.key_pressed(egui::Key::F2) {
                do_rename = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::C) {
                do_copy = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::X) {
                do_cut = true;
            }
            if i.modifiers.ctrl && i.key_pressed(egui::Key::V) {
                do_paste = true;
            }
            if i.key_pressed(egui::Key::Delete) {
                do_delete = true;
            }
        });

        if go_back {
            self.go_back();
        }
        if go_forward {
            self.go_forward();
        }
        if go_up {
            self.go_up();
        }
        if do_undo {
            self.undo_last();
        }
        if do_rename {
            if let Some(p) = self.last_selected.clone() {
                self.rename_buffer = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                self.rename_target = Some(p);
            }
        }
        if do_copy && !self.selected_paths.is_empty() {
            let paths: Vec<_> = self.selected_paths.iter().cloned().collect();
            self.status_message = format!("Copied {} item(s)", paths.len());
            self.clipboard = Some(ClipboardOp { paths, is_cut: false });
        }
        if do_cut && !self.selected_paths.is_empty() {
            let paths: Vec<_> = self.selected_paths.iter().cloned().collect();
            self.status_message = format!("Cut {} item(s)", paths.len());
            self.clipboard = Some(ClipboardOp { paths, is_cut: true });
        }
        if do_paste {
            self.paste_clipboard();
        }
        if do_delete && !self.selected_paths.is_empty() {
            let paths: Vec<_> = self.selected_paths.iter().cloned().collect();
            self.confirm_delete = Some(paths);
        }
    }

    fn paste_clipboard(&mut self) {
        let op = match self.clipboard.clone() {
            Some(c) => c,
            None => return,
        };
        let dest_dir = PathBuf::from(&self.current_path);
        let mut done = 0usize;
        for src in &op.paths {
            let name = match src.file_name() {
                Some(n) => n,
                None => continue,
            };
            let dst = unique_path(&dest_dir, name);
            let res = if op.is_cut {
                fs::rename(src, &dst).or_else(|_| copy_recursive(src, &dst).and_then(|_| remove_recursive(src)))
            } else {
                copy_recursive(src, &dst)
            };
            match res {
                Ok(()) => {
                    done += 1;
                    if op.is_cut {
                        self.undo_stack.push(UndoAction::Move {
                            from: src.clone(),
                            to: dst.clone(),
                        });
                    }
                    self.transfer_logs.push(TransferLog {
                        label: format!("{} -> {}", src.display(), dst.display()),
                        status: if op.is_cut { "Moved".to_string() } else { "Copied".to_string() },
                    });
                }
                Err(e) => {
                    self.transfer_logs.push(TransferLog {
                        label: format!("{}", src.display()),
                        status: format!("Error: {}", e),
                    });
                }
            }
        }
        if op.is_cut {
            self.clipboard = None;
        }
        self.reload_dir();
        self.status_message = format!("Pasted {} item(s)", done);
    }

    fn undo_last(&mut self) {
        if let Some(action) = self.undo_stack.pop() {
            let res = match &action {
                UndoAction::Rename { from, to } => fs::rename(to, from),
                UndoAction::Move { from, to } => fs::rename(to, from),
            };
            match res {
                Ok(()) => {
                    self.status_message = "Undid last operation.".to_string();
                    self.reload_dir();
                }
                Err(e) => {
                    self.status_message = format!("Undo failed: {}", e);
                }
            }
        } else {
            self.status_message = "Nothing to undo.".to_string();
        }
    }

    fn move_item_to_dialog(&mut self, src: &Path) {
        let dest_dir = match rfd::FileDialog::new().pick_folder() {
            Some(d) => d,
            None => return,
        };
        let name = match src.file_name() {
            Some(n) => n,
            None => return,
        };
        let dst = unique_path(&dest_dir, name);
        let res = fs::rename(src, &dst)
            .or_else(|_| copy_recursive(src, &dst).and_then(|_| remove_recursive(src)));
        match res {
            Ok(()) => {
                self.undo_stack.push(UndoAction::Move {
                    from: src.to_path_buf(),
                    to: dst.clone(),
                });
                self.transfer_logs.push(TransferLog {
                    label: format!("{} -> {}", src.display(), dst.display()),
                    status: "Moved".to_string(),
                });
                self.status_message = format!("Moved to {}", dst.display());
                self.reload_dir();
            }
            Err(e) => {
                self.status_message = format!("Move failed: {}", e);
            }
        }
    }

    fn start_scan(&mut self, kind: AnalyticsTab) {
        let path = PathBuf::from(self.current_path.trim());
        if !path.exists() || !path.is_dir() {
            self.status_message = "Please enter a valid folder path.".to_string();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        self.scanning = true;

        match kind {
            AnalyticsTab::Storage => {
                self.storage_report = None;
                self.scan_progress = Some(ScanProgress {
                    total_bytes: 0,
                    total_files: 0,
                    total_folders: 0,
                    current_path: path.to_string_lossy().to_string(),
                });
                self.status_message = format!("Scanning {}...", path.display());
                thread::spawn(move || {
                    let tx_prog = tx.clone();
                    let report = scanner::scan_storage_with_progress(&path, move |p| {
                        let _ = tx_prog.send(ScanResult::Progress(p));
                    });
                    let _ = tx.send(ScanResult::Storage(report));
                });
            }
            AnalyticsTab::Duplicates => {
                self.duplicates = None;
                self.status_message = format!("Scanning duplicates in {}...", path.display());
                thread::spawn(move || {
                    let _ = tx.send(ScanResult::Duplicates(duplicates::find_duplicates(&path)));
                });
            }
            AnalyticsTab::EmptyFolders => {
                self.empty_folders = None;
                self.status_message = format!("Scanning empty folders in {}...", path.display());
                thread::spawn(move || {
                    let _ = tx.send(ScanResult::EmptyFolders(duplicates::find_empty_folders(&path)));
                });
            }
            AnalyticsTab::Organize => {
                self.scanning = false;
                self.receiver = None;
                self.organize_plan = organizer::build_organize_plan(&path);
                self.status_message = format!("{} item(s) ready to organize.", self.organize_plan.len());
            }
        }
    }

    fn poll_scan(&mut self) {
        let mut finished = false;
        if let Some(rx) = &self.receiver {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ScanResult::Progress(p) => {
                        self.status_message = format!(
                            "Scanning: {}  |  {} files  |  {} folders",
                            scanner::format_bytes(p.total_bytes),
                            p.total_files,
                            p.total_folders
                        );
                        self.scan_progress = Some(p);
                    }
                    ScanResult::Storage(report) => {
                        self.status_message = format!(
                            "{} files  |  {}  |  {} folders",
                            report.total_files,
                            scanner::format_bytes(report.total_bytes),
                            report.total_folders
                        );
                        self.storage_report = Some(report);
                        self.scan_progress = None;
                        finished = true;
                    }
                    ScanResult::Duplicates(groups) => {
                        let wasted: u64 = groups.iter().map(|g| g.wasted_bytes()).sum();
                        self.status_message = format!(
                            "{} duplicate group(s)  |  {} reclaimable",
                            groups.len(),
                            scanner::format_bytes(wasted)
                        );
                        self.duplicates = Some(groups);
                        finished = true;
                    }
                    ScanResult::EmptyFolders(folders) => {
                        self.status_message = format!("{} empty folder(s) found", folders.len());
                        self.empty_folders = Some(folders);
                        finished = true;
                    }
                }
            }
        }
        if finished {
            self.scanning = false;
            self.receiver = None;
        }
    }

    fn draw_icon_rail(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(6.0);
            // App emblem
            let (rect, _) = ui.allocate_exact_size(Vec2::new(32.0, 32.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, Rounding::same(8.0), BG_CARD);
            ui.painter().rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, BORDER));
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "R",
                egui::FontId::monospace(15.0),
                ACCENT,
            );
            ui.add_space(16.0);

            if rail_btn(ui, "H", "Home / Drives", self.rail_view == RailView::Home) {
                self.rail_view = RailView::Home;
            }
            ui.add_space(6.0);
            if rail_btn(ui, "E", "Explorer", self.rail_view == RailView::Explorer) {
                self.rail_view = RailView::Explorer;
            }
            ui.add_space(6.0);
            if rail_btn(ui, "T", "Transfers & Undo", self.rail_view == RailView::Transfers) {
                self.rail_view = RailView::Transfers;
            }
            ui.add_space(6.0);
            if rail_btn(ui, "A", "Storage Analytics", self.rail_view == RailView::Analytics) {
                self.rail_view = RailView::Analytics;
            }
        });
    }

    fn draw_sidebar(&mut self, ui: &mut egui::Ui) {
        let mut clicked_path: Option<PathBuf> = None;

        ui.horizontal(|ui| {
            let root_name = Path::new(&self.current_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "This PC".to_string());
            ui.label(RichText::new(root_name).strong().size(13.5).color(TEXT_PRIMARY));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("×").on_hover_text("Collapse sidebar").clicked() {
                    self.sidebar_open = false;
                }
                if ui.small_button("+").on_hover_text("New Folder").clicked() {
                    self.show_new_folder = true;
                    self.new_folder_name.clear();
                }
            });
        });
        ui.add_space(6.0);

        // Live Search bar
        ui.add(
            egui::TextEdit::singleline(&mut self.search_query)
                .hint_text("Search...")
                .desired_width(f32::INFINITY)
                .margin(Vec2::new(8.0, 5.0)),
        );
        ui.add_space(8.0);

        // Segmented pill toggle: Folders | Tags
        egui::Frame::none()
            .fill(BG_ROOT)
            .stroke(Stroke::new(1.0_f32, BORDER))
            .rounding(Rounding::same(6.0))
            .inner_margin(Margin::same(3.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let half = (ui.available_width() - 4.0) * 0.5;
                    let f_sel = self.sidebar_mode == SidebarMode::Folders;
                    let t_sel = self.sidebar_mode == SidebarMode::Tags;
                    if pill_btn(ui, "Folders", half, f_sel) {
                        self.sidebar_mode = SidebarMode::Folders;
                    }
                    if pill_btn(ui, "Tags", half, t_sel) {
                        self.sidebar_mode = SidebarMode::Tags;
                    }
                });
            });

        ui.add_space(10.0);

        egui::ScrollArea::vertical()
            .id_salt("sidebar_tree")
            .show(ui, |ui| match self.sidebar_mode {
                SidebarMode::Folders => {
                    tree_section(ui, "QUICK ACCESS");
                    for (label, path) in &self.quick_access {
                        let count = quick_entry_count(path);
                        let sel = self
                            .current_path
                            .eq_ignore_ascii_case(&path.to_string_lossy());
                        if tree_row(ui, label, count, sel, 0) {
                            clicked_path = Some(path.clone());
                        }
                    }

                    ui.add_space(10.0);
                    tree_section(ui, "DRIVES");
                    for disk in &self.disks {
                        let label = format!(
                            "{} ({})",
                            disk.name,
                            disk.mount_point.trim_end_matches('\\')
                        );
                        let p = PathBuf::from(&disk.mount_point);
                        let sel = self.current_path.eq_ignore_ascii_case(&disk.mount_point);
                        let free_pct = if disk.total_bytes > 0 {
                            ((disk.available_bytes as f64 / disk.total_bytes as f64) * 100.0)
                                .round() as usize
                        } else {
                            0
                        };
                        if tree_row_badge(ui, &label, &format!("{}%", free_pct), sel, 0) {
                            clicked_path = Some(p);
                        }
                    }

                    ui.add_space(10.0);
                    tree_section(ui, "SUBFOLDERS");
                    for item in self.dir_items.iter().filter(|i| i.is_dir).take(30) {
                        if tree_row(ui, &item.name, item.child_count, false, 1) {
                            clicked_path = Some(item.path.clone());
                        }
                    }
                }
                SidebarMode::Tags => {
                    if self.tags.is_empty() {
                        ui.label(
                            RichText::new("No tags yet. Right-click a file or folder to add tags.")
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    } else {
                        let mut grouped: HashMap<String, usize> = HashMap::new();
                        for list in self.tags.values() {
                            for tag in list {
                                *grouped.entry(tag.clone()).or_insert(0) += 1;
                            }
                        }
                        for (tag, count) in grouped {
                            let _ = tree_row(ui, &tag, count, false, 0);
                        }
                    }
                }
            });

        if let Some(p) = clicked_path {
            if self.rail_view != RailView::Analytics {
                self.rail_view = RailView::Explorer;
            }
            self.navigate_to(p, true);
        }
    }

    fn draw_home_dashboard(&mut self, ui: &mut egui::Ui) {
        let mut clicked_path: Option<PathBuf> = None;

        egui::ScrollArea::vertical()
            .id_salt("home_scroll")
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Drives Dashboard")
                        .strong()
                        .size(18.0)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Live capacity telemetry for connected drives.")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(14.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                    for disk in &self.disks {
                        let ratio = if disk.total_bytes > 0 {
                            disk.used_bytes as f32 / disk.total_bytes as f32
                        } else {
                            0.0
                        };
                        let free_pct = (1.0 - ratio).max(0.0) * 100.0;
                        let color = if ratio >= 0.9 { ACCENT_WARN } else { ACCENT };
                        let card = card_frame(Margin::same(16.0)).show(ui, |ui| {
                            ui.vertical(|ui| {
                                ui.set_width(280.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({})",
                                            disk.name,
                                            disk.mount_point.trim_end_matches('\\')
                                        ))
                                        .strong()
                                        .size(13.5)
                                        .color(TEXT_PRIMARY),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!("{:.0}%", ratio * 100.0))
                                                    .monospace()
                                                    .size(13.0)
                                                    .color(color),
                                            );
                                        },
                                    );
                                });
                                ui.add_space(10.0);
                                draw_dot_grid(ui, 280.0, 3, ratio, color);
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!(
                                            "{} used / {}",
                                            scanner::format_bytes(disk.used_bytes),
                                            scanner::format_bytes(disk.total_bytes)
                                        ))
                                        .monospace()
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!("{:.0}% free", free_pct))
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(TEXT_PRIMARY),
                                            );
                                        },
                                    );
                                });
                            });
                        });
                        let resp = ui.interact(
                            card.response.rect,
                            ui.id().with(&disk.mount_point),
                            egui::Sense::click(),
                        );
                        if resp.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            clicked_path = Some(PathBuf::from(&disk.mount_point));
                        }
                    }
                });

                ui.add_space(20.0);
                ui.label(
                    RichText::new("Quick Access")
                        .strong()
                        .size(14.0)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                    for (label, path) in &self.quick_access {
                        let count = quick_entry_count(path);
                        let badges = folder_ext_badges(path);
                        if draw_folder_card(ui, label, count, &badges, false).clicked() {
                            clicked_path = Some(path.clone());
                        }
                    }
                });
            });

        if let Some(p) = clicked_path {
            if self.rail_view != RailView::Analytics {
                self.rail_view = RailView::Explorer;
            }
            self.navigate_to(p, true);
        }
    }

    fn draw_explorer_workspace(&mut self, ui: &mut egui::Ui) {
        let query = self.search_query.trim().to_lowercase();
        let filtered: Vec<DirItem> = self
            .dir_items
            .iter()
            .filter(|i| query.is_empty() || i.name.to_lowercase().contains(&query))
            .cloned()
            .collect();

        let folders: Vec<&DirItem> = filtered.iter().filter(|i| i.is_dir).collect();
        let files: Vec<&DirItem> = filtered.iter().filter(|i| !i.is_dir).collect();

        let mut nav_target: Option<PathBuf> = None;
        let mut open_target: Option<PathBuf> = None;
        let mut click_select: Option<(PathBuf, bool)> = None;
        let mut ctx_action: Option<(&'static str, PathBuf)> = None;

        egui::ScrollArea::vertical()
            .id_salt("explorer_scroll")
            .show(ui, |ui| {
                // Folders Row
                if !folders.is_empty() {
                    ui.label(
                        RichText::new("Folders")
                            .strong()
                            .size(13.5)
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                        for folder in &folders {
                            let selected = self.selected_paths.contains(&folder.path);
                        let resp = draw_folder_card(
                            ui,
                            &folder.name,
                            folder.child_count,
                            &folder.ext_badges,
                            selected,
                        );
                        if resp.clicked() {
                            nav_target = Some(folder.path.clone());
                        }
                        item_context_menu(&resp, &folder.path, &mut ctx_action);
                        }
                    });
                    ui.add_space(18.0);
                }

                // Files Section
                ui.label(
                    RichText::new("Files")
                        .strong()
                        .size(13.5)
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(8.0);

                if files.is_empty() && folders.is_empty() {
                    ui.label(
                        RichText::new("This folder is empty.")
                            .size(12.5)
                            .color(TEXT_MUTED),
                    );
                } else {
                    card_frame(Margin::same(10.0)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match self.view_mode {
                            ViewMode::Details => {
                                // Column header row
                                ui.horizontal(|ui| {
                                    ui.set_height(24.0);
                                    let name_w = (ui.available_width() - 320.0).max(180.0);
                                    if header_btn(ui, "Name", name_w, self.sort_field == SortField::Name) {
                                        self.toggle_sort(SortField::Name);
                                    }
                                    if header_btn(ui, "Date Modified", 140.0, self.sort_field == SortField::Modified) {
                                        self.toggle_sort(SortField::Modified);
                                    }
                                    if header_btn(ui, "Type", 90.0, self.sort_field == SortField::Type) {
                                        self.toggle_sort(SortField::Type);
                                    }
                                    if header_btn(ui, "Size", 80.0, self.sort_field == SortField::Size) {
                                        self.toggle_sort(SortField::Size);
                                    }
                                });
                                ui.separator();

                                for (idx, file) in files.iter().enumerate() {
                                    let is_sel = self.selected_paths.contains(&file.path);
                                    let row_bg = if is_sel {
                                        BG_ACTIVE
                                    } else if idx % 2 == 1 {
                                        BG_STRIPE
                                    } else {
                                        Color32::TRANSPARENT
                                    };
                                    let row = egui::Frame::none()
                                        .fill(row_bg)
                                        .rounding(Rounding::same(4.0))
                                        .inner_margin(Margin::symmetric(8.0, 5.0))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                let name_w = (ui.available_width() - 320.0).max(180.0);
                                                ui.allocate_ui(Vec2::new(name_w, 18.0), |ui| {
                                                    ui.label(
                                                        RichText::new(&file.name)
                                                            .size(12.5)
                                                            .color(TEXT_PRIMARY),
                                                    );
                                                });
                                                ui.allocate_ui(Vec2::new(140.0, 18.0), |ui| {
                                                    ui.label(
                                                        RichText::new(format_timestamp(file.modified_secs))
                                                            .monospace()
                                                            .size(11.0)
                                                            .color(TEXT_MUTED),
                                                    );
                                                });
                                                ui.allocate_ui(Vec2::new(90.0, 18.0), |ui| {
                                                    ui.label(
                                                        RichText::new(&file.file_type)
                                                            .size(11.5)
                                                            .color(TEXT_MUTED),
                                                    );
                                                });
                                                ui.allocate_ui(Vec2::new(80.0, 18.0), |ui| {
                                                    ui.label(
                                                        RichText::new(scanner::format_bytes(file.size_bytes))
                                                            .monospace()
                                                            .size(11.5)
                                                            .color(TEXT_PRIMARY),
                                                    );
                                                });
                                            });
                                        });
                                    let resp = ui.interact(
                                        row.response.rect,
                                        ui.id().with(&file.path),
                                        egui::Sense::click(),
                                    );
                                    if resp.clicked() {
                                        let ctrl = ui.input(|i| i.modifiers.ctrl);
                                        click_select = Some((file.path.clone(), ctrl));
                                    }
                                    if resp.double_clicked() {
                                        open_target = Some(file.path.clone());
                                    }
                                    item_context_menu(&resp, &file.path, &mut ctx_action);
                                }
                            }
                            ViewMode::Grid => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                                    for file in &files {
                                        let is_sel = self.selected_paths.contains(&file.path);
                                        let frame = egui::Frame::none()
                                            .fill(if is_sel { BG_ACTIVE } else { BG_CARD })
                                            .stroke(Stroke::new(
                                                1.0_f32,
                                                if is_sel { ACCENT } else { BORDER },
                                            ))
                                            .rounding(Rounding::same(8.0))
                                            .inner_margin(Margin::same(10.0))
                                            .show(ui, |ui| {
                                                ui.vertical(|ui| {
                                                    ui.set_width(150.0);
                                                    ui.set_height(56.0);
                                                    ui.label(
                                                        RichText::new(&file.file_type)
                                                            .monospace()
                                                            .size(10.0)
                                                            .color(ACCENT),
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.label(
                                                        RichText::new(&file.name)
                                                            .size(12.0)
                                                            .color(TEXT_PRIMARY),
                                                    );
                                                    ui.label(
                                                        RichText::new(scanner::format_bytes(file.size_bytes))
                                                            .monospace()
                                                            .size(10.5)
                                                            .color(TEXT_MUTED),
                                                    );
                                                });
                                            });
                                        let resp = ui.interact(
                                            frame.response.rect,
                                            ui.id().with(&file.path),
                                            egui::Sense::click(),
                                        );
                                        if resp.double_clicked() {
                                            open_target = Some(file.path.clone());
                                        }
                                        item_context_menu(&resp, &file.path, &mut ctx_action);
                                    }
                                });
                            }
                        }
                    });
                }
            });

        if let Some((path, ctrl)) = click_select {
            if !ctrl {
                self.selected_paths.clear();
            }
            if !self.selected_paths.insert(path.clone()) && ctrl {
                self.selected_paths.remove(&path);
            }
            self.last_selected = Some(path);
        }
        if let Some(p) = nav_target {
            self.navigate_to(p, true);
        }
        if let Some(p) = open_target {
            open_with_default(&p);
        }
        if let Some((action, p)) = ctx_action {
            match action {
                "open" => open_with_default(&p),
                "terminal" => open_in_terminal(&p),
                "reveal" => reveal_in_explorer(&p),
                "copy_path" => {
                    ui.ctx().copy_text(p.to_string_lossy().to_string());
                    self.status_message = "Copied path to clipboard.".to_string();
                }
                "cut" => {
                    self.clipboard = Some(ClipboardOp {
                        paths: vec![p],
                        is_cut: true,
                    });
                    self.status_message = "Cut 1 item.".to_string();
                }
                "copy" => {
                    self.clipboard = Some(ClipboardOp {
                        paths: vec![p],
                        is_cut: false,
                    });
                    self.status_message = "Copied 1 item.".to_string();
                }
                "move" => self.move_item_to_dialog(&p),
                "rename" => {
                    self.rename_buffer = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    self.rename_target = Some(p);
                }
                "props" => {
                    self.properties_stats = Some(compute_properties(&p));
                    self.properties_target = Some(p);
                }
                "delete" => self.confirm_delete = Some(vec![p]),
                _ => {}
            }
        }
    }

    fn toggle_sort(&mut self, field: SortField) {
        if self.sort_field == field {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_field = field;
            self.sort_asc = true;
        }
        self.sort_items();
    }

    fn draw_transfers_view(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Transfers & History")
                    .strong()
                    .size(18.0)
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Undo Last (Ctrl+Z)").clicked() {
                    self.undo_last();
                }
            });
        });
        ui.add_space(12.0);
        if self.transfer_logs.is_empty() {
            ui.label(
                RichText::new("No copy or move operations recorded in this session.")
                    .color(TEXT_MUTED),
            );
        } else {
            card_frame(Margin::same(12.0)).show(ui, |ui| {
                for entry in self.transfer_logs.iter().rev() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&entry.status).monospace().color(ACCENT));
                        ui.label(RichText::new(&entry.label).size(12.0).color(TEXT_PRIMARY));
                    });
                    ui.add_space(4.0);
                }
            });
        }
    }

    fn draw_analytics_view(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Storage Analytics")
                .strong()
                .size(18.0)
                .color(TEXT_PRIMARY),
        );
        ui.add_space(2.0);
        ui.label(
            RichText::new("Filter by extension, inspect folder sizes, and bulk-delete files.")
                .size(12.0)
                .color(TEXT_MUTED),
        );
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.analytics_tab, AnalyticsTab::Storage, "Storage");
            ui.selectable_value(&mut self.analytics_tab, AnalyticsTab::Duplicates, "Duplicates");
            ui.selectable_value(&mut self.analytics_tab, AnalyticsTab::EmptyFolders, "Empty Folders");
            ui.selectable_value(&mut self.analytics_tab, AnalyticsTab::Organize, "Organize");
            ui.separator();
            if ui
                .add_enabled(!self.scanning, egui::Button::new("Run Scan"))
                .clicked()
            {
                self.start_scan(self.analytics_tab);
            }
            if self.analytics_tab == AnalyticsTab::Storage && self.storage_report.is_some() {
                ui.checkbox(&mut self.show_extensions, "By extension");
                if !self.selected_paths.is_empty() {
                    ui.separator();
                    let count = self.selected_paths.len();
                    if ui
                        .button(
                            RichText::new(format!("Delete Selected ({})", count))
                                .color(ACCENT_WARN),
                        )
                        .clicked()
                    {
                        let targets: Vec<_> = self.selected_paths.iter().cloned().collect();
                        self.confirm_delete = Some(targets);
                    }
                    if ui.button("Clear").clicked() {
                        self.selected_paths.clear();
                    }
                }
            }
        });
        ui.add_space(10.0);

        if let Some(p) = &self.scan_progress {
            egui::Frame::none()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, ACCENT))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(12.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(format!(
                                "Scanning live: {}  |  {} files  |  {} folders",
                                scanner::format_bytes(p.total_bytes),
                                p.total_files,
                                p.total_folders
                            ))
                            .monospace()
                            .color(TEXT_PRIMARY),
                        );
                    });
                    ui.label(RichText::new(&p.current_path).size(11.0).color(TEXT_MUTED));
                });
            ui.add_space(10.0);
        }

        let mut nav_path: Option<PathBuf> = None;
        let mut nav_back = false;
        let mut ctx_action: Option<(&'static str, PathBuf)> = None;
        egui::ScrollArea::vertical()
            .id_salt("analytics_scroll")
            .show(ui, |ui| match self.analytics_tab {
                AnalyticsTab::Storage => {
                    if let Some(report) = &self.storage_report {
                        let total = report.total_bytes.max(1) as f32;

                        // Summary dot-matrix cards (matching H dashboard style)
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                            card_frame(Margin::same(12.0)).show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(180.0);
                                    ui.label(RichText::new("TOTAL SIZE").size(10.0).color(TEXT_MUTED).strong());
                                    ui.label(RichText::new(scanner::format_bytes(report.total_bytes)).monospace().size(16.0).color(ACCENT));
                                });
                            });
                            card_frame(Margin::same(12.0)).show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(140.0);
                                    ui.label(RichText::new("FILES").size(10.0).color(TEXT_MUTED).strong());
                                    ui.label(RichText::new(report.total_files.to_string()).monospace().size(16.0).color(TEXT_PRIMARY));
                                });
                            });
                            card_frame(Margin::same(12.0)).show(ui, |ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(140.0);
                                    ui.label(RichText::new("FOLDERS").size(10.0).color(TEXT_MUTED).strong());
                                    ui.label(RichText::new(report.total_folders.to_string()).monospace().size(16.0).color(TEXT_PRIMARY));
                                });
                            });
                        });
                        ui.add_space(10.0);

                        // Extension filter chips + Select all visible
                        if !self.show_extensions {
                            let top_exts: Vec<String> = report
                                .extensions
                                .iter()
                                .take(8)
                                .map(|e| e.extension.clone())
                                .collect();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Filter:").size(11.5).color(TEXT_MUTED));
                                if ui
                                    .selectable_label(self.analytics_ext_filter.is_empty(), "All")
                                    .clicked()
                                {
                                    self.analytics_ext_filter.clear();
                                }
                                for ext in &top_exts {
                                    let active = self.analytics_ext_filter.eq_ignore_ascii_case(ext);
                                    if ui.selectable_label(active, ext).clicked() {
                                        self.analytics_ext_filter = ext.clone();
                                    }
                                }
                                if ui.button("Select all visible").clicked() {
                                    let filter = self.analytics_ext_filter.to_lowercase();
                                    for entry in &report.children {
                                        let matches = filter.is_empty()
                                            || entry.name.to_lowercase().ends_with(&filter);
                                        if matches {
                                            self.selected_paths.insert(entry.path.clone());
                                        }
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }

                        card_frame(Margin::same(12.0)).show(ui, |ui| {
                            if ui
                                .link(RichText::new("_").monospace().strong().color(ACCENT))
                                .on_hover_text("Back to previous directory")
                                .clicked()
                            {
                                nav_back = true;
                            }
                            ui.add_space(4.0);
                            if self.show_extensions {
                                for ext in &report.extensions {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&ext.extension).monospace().color(TEXT_PRIMARY));
                                        ui.label(RichText::new(format!("{} files", ext.count)).color(TEXT_MUTED));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            ui.label(RichText::new(scanner::format_bytes(ext.size_bytes)).monospace().color(ACCENT));
                                        });
                                    });
                                    ui.add_space(3.0);
                                }
                            } else {
                                let filter = self.analytics_ext_filter.to_lowercase();
                                for entry in &report.children {
                                    if !filter.is_empty() && !entry.name.to_lowercase().ends_with(&filter) {
                                        continue;
                                    }
                                    let pct = entry.size_bytes as f32 / total;
                                    ui.horizontal(|ui| {
                                        let mut checked = self.selected_paths.contains(&entry.path);
                                        if ui.checkbox(&mut checked, "").changed() {
                                            if checked {
                                                self.selected_paths.insert(entry.path.clone());
                                            } else {
                                                self.selected_paths.remove(&entry.path);
                                            }
                                        }
                                        let resp = if entry.is_dir {
                                            ui.link(RichText::new(&entry.name).color(TEXT_PRIMARY))
                                        } else {
                                            ui.label(&entry.name)
                                        };
                                        if entry.is_dir && resp.clicked() {
                                            nav_path = Some(entry.path.clone());
                                        }
                                        item_context_menu(&resp, &entry.path, &mut ctx_action);

                                        let right_block_w = 185.0;
                                        let avail = (ui.available_width() - right_block_w).max(0.0);
                                        if avail > 16.0 {
                                            let (dash_rect, _) = ui.allocate_exact_size(
                                                Vec2::new(avail, 16.0),
                                                egui::Sense::hover(),
                                            );
                                            let y = dash_rect.center().y + 2.0;
                                            let mut x = dash_rect.left() + 6.0;
                                            let end = dash_rect.right() - 8.0;
                                            let dash_color = Color32::from_rgb(62, 62, 68);
                                            while x + 4.0 < end {
                                                ui.painter().line_segment(
                                                    [egui::pos2(x, y), egui::pos2(x + 4.0, y)],
                                                    Stroke::new(1.0_f32, dash_color),
                                                );
                                                x += 8.0;
                                            }
                                        }

                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            draw_dot_grid(ui, 90.0, 1, pct, ACCENT);
                                            ui.label(RichText::new(scanner::format_bytes(entry.size_bytes)).monospace().color(TEXT_PRIMARY));
                                        });
                                    });
                                    ui.add_space(4.0);
                                }
                            }
                        });
                    } else if !self.scanning {
                        ui.label(RichText::new("Click \"Run Scan\" to analyze storage usage.").color(TEXT_MUTED));
                    }
                }
                AnalyticsTab::Duplicates => {
                    let mut del: Option<PathBuf> = None;
                    if let Some(groups) = &self.duplicates {
                        for (i, g) in groups.iter().enumerate() {
                            card_frame(Margin::same(10.0)).show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Group {}  |  {} wasted",
                                        i + 1,
                                        scanner::format_bytes(g.wasted_bytes())
                                    ))
                                    .monospace()
                                    .color(ACCENT),
                                );
                                for p in &g.paths {
                                    ui.horizontal(|ui| {
                                        if ui.small_button("Delete").clicked() {
                                            del = Some(p.clone());
                                        }
                                        ui.label(p.to_string_lossy().to_string());
                                    });
                                }
                            });
                            ui.add_space(6.0);
                        }
                    } else if !self.scanning {
                        ui.label(RichText::new("Click \"Run Scan\" to find duplicate files.").color(TEXT_MUTED));
                    }
                    if let Some(t) = del {
                        let _ = duplicates::delete_file(&t);
                        if let Some(groups) = &mut self.duplicates {
                            for g in groups.iter_mut() {
                                g.paths.retain(|p| p != &t);
                            }
                            groups.retain(|g| g.paths.len() >= 2);
                        }
                    }
                }
                AnalyticsTab::EmptyFolders => {
                    if let Some(folders) = &self.empty_folders {
                        card_frame(Margin::same(10.0)).show(ui, |ui| {
                            for f in folders {
                                ui.label(f.to_string_lossy().to_string());
                            }
                        });
                    } else if !self.scanning {
                        ui.label(RichText::new("Click \"Run Scan\" to find empty folders.").color(TEXT_MUTED));
                    }
                }
                AnalyticsTab::Organize => {
                    if !self.organize_plan.is_empty() && ui.button("Apply Changes").clicked() {
                        let (moved, errors) = organizer::apply_organize_plan(&self.organize_plan);
                        self.organize_plan.clear();
                        self.status_message = format!("Moved {} file(s), {} error(s).", moved, errors.len());
                    }
                    if self.organize_plan.is_empty() {
                        ui.label(RichText::new("Click \"Run Scan\" to preview organizing files.").color(TEXT_MUTED));
                    } else {
                        card_frame(Margin::same(10.0)).show(ui, |ui| {
                            for plan in &self.organize_plan {
                                ui.label(format!("{} -> {}", plan.category, plan.destination.display()));
                            }
                        });
                    }
                }
            });

        if nav_back {
            if !self.history_back.is_empty() {
                self.go_back();
            } else {
                self.go_up();
            }
        }
        if let Some(p) = nav_path {
            self.navigate_to(p, true);
        }
        if let Some((action, p)) = ctx_action {
            match action {
                "open" => open_with_default(&p),
                "terminal" => open_in_terminal(&p),
                "reveal" => reveal_in_explorer(&p),
                "copy_path" => {
                    ui.ctx().copy_text(p.to_string_lossy().to_string());
                    self.status_message = "Copied path to clipboard.".to_string();
                }
                "cut" => {
                    self.clipboard = Some(ClipboardOp { paths: vec![p], is_cut: true });
                    self.status_message = "Cut 1 item.".to_string();
                }
                "copy" => {
                    self.clipboard = Some(ClipboardOp { paths: vec![p], is_cut: false });
                    self.status_message = "Copied 1 item.".to_string();
                }
                "move" => self.move_item_to_dialog(&p),
                "rename" => {
                    self.rename_buffer = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.rename_target = Some(p);
                }
                "props" => {
                    self.properties_stats = Some(compute_properties(&p));
                    self.properties_target = Some(p);
                }
                "delete" => self.confirm_delete = Some(vec![p]),
                _ => {}
            }
        }
    }

    fn draw_dialogs(&mut self, ctx: &egui::Context) {
        if self.show_new_folder {
            egui::Window::new("New Folder").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.text_edit_singleline(&mut self.new_folder_name);
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        let name = self.new_folder_name.trim();
                        if !name.is_empty() {
                            let target = PathBuf::from(&self.current_path).join(name);
                            match fs::create_dir_all(&target) {
                                Ok(()) => {
                                    self.status_message = format!("Created folder: {}", name);
                                    self.reload_dir();
                                }
                                Err(e) => self.status_message = format!("Error: {}", e),
                            }
                        }
                        self.show_new_folder = false;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_new_folder = false;
                    }
                });
            });
        }

        if let Some(target) = self.rename_target.clone() {
            egui::Window::new("Rename").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.text_edit_singleline(&mut self.rename_buffer);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        let new_name = self.rename_buffer.trim();
                        if !new_name.is_empty() {
                            if let Some(parent) = target.parent() {
                                let dst = parent.join(new_name);
                                match fs::rename(&target, &dst) {
                                    Ok(()) => {
                                        self.undo_stack.push(UndoAction::Rename { from: target.clone(), to: dst });
                                        self.reload_dir();
                                    }
                                    Err(e) => self.status_message = format!("Rename failed: {}", e),
                                }
                            }
                        }
                        self.rename_target = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.rename_target = None;
                    }
                });
            });
        }

            if let Some(targets) = self.confirm_delete.clone() {
            egui::Window::new("Confirm Delete")
                .collapsible(false)
                .resizable(true)
                .min_width(380.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Permanently delete {} item(s)? This cannot be undone.",
                            targets.len()
                        ))
                        .strong()
                        .color(ACCENT_WARN),
                    );
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .id_salt("confirm_delete_list")
                        .max_height(200.0)
                        .show(ui, |ui| {
                            for p in &targets {
                                let kind = if p.is_dir() { "[DIR]" } else { "[FILE]" };
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(kind).monospace().size(11.0).color(ACCENT));
                                    ui.label(RichText::new(p.to_string_lossy().to_string()).size(11.5).color(TEXT_PRIMARY));
                                });
                            }
                        });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Delete").color(ACCENT_WARN)).clicked() {
                            for p in &targets {
                                let _ = remove_recursive(p);
                                self.selected_paths.remove(p);
                            }
                            self.confirm_delete = None;
                            self.reload_dir();
                            if self.rail_view == RailView::Analytics
                                && self.analytics_tab == AnalyticsTab::Storage
                            {
                                self.start_scan(AnalyticsTab::Storage);
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_delete = None;
                        }
                    });
                });
        }

        if let Some(p) = self.properties_target.clone() {
            egui::Window::new("Properties")
                .collapsible(false)
                .resizable(false)
                .min_width(320.0)
                .show(ctx, |ui| {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| p.to_string_lossy().to_string());
                    ui.label(RichText::new(name).strong().size(14.0).color(TEXT_PRIMARY));
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(6.0);

                    let is_dir = p.is_dir();
                    let type_label = if is_dir {
                        "File folder".to_string()
                    } else {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(|s| format!("{} File", s.to_uppercase()))
                            .unwrap_or_else(|| "File".to_string())
                    };
                    let location = p
                        .parent()
                        .map(|par| par.to_string_lossy().to_string())
                        .unwrap_or_else(|| "-".to_string());

                    let (size_bytes, files, folders, readonly) = match &self.properties_stats {
                        Some((sp, sz, fl, fd, ro)) if sp == &p => (*sz, *fl, *fd, *ro),
                        _ => {
                            let st = compute_properties(&p);
                            let vals = (st.1, st.2, st.3, st.4);
                            self.properties_stats = Some(st);
                            vals
                        }
                    };

                    egui::Grid::new("props_grid")
                        .num_columns(2)
                        .spacing([16.0, 6.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Type:").color(TEXT_MUTED));
                            ui.label(type_label);
                            ui.end_row();

                            ui.label(RichText::new("Location:").color(TEXT_MUTED));
                            ui.label(location);
                            ui.end_row();

                            ui.label(RichText::new("Size:").color(TEXT_MUTED));
                            ui.label(format!(
                                "{} ({} bytes)",
                                scanner::format_bytes(size_bytes),
                                size_bytes
                            ));
                            ui.end_row();

                            if is_dir {
                                ui.label(RichText::new("Contains:").color(TEXT_MUTED));
                                ui.label(format!("{} files, {} folders", files, folders));
                                ui.end_row();
                            }

                            ui.label(RichText::new("Read-only:").color(TEXT_MUTED));
                            ui.label(if readonly { "Yes" } else { "No" });
                            ui.end_row();
                        });

                    ui.add_space(10.0);
                    if ui.button("Close").clicked() {
                        self.properties_target = None;
                        self.properties_stats = None;
                    }
                });
        }
    }
}

impl eframe::App for FileManagerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_scan();
        self.handle_shortcuts(ctx);
        if self.scanning {
            ctx.request_repaint();
        }

        // 1. Left Icon Rail (~52px)
        egui::SidePanel::left("icon_rail")
            .resizable(false)
            .exact_width(52.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_ROOT)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::symmetric(4.0, 8.0)),
            )
            .show(ctx, |ui| {
                self.draw_icon_rail(ui);
            });

        // 2. Resizable Navigation Sidebar (~240px)
        if self.sidebar_open {
            egui::SidePanel::left("nav_sidebar")
                .resizable(true)
                .default_width(240.0)
                .width_range(180.0..=360.0)
                .frame(
                    egui::Frame::none()
                        .fill(BG_PANEL)
                        .stroke(Stroke::new(1.0_f32, BORDER))
                        .inner_margin(Margin::symmetric(10.0, 10.0)),
                )
                .show(ctx, |ui| {
                    self.draw_sidebar(ui);
                });
        }

        // 3. Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::none()
                    .fill(BG_ROOT)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::symmetric(14.0, 5.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.scanning {
                        ui.spinner();
                    }
                    ui.label(
                        RichText::new(&self.status_message)
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                    if !self.selected_paths.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} selected", self.selected_paths.len()))
                                    .monospace()
                                    .size(11.0)
                                    .color(ACCENT),
                            );
                        });
                    }
                });
            });

        // 4. Top Breadcrumb & Action Bar
        egui::TopBottomPanel::top("top_action_bar")
            .frame(
                egui::Frame::none()
                    .fill(BG_PANEL)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if !self.sidebar_open && ui.button("☰").clicked() {
                        self.sidebar_open = true;
                    }
                    if ui
                        .add_enabled(!self.history_back.is_empty(), egui::Button::new(" < "))
                        .on_hover_text("Back (Alt+Left)")
                        .clicked()
                    {
                        self.go_back();
                    }
                    if ui
                        .add_enabled(!self.history_forward.is_empty(), egui::Button::new(" > "))
                        .on_hover_text("Forward (Alt+Right)")
                        .clicked()
                    {
                        self.go_forward();
                    }
                    if ui
                        .button(" ^ ")
                        .on_hover_text("Up (Alt+Up)")
                        .clicked()
                    {
                        self.go_up();
                    }
                    if ui.button(" R ").on_hover_text("Refresh").clicked() {
                        self.disks = scanner::get_disks();
                        self.reload_dir();
                    }

                    ui.add_space(6.0);
                    let w = (ui.available_width() - 180.0).max(160.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.path_input)
                            .desired_width(w)
                            .margin(Vec2::new(8.0, 4.0)),
                    );
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let p = PathBuf::from(self.path_input.trim());
                        if p.exists() && p.is_dir() {
                            self.navigate_to(p, true);
                        } else {
                            self.status_message = "Invalid folder path.".to_string();
                        }
                    }

                    ui.selectable_value(&mut self.view_mode, ViewMode::Details, "List");
                    ui.selectable_value(&mut self.view_mode, ViewMode::Grid, "Grid");
                    if ui.button("Browse").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.navigate_to(folder, true);
                        }
                    }
                });
            });

        // 5. Main Content Workspace
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_ROOT).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| match self.rail_view {
                RailView::Home => self.draw_home_dashboard(ui),
                RailView::Explorer => self.draw_explorer_workspace(ui),
                RailView::Transfers => self.draw_transfers_view(ui),
                RailView::Analytics => self.draw_analytics_view(ui),
            });

        self.draw_dialogs(ctx);
    }
}

fn card_frame(margin: Margin) -> egui::Frame {
    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(10.0))
        .inner_margin(margin)
}

fn apply_matte_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_ROOT;
    visuals.extreme_bg_color = BG_ROOT;
    visuals.faint_bg_color = BG_STRIPE;
    visuals.selection.bg_fill = BG_ACTIVE;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.inactive.bg_fill = BG_CARD;
    visuals.widgets.inactive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.rounding = Rounding::same(6.0);
    visuals.widgets.hovered.bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_HOVER);
    visuals.widgets.hovered.rounding = Rounding::same(6.0);
    visuals.widgets.active.bg_fill = BG_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.rounding = Rounding::same(6.0);
    visuals.override_text_color = Some(TEXT_PRIMARY);
    ctx.set_visuals(visuals);
}

fn rail_btn(ui: &mut egui::Ui, label: &str, tooltip: &str, active: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(34.0, 34.0), egui::Sense::click());
    let bg = if active {
        BG_ACTIVE
    } else if resp.hovered() {
        BG_CARD_HOVER
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, Rounding::same(8.0), bg);
    if active {
        ui.painter()
            .rect_stroke(rect, Rounding::same(8.0), Stroke::new(1.0_f32, ACCENT));
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::monospace(13.0),
        if active { ACCENT } else { TEXT_MUTED },
    );
    resp.on_hover_text(tooltip).clicked()
}

fn pill_btn(ui: &mut egui::Ui, label: &str, width: f32, active: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), egui::Sense::click());
    let bg = if active { BG_CARD_HOVER } else { Color32::TRANSPARENT };
    ui.painter().rect_filled(rect, Rounding::same(5.0), bg);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.0),
        if active { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    resp.clicked()
}

fn tree_section(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(10.0).color(TEXT_MUTED).strong());
    ui.add_space(4.0);
}

fn tree_row(ui: &mut egui::Ui, label: &str, count: usize, selected: bool, indent: usize) -> bool {
    tree_row_badge(ui, label, &count.to_string(), selected, indent)
}

fn tree_row_badge(
    ui: &mut egui::Ui,
    label: &str,
    badge: &str,
    selected: bool,
    indent: usize,
) -> bool {
    let desired = Vec2::new(ui.available_width(), 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::click());
    let bg = if selected {
        BG_ACTIVE
    } else if resp.hovered() {
        BG_CARD_HOVER
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, Rounding::same(6.0), bg);
    let left_pad = 10.0 + (indent as f32) * 14.0;
    if indent > 0 {
        let x = rect.left() + left_pad - 8.0;
        ui.painter().line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.0_f32, BORDER),
        );
    }
    ui.painter().text(
        egui::pos2(rect.left() + left_pad, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if selected { TEXT_PRIMARY } else { Color32::from_rgb(212, 212, 216) },
    );
    let badge_rect = egui::Rect::from_min_size(
        egui::pos2(rect.right() - 36.0, rect.center().y - 9.0),
        Vec2::new(30.0, 18.0),
    );
    ui.painter().rect_filled(badge_rect, Rounding::same(4.0), BG_CARD);
    ui.painter().text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        badge,
        egui::FontId::monospace(10.0),
        TEXT_MUTED,
    );
    resp.clicked()
}

fn header_btn(ui: &mut egui::Ui, label: &str, width: f32, active: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), egui::Sense::click());
    ui.painter().text(
        egui::pos2(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(11.5),
        if active { ACCENT } else { TEXT_MUTED },
    );
    resp.clicked()
}

fn draw_folder_card(
    ui: &mut egui::Ui,
    name: &str,
    item_count: usize,
    badges: &[String],
    selected: bool,
) -> egui::Response {
    let card_size = Vec2::new(168.0, 128.0);
    let (rect, resp) = ui.allocate_exact_size(card_size, egui::Sense::click());
    let bg = if selected {
        BG_ACTIVE
    } else if resp.hovered() {
        BG_CARD_HOVER
    } else {
        BG_CARD
    };
    let border = if selected {
        ACCENT
    } else if resp.hovered() {
        BORDER_HOVER
    } else {
        BORDER
    };
    ui.painter().rect_filled(rect, Rounding::same(12.0), bg);
    ui.painter()
        .rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, border));

    // Layered dark folder icon with peeking white sheet
    let fx = rect.left() + 14.0;
    let fy = rect.top() + 16.0;
    let sheet = egui::Rect::from_min_size(egui::pos2(fx + 10.0, fy), Vec2::new(56.0, 20.0));
    ui.painter().rect_filled(sheet, Rounding::same(3.0), Color32::from_rgb(235, 235, 240));
    let tab = egui::Rect::from_min_size(egui::pos2(fx, fy + 6.0), Vec2::new(34.0, 12.0));
    ui.painter().rect_filled(tab, Rounding::same(4.0), Color32::from_rgb(42, 42, 46));
    let body = egui::Rect::from_min_size(egui::pos2(fx, fy + 12.0), Vec2::new(82.0, 46.0));
    ui.painter().rect_filled(body, Rounding::same(7.0), Color32::from_rgb(30, 30, 34));
    ui.painter()
        .rect_stroke(body, Rounding::same(7.0), Stroke::new(1.0_f32, BORDER_HOVER));

    // Mini extension badges tucked bottom-left inside folder icon
    for (idx, ext) in badges.iter().take(3).enumerate() {
        let bx = fx + 8.0 + (idx as f32) * 24.0;
        let by = fy + 40.0;
        let b_rect = egui::Rect::from_min_size(egui::pos2(bx, by), Vec2::new(22.0, 12.0));
        ui.painter().rect_filled(b_rect, Rounding::same(3.0), BG_PANEL);
        ui.painter().text(
            b_rect.center(),
            egui::Align2::CENTER_CENTER,
            ext,
            egui::FontId::monospace(7.5),
            ACCENT,
        );
    }

    // Folder name and item count
    let display_name = if name.len() > 18 {
        format!("{}…", &name[..17])
    } else {
        name.to_string()
    };
    ui.painter().text(
        egui::pos2(rect.left() + 14.0, rect.top() + 88.0),
        egui::Align2::LEFT_CENTER,
        display_name,
        egui::FontId::proportional(13.0),
        TEXT_PRIMARY,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 14.0, rect.top() + 106.0),
        egui::Align2::LEFT_CENTER,
        format!("{} Files", item_count),
        egui::FontId::monospace(10.5),
        TEXT_MUTED,
    );

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn item_context_menu(
    resp: &egui::Response,
    path: &Path,
    ctx_action: &mut Option<(&'static str, PathBuf)>,
) {
    resp.context_menu(|ui| {
        if ui.button("Open").clicked() {
            *ctx_action = Some(("open", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Open in Terminal").clicked() {
            *ctx_action = Some(("terminal", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Show in Explorer").clicked() {
            *ctx_action = Some(("reveal", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Copy as path").clicked() {
            *ctx_action = Some(("copy_path", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Properties").clicked() {
            *ctx_action = Some(("props", path.to_path_buf()));
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Cut").clicked() {
            *ctx_action = Some(("cut", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Copy").clicked() {
            *ctx_action = Some(("copy", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Move to...").clicked() {
            *ctx_action = Some(("move", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Rename").clicked() {
            *ctx_action = Some(("rename", path.to_path_buf()));
            ui.close_menu();
        }
        if ui.button("Delete").clicked() {
            *ctx_action = Some(("delete", path.to_path_buf()));
            ui.close_menu();
        }
    });
}

fn draw_dot_grid(ui: &mut egui::Ui, width: f32, rows: usize, ratio: f32, color: Color32) {
    let dot = 4.0;
    let gap = 3.0;
    let step = dot + gap;
    let cols = ((width / step).floor() as usize).max(8);
    let filled_cols = (ratio.clamp(0.0, 1.0) * cols as f32).round() as usize;
    let total_h = rows as f32 * step;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, total_h), egui::Sense::hover());
    let dim = Color32::from_rgb(38, 38, 42);
    for r in 0..rows {
        for c in 0..cols {
            let center = egui::pos2(
                rect.left() + c as f32 * step + dot * 0.5,
                rect.top() + r as f32 * step + dot * 0.5,
            );
            ui.painter()
                .circle_filled(center, dot * 0.5, if c < filled_cols { color } else { dim });
        }
    }
}

fn build_quick_access(home: &str) -> Vec<(String, PathBuf)> {
    let base = PathBuf::from(home);
    let mut items = vec![("Home".to_string(), base.clone())];
    for name in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"] {
        let p = base.join(name);
        if p.exists() && p.is_dir() {
            items.push((name.to_string(), p));
        }
    }
    items
}

fn read_directory(root: &Path) -> Vec<DirItem> {
    let mut items = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        Err(_) => return items,
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let is_dir = meta.is_dir();
        let name = entry.file_name().to_string_lossy().to_string();
        let modified_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let file_type = if is_dir {
            "Folder".to_string()
        } else {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_uppercase())
                .unwrap_or_else(|| "FILE".to_string())
        };
        let (child_count, ext_badges) = if is_dir {
            (quick_entry_count(&path), folder_ext_badges(&path))
        } else {
            (0, Vec::new())
        };
        items.push(DirItem {
            name,
            path,
            is_dir,
            size_bytes: if is_dir { 0 } else { meta.len() },
            modified_secs,
            file_type,
            child_count,
            ext_badges,
        });
    }
    items
}

fn quick_entry_count(dir: &Path) -> usize {
    fs::read_dir(dir).map(|r| r.take(999).count()).unwrap_or(0)
}

fn folder_ext_badges(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.filter_map(|e| e.ok()).take(24) {
            if let Some(ext) = e.path().extension().and_then(|s| s.to_str()) {
                let up = ext.to_uppercase();
                let short = if up.len() > 3 { up[..3].to_string() } else { up };
                if !out.contains(&short) {
                    out.push(short);
                    if out.len() >= 3 {
                        break;
                    }
                }
            }
        }
    }
    out
}

fn format_timestamp(secs: u64) -> String {
    if secs == 0 {
        return "-".to_string();
    }
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let h = rem / 3600;
    let m = (rem % 3600) / 60;
    let _ = SystemTime::UNIX_EPOCH;
    format!("d{} {:02}:{:02}", days % 365, h, m)
}

fn open_with_default(path: &Path) {
    let _ = Command::new("cmd")
        .args(["/C", "start", "", &path.to_string_lossy()])
        .spawn();
}

fn reveal_in_explorer(path: &Path) {
    let _ = Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
}

fn open_in_terminal(path: &Path) {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    let _ = Command::new("cmd")
        .args(["/C", "start", "powershell", "-NoExit", "-Command", &format!("Set-Location -LiteralPath '{}'", dir.display())])
        .spawn();
}

fn unique_path(dir: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let cand = dir.join(name);
    if !cand.exists() {
        return cand;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = p.extension().and_then(|e| e.to_str());
    let mut i = 1;
    loop {
        let next = match ext {
            Some(e) => dir.join(format!("{} ({}).{}", stem, i, e)),
            None => dir.join(format!("{} ({})", stem, i)),
        };
        if !next.exists() {
            return next;
        }
        i += 1;
    }
}

fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let e = entry?;
            copy_recursive(&e.path(), &dst.join(e.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst)?;
        Ok(())
    }
}

fn remove_recursive(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn compute_properties(path: &Path) -> (PathBuf, u64, usize, usize, bool) {
    let readonly = fs::metadata(path)
        .map(|m| m.permissions().readonly())
        .unwrap_or(false);
    if path.is_dir() {
        let mut total_bytes = 0u64;
        let mut files = 0usize;
        let mut folders = 0usize;
        for entry in walkdir::WalkDir::new(path)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.path() == path {
                continue;
            }
            if entry.file_type().is_dir() {
                folders += 1;
            } else if entry.file_type().is_file() {
                files += 1;
                total_bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
        (path.to_path_buf(), total_bytes, files, folders, readonly)
    } else {
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        (path.to_path_buf(), size, 1, 0, readonly)
    }
}

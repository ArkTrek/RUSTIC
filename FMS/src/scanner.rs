use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use sysinfo::Disks;
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct ScanProgress {
    pub total_bytes: u64,
    pub total_files: usize,
    pub total_folders: usize,
    pub current_path: String,
}

#[derive(Clone, Debug)]
pub struct DiskInfo {
    pub name: String,
    pub mount_point: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct FolderEntry {
    pub name: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    #[allow(dead_code)]
    pub file_count: usize,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    #[allow(dead_code)]
    pub name: String,
    #[allow(dead_code)]
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct ExtensionStat {
    pub extension: String,
    pub count: usize,
    pub size_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct StorageReport {
    #[allow(dead_code)]
    pub root: PathBuf,
    pub total_bytes: u64,
    pub total_files: usize,
    pub total_folders: usize,
    pub children: Vec<FolderEntry>,
    #[allow(dead_code)]
    pub largest_files: Vec<FileEntry>,
    pub extensions: Vec<ExtensionStat>,
}

pub fn get_disks() -> Vec<DiskInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut result = Vec::new();

    for disk in &disks {
        let total = disk.total_space();
        let available = disk.available_space();
        let used = total.saturating_sub(available);
        let name = disk.name().to_string_lossy().to_string();
        let mount = disk.mount_point().to_string_lossy().to_string();

        result.push(DiskInfo {
            name: if name.is_empty() {
                "Local Disk".to_string()
            } else {
                name
            },
            mount_point: mount,
            total_bytes: total,
            available_bytes: available,
            used_bytes: used,
        });
    }

    result.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    result
}

#[allow(dead_code)]
pub fn scan_storage(root: &Path) -> StorageReport {
    scan_storage_with_progress(root, |_| {})
}

pub fn scan_storage_with_progress<F>(root: &Path, mut on_progress: F) -> StorageReport
where
    F: FnMut(ScanProgress),
{
    let mut total_bytes: u64 = 0;
    let mut total_files: usize = 0;
    let mut total_folders: usize = 0;
    let mut last_report = Instant::now();
    let report_interval = Duration::from_millis(60);

    let mut child_sizes: HashMap<PathBuf, (u64, usize, bool)> = HashMap::new();
    let mut ext_stats: HashMap<String, (usize, u64)> = HashMap::new();
    let mut largest_files: Vec<FileEntry> = Vec::new();

    for entry in WalkDir::new(root).follow_links(false).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if path == root {
            continue;
        }

        let rel = match path.strip_prefix(root) {
            Ok(r) => r,
            Err(_) => continue,
        };

        let top_component = match rel.components().next() {
            Some(c) => root.join(c.as_os_str()),
            None => continue,
        };

        if entry.file_type().is_dir() {
            total_folders += 1;
            child_sizes.entry(top_component).or_insert((0, 0, true));
        } else if entry.file_type().is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            total_bytes += size;
            total_files += 1;

            let is_top_dir = rel.components().count() > 1;
            let stat = child_sizes.entry(top_component).or_insert((0, 0, is_top_dir));
            stat.0 += size;
            stat.1 += 1;

            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| format!(".{}", s.to_lowercase()))
                .unwrap_or_else(|| "(no ext)".to_string());
            let ext_entry = ext_stats.entry(ext).or_insert((0, 0));
            ext_entry.0 += 1;
            ext_entry.1 += size;

            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();

            largest_files.push(FileEntry {
                name: file_name,
                path: path.to_path_buf(),
                size_bytes: size,
            });
        }

        if last_report.elapsed() >= report_interval {
            last_report = Instant::now();
            on_progress(ScanProgress {
                total_bytes,
                total_files,
                total_folders,
                current_path: path.to_string_lossy().to_string(),
            });
        }
    }

    let mut children: Vec<FolderEntry> = child_sizes
        .into_iter()
        .map(|(path, (size_bytes, file_count, is_dir))| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string());
            FolderEntry {
                name,
                path,
                size_bytes,
                file_count,
                is_dir,
            }
        })
        .collect();
    children.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));

    largest_files.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));
    largest_files.truncate(50);

    let mut extensions: Vec<ExtensionStat> = ext_stats
        .into_iter()
        .map(|(extension, (count, size_bytes))| ExtensionStat {
            extension,
            count,
            size_bytes,
        })
        .collect();
    extensions.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes));

    StorageReport {
        root: root.to_path_buf(),
        total_bytes,
        total_files,
        total_folders,
        children,
        largest_files,
        extensions,
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

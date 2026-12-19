use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct MovePlan {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub category: &'static str,
}

pub fn category_for_extension(ext: &str) -> &'static str {
    match ext.to_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "svg" | "ico" | "tiff" | "heic" => {
            "Images"
        }
        "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "xls" | "xlsx" | "csv"
        | "ppt" | "pptx" => "Documents",
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" => "Videos",
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" => "Audio",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => "Archives",
        "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "html" | "css" | "json" | "toml" | "yaml"
        | "yml" | "c" | "cpp" | "h" | "cs" | "java" | "go" | "sh" | "ps1" => "Code",
        "exe" | "msi" | "bat" | "cmd" | "dll" | "appimage" => "Executables",
        _ => "Other",
    }
}

pub fn build_organize_plan(root: &Path) -> Vec<MovePlan> {
    let mut plans = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(e) => e,
        Err(_) => return plans,
    };

    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        let category = category_for_extension(ext);
        let file_name = match path.file_name() {
            Some(n) => n,
            None => continue,
        };

        let target_dir = root.join(category);
        let destination = unique_destination(&target_dir, file_name);

        plans.push(MovePlan {
            source: path,
            destination,
            category,
        });
    }

    plans.sort_by(|a, b| a.category.cmp(b.category).then_with(|| a.source.cmp(&b.source)));
    plans
}

fn unique_destination(dir: &Path, file_name: &std::ffi::OsStr) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(file_name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|e| e.to_str());

    let mut index = 1;
    loop {
        let new_name = match ext {
            Some(e) => format!("{}_{}.{}", stem, index, e),
            None => format!("{}_{}", stem, index),
        };
        let next = dir.join(new_name);
        if !next.exists() {
            return next;
        }
        index += 1;
    }
}

pub fn apply_organize_plan(plans: &[MovePlan]) -> (usize, Vec<String>) {
    let mut moved = 0;
    let mut errors = Vec::new();

    for plan in plans {
        if let Some(parent) = plan.destination.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                errors.push(format!("{}: {}", parent.display(), e));
                continue;
            }
        }

        let final_dest = if plan.destination.exists() {
            match plan.destination.parent().zip(plan.destination.file_name()) {
                Some((parent, name)) => unique_destination(parent, name),
                None => plan.destination.clone(),
            }
        } else {
            plan.destination.clone()
        };

        match move_file(&plan.source, &final_dest) {
            Ok(()) => moved += 1,
            Err(e) => errors.push(format!("{}: {}", plan.source.display(), e)),
        }
    }

    (moved, errors)
}

fn move_file(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst)?;
            fs::remove_file(src)?;
            Ok(())
        }
    }
}

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct DuplicateGroup {
    #[allow(dead_code)]
    pub hash: String,
    pub file_size: u64,
    pub paths: Vec<PathBuf>,
}

impl DuplicateGroup {
    pub fn wasted_bytes(&self) -> u64 {
        if self.paths.len() > 1 {
            self.file_size * (self.paths.len() as u64 - 1)
        } else {
            0
        }
    }
}

pub fn find_duplicates(root: &Path) -> Vec<DuplicateGroup> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();

    for entry in WalkDir::new(root).follow_links(false).into_iter().filter_map(|e| e.ok()) {
        if !entry.file_type().is_file() {
            continue;
        }
        let size = match entry.metadata() {
            Ok(m) => m.len(),
            Err(_) => continue,
        };
        if size == 0 {
            continue;
        }
        by_size.entry(size).or_default().push(entry.path().to_path_buf());
    }

    let mut groups: Vec<DuplicateGroup> = Vec::new();

    for (size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        let mut by_hash: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for path in paths {
            if let Ok(hash) = hash_file(&path) {
                by_hash.entry(hash).or_default().push(path);
            }
        }
        for (hash, mut matched) in by_hash {
            if matched.len() >= 2 {
                matched.sort();
                groups.push(DuplicateGroup {
                    hash,
                    file_size: size,
                    paths: matched,
                });
            }
        }
    }

    groups.sort_by(|a, b| b.wasted_bytes().cmp(&a.wasted_bytes()));
    groups
}

fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];

    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        hex.push_str(&format!("{:02x}", b));
    }
    Ok(hex)
}

pub fn find_empty_folders(root: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_dir() && e.path() != root)
        .map(|e| e.path().to_path_buf())
        .collect();

    // Sort deepest first so we can identify folders that only contain empty folders.
    dirs.sort_by(|a, b| b.components().count().cmp(&a.components().count()));

    let mut empty_set = std::collections::HashSet::new();
    let mut result = Vec::new();

    for dir in dirs {
        let is_empty = match fs::read_dir(&dir) {
            Ok(entries) => entries.filter_map(|e| e.ok()).all(|e| {
                let p = e.path();
                p.is_dir() && empty_set.contains(&p)
            }),
            Err(_) => false,
        };

        if is_empty {
            empty_set.insert(dir.clone());
            result.push(dir);
        }
    }

    result.sort();
    result
}

pub fn delete_file(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

#[allow(dead_code)]
pub fn delete_empty_folder(path: &Path) -> io::Result<()> {
    fs::remove_dir(path)
}

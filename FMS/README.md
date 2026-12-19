# RUSTIC

A small Windows desktop app for managing local files, written in Rust with `eframe`/`egui`.

## What It Does

- **Storage**: Lists connected drives with used and free space. Scans a chosen folder to show top-level item sizes, the 50 largest files, and a breakdown by file extension.
- **Duplicates**: Finds duplicate files in a folder by comparing file sizes first and then SHA-256 content hashes. Lets you delete individual files.
- **Empty Folders**: Finds empty folders, including folders that only contain empty subfolders. Lets you remove them one by one or all at once.
- **Organize**: Previews sorting top-level files in a folder into category subfolders (`Images`, `Documents`, `Videos`, `Audio`, `Archives`, `Code`, `Executables`, `Other`) and moves them when you apply the changes. Adds a numeric suffix if a file with the same name already exists in the destination.

## Project Structure

- `src/main.rs` — Window setup and app entry point.
- `src/app.rs` — UI tabs, folder picker, background scan threads, and status bar.
- `src/scanner.rs` — Drive info, folder storage scan, and byte formatting.
- `src/duplicates.rs` — Duplicate file detection, empty folder detection, and file/folder deletion.
- `src/organizer.rs` — File extension categorization, move preview, and file moving.

## Building

Requires Rust and a Windows linker (either Visual Studio / Build Tools with the **Desktop development with C++** workload, or MinGW-w64 with the GNU toolchain).

```powershell
cargo build --release
```

The built executable is written to:

```text
target\release\rustic.exe
```

If using the GNU toolchain instead of MSVC:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu
cargo build --release
```

## Current Limitations

- Deleting files or empty folders removes them directly instead of moving them to the Recycle Bin.
- There is no undo for moves or deletions.
- On the Organize tab, move errors are counted in the status bar rather than listed individually.
- On the Storage tab, clicking a folder rescans into it, with no Back/Up button yet.

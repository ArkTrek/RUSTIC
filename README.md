# RUSTIC

A Windows desktop app written in Rust (`eframe`/`egui`) combining two local tools inside one window:

- **FMS (File Management System)** — browse drives, analyze folder sizes, filter by extension, find duplicates, remove empty folders, and organize files by type.
- **MPS (Music Player System)** — play local audio files (`.mp3`, `.flac`, `.wav`, `.ogg`, `.m4a`) with a waveform scrubber, queue bar, favorites, volume persistence, and keyboard shortcuts.

The app opens with a workspace switcher (`FMS | MPS`). Music continues playing in the background when switching between tools.

## Project Structure

- `src/main.rs` — Root launcher and switcher bar combining `FMS/` and `MPS/`.
- `FMS/` — File Management System (`app.rs`, `scanner.rs`, `duplicates.rs`, `organizer.rs`, icons, `build.rs`).
- `MPS/` — Music Player System (`mps.rs` using `rodio`, `serde`, `serde_json`).
- [documentation.md](documentation.md) — Detailed reference for layout, features, shortcuts, and build steps.

## Building on Windows (MinGW / GNU)

Requires Rust (`stable-x86_64-pc-windows-gnu`) and MinGW-w64:

```powershell
cargo build --release
```

The built executable is written to:

```text
target\release\rustic.exe
```

## Shortcuts

**FMS**: `Alt+Left` / `Alt+Right` / `Alt+Up` / `Backspace` (navigate), `F2` (rename), `Ctrl+C` / `Ctrl+X` / `Ctrl+V` (copy/cut/paste), `Ctrl+Z` (undo rename/move), `Delete` (delete with confirmation).

**MPS**: `Space` (play/pause), `Left` / `Right` (seek ±5s), `Ctrl+Left` / `Ctrl+Right` (previous/next track), `M` (mute).

## Notes

- Deleting files or folders removes them directly rather than moving them to the Recycle Bin.
- MPS saves favorites, volume, shuffle/repeat mode, and the last folder to `mps_state.json`.

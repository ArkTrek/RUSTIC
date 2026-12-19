# RUSTIC Documentation

RUSTIC is a local Windows desktop suite written in Rust with `eframe`/`egui`. It combines two separate tools inside one window:

- **FMS (File Management System)** — drive overview, folder browsing, storage analysis, duplicate finder, empty folder cleanup, and file organization.
- **MPS (Music Player System)** — local audio player with waveform scrubber, queue bar, favorites, volume persistence, and keyboard shortcuts.

The two tools keep their source code in separate folders (`FMS/` and `MPS/`), while the root crate compiles them into a single executable (`rustic.exe`).

---

## 1. Repository Layout

```text
rustic/
├── Cargo.toml            # Root binary crate combining FMS and MPS
├── Cargo.lock            # Locked dependency versions
├── src/
│   └── main.rs           # Launcher UI (glassmorphic pill switcher) & top switcher bar
├── FMS/
│   ├── Cargo.toml        # Standalone FMS manifest
│   ├── build.rs          # Embeds rustic.ico into the Windows .exe via windres
│   ├── assets/
│   │   ├── rustic.ico    # Windows executable icon
│   │   ├── rustic.png    # 256x256 icon PNG
│   │   ├── rustic.rgba   # 64x64 raw RGBA bytes embedded via include_bytes!
│   │   └── rustic.rc     # Windows resource script referencing rustic.ico
│   └── src/
│       ├── main.rs       # Standalone FMS entry point
│       ├── app.rs        # 3-pane matte-black Explorer UI & dialogs
│       ├── scanner.rs    # Drive info & recursive storage scanner with live progress
│       ├── duplicates.rs # Duplicate file & empty folder finder
│       └── organizer.rs  # Extension-based file organizer with collision handling
├── MPS/
│   ├── Cargo.toml        # Standalone MPS manifest
│   └── src/
│       ├── main.rs       # Standalone MPS entry point
│       └── mps.rs        # Audio player UI, rodio background thread & JSON persistence
├── README.md
└── documentation.md
```

---

## 2. Root Launcher (`src/main.rs`)

- Starts on `Screen::Launcher` with an obsidian background (`#05080C`), subtle cyan grid, and a two-slot pill switcher (`FMS | MPS`) with a sliding glass lens animated on hover.
- Clicking **FMS** or **MPS** switches the active view inside the same window.
- A slim top bar (`< RUSTIC`, `Switch to MPS` / `Switch to FMS`) lets you jump between tools at any time.
- `self.mps.tick(ctx)` runs on every frame regardless of the active screen, so music playback continues uninterrupted while browsing files in FMS.

---

## 3. File Management System (`FMS/`)

### 3.1 Shell Layout (`FMS/src/app.rs`)
- **Color Palette**: Matte obsidian (`#0A0A0A`), panel (`#121212`), card (`#181818`), borders (`#262626`), primary text (`#F5F5F5`), muted text (`#9E9E9E`), and cool blue accent (`#7DD3FC`).
- **Left Icon Rail (52px)**:
  - `H` — **Home / Drives Dashboard**: Shows dot-matrix capacity gauges for each drive and Quick Access folder cards.
  - `E` — **Explorer**: Active directory view with folder cards (layered dark folder glyph + extension badges + file count) and a sortable file table (`Name`, `Date Modified`, `Type`, `Size`) or grid view.
  - `T` — **Transfers & History**: Displays copy/move operations performed during the session and provides an **Undo Last (`Ctrl+Z`)** button.
  - `A` — **Storage Analytics**: Houses four sub-tabs (`Storage`, `Duplicates`, `Empty Folders`, `Organize`).
- **Navigation Sidebar (resizable, collapsible)**:
  - Header with current folder name, `+` (New Folder), and collapse button.
  - Live `Search...` input filtering the current directory.
  - `Folders | Tags` pill toggle.
  - Indented tree listing Quick Access folders, Drives (with free %), and Subfolders (with item counts).
- **Top Navigation & Action Bar**:
  - Back (`<`), Forward (`>`), Up (`^`), Refresh (`R`), editable path bar (`Enter` navigates), `List`/`Grid` toggle, and `Browse` native folder picker.

### 3.2 Core Features
- **Storage Scanner (`FMS/src/scanner.rs`)**:
  - `get_disks()` uses `sysinfo::Disks` to enumerate local drives and calculate used/free space.
  - `scan_storage_with_progress()` walks the target directory using `walkdir` (skipping symlinks and unreadable entries) and emits `ScanProgress` updates every 60ms.
  - Displays summary cards (`TOTAL SIZE`, `FILES`, `FOLDERS`), extension filter chips (`All` + top 8 extensions), **Select all visible**, dashed leader lines connecting names to sizes, and a `_` link at the top of the list to navigate back to the previous folder in place.
- **Duplicates (`FMS/src/duplicates.rs`)**:
  - Groups non-empty files by exact byte size first, then hashes only size-matching candidates with SHA-256 (`sha2`).
  - Sorts duplicate groups by reclaimable wasted space.
- **Empty Folders (`FMS/src/duplicates.rs`)**:
  - Walks directories deepest-first to detect empty folders, including parent folders that only contain empty subfolders.
- **Organizer (`FMS/src/organizer.rs`)**:
  - Categorizes top-level files into `Images`, `Documents`, `Videos`, `Audio`, `Archives`, `Code`, `Executables`, or `Other`.
  - Shows a preview plan before moving files, and resolves name collisions by appending `_1`, `_2`, etc.
  - Falls back to copy + remove if `fs::rename` fails across different drives.

### 3.3 Context Menu & Keyboard Shortcuts
- Right-clicking folders or files opens a core action menu:
  - **Open**, **Open in Terminal** (PowerShell at the folder), **Show in Explorer**, **Copy as path**, **Properties** (recursive folder size, exact bytes, file/folder counts, read-only status), **Cut**, **Copy**, **Move to...** (folder picker), **Rename**, **Delete** (scrollable confirmation preview).
- Shortcuts: `Alt+Left` (Back), `Alt+Right` (Forward), `Alt+Up` / `Backspace` (Up), `F2` (Rename), `Ctrl+C` (Copy), `Ctrl+X` (Cut), `Ctrl+V` (Paste), `Ctrl+Z` (Undo rename/move), `Delete` (Delete confirmation).

---

## 4. Music Player System (`MPS/`)

### 4.1 Audio Engine (`MPS/src/mps.rs`)
- Runs on a dedicated background thread using `rodio` (`OutputStream`, `Sink`, `Decoder`).
- Communicates with the UI via `mpsc::channel` (`PlayerCmd` / `PlayerEvent`).
- Tracks `current_volume` inside the audio thread so the chosen volume is preserved when switching tracks (each new `Sink` inherits the current volume immediately).
- Supports seeking via `sink.try_seek(Duration::from_secs_f32(...))` when clicking/dragging the waveform scrubber or pressing Left/Right arrows.
- Supported formats: `.mp3`, `.flac`, `.wav`, `.ogg`, `.m4a`.

### 4.2 Interface & Persistence
- Centered floating obsidian card (`24px` rounded corners) with an 8-ring radial ambient glow tinted to the active track's accent color.
- Left column: square vinyl-style cover art placeholder with concentric grooves and track label.
- Right column: `Now playing · <Folder>`, favorite toggle (`♥`/`♡`), `Open Folder`, `···` info menu (`Show in FMS`), title & artist, interactive vertical-bar waveform scrubber, monospace elapsed/remaining timestamps, centered transport row (`SHF`, `⏮`, vector Play/Pause button, `⏭`, `RPT`/`ALL`/`1X`), and volume slider (`VOL`/`MUTE` + percentage readout).
- Bottom `Up next` pill bar: track count, total duration in minutes, and clickable thumbnails with a white active ring and hover tooltips.
- Persists `favorites`, `volume`, `muted`, `shuffle`, `repeat`, and `last_folder` to `mps_state.json`.
- Keyboard shortcuts (when MPS is active): `Space` (Play/Pause), `Left`/`Right` (Seek ±5s), `Ctrl+Left`/`Ctrl+Right` (Previous/Next), `M` (Mute).

---

## 5. Building on Windows (MinGW / GNU)

Requires Rust with the `stable-x86_64-pc-windows-gnu` toolchain and MinGW-w64 (for `gcc` and `windres`).

```powershell
# Switch to GNU toolchain if needed
rustup toolchain install stable-x86_64-pc-windows-gnu
rustup default stable-x86_64-pc-windows-gnu

# Install MinGW-w64 (no Visual Studio Installer required)
winget install BrechtSanders.WinLibs.POSIX.UCRT

# Build the combined RUSTIC executable
cd C:\Users\ar646\Desktop\rustic
cargo build --release
```

Output binary:

```text
target\release\rustic.exe
```

---

## 6. Known Limitations

- Deletions in FMS remove files and folders directly instead of sending them to the Recycle Bin.
- File tags in the FMS sidebar (`Folders | Tags`) are stored in memory only and are not yet persisted to disk.
- MPS currently uses deterministic accent art and waveform bars rather than decoding embedded ID3 cover art and PCM peaks.
- Cross-drive undo is limited to rename/move operations within the current session.

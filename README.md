<h1 align="center">Tempelin</h1>

<p align="center">
  <strong>Native sticky notes for Windows 11 — built with pure Rust, no browser engine.</strong>
</p>

<p align="center">
  <a href="https://github.com/rino237gk/Tempelin/actions/workflows/build.yml">
    <img alt="Build" src="https://github.com/rino237gk/Tempelin/actions/workflows/build.yml/badge.svg" />
  </a>
  <a href="LICENSE">
    <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue.svg" />
  </a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6.svg" />
  <img alt="Rust" src="https://img.shields.io/badge/rust-1.85%2B-orange.svg" />
  <img alt="UI" src="https://img.shields.io/badge/UI-eframe%20%2F%20egui%200.31-4B8BBE.svg" />
</p>

<p align="center">
  <a href="#-overview">Overview</a> ·
  <a href="#-features">Features</a> ·
  <a href="#-keyboard-shortcuts">Shortcuts</a> ·
  <a href="#-build--run">Build</a> ·
  <a href="#-project-structure">Structure</a> ·
  <a href="#-license">License</a>
</p>

---

## 📖 Overview

**Tempelin** is a lightweight, native sticky-notes application for Windows 10/11. It is written entirely in **Rust** using `eframe`/`egui` — **no Electron, no WebView2, no Chromium** — so it starts instantly, stays out of the taskbar, and keeps memory usage low.

| Highlight                | Description                                                                                           |
| :----------------------- | :---------------------------------------------------------------------------------------------------- |
| **Native & lightweight** | Single native process; no browser runtime bundled.                                                    |
| **Zero taskbar clutter** | Runs in the system tray and is hidden from the taskbar and `Alt+Tab` (`WS_EX_TOOLWINDOW`).            |
| **Multi-window notes**   | Many notes rendered as separate frameless viewports in one process.                                   |
| **Global hotkeys**       | Create notes, toggle visibility, and open Quick Capture from any app.                                 |
| **Local-first storage**  | Plain JSON in `%APPDATA%\Tempelin\notes.json`, auto-saved with a 500 ms debounce.                     |
| **Everyday-ready**       | Rich text, checklists, reminders, tags, images, privacy blur, themes, export/import, trash & archive. |

---

## ✨ Features

### Notes & Editing

- **Frameless sticky notes** with a custom draggable header bar.
- **Inline rich text** — **bold**, _italic_, <u>underline</u>, ~~strikethrough~~ rendered directly in the editor via a custom `LayoutJob` (no visible markdown syntax).
- **Interactive checklists** with completion state and ordering.
- **Font size per note** (`A-` / `A+` or `Ctrl + Scroll`).
- **Word & character count** in the corner (toggleable).
- **Lock note (read-only)** to prevent accidental edits.
- **Copy to clipboard** in one click, with a _"Tersalin!"_ confirmation.
- **Auto-save** — debounced 500 ms writes.

### Windows & Desktop

- **Multi-viewport** — every note is its own frameless window.
- **Always on top (pin)** per note.
- **Roll-up / collapse** — double-click the header to shrink a note to its title bar.
- **Opacity control** per note via the scroll wheel over the header.
- **Edge snap & multi-monitor safe** — windows snap to screen edges; positions are validated so notes never get lost off-screen.
- **Click-through (Ghost Mode)** — Win32 `WS_EX_TRANSPARENT` so clicks pass through to the window behind.
- **System tray integration** — context menu with New Note, Quick Capture, Show/Hide All, Autostart, Recent Notes quick-list, and Exit.
- **Start with Windows** — toggle registry autostart from the tray.

### Notes Manager (Main Panel)

- **Search** across titles, content, tags, and checklist items with **match highlighting**.
- **Tabbed views**: **Notes**, **Archive**, and **Trash**.
- **Tag filtering** via chips.
- **Keyboard-first navigation** (`↑` / `↓` / `Enter` / `Esc`).
- **Trash with soft delete** and 30-day retention, restore, and permanent delete.
- **Archive** completed notes separately from the trash.
- **Export / Import** — full backup to `.json` or `.md`, and JSON import.

### Productivity & Smart Utilities

- **Quick Capture** — a small centered popup (`Ctrl+Shift+Space`): type and press `Enter` to create a note. Adapts to light/dark themes.
- **Reminders / alarms** — native Windows Toast notifications that also reveal the note when due.
- **Image paste & drag-and-drop** — `Ctrl+V` or drop image files; stored in `%APPDATA%\Tempelin\images\` and lazily loaded to keep idle RAM low.
- **Privacy blur** — note content is blurred until the pointer hovers the window.
- **Contextual notes** — pin a note to a specific foreground application and show it automatically when that app is active.
- **Themes** — built-in palettes (yellow, blue, green, pink, dark) plus **custom hex themes** with automatic text-contrast selection.
- **Note templates** — Daily To-Do, Meeting Notes, Shopping List, Reply Template.

---

## ⌨️ Keyboard Shortcuts

| Action                               | Shortcut                    |
| :----------------------------------- | :-------------------------- |
| New note                             | `Ctrl+Alt+N`                |
| Quick Capture                        | `Ctrl+Shift+Space`          |
| Show / Hide all notes                | `Ctrl+Shift+S`              |
| Bold                                 | `Ctrl+B`                    |
| Italic                               | `Ctrl+I`                    |
| Underline                            | `Ctrl+U`                    |
| Strikethrough                        | `Ctrl+Shift+X`              |
| Paste image                          | `Ctrl+V`                    |
| Quick Capture — save                 | `Enter`                     |
| Quick Capture — cancel               | `Esc`                       |
| Main Panel — navigate / open / close | `↑` / `↓` / `Enter` / `Esc` |

---

## 🧱 Tech Stack

| Component           | Crate / Technology                                       |
| :------------------ | :------------------------------------------------------- |
| GUI                 | `eframe` / `egui` 0.31 (multi-viewport, Direct3D 12 with WARP preferred and OpenGL fallback) |
| System tray         | `tray-icon`                                              |
| Windows API         | `windows` (`windows-rs`)                                 |
| Global hotkeys      | `global-hotkey`                                          |
| Persistence         | `serde` + `serde_json` (local JSON)                      |
| Paths               | `directories`                                            |
| Native file dialogs | `rfd`                                                    |
| Clipboard & images  | `arboard` + `image`                                      |
| Single instance     | `single-instance`                                        |

**Release profile (`Cargo.toml`):** `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true` — tuned for a small, fast executable.

---

## 📦 Build & Run

### Prerequisites

- **Windows 10 / 11**
- **Rust 1.85+** (edition 2024) — install via [rustup.rs](https://rustup.rs)
- **Visual Studio Build Tools** with _Desktop development with C++_ (provides the MSVC linker)

### Debug build

```powershell
git clone https://github.com/rino237gk/Tempelin.git
cd Tempelin
cargo build
.\target\debug\tempelin.exe
```

### Release build

```powershell
cargo build --release
```

The executable is written to `target\release\tempelin.exe`.

### Run tests

```powershell
cargo test
```

---

## ⚙️ Continuous Integration & Releases

The workflow [`.github/workflows/build.yml`](.github/workflows/build.yml) runs automatically on:

- `push` to `main` / `master`
- `push` of a version tag (`v*`)
- `pull_request` to `main` / `master`
- manual dispatch from the **Actions** tab

**What it does**

1. Checks out the repository and installs Rust `stable` (`x86_64-pc-windows-msvc`) on `windows-latest`.
2. Caches the Cargo registry and `target/`.
3. Runs `cargo test --locked`.
4. Builds `cargo build --release --locked --target x86_64-pc-windows-msvc`.
5. Uploads `tempelin.exe` as the artifact **`tempelin-windows-x64`**.

**Automated release** — after committing a new package version, tag it to publish a GitHub Release with `tempelin.exe` attached.

```powershell
$version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
git tag "v$version"
git push origin "v$version"
```

---

## 📁 Project Structure

```text
Tempelin/
├── .github/
│   └── workflows/
│       └── build.yml        # CI: test + release build + artifact
├── assets/
│   └── tray_icon.ico        # System tray icon (embedded at compile time)
├── src/
│   ├── main.rs              # Entry point, single-instance guard, storage init
│   ├── app.rs               # Application state, startup, update loop and timers
│   ├── app/
│   │   ├── actions.rs       # Deferred UI actions, import, export and backup settings
│   │   ├── events.rs        # Tray, hotkeys, reminders, clipboard and foreground app
│   │   ├── frame.rs         # Root and child viewport rendering order
│   │   ├── note_view.rs     # Note editor state, image textures and window actions
│   │   ├── notes.rs         # Note lifecycle, archive, trash and undo
│   │   └── windows.rs       # Win32 window styles, root transitions and geometry
│   ├── storage.rs           # Load & debounced auto-save (500 ms)
│   ├── tray.rs              # System tray icon & context menu
│   ├── hotkey.rs            # Global hotkey registration
│   ├── reminder.rs          # Reminder scheduler & Windows Toast
│   ├── images.rs            # Image paste/drop & lazy texture loading
│   ├── clipboard.rs         # Clipboard history and change detection
│   ├── context_watcher.rs   # Foreground app watcher (contextual notes)
│   ├── win32.rs             # Win32 helpers (tool window, TOPMOST, autostart, ...)
│   ├── models/
│   │   ├── mod.rs           # StoreData
│   │   ├── note.rs          # Note, ChecklistItem, TextStyleRun, NoteTheme
│   │   └── settings.rs      # AppSettings
│   └── ui/
│       ├── mod.rs           # UI module declarations
│       ├── main_panel.rs    # Notes Manager (Notes / Archive / Trash / Clipboard)
│       ├── note_window.rs   # Note window & rich-text editor
│       ├── quick_capture.rs # Quick Capture popup
│       └── theme.rs         # Theme palettes, custom themes, fonts
├── Cargo.toml
├── Cargo.lock
├── LICENSE
└── README.md
```

---

## 💾 Data Locations

| Data                   | Path                                |
| :--------------------- | :---------------------------------- |
| Notes & settings       | `%APPDATA%\Tempelin\notes.json`     |
| Pasted images          | `%APPDATA%\Tempelin\images\`        |
| Backup of corrupt JSON | `%APPDATA%\Tempelin\notes.json.bak` |
| Startup errors only    | `%LOCALAPPDATA%\Tempelin\startup.log` |

---

## 🤝 Contributing

Contributions are welcome.

1. Fork the repository.
2. Create a feature branch: `git checkout -b feature/your-feature`.
3. Commit your changes: `git commit -m "feat: describe your change"`.
4. Push the branch: `git push origin feature/your-feature`.
5. Open a Pull Request — GitHub Actions runs the tests and build automatically.

---

## 📄 License

Released under the **MIT License**. See [`LICENSE`](LICENSE) for the full text.

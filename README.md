# 📝 Tempelin

**Tempelin** adalah aplikasi _sticky notes_ native untuk Windows 11 yang dibangun dengan **Pure Rust** tanpa browser engine (tanpa Electron / WebView2). Ringan, cepat, dan irit RAM — semua catatan berjalan dalam satu proses.

---

## ✨ Fitur

- **Multi-viewport Sticky Notes** — banyak catatan dalam satu proses `eframe`/`egui`, masing-masing jendela _frameless_ dengan drag bar kustom.
- **Zero Taskbar Clutter** — berjalan di System Tray; jendela disembunyikan dari Taskbar dan `Alt+Tab` lewat `WS_EX_TOOLWINDOW`.
- **Always on Top (Pin)** — setiap catatan dapat di-pin independen.
- **Global Hotkey** — buat catatan baru, sembunyikan/tampilkan semua, dan Quick Capture dari aplikasi mana pun.
- **Quick Capture** — popup input kilat di tengah layar (`Enter` simpan, `Esc` batal), otomatis menyesuaikan tema terang/gelap.
- **Notes Manager (Main Panel)** — pencarian dengan _highlight_, filter tag, tab **Notes / Archive / Trash**, navigasi keyboard.
- **Rich Text Inline** — **Bold**, _Italic_, <u>Underline</u>, ~~Strikethrough~~ langsung di editor (tanpa sintaks markdown yang terlihat).
- **Checklist Interaktif** — item tugas dengan status selesai dan urutan.
- **Tema Warna & Tema Kustom** — palet bawaan (kuning, biru, hijau, pink, gelap) + warna hex kustom dengan auto-kontras teks.
- **Opacity per Catatan** — atur transparansi jendela dengan scroll wheel pada header.
- **Roll-up / Collapse** — double-click header untuk menggulung catatan menjadi baris judul.
- **Reminder / Alarm** — notifikasi Windows Toast native dan catatan otomatis muncul saat waktunya tiba.
- **Image Paste & Drag-Drop** — tempel gambar (`Ctrl+V`) atau tarik file gambar ke catatan; gambar disimpan di `%APPDATA%\Tempelin\images\`.
- **Privacy Blur** — isi catatan dikaburkan saat kursor tidak berada di atas jendela (_hover to reveal_).
- **Catatan Kontekstual** — catatan dapat di-pin ke aplikasi tertentu dan muncul otomatis saat aplikasi itu aktif.
- **Click-Through (Ghost Mode)** — klik mouse tembus ke jendela di belakangnya.
- **Edge Snap & Multi-Monitor** — jendela menempel ke tepi monitor; posisi catatan divalidasi agar tidak hilang di luar layar.
- **Copy-to-Clipboard** — salin seluruh isi catatan dengan satu klik.
- **Export / Import** — backup penuh ke `.json` atau `.md`, serta impor kembali.
- **Trash / Archive** — soft delete dengan retensi 30 hari, restore, dan hapus permanen.
- **Lock Note (Read-Only)** — cegah catatan teredit tanpa sengaja.
- **Word & Character Count** — penghitung kata/karakter di pojok bawah.
- **Font Size per Catatan** — perbesar/perkecil teks dengan `A-` / `A+` atau `Ctrl + Scroll`.
- **Auto-Save** — penyimpanan otomatis _debounced_ 500 ms ke `%APPDATA%\Tempelin\notes.json`.
- **Start with Windows** — autostart via registry (toggle dari System Tray).

---

## ⌨️ Hotkey

| Aksi                          | Shortcut                    |
| :---------------------------- | :-------------------------- |
| New Note                      | `Ctrl+Alt+N`                |
| Quick Capture                 | `Ctrl+Shift+Space`          |
| Show / Hide All               | `Ctrl+Shift+S`              |
| Bold                          | `Ctrl+B`                    |
| Italic                        | `Ctrl+I`                    |
| Underline                     | `Ctrl+U`                    |
| Strikethrough                 | `Ctrl+Shift+X`              |
| Paste gambar                  | `Ctrl+V`                    |
| Simpan Quick Capture          | `Enter`                     |
| Batal Quick Capture           | `Esc`                       |
| Navigasi daftar di Main Panel | `↑` / `↓` / `Enter` / `Esc` |

---

## 🧱 Tech Stack

| Komponen           | Crate / Teknologi                                      |
| :----------------- | :----------------------------------------------------- |
| GUI                | `eframe` / `egui` 0.31 (multi-viewport, glow renderer) |
| System Tray        | `tray-icon`                                            |
| Windows API        | `windows` (`windows-rs`)                               |
| Global Hotkey      | `global-hotkey`                                        |
| Storage            | `serde` + `serde_json` (JSON lokal)                    |
| Direktori          | `directories`                                          |
| Dialog File        | `rfd`                                                  |
| Clipboard & Gambar | `arboard` + `image`                                    |
| Single Instance    | `single-instance`                                      |

---

## 📦 Cara Build

### Prasyarat

- **Windows 10/11** (proyek ini khusus Windows)
- **Rust toolchain** 1.85+ (edition 2024) — pasang via [rustup.rs](https://rustup.rs)
- **Visual Studio Build Tools** dengan _Desktop development with C++_ (menyediakan linker MSVC)

### Build Debug

```powershell
git clone https://github.com/USERNAME/Tempelin.git
cd Tempelin
cargo build
.\target\debug\tempelin.exe
```

### Build Release

```powershell
cargo build --release
```

Hasil ada di `target\release\tempelin.exe`. Profil rilis sudah dioptimalkan untuk ukuran kecil (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`).

### Jalankan Test

```powershell
cargo test
```

---

## ⚙️ GitHub Actions (Auto Build)

Workflow `.github/workflows/build.yml` otomatis berjalan saat:

- `push` ke branch `main` / `master`
- `push` tag berawalan `v` (mis. `v1.0.0`)
- `pull_request` ke `main` / `master`
- manual lewat tab **Actions → Build App → Run workflow**

Yang dilakukan workflow:

1. Checkout repo dan setup Rust `stable` (target `x86_64-pc-windows-msvc`) di runner `windows-latest`
2. Cache Cargo registry & `target/`
3. `cargo test --locked`
4. `cargo build --release --locked`
5. Upload `tempelin.exe` sebagai artifact **`tempelin-windows-x64`** (bisa diunduh dari halaman run Actions)

### Rilis otomatis

Push tag berawalan `v` untuk membuat GitHub Release otomatis:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

Workflow akan build release lalu melampirkan `tempelin.exe` ke GitHub Release tersebut.

---

## 📁 Struktur Proyek

```text
Tempelin/
├── .github/
│   └── workflows/
│       └── build.yml        # CI: test + build release + upload artifact
├── assets/
│   └── tray_icon.ico        # Ikon system tray (di-embed saat kompilasi)
├── src/
│   ├── main.rs              # Entry point, single-instance, init storage
│   ├── app.rs               # State utama & manajemen multi-viewport
│   ├── storage.rs           # Load & debounced auto-save (500 ms)
│   ├── tray.rs              # Ikon System Tray & menu konteks
│   ├── hotkey.rs            # Registrasi global hotkey
│   ├── reminder.rs          # Scheduler pengingat & Windows Toast
│   ├── images.rs            # Paste/drop gambar & lazy load tekstur
│   ├── context_watcher.rs   # Pemantau aplikasi aktif (catatan kontekstual)
│   ├── win32.rs             # Helper Win32 API (taskbar hide, TOPMOST, autostart, dll.)
│   ├── models/
│   │   ├── mod.rs           # StoreData
│   │   ├── note.rs          # Note, ChecklistItem, TextStyleRun, NoteTheme
│   │   └── settings.rs      # AppSettings
│   └── ui/
│       ├── mod.rs
│       ├── main_panel.rs    # Notes Manager (Notes/Archive/Trash)
│       ├── note_window.rs   # Jendela catatan & rich text editor
│       ├── quick_capture.rs # Popup Quick Capture
│       └── theme.rs         # Palet tema, tema kustom, font
├── Cargo.toml
├── Cargo.lock
└── README.md
```

---

## 💾 Lokasi Data

| Data                 | Path                                |
| :------------------- | :---------------------------------- |
| Catatan & pengaturan | `%APPDATA%\Tempelin\notes.json`     |
| Gambar tempelan      | `%APPDATA%\Tempelin\images\`        |
| Backup JSON korup    | `%APPDATA%\Tempelin\notes.json.bak` |

---

## 📄 Lisensi

Belum ditentukan. Tambahkan file `LICENSE` bila ingin mempublikasikan dengan lisensi tertentu (mis. MIT).

---

## 🤝 Kontribusi

1. Fork repo ini
2. Buat branch fitur (`git checkout -b fitur/nama-fitur`)
3. Commit perubahan (`git commit -m "feat: deskripsi"`)
4. Push ke branch (`git push origin fitur/nama-fitur`)
5. Buka Pull Request — GitHub Actions akan otomatis menjalankan test & build
